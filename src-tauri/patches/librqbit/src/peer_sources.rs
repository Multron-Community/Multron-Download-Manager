use std::collections::HashMap;
use std::sync::LazyLock;

use parking_lot::RwLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SourcesOff {
    pub dht: bool,
    pub pex: bool,
    pub lsd: bool,
}

static OFF: LazyLock<RwLock<HashMap<[u8; 20], SourcesOff>>> = LazyLock::new(Default::default);

pub fn set_sources_off(info_hash: [u8; 20], off: SourcesOff) -> bool {
    let mut all = OFF.write();
    let before = all.get(&info_hash).copied().unwrap_or_default();
    if off == SourcesOff::default() {
        all.remove(&info_hash);
    } else {
        all.insert(info_hash, off);
    }
    before != off
}

pub fn sources_off(info_hash: &[u8; 20]) -> SourcesOff {
    OFF.read().get(info_hash).copied().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_are_on_until_they_are_turned_off_for_one_torrent() {
        let (a, b) = ([0xa1; 20], [0xb2; 20]);
        assert_eq!(sources_off(&a), SourcesOff::default());
        let off = SourcesOff {
            dht: true,
            ..Default::default()
        };
        assert!(set_sources_off(a, off));
        assert!(!set_sources_off(a, off));
        assert_eq!(sources_off(&a), off);
        assert_eq!(sources_off(&b), SourcesOff::default());
        assert!(set_sources_off(a, SourcesOff::default()));
        assert_eq!(sources_off(&a), SourcesOff::default());
        assert!(!OFF.read().contains_key(&a));
    }
}
