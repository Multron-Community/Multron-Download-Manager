# librqbit-core 9.1.0, changed for Multron Download Manager

This is the `librqbit-core` crate 9.1.0 by Igor Katson (https://github.com/ikatson/rqbit), Apache-2.0, see `LICENSE`.
`src-tauri/Cargo.toml` uses it in place of the crate from crates.io.

Changes:

- `src/torrent_metainfo.rs`: a `/`, a `\` or a zero byte inside a file name of a torrent is replaced with `_` (`without_separators()`). Before, the whole torrent was refused. Names such as `..` are still refused.
- The unused `memchr` dependency was removed.

The comments and the tests that need files from the upstream repository were left out.
