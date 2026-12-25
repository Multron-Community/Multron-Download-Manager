mod rules;
mod tracker_comms;
mod tracker_comms_http;
mod tracker_comms_udp;

pub use rules::{set_tracker_filter, set_tracker_rules};
pub use tracker_comms::*;
pub use tracker_comms_udp::UdpTrackerClient;

#[doc(hidden)]
pub fn read_untrusted(data: &[u8]) {
    if let Ok((answer, _)) =
        bencode::from_bytes_with_rest::<tracker_comms_http::TrackerResponse>(data)
    {
        let _ = answer.iter_peers().take(10_000).count();
        let _ = announce_interval(answer.interval, answer.min_interval);
    }
    let _ = bencode::from_bytes_with_rest::<tracker_comms_http::TrackerError>(data);
    for v6 in [false, true] {
        let _ = tracker_comms_udp::Response::parse(data, v6);
    }
}
