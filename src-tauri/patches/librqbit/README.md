# librqbit 9.1.0, changed for Multron Download Manager

This is the `librqbit` crate 9.1.0 by Igor Katson (https://github.com/ikatson/rqbit), Apache-2.0, see `LICENSE`.
`src-tauri/Cargo.toml` uses it in place of the crate from crates.io.

Changes:

- `src/mse.rs`: protocol encryption (MSE/PE). Incoming peers may use it, and a peer that refuses a plain connection is asked again with encryption.
- `src/piece_tracker.rs`, `src/torrent_state/live`: pieces that few connected peers have are asked for first. When there are plenty of copies the order stays the same as before.
- `src/torrent_state/live/mod.rs`: `ratelimits()`, `add_peer()` and `add_peers_from()`, so the app can set a limit for one torrent and add peers to it while it runs.
- `src/session.rs`: `ask_trackers()` asks a list of trackers for peers of a torrent that is already running.

The tests that need files from the upstream repository were left out.
