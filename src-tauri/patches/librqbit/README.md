# librqbit 9.1.0, changed for Multron Download Manager

This is the `librqbit` crate 9.1.0 by Igor Katson (https://github.com/ikatson/rqbit), Apache-2.0, see `LICENSE`.
`src-tauri/Cargo.toml` uses it in place of the crate from crates.io.

Changes:

- `src/mse.rs`: protocol encryption (MSE/PE). Incoming peers may use it, and a peer that refuses a plain connection is asked again with encryption.
- `src/peer_connection.rs`, `src/stream_connect.rs`: a peer that takes the TCP connection and closes it in the handshake is tried over uTP, as qBittorrent does when it is set to uTP only.
- `src/piece_tracker.rs`, `src/torrent_state/live`: pieces that few connected peers have are asked for first. When there are plenty of copies the order stays the same as before.
- `src/torrent_state/live/mod.rs`: `ratelimits()`, `add_peer()` and `add_peers_from()`, so the app can set a limit for one torrent and add peers to it while it runs.
- `src/piece_tracker.rs`, `src/chunk_tracker.rs`: a piece that was being checked when the torrent was paused is queued again. Before, it was lost until the next start. A piece that could not be read back for the check is queued again too.
- `src/session.rs`: `ask_trackers()` asks a list of trackers for peers of a torrent that is already running.

The tests that need files from the upstream repository were left out.
