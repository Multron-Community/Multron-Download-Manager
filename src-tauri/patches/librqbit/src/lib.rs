#![warn(clippy::cast_possible_truncation)]

macro_rules! aframe {
    ($e:expr) => {{
        #[cfg(feature = "async-bt")]
        {
            async_backtrace::frame!($e)
        }
        #[cfg(not(feature = "async-bt"))]
        {
            $e
        }
    }};
}

#[macro_use]
mod stat_gen;

pub mod api;
mod api_error;
mod bitv;
mod bitv_factory;
mod chunk_tracker;
mod create_torrent_file;
mod dht_utils;
mod dial_pace;
mod error;
pub mod file_info;
mod file_ops;
#[cfg(feature = "http-api-client")]
pub mod http_api_client;
#[cfg(any(feature = "http-api", feature = "http-api-client"))]
pub mod http_api_types;
mod i2p;
mod ip_ranges;
pub mod limits;
mod line_guard;
mod listen;
mod merge_streams;
mod mse;
pub use i2p::{
    I2pOptions, I2pStatus, check_i2p, i2p_allows_tracker, i2p_name, i2p_only, i2p_status,
    is_i2p_address, is_i2p_url, set_i2p_mode,
};
mod ssl;
mod web_source;
mod webtorrent;
pub use librqbit_dualstack_sockets::set_dscp;
pub use mse::{
    ALLOW as ENCRYPTION_ALLOW, OFF as ENCRYPTION_OFF, REQUIRE as ENCRYPTION_REQUIRE,
    set_mode as set_encryption_mode,
};
pub use ssl::{expect_ssl_port, is_ssl_torrent, set_ssl_credentials, ssl_port, ssl_ready};
pub use tracker_comms::set_tracker_rules;
pub use tuning::{DownloadGate, Tuning, open_connections, set_download_gate, set_tuning, tuning};
pub use web_source::{WebSourcePeer, is_web_source_address, web_source_name};
pub use webtorrent::{
    is_webrtc_address, is_webtorrent_url, set_webtorrent, webrtc_name, webtorrent_enabled,
};
mod peer_connection;
mod peer_info_reader;
mod peer_sources;
mod piece_tracker;
pub use peer_sources::{SourcesOff, set_sources_off, sources_off};
mod read_ahead;
mod read_buf;
mod session;
mod session_persistence;
pub mod session_stats;
pub mod spawn_utils;

pub mod storage;
mod stream_connect;
mod torrent_state;
pub use torrent_state::initializing::FILES_MISSING;
#[cfg(feature = "tracing-subscriber-utils")]
pub mod tracing_subscriber_config_utils;
mod tuning;
mod type_aliases;
#[cfg(all(feature = "http-api", feature = "upnp-serve-adapter"))]
pub mod upnp_server_adapter;
mod vectored_traits;
#[cfg(feature = "watch")]
pub mod watch;

pub use error::{Error, Result};

pub use api::Api;
pub use api_error::{ApiError, WithStatus, WithStatusError};
pub use create_torrent_file::{CreateTorrentOptions, CreateTorrentResult, create_torrent};
pub use dht;
pub use librqbit_core::spawn_utils::spawn as librqbit_spawn;
pub use listen::{ListenerMode, ListenerOptions};
pub use peer_connection::PeerConnectionOptions;
pub use session::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, ListOnlyResponse,
    SUPPORTED_SCHEMES, Session, SessionOptions, SessionPersistenceConfig,
};
pub use stream_connect::ConnectionOptions;
pub use torrent_state::peer::stats::snapshot::{PeerStatsFilter, PeerStatsFilterState};
pub use torrent_state::{
    ManagedTorrent, ManagedTorrentShared, ManagedTorrentState, PIECE_ORDER_FIRST_LAST,
    PIECE_ORDER_SEQUENTIAL, TorrentMetadata, TorrentStats, TorrentStatsState,
};
pub use type_aliases::FileInfos;

pub use buffers::*;
pub use clone_to_owned::CloneToOwned;
pub use librqbit_core::magnet::*;
pub use librqbit_core::peer_id::*;
pub use librqbit_core::torrent_metainfo::*;

pub const fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub const fn client_name_and_version() -> &'static str {
    concat!("rqbit ", env!("CARGO_PKG_VERSION"))
}

pub fn try_increase_nofile_limit() -> anyhow::Result<u64> {
    allow_open_files(1024 * 1024)
}

pub fn allow_open_files(most: u64) -> anyhow::Result<u64> {
    Ok(rlimit::increase_nofile_limit(most)?)
}

#[doc(hidden)]
pub fn read_untrusted(data: &[u8]) {
    webtorrent::read_untrusted(data);
    i2p::read_untrusted(data);
    ssl::read_untrusted(data);
    let _ = peer_binary_protocol::Message::deserialize(data, &[]);
    let _ = peer_binary_protocol::Handshake::deserialize(data);
    if let Ok(meta) = librqbit_core::torrent_metainfo::torrent_from_bytes(data) {
        let _ = meta.info.data.validate();
    }
}

#[doc(hidden)]
pub fn sample_webrtc_offer() -> String {
    webtorrent::sample_offer()
}
