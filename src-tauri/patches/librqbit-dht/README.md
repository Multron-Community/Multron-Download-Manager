# librqbit-dht 9.1.0, changed for Multron Download Manager

This is the `librqbit-dht` crate 9.1.0 by Igor Katson (https://github.com/ikatson/rqbit), Apache-2.0, see `LICENSE`.
`src-tauri/Cargo.toml` uses it in place of the crate from crates.io.

Changes:

- `src/search_order.rs` (new), `src/dht.rs`: a search asks the addresses closest to the torrent first, 24 at a time, and stops when the closest ones have answered. Before, hundreds of addresses were asked at once.
- `src/dht.rs`, `src/persistence.rs`: saved addresses are checked slowly in the background and do not delay a search.

The comments and the tests that need files from the upstream repository were left out.
