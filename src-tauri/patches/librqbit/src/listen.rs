use std::{
    net::{Ipv6Addr, SocketAddr},
    sync::Arc,
};

use anyhow::Context;
use librqbit_dualstack_sockets::{BindOpts, TcpListener};
use librqbit_utp::{BindDevice, UtpSocketUdp, UtpSocketUdpOpts};
use tokio::io::AsyncWrite;
use tokio_util::sync::CancellationToken;
use tracing::info;

use crate::{
    line_guard::WatchedWriter, stream_connect::ConnectionKind, vectored_traits::AsyncReadVectored,
};

pub(crate) struct ListenResult {
    pub tcp_socket: Option<TcpListener>,
    pub utp_socket: Option<Arc<UtpSocketUdp>>,
    pub enable_upnp_port_forwarding: bool,
    pub addr: SocketAddr,
    pub announce_port: Option<u16>,
    pub max_pending_incoming_handshake_checks: usize,
}

#[derive(Debug, Clone, Copy)]
pub enum ListenerMode {
    TcpOnly,
    UtpOnly,
    TcpAndUtp,
}

pub const DEFAULT_MAX_PENDING_INCOMING_HANDSHAKE_CHECKS: usize = 256;

impl ListenerMode {
    pub fn tcp_enabled(&self) -> bool {
        match self {
            ListenerMode::TcpOnly => true,
            ListenerMode::UtpOnly => false,
            ListenerMode::TcpAndUtp => true,
        }
    }

    pub fn utp_enabled(&self) -> bool {
        match self {
            ListenerMode::TcpOnly => false,
            ListenerMode::UtpOnly => true,
            ListenerMode::TcpAndUtp => true,
        }
    }
}

const MTU_FOR_EVERY_LINE: std::num::NonZeroUsize = std::num::NonZeroUsize::new(1400).unwrap();

#[derive(Debug, Clone)]
pub struct ListenerOptions {
    pub mode: ListenerMode,
    pub listen_addr: SocketAddr,
    pub enable_upnp_port_forwarding: bool,
    pub utp_opts: Option<librqbit_utp::SocketOpts>,
    pub announce_port: Option<u16>,
    pub ipv4_only: bool,
    pub max_pending_incoming_handshake_checks: usize,
}

impl Default for ListenerOptions {
    fn default() -> Self {
        Self {
            mode: ListenerMode::TcpOnly,
            listen_addr: (Ipv6Addr::UNSPECIFIED, 0).into(),
            enable_upnp_port_forwarding: false,
            utp_opts: None,
            announce_port: None,
            ipv4_only: false,
            max_pending_incoming_handshake_checks: DEFAULT_MAX_PENDING_INCOMING_HANDSHAKE_CHECKS,
        }
    }
}

impl ListenerOptions {
    pub(crate) async fn start(
        mut self,
        parent_span: Option<tracing::Id>,
        cancellation_token: CancellationToken,
        bind_device: Option<&BindDevice>,
    ) -> anyhow::Result<ListenResult> {
        let mut utp_opts = self.utp_opts.take().unwrap_or_default();
        utp_opts.cancellation_token = cancellation_token.clone();
        utp_opts.parent_span = parent_span;
        utp_opts.dont_wait_for_lastack = true;
        utp_opts.link_mtu.get_or_insert(MTU_FOR_EVERY_LINE);

        let mut listen_addr = if self.ipv4_only {
            if self.listen_addr.is_ipv6() && self.listen_addr.ip().is_unspecified() {
                SocketAddr::from(([0, 0, 0, 0], self.listen_addr.port()))
            } else {
                self.listen_addr
            }
        } else {
            self.listen_addr
        };

        let tcp_socket = if self.mode.tcp_enabled() {
            let listener = TcpListener::bind_tcp(
                listen_addr,
                BindOpts {
                    request_dualstack: !self.ipv4_only,
                    reuseport: false,
                    device: bind_device,
                },
            )
            .context("error starting TCP listener")?;
            listen_addr = listener.bind_addr();
            info!(
                "Listening on TCP {:?} for incoming peer connections",
                listen_addr
            );
            Some(listener)
        } else {
            None
        };

        let utp_socket = if self.mode.utp_enabled() {
            let bind_result = UtpSocketUdp::new_udp_with_opts(
                listen_addr,
                utp_opts,
                UtpSocketUdpOpts { bind_device },
            )
            .await;
            match bind_result {
                Ok(sock) => {
                    listen_addr = sock.bind_addr();
                    info!(
                        "Listening on UDP {:?} for incoming uTP peer connections",
                        listen_addr
                    );
                    Some(sock)
                }
                Err(e) if tcp_socket.is_some() => {
                    tracing::error!("Error listening on UDP {listen_addr:?}: {e:#}");
                    None
                }
                Err(e) => {
                    return Err(e.into());
                }
            }
        } else {
            None
        };

        let announce_port = if let Some(p) = self.announce_port {
            Some(p)
        } else if listen_addr.ip().is_loopback() {
            None
        } else {
            Some(listen_addr.port())
        };
        Ok(ListenResult {
            tcp_socket,
            utp_socket,
            announce_port,
            addr: listen_addr,
            enable_upnp_port_forwarding: self.enable_upnp_port_forwarding,
            max_pending_incoming_handshake_checks: self.max_pending_incoming_handshake_checks,
        })
    }
}

pub(crate) trait Accept {
    const KIND: ConnectionKind;

    async fn accept(
        &self,
    ) -> anyhow::Result<(
        SocketAddr,
        (
            impl AsyncReadVectored + Send + 'static,
            impl AsyncWrite + Unpin + Send + 'static,
        ),
    )>;
}

impl Accept for TcpListener {
    const KIND: ConnectionKind = ConnectionKind::Tcp;
    async fn accept(
        &self,
    ) -> anyhow::Result<(
        SocketAddr,
        (
            impl AsyncReadVectored + Send + 'static,
            impl AsyncWrite + Send + 'static,
        ),
    )> {
        let (stream, addr) = self.accept().await.context("error accepting TCP")?;
        let (read, write) = stream.into_split();
        Ok((addr, (read, WatchedWriter::new(write))))
    }
}

impl Accept for Arc<UtpSocketUdp> {
    const KIND: ConnectionKind = ConnectionKind::Utp;
    async fn accept(
        &self,
    ) -> anyhow::Result<(
        SocketAddr,
        (
            impl AsyncReadVectored + Send + 'static,
            impl AsyncWrite + Unpin + Send + 'static,
        ),
    )> {
        let stream = self.accept().await.context("error accepting uTP")?;
        let addr = stream.remote_addr();
        let (read, write) = stream.split();
        Ok((addr, (read, write)))
    }
}

#[cfg(test)]
mod packet_tests {
    use std::{net::Ipv4Addr, num::NonZeroUsize, sync::Mutex};

    use tokio::{io::AsyncWriteExt, net::UdpSocket};

    use super::*;

    async fn socket(link_mtu: NonZeroUsize) -> Arc<UtpSocketUdp> {
        UtpSocketUdp::new_udp_with_opts(
            (Ipv4Addr::LOCALHOST, 0).into(),
            librqbit_utp::SocketOpts {
                link_mtu: Some(link_mtu),
                ..Default::default()
            },
            UtpSocketUdpOpts { bind_device: None },
        )
        .await
        .unwrap()
    }

    async fn send(stream: &mut librqbit_utp::UtpStreamWriteHalf, len: usize) {
        stream.write_all(&vec![5u8; len]).await.unwrap();
        stream.flush().await.unwrap();
    }

    async fn receive(stream: &mut librqbit_utp::UtpStreamReadHalf, len: usize) {
        use tokio::io::AsyncReadExt;
        let mut all = vec![0u8; len];
        stream.read_exact(&mut all).await.unwrap();
        assert!(all.iter().all(|b| *b == 5));
    }

    #[tokio::test]
    async fn large_packets_from_a_peer_do_not_make_ours_too_large_for_the_line() {
        let ours = socket(MTU_FOR_EVERY_LINE).await;
        let theirs = socket(NonZeroUsize::new(1500).unwrap()).await;
        let relay = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let relay_addr = relay.local_addr().unwrap();
        let their_addr = theirs.bind_addr();
        let sizes: Arc<Mutex<(usize, usize)>> = Default::default();
        let seen = sizes.clone();
        tokio::spawn(async move {
            let mut buf = vec![0u8; 65536];
            let mut our_addr = None;
            while let Ok((n, from)) = relay.recv_from(&mut buf).await {
                let to = if from == their_addr {
                    let mut s = seen.lock().unwrap();
                    s.1 = s.1.max(n);
                    our_addr
                } else {
                    our_addr = Some(from);
                    let mut s = seen.lock().unwrap();
                    s.0 = s.0.max(n);
                    Some(their_addr)
                };
                if let Some(to) = to {
                    let _ = relay.send_to(&buf[..n], to).await;
                }
            }
        });
        let (a, b) = tokio::join!(ours.connect(relay_addr), theirs.accept());
        let (mut our_read, mut our_write) = a.unwrap().split();
        let (mut their_read, mut their_write) = b.unwrap().split();
        const LEN: usize = 600_000;
        tokio::join!(send(&mut our_write, 1000), receive(&mut their_read, 1000));
        tokio::join!(send(&mut their_write, LEN), receive(&mut our_read, LEN));
        tokio::join!(send(&mut our_write, LEN), receive(&mut their_read, LEN));
        let (from_us, from_them) = *sizes.lock().unwrap();
        assert!(
            from_them > 1400,
            "the peer never sent a large packet: {from_them}"
        );
        assert!(
            from_us > 1000 && from_us <= 1400 - 28,
            "we sent {from_us} bytes"
        );
    }
}
