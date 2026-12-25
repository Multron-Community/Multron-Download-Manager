use crate::constants::{IPV4_HEADER, IPV6_HEADER, UDP_HEADER, UTP_HEADER};

#[derive(Clone, Copy, Debug)]
pub struct SegmentSizes {
    min_ss: u16,
    max_ss: u16,
    limit_ss: u16,

    cooldown_remaining_packets: u16,
    cooldown_max_packets: u16,
}

pub struct SegmentSizesConfig {
    pub is_ipv4: bool,
    pub link_mtu: u16,
    pub probe_expiry_cooldown_packets: u16,
}

impl Default for SegmentSizesConfig {
    fn default() -> Self {
        Self {
            is_ipv4: true,
            link_mtu: 1500,
            probe_expiry_cooldown_packets: 3,
        }
    }
}

impl SegmentSizes {
    pub fn new(config: SegmentSizesConfig) -> Self {
        let ip_header_size = if config.is_ipv4 {
            IPV4_HEADER
        } else {
            IPV6_HEADER
        };
        let default_min_mtu = if config.is_ipv4 { 576 } else { 1280 };

        let calc = |mtu: u16| mtu - ip_header_size - UTP_HEADER - UDP_HEADER;

        let link_mtu = config
            .link_mtu
            .max(ip_header_size + UDP_HEADER + UTP_HEADER + 1);
        let min_mtu = default_min_mtu.min(link_mtu);
        let max_mtu = link_mtu;

        let min_ss = calc(min_mtu);
        let max_ss = calc(max_mtu);
        Self {
            min_ss,
            max_ss,
            limit_ss: max_ss,
            cooldown_remaining_packets: 1,
            cooldown_max_packets: config.probe_expiry_cooldown_packets,
        }
    }

    pub fn on_payload_delivered(&mut self, payload_size: usize) {
        let payload_size = payload_size.min(self.limit_ss as usize) as u16;
        self.min_ss = self.min_ss.max(payload_size);
        self.max_ss = self.max_ss.max(self.min_ss);
    }

    pub fn mss(&self) -> u16 {
        self.min_ss
    }

    pub fn max_ss(&self) -> u16 {
        self.max_ss
    }

    pub fn next_segment_size(&mut self) -> u16 {
        if self.cooldown_remaining_packets == 0 {
            self.cooldown_remaining_packets = self.cooldown_max_packets;
            return self.next_probe();
        }
        self.cooldown_remaining_packets = self.cooldown_remaining_packets.saturating_sub(1);
        self.min_ss
    }

    #[cfg(test)]
    pub fn set_probe_expiry_cooldown_max_packets(&mut self, new_value: u16) {
        self.cooldown_max_packets = new_value
    }

    fn next_probe(&self) -> u16 {
        (self.min_ss + (self.max_ss - self.min_ss) / 2 + 1).min(self.max_ss)
    }

    pub fn is_probing(&self) -> bool {
        self.next_probe() > self.min_ss
    }

    pub fn on_probe_failed(&mut self, size: usize) {
        self.max_ss = self
            .max_ss
            .min((size as u16).saturating_sub(1))
            .max(self.min_ss);
    }

    pub fn disarm_cooldown(&mut self) {
        self.cooldown_remaining_packets = 0;
    }

    pub fn log_debug(&self) -> impl std::fmt::Debug + '_ {
        struct D<'a>(&'a SegmentSizes);
        impl std::fmt::Debug for D<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "min_ss={}:max_ss={}", self.0.min_ss, self.0.max_ss)
            }
        }
        D(self)
    }
}

#[cfg(test)]
mod limit_tests {
    use super::*;

    #[test]
    fn a_larger_packet_from_the_peer_does_not_raise_the_limit() {
        let mut sizes = SegmentSizes::new(SegmentSizesConfig {
            link_mtu: 1400,
            ..Default::default()
        });
        let most = 1400 - IPV4_HEADER - UDP_HEADER - UTP_HEADER;
        sizes.on_payload_delivered(1452);
        assert_eq!(sizes.mss(), most);
        assert_eq!(sizes.max_ss(), most);
        for _ in 0..20 {
            assert!(sizes.next_segment_size() <= most);
        }
        sizes.on_payload_delivered(usize::MAX);
        assert_eq!(sizes.max_ss(), most);
    }

    #[test]
    fn a_failed_probe_is_still_corrected_by_a_later_delivery() {
        let mut sizes = SegmentSizes::new(SegmentSizesConfig {
            link_mtu: 1400,
            ..Default::default()
        });
        sizes.on_probe_failed(1000);
        assert_eq!(sizes.max_ss(), 999);
        sizes.on_payload_delivered(1200);
        assert_eq!((sizes.mss(), sizes.max_ss()), (1200, 1200));
    }
}
