use std::time::{Duration, Instant};

use tracing::event;

use crate::{
    congestion::CongestionController,
    constants::{RECOVERY_TRACING_LOG_LEVEL, SACK_DUP_THRESH},
    metrics::METRICS,
    raw::{Type, UtpHeader},
    seq_nr::SeqNr,
    stream_tx_segments::{OnAckResult, Pipe, Segments},
};

#[derive(Debug, Clone, Copy)]
pub struct Recovering {
    recovery_point: SeqNr,

    pub high_rxt: SeqNr,
    total_retransmitted_segments: usize,

    pub pipe_estimate: Pipe,

    cwnd: usize,
}

impl Recovering {
    pub fn recovery_point(&self) -> SeqNr {
        self.recovery_point
    }

    pub fn cwnd(&self) -> usize {
        self.cwnd.saturating_sub(self.pipe_estimate.pipe)
    }

    pub fn total_retransmitted_segments(&self) -> usize {
        self.total_retransmitted_segments
    }

    pub fn increment_total_transmitted_segments(&mut self) {
        self.total_retransmitted_segments += 1;
        METRICS.recovery_retransmitted_segments_count.increment(1);
    }
}

#[derive(Debug, Clone, Copy)]
enum RecoveryPhase {
    IgnoringUntilRecoveryPoint { recovery_point: SeqNr },
    CountingDuplicates { dup_acks: u8 },
    Recovering(Recovering),
}

#[derive(Debug, Clone, Copy)]
struct LastAck {
    window: u32,
    ack_nr: SeqNr,
}

fn count_sack_duplicates(
    header: &UtpHeader,
    _on_ack_result: &OnAckResult,
    prev_dup_acks: u8,
) -> u8 {
    match &header.extensions.selective_ack {
        Some(sack) => {
            let segments_past_first = sack.as_bitslice().count_ones();
            if segments_past_first >= SACK_DUP_THRESH as usize {
                event!(
                    RECOVERY_TRACING_LOG_LEVEL,
                    prev_dup_acks,
                    segments_past_first,
                    ?header.ack_nr,
                    "too many segments past first ACKed"
                );
                METRICS.duplicate_acks_received.increment(1);
                return SACK_DUP_THRESH;
            }

            METRICS.duplicate_acks_received.increment(1);
            prev_dup_acks + 1
        }
        None => 0,
    }
}

fn count_non_sack_duplicates(
    header: &UtpHeader,
    _on_ack_result: &OnAckResult,
    prev_dup_acks: u8,

    last_ack: &mut Option<LastAck>,
) -> u8 {
    let is_window_update = last_ack.is_some_and(|l| l.window != header.wnd_size);

    match *last_ack {
        Some(last)
            if header.htype == Type::ST_STATE
                && last.ack_nr == header.ack_nr
                && !is_window_update =>
        {
            METRICS.duplicate_acks_received.increment(1);
            let dup_acks = prev_dup_acks.saturating_add(1);
            event!(RECOVERY_TRACING_LOG_LEVEL, ?header.ack_nr, high_ack=?*last.ack_nr, ?dup_acks, "counted duplicate ACK in non-sack mode");
            dup_acks
        }
        _ => {
            *last_ack = Some(LastAck {
                window: header.wnd_size,
                ack_nr: header.ack_nr,
            });
            0
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Recovery {
    receiver_supports_sack: bool,
    last_ack: Option<LastAck>,
    phase: RecoveryPhase,
}

impl Recovery {
    pub fn new() -> Self {
        Self {
            receiver_supports_sack: false,
            last_ack: None,
            phase: RecoveryPhase::CountingDuplicates { dup_acks: 0 },
        }
    }

    #[allow(unused)]
    pub fn cwnd(&self) -> Option<usize> {
        match &self.phase {
            RecoveryPhase::Recovering(rec) => Some(rec.cwnd),
            _ => None,
        }
    }

    pub fn remaining_cwnd(&self, last_remote_window: u32) -> Option<usize> {
        match &self.phase {
            RecoveryPhase::Recovering(rec) => Some(
                rec.cwnd
                    .min(last_remote_window as usize)
                    .saturating_sub(rec.pipe_estimate.pipe),
            ),
            _ => None,
        }
    }

    pub fn is_recovering(&self) -> bool {
        matches!(self.phase, RecoveryPhase::Recovering { .. })
    }

    pub fn recovering_mut(&mut self) -> Option<&mut Recovering> {
        match &mut self.phase {
            RecoveryPhase::Recovering(rec) => Some(rec),
            _ => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_ack(
        &mut self,
        header: &UtpHeader,
        on_ack_result: &OnAckResult,
        tx_segs: &mut Segments,
        last_sent_seq_nr: SeqNr,
        congestion_controller: &mut dyn CongestionController,
        now: Instant,
        rtt: Duration,
    ) {
        self.receiver_supports_sack |= header.extensions.selective_ack.is_some();

        match &mut self.phase {
            RecoveryPhase::IgnoringUntilRecoveryPoint { recovery_point } => {
                if header.ack_nr >= *recovery_point {
                    event!(RECOVERY_TRACING_LOG_LEVEL, ?recovery_point, ?header.ack_nr, "exiting IgnoringUntilRecoveryPoint");
                    self.phase = RecoveryPhase::CountingDuplicates { dup_acks: 0 }
                }
            }
            RecoveryPhase::CountingDuplicates { dup_acks } => {
                let high_ack = match tx_segs.first_seq_nr() {
                    Some(s) => s - 1,
                    None => {
                        *dup_acks = 0;
                        return;
                    }
                };

                if self.receiver_supports_sack {
                    *dup_acks = count_sack_duplicates(header, on_ack_result, *dup_acks);
                } else {
                    *dup_acks = count_non_sack_duplicates(
                        header,
                        on_ack_result,
                        *dup_acks,
                        &mut self.last_ack,
                    );
                }

                let should_enter_recovery = *dup_acks >= SACK_DUP_THRESH;
                if !should_enter_recovery {
                    return;
                }

                congestion_controller.on_enter_recovery(now);

                let high_rxt = high_ack;
                let pipe_estimate = tx_segs.calc_pipe(high_rxt, last_sent_seq_nr, rtt, now);
                let cwnd = congestion_controller.sshthresh();

                let rec = Recovering {
                    recovery_point: last_sent_seq_nr,

                    high_rxt: high_ack,
                    total_retransmitted_segments: 0,

                    pipe_estimate,
                    cwnd,
                };

                METRICS.recovery_enter_count.increment(1);

                event!(RECOVERY_TRACING_LOG_LEVEL, ?rec.recovery_point, ?high_ack, high_data=?last_sent_seq_nr, ack_nr=?header.ack_nr, ?pipe_estimate, ?cwnd, ?rtt, "entered recovery");
                self.phase = RecoveryPhase::Recovering(rec);
            }
            RecoveryPhase::Recovering(rec) => {
                if header.ack_nr >= rec.recovery_point {
                    let mss = congestion_controller.smss();
                    let cwnd = congestion_controller
                        .sshthresh()
                        .min(tx_segs.calc_flight_size(last_sent_seq_nr).max(mss) + mss);
                    let sshthresh = rec.cwnd;
                    congestion_controller.on_recovered(cwnd, sshthresh);

                    event!(RECOVERY_TRACING_LOG_LEVEL, ?rec.recovery_point, ?header.ack_nr, prev_cwnd=rec.cwnd,
                        ?congestion_controller, ?rec.total_retransmitted_segments, ?rtt, "exited recovery");
                    self.phase = RecoveryPhase::CountingDuplicates { dup_acks: 0 };
                }
            }
        }
    }

    pub(crate) fn on_rto_timeout(&mut self, last_sent_seq_nr: SeqNr) {
        if let RecoveryPhase::Recovering(rec) = &self.phase {
            event!(
                RECOVERY_TRACING_LOG_LEVEL,
                recovery_point = ?last_sent_seq_nr,
                recovery_state=?rec,
                "on_rto_timeout: RTO during recovery. Ignoring duplicate acks until new recovery point."
            );
            METRICS.recovery_rto_during_recovery_count.increment(1);
            self.phase = RecoveryPhase::IgnoringUntilRecoveryPoint {
                recovery_point: last_sent_seq_nr,
            }
        }
    }
}

impl Default for Recovery {
    fn default() -> Self {
        Self::new()
    }
}
