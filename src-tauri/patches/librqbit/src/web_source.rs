use std::{
    collections::HashMap,
    net::{IpAddr, Ipv6Addr, SocketAddr},
    sync::{Arc, LazyLock},
};

use parking_lot::RwLock;
use tokio::io::DuplexStream;

use crate::{
    session::{Session, Via},
    stream_connect::ConnectionKind,
    type_aliases::BoxAsyncReadVectored,
    vectored_traits::AsyncReadVectoredIntoCompat,
};

const PREFIX: [u8; 6] = [0xfd, 0x77, 0x65, 0x62, 0x73, 0x72];

struct Known {
    name: String,
    wrong: Vec<u32>,
}

static KNOWN: LazyLock<RwLock<HashMap<IpAddr, Known>>> = LazyLock::new(Default::default);

pub fn is_web_source_address(addr: &SocketAddr) -> bool {
    matches!(addr.ip(), IpAddr::V6(ip) if ip.octets()[..6] == PREFIX)
}

pub fn web_source_name(addr: &SocketAddr) -> Option<String> {
    KNOWN.read().get(&addr.ip()).map(|k| k.name.clone())
}

pub(crate) fn sent_wrong_data(addr: &SocketAddr, piece: u32) {
    if is_web_source_address(addr)
        && let Some(known) = KNOWN.write().get_mut(&addr.ip())
    {
        known.wrong.push(piece);
    }
}

pub(crate) fn is_made_up(addr: &SocketAddr) -> bool {
    crate::i2p::is_i2p_address(addr)
        || crate::webtorrent::is_webrtc_address(addr)
        || is_web_source_address(addr)
}

pub struct WebSourcePeer(IpAddr);

impl WebSourcePeer {
    pub fn new(name: &str) -> Self {
        let mut octets = [0u8; 16];
        octets[..6].copy_from_slice(&PREFIX);
        octets[6..].copy_from_slice(&rand::random::<[u8; 10]>());
        let ip: IpAddr = Ipv6Addr::from(octets).into();
        KNOWN.write().insert(
            ip,
            Known {
                name: name.to_string(),
                wrong: Vec::new(),
            },
        );
        Self(ip)
    }

    pub fn address(&self) -> SocketAddr {
        SocketAddr::new(self.0, 1)
    }

    pub fn wrong_pieces(&self) -> Vec<u32> {
        KNOWN
            .read()
            .get(&self.0)
            .map(|k| k.wrong.clone())
            .unwrap_or_default()
    }

    pub async fn join(&self, session: &Arc<Session>, stream: DuplexStream) -> anyhow::Result<()> {
        let (r, w) = tokio::io::split(stream);
        let r: BoxAsyncReadVectored = Box::new(r.into_vectored_compat());
        let (live, peer) = session
            .clone()
            .check_incoming(
                self.address(),
                ConnectionKind::Web,
                r,
                Box::new(w),
                Via::Web,
            )
            .await?;
        live.add_incoming_peer(peer)?;
        Ok(())
    }
}

impl Drop for WebSourcePeer {
    fn drop(&mut self) {
        KNOWN.write().remove(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_web_source_has_an_address_of_its_own_while_it_lives() {
        let one = WebSourcePeer::new("a.example");
        let two = WebSourcePeer::new("b.example");
        let addr = one.address();
        assert_ne!(addr, two.address());
        assert!(is_web_source_address(&addr) && is_made_up(&addr));
        assert!(!crate::webtorrent::is_webrtc_address(&addr));
        assert!(!crate::i2p::is_i2p_address(&addr));
        assert_eq!(web_source_name(&addr).as_deref(), Some("a.example"));
        assert!(one.wrong_pieces().is_empty());
        sent_wrong_data(&addr, 7);
        assert_eq!(one.wrong_pieces(), [7]);
        assert!(two.wrong_pieces().is_empty());
        drop(one);
        assert_eq!(web_source_name(&addr), None);
        assert!(!is_made_up(&"192.168.1.2:6881".parse().unwrap()));
        sent_wrong_data(&"192.168.1.2:6881".parse().unwrap(), 1);
    }
}
