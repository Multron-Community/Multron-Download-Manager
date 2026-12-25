use std::{
    collections::VecDeque,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use crate::{Error, Result, session::CheckedIncomingConnection, stream_connect::ConnectionKind};
use buffers::{ByteBuf, ByteBufOwned};
use futures::TryFutureExt;
use librqbit_core::{
    hash_id::Id20,
    lengths::{ChunkInfo, ValidPieceIndex},
    peer_id::try_decode_peer_id,
};
use parking_lot::RwLock;
use peer_binary_protocol::{
    Handshake, MAX_MSG_LEN, Message,
    extended::{
        ExtendedMessage, PeerExtendedMessageIds, handshake::ExtendedHandshake,
        ut_metadata::UtMetadata, ut_pex::UtPex,
    },
    serialize_piece_preamble,
};
use serde::{Deserialize, Serialize};
use serde_with::serde_as;
use tokio::time::timeout;
use tracing::{Instrument, debug, trace, trace_span};

use crate::{
    read_buf::ReadBuf,
    spawn_utils::BlockingSpawner,
    stream_connect::StreamConnector,
    type_aliases::{BoxAsyncReadVectored, BoxAsyncWrite},
};

const UTP_AFTER_TCP_CLOSED: Duration = Duration::from_secs(4);

fn closed_in_handshake(e: &Error) -> bool {
    matches!(
        e,
        Error::PeerDisconnectedReadingHandshake
            | Error::ReadHandshake(_)
            | Error::WriteHandshake(_)
    )
}

pub trait PeerConnectionHandler {
    fn on_connected(&self, _connection_time: Duration) {}
    fn should_send_bitfield(&self) -> bool;
    fn should_unchoke_at_start(&self) -> bool {
        true
    }
    fn serialize_bitfield_message_to_buf(&self, buf: &mut [u8]) -> anyhow::Result<usize>;
    fn on_handshake(&self, handshake: Handshake, ckind: ConnectionKind) -> anyhow::Result<()>;
    fn on_extended_handshake(
        &self,
        extended_handshake: &ExtendedHandshake<ByteBuf>,
    ) -> anyhow::Result<()>;
    async fn on_received_message(&self, msg: Message<'_>) -> anyhow::Result<()>;
    fn should_transmit_have(&self, id: ValidPieceIndex) -> bool;
    async fn before_upload(&self, _bytes: u32) -> crate::Result<()> {
        Ok(())
    }
    fn on_uploaded_bytes(&self, bytes: u32);
    fn read_chunk(&self, chunk: &ChunkInfo, buf: &mut [u8]) -> anyhow::Result<()>;
    fn update_my_extended_handshake(
        &self,
        _handshake: &mut ExtendedHandshake<ByteBuf>,
    ) -> anyhow::Result<()> {
        Ok(())
    }
    fn client_name_and_version(&self) -> &str {
        crate::client_name_and_version()
    }
}

#[derive(Debug)]
pub enum WriterRequest {
    Message(Message<'static>),
    UtMetadata(UtMetadata<ByteBufOwned>),
    UtPex(UtPex<ByteBufOwned>),
    ReadChunkRequest(ChunkInfo),
    Disconnect(anyhow::Result<()>),
}

#[serde_as]
#[derive(Default, Debug, Copy, Clone, Serialize, Deserialize, Eq, PartialEq)]
pub struct PeerConnectionOptions {
    #[serde_as(as = "Option<serde_with::DurationSeconds>")]
    pub connect_timeout: Option<Duration>,

    #[serde_as(as = "Option<serde_with::DurationSeconds>")]
    pub read_write_timeout: Option<Duration>,

    #[serde_as(as = "Option<serde_with::DurationSeconds>")]
    pub keep_alive_interval: Option<Duration>,

    pub max_request_window: Option<usize>,
}

pub(crate) struct PeerConnection<H> {
    handler: H,
    addr: SocketAddr,
    info_hash: Id20,
    peer_id: Id20,
    options: PeerConnectionOptions,
    spawner: BlockingSpawner,
    connector: Arc<StreamConnector>,
}

#[cfg(not(feature = "miri"))]
pub(crate) async fn with_timeout<T>(
    name: &'static str,
    timeout_value: Duration,
    fut: impl std::future::Future<Output = Result<T>>,
) -> crate::Result<T> {
    match timeout(timeout_value, fut).await {
        Ok(v) => v,
        Err(_) => Err(Error::Timeout(name)),
    }
}

#[cfg(feature = "miri")]
pub(crate) async fn with_timeout<T>(
    _name: &'static str,
    _timeout_value: Duration,
    fut: impl std::future::Future<Output = Result<T>>,
) -> crate::Result<T> {
    fut.await
}

struct ManagePeerArgs {
    handshake_supports_extended: bool,
    read_buf: ReadBuf,
    write_buf: Box<[u8; MAX_MSG_LEN]>,
    read: BoxAsyncReadVectored,
    write: BoxAsyncWrite,
    outgoing_chan: tokio::sync::mpsc::UnboundedReceiver<WriterRequest>,
    have_broadcast: tokio::sync::broadcast::Receiver<ValidPieceIndex>,
}

impl<H: PeerConnectionHandler> PeerConnection<H> {
    pub fn new(
        addr: SocketAddr,
        info_hash: Id20,
        peer_id: Id20,
        handler: H,
        options: Option<PeerConnectionOptions>,
        spawner: BlockingSpawner,
        connector: Arc<StreamConnector>,
    ) -> Self {
        PeerConnection {
            handler,
            addr,
            info_hash,
            peer_id,
            spawner,
            options: options.unwrap_or_default(),
            connector,
        }
    }

    fn patient(&self, usual: Duration, over_i2p: Duration) -> Duration {
        if crate::i2p::is_i2p_address(&self.addr) {
            usual.max(over_i2p)
        } else {
            usual
        }
    }

    pub async fn manage_peer_incoming(
        &self,
        outgoing_chan: tokio::sync::mpsc::UnboundedReceiver<WriterRequest>,
        mut incoming: CheckedIncomingConnection,
        have_broadcast: tokio::sync::broadcast::Receiver<ValidPieceIndex>,
    ) -> Result<()> {
        use tokio::io::AsyncWriteExt;

        let rwtimeout = self
            .options
            .read_write_timeout
            .unwrap_or_else(|| Duration::from_secs(10));
        let rwtimeout = self.patient(rwtimeout, crate::i2p::READ_WRITE_TIMEOUT);

        if incoming.handshake.info_hash != self.info_hash {
            return Err(Error::WrongInfoHash);
        }

        if incoming.handshake.peer_id == self.peer_id {
            return Err(Error::ConnectingToOurselves);
        }

        trace!(
            "incoming connection: id={:?}",
            try_decode_peer_id(incoming.handshake.peer_id)
        );

        let mut write_buf = Box::new([0u8; MAX_MSG_LEN]);
        let my_handshake = Handshake::new(self.info_hash, self.peer_id);
        let hlen = my_handshake.serialize_unchecked_len(&mut *write_buf);
        with_timeout(
            "writing handshake",
            rwtimeout,
            incoming
                .writer
                .write_all(&write_buf[..hlen])
                .map_err(Error::WriteHandshake),
        )
        .await?;

        let handshake_supports_extended = incoming.handshake.supports_extended();

        self.handler
            .on_handshake(incoming.handshake, incoming.kind)
            .map_err(Error::Anyhow)?;

        self.manage_peer(ManagePeerArgs {
            handshake_supports_extended,
            read_buf: incoming.read_buf,
            write_buf,
            read: incoming.reader,
            write: incoming.writer,
            outgoing_chan,
            have_broadcast,
        })
        .await
    }

    pub async fn manage_peer_outgoing(
        &self,
        outgoing_chan: tokio::sync::mpsc::UnboundedReceiver<WriterRequest>,
        have_broadcast: tokio::sync::broadcast::Receiver<ValidPieceIndex>,
    ) -> Result<()> {
        use tokio::io::AsyncWriteExt;
        let rwtimeout = self
            .options
            .read_write_timeout
            .unwrap_or_else(|| Duration::from_secs(10));
        let rwtimeout = self.patient(rwtimeout, crate::i2p::READ_WRITE_TIMEOUT);

        let connect_timeout = self
            .options
            .connect_timeout
            .unwrap_or_else(|| Duration::from_secs(10));
        let connect_timeout = self.patient(connect_timeout, crate::i2p::CONNECT_TIMEOUT);
        if !crate::i2p::allows_peer(&self.info_hash.0, &self.addr) {
            return Err(Error::Anyhow(anyhow::anyhow!(
                "this torrent may not connect to {}",
                self.addr
            )));
        }

        let mut write_buf = Box::new([0u8; MAX_MSG_LEN]);
        let handshake = Handshake::new(self.info_hash, self.peer_id);
        let hsz = handshake.serialize_unchecked_len(&mut *write_buf);

        let was_tcp = AtomicBool::new(false);
        let open = async |encrypted: bool, utp: bool| {
            let now = Instant::now();
            let (ckind, mut read, mut write) = if utp {
                with_timeout(
                    "connecting",
                    connect_timeout.min(UTP_AFTER_TCP_CLOSED),
                    self.connector.connect_utp(self.addr),
                )
                .await?
            } else {
                with_timeout(
                    "connecting",
                    connect_timeout,
                    self.connector.connect(self.addr),
                )
                .await?
            };
            was_tcp.store(matches!(ckind, ConnectionKind::Tcp), Ordering::Relaxed);
            self.handler.on_connected(now.elapsed());
            let ssl = crate::ssl::is_ssl_torrent(&self.info_hash.0);
            if ssl {
                (read, write) = with_timeout(
                    "SSL handshake",
                    rwtimeout,
                    crate::ssl::connect(read, write, &self.info_hash.0)
                        .map_err(Error::ReadHandshake),
                )
                .await?;
            }
            if encrypted && !ssl {
                (read, write) = with_timeout(
                    "encrypted handshake",
                    rwtimeout,
                    crate::mse::connect(read, write, &self.info_hash.0, &write_buf[..hsz])
                        .map_err(Error::ReadHandshake),
                )
                .await?;
            } else {
                with_timeout(
                    "writing",
                    rwtimeout,
                    write
                        .write_all(&write_buf[..hsz])
                        .map_err(Error::WriteHandshake),
                )
                .await?;
            }
            let mut read_buf = ReadBuf::new();
            let h = read_buf.read_handshake(&mut read, rwtimeout).await?;
            Ok::<_, Error>((ckind, read, write, read_buf, h))
        };

        let ssl = crate::ssl::is_ssl_torrent(&self.info_hash.0);
        let plain = ssl || crate::web_source::is_made_up(&self.addr);
        let open_either_way = async |utp: bool| match crate::mse::mode() {
            _ if plain => open(false, utp).await,
            crate::mse::REQUIRE => open(true, utp).await,
            crate::mse::OFF => open(false, utp).await,
            _ => match open(false, utp).await {
                Err(e) if closed_in_handshake(&e) => {
                    if self.connector.is_paced(&self.addr) {
                        self.connector.pace().spent();
                    }
                    let opened = open(true, utp).await?;
                    debug!(addr = %self.addr, "connected with encryption");
                    Ok(opened)
                }
                other => other,
            },
        };

        let (ckind, read, write, read_buf, h) = match open_either_way(false).await {
            Err(e)
                if closed_in_handshake(&e)
                    && was_tcp.load(Ordering::Relaxed)
                    && self.connector.has_utp() =>
            {
                debug!(addr = %self.addr, "closed over TCP, trying uTP");
                open_either_way(true).await.map_err(|_| e)?
            }
            other => other?,
        };
        self.connector.pace().answered(&self.addr);

        async move {
            let handshake_supports_extended = h.supports_extended();
            trace!(
                peer_id=?h.peer_id,
                decoded_id=?try_decode_peer_id(h.peer_id),
                "connected",
            );
            if h.info_hash != self.info_hash {
                return Err(Error::WrongInfoHash);
            }

            if h.peer_id == self.peer_id {
                return Err(Error::ConnectingToOurselves);
            }

            self.handler.on_handshake(h, ckind).map_err(Error::Anyhow)?;

            self.manage_peer(ManagePeerArgs {
                handshake_supports_extended,
                read_buf,
                write_buf,
                read,
                write,
                outgoing_chan,
                have_broadcast,
            })
            .await
        }
        .instrument(trace_span!("", kind=%ckind))
        .await
    }

    async fn manage_peer(&self, args: ManagePeerArgs) -> Result<()> {
        let ManagePeerArgs {
            handshake_supports_extended,
            mut read_buf,
            mut write_buf,
            read,
            mut write,
            mut outgoing_chan,
            mut have_broadcast,
        } = args;
        let mut read: BoxAsyncReadVectored = Box::new(crate::read_ahead::ReadAhead::new(read));

        use tokio::io::AsyncWriteExt;

        let rwtimeout = self
            .options
            .read_write_timeout
            .unwrap_or_else(|| Duration::from_secs(10));
        let rwtimeout = self.patient(rwtimeout, crate::i2p::READ_WRITE_TIMEOUT);

        let extended_handshake: RwLock<Option<PeerExtendedMessageIds>> = RwLock::new(None);
        let extended_handshake_ref = &extended_handshake;
        let supports_extended = handshake_supports_extended;

        if supports_extended {
            let mut my_extended = ExtendedHandshake::new();
            my_extended.v = Some(ByteBuf(self.handler.client_name_and_version().as_bytes()));
            if !crate::web_source::is_made_up(&self.addr) {
                my_extended.yourip = Some(self.addr.ip().into());
            }
            self.handler
                .update_my_extended_handshake(&mut my_extended)
                .map_err(Error::Anyhow)?;
            let my_extended = Message::Extended(ExtendedMessage::Handshake(my_extended));
            trace!("sending extended handshake: {:?}", &my_extended);
            let esz = my_extended.serialize(&mut *write_buf, &Default::default)?;
            with_timeout(
                "writing extended handshake",
                rwtimeout,
                write.write_all(&write_buf[..esz]).map_err(Error::Write),
            )
            .await?;
        }

        let writer = async move {
            let keep_alive_interval = self
                .options
                .keep_alive_interval
                .unwrap_or_else(|| Duration::from_secs(120));

            if self.handler.should_send_bitfield() {
                let len = self
                    .handler
                    .serialize_bitfield_message_to_buf(&mut *write_buf)
                    .map_err(Error::Anyhow)?;
                with_timeout(
                    "writing bitfield",
                    rwtimeout,
                    write.write_all(&write_buf[..len]).map_err(Error::Write),
                )
                .await?;
                trace!("sent bitfield");
            }

            if self.handler.should_unchoke_at_start() {
                let len = Message::Unchoke.serialize(&mut *write_buf, &Default::default)?;
                with_timeout(
                    "writing",
                    rwtimeout,
                    write.write_all(&write_buf[..len]).map_err(Error::Write),
                )
                .await?;
                trace!("sent unchoke");
            }

            let mut broadcast_closed = false;
            let mut uploads: VecDeque<ChunkInfo> = VecDeque::new();

            loop {
                let req = loop {
                    let next_size = uploads.front().map_or(0, |c| c.size);
                    break tokio::select! {
                        biased;
                        r = have_broadcast.recv(), if !broadcast_closed => match r {
                            Ok(id) => {
                                if self.handler.should_transmit_have(id) {
                                     WriterRequest::Message(Message::Have(id.get()))
                                } else {
                                    continue
                                }
                            },
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                                broadcast_closed = true;
                                debug!("broadcast channel closed, will not poll it anymore");
                                continue
                            },
                            _ => continue
                        },
                        r = timeout(keep_alive_interval, outgoing_chan.recv()) => match r {
                            Ok(Some(WriterRequest::ReadChunkRequest(chunk))) => {
                                uploads.push_back(chunk);
                                continue;
                            }
                            Ok(Some(msg)) => msg,
                            Ok(None) => {
                                return Err(Error::TorrentIsNotLive);
                            }
                            Err(_) => WriterRequest::Message(Message::KeepAlive),
                        },
                        r = self.handler.before_upload(next_size), if next_size > 0 => {
                            r?;
                            match uploads.pop_front() {
                                Some(chunk) => WriterRequest::ReadChunkRequest(chunk),
                                None => continue,
                            }
                        }
                    };
                };

                tokio::task::yield_now().await;

                let mut uploaded_add = None;

                trace!("about to send: {:?}", &req);
                let ext_msg_ids = &|| {
                    extended_handshake_ref
                        .read()
                        .as_ref()
                        .map(|e| *e)
                        .unwrap_or_default()
                };

                let len = match req {
                    WriterRequest::Message(msg) => msg.serialize(&mut *write_buf, ext_msg_ids)?,
                    WriterRequest::UtMetadata(utm) => {
                        Message::Extended(ExtendedMessage::UtMetadata(utm.as_borrowed()))
                            .serialize(&mut *write_buf, ext_msg_ids)?
                    }
                    WriterRequest::UtPex(ut_pex) => {
                        Message::Extended(ExtendedMessage::UtPex(ut_pex.as_borrowed()))
                            .serialize(&mut *write_buf, ext_msg_ids)?
                    }
                    WriterRequest::ReadChunkRequest(chunk) => {
                        #[allow(unused_mut)]
                        let mut skip_reading_for_e2e_tests = false;

                        #[cfg(test)]
                        {
                            use crate::tests::test_util::TestPeerMetadata;
                            use tracing::warn;
                            let tpm = TestPeerMetadata::from_peer_id(self.peer_id);
                            use rand::RngExt;
                            if rand::rng().random_bool(tpm.disconnect_probability()) {
                                return Err(Error::TestDisconnect);
                            }

                            #[allow(clippy::cast_possible_truncation)]
                            let sleep_ms = (rand::rng().random::<f64>()
                                * (tpm.max_random_sleep_ms as f64))
                                as u64;
                            if sleep_ms > 0 {
                                tokio::time::sleep(Duration::from_millis(sleep_ms)).await;
                            }

                            if rand::rng().random_bool(tpm.bad_data_probability()) {
                                warn!(
                                    "will NOT actually read the data to simulate a malicious peer that sends garbage"
                                );
                                write_buf.fill(0);
                                skip_reading_for_e2e_tests = true;
                            }
                        }

                        let preamble_len = serialize_piece_preamble(&chunk, &mut *write_buf);
                        let full_len = preamble_len + chunk.size as usize;
                        if !skip_reading_for_e2e_tests {
                            self.spawner
                                .block_in_place_with_semaphore(|| {
                                    self.handler
                                        .read_chunk(&chunk, &mut write_buf[preamble_len..full_len])
                                })
                                .await
                                .map_err(Error::ReadChunk)?;
                        }

                        uploaded_add = Some(chunk.size);
                        full_len
                    }
                    WriterRequest::Disconnect(res) => {
                        trace!("disconnect requested, closing writer");
                        match res {
                            Ok(()) => return Err(Error::Disconnect),
                            Err(e) => return Err(Error::DisconnectWithSource(e)),
                        }
                    }
                };

                with_timeout(
                    "writing",
                    rwtimeout,
                    write.write_all(&write_buf[..len]).map_err(Error::Write),
                )
                .await?;

                if let Some(uploaded_add) = uploaded_add {
                    self.handler.on_uploaded_bytes(uploaded_add)
                }
            }

            #[allow(unreachable_code)]
            Ok::<_, Error>(())
        };

        let reader = async move {
            loop {
                let message = read_buf.read_message(&mut read, rwtimeout).await?;
                trace!("received: {:?}", &message);

                tokio::task::yield_now().await;

                if let Message::Extended(ExtendedMessage::Handshake(h)) = &message {
                    *extended_handshake_ref.write() = Some(h.peer_extended_messages());
                    self.handler
                        .on_extended_handshake(h)
                        .map_err(Error::Anyhow)?;
                } else {
                    self.handler
                        .on_received_message(message)
                        .await
                        .map_err(Error::Anyhow)?;
                }
            }

            #[allow(unreachable_code)]
            Ok::<_, Error>(())
        };

        tokio::select! {
            r = reader => {
                if let Err(e) = r.as_ref() {
                    trace!("reader finished with error: {e:#}");
                } else {
                    trace!("reader finished without error");
                }
                r
            }
            r = writer => {
                if let Err(e) = r.as_ref() {
                    trace!("writer finished with error: {e:#}");
                } else {
                    trace!("writer finished without error");
                }
                r
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use librqbit_utp::UtpSocketUdp;
    use parking_lot::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;
    use crate::stream_connect::StreamConnectorArgs;

    #[derive(Default)]
    struct Shook(Mutex<Option<ConnectionKind>>);

    impl PeerConnectionHandler for &Shook {
        fn should_send_bitfield(&self) -> bool {
            false
        }
        fn serialize_bitfield_message_to_buf(&self, _: &mut [u8]) -> anyhow::Result<usize> {
            Ok(0)
        }
        fn on_handshake(&self, _: Handshake, kind: ConnectionKind) -> anyhow::Result<()> {
            *self.0.lock() = Some(kind);
            anyhow::bail!("seen")
        }
        fn on_extended_handshake(&self, _: &ExtendedHandshake<ByteBuf>) -> anyhow::Result<()> {
            Ok(())
        }
        async fn on_received_message(&self, _: Message<'_>) -> anyhow::Result<()> {
            Ok(())
        }
        fn should_transmit_have(&self, _: ValidPieceIndex) -> bool {
            false
        }
        fn on_uploaded_bytes(&self, _: u32) {}
        fn read_chunk(&self, _: &ChunkInfo, _: &mut [u8]) -> anyhow::Result<()> {
            Ok(())
        }
    }

    async fn utp_on_this_computer() -> Arc<UtpSocketUdp> {
        UtpSocketUdp::new_udp((Ipv4Addr::LOCALHOST, 0).into())
            .await
            .unwrap()
    }

    async fn connection_to_a_peer_that_closes_tcp(
        with_utp: bool,
    ) -> (Option<ConnectionKind>, Error) {
        let (peer, tcp) = loop {
            let peer = utp_on_this_computer().await;
            if let Ok(tcp) = tokio::net::TcpListener::bind(peer.bind_addr()).await {
                break (peer, tcp);
            }
        };
        let addr = peer.bind_addr();
        let info_hash = Id20::new([7; 20]);
        tokio::spawn(async move {
            loop {
                drop(tcp.accept().await);
            }
        });
        tokio::spawn(async move {
            let (mut r, mut w) = peer.accept().await.unwrap().split();
            let mut buf = [0u8; 68];
            r.read_exact(&mut buf).await.unwrap();
            let len =
                Handshake::new(info_hash, Id20::new([9; 20])).serialize_unchecked_len(&mut buf);
            w.write_all(&buf[..len]).await.unwrap();
            w.flush().await.unwrap();
            r.read_exact(&mut buf).await.ok();
        });

        let connector = StreamConnector::new(StreamConnectorArgs {
            enable_tcp: true,
            utp_socket: if with_utp {
                Some(utp_on_this_computer().await)
            } else {
                None
            },
            ..Default::default()
        })
        .await
        .unwrap();
        let shook = Shook::default();
        let connection = PeerConnection::new(
            addr,
            info_hash,
            Id20::new([8; 20]),
            &shook,
            None,
            BlockingSpawner::new(1),
            Arc::new(connector),
        );
        let (_requests, outgoing) = tokio::sync::mpsc::unbounded_channel();
        let (_have, have) = tokio::sync::broadcast::channel(1);
        let error = tokio::time::timeout(
            Duration::from_secs(20),
            connection.manage_peer_outgoing(outgoing, have),
        )
        .await
        .unwrap()
        .unwrap_err();
        let kind = *shook.0.lock();
        (kind, error)
    }

    #[tokio::test]
    async fn a_peer_that_closes_tcp_is_asked_over_utp() {
        let (kind, _) = connection_to_a_peer_that_closes_tcp(true).await;
        assert!(matches!(kind, Some(ConnectionKind::Utp)), "{kind:?}");
    }

    #[tokio::test]
    async fn without_utp_the_first_error_stays() {
        let (kind, error) = connection_to_a_peer_that_closes_tcp(false).await;
        assert!(kind.is_none());
        assert!(closed_in_handshake(&error), "{error:?}");
    }
}
