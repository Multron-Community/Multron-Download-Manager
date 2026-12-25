# librqbit-tracker-comms 9.1.0, changed for Multron Download Manager

This is the `librqbit-tracker-comms` crate 9.1.0 by Igor Katson (https://github.com/ikatson/rqbit), Apache-2.0, see `LICENSE`.
`src-tauri/Cargo.toml` uses it in place of the crate from crates.io.

Changes:

- `src/rules.rs` (new): own address for trackers, protection of local addresses, and a filter for blocked addresses.
- `src/tracker_comms_http.rs`: answers are limited to 8 MB, and one broken entry in the list of peers does not spoil the others.
- `src/tracker_comms.rs`: a tracker that does not answer is asked again later and later, trackers can be asked at once, and the time of the next question can be read. WebTorrent and I2P trackers are passed on to the app.

The comments and the tests that need files from the upstream repository were left out.
