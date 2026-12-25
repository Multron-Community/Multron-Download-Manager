# librqbit-utp 0.7.0, changed for Multron Download Manager

This is the `librqbit-utp` crate 0.7.0 by Igor Katson (https://github.com/ikatson/librqbit-utp), Apache-2.0, see `LICENSE`.
`src-tauri/Cargo.toml` uses it in place of the crate from crates.io.

Changes:

- `src/mtu.rs`: a large packet from the other side does not raise the size of our own packets, so they are not cut in two on PPPoE lines.
- `src/seq_nr.rs`: packet numbers wrap around over the full 16 bits.
- `src/constants.rs`: the receive window is 4 MB, so senders far away are faster.

The comments and the tests that need files from the upstream repository were left out.
