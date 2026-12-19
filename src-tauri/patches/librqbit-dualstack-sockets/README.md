# librqbit-dualstack-sockets 0.7.0 with one change

This is a copy of [librqbit-dualstack-sockets](https://github.com/ikatson/librqbit-dualstack-sockets) 0.7.0 by Igor Katson, under the Apache License 2.0 (see `LICENSE`).

Changed by Multron Download Manager: on Windows, UDP sockets are told to ignore "port unreachable" answers (`SIO_UDP_CONNRESET` and `SIO_UDP_NETRESET`, in `src/windows_udp.rs`). Without this, one closed peer makes the next receive fail with error 10054, and that ended all uTP connections until the app was restarted. `src/socket.rs` has a test for this. The comments and the tests of the original were left out.

Remove this folder and its line in `src-tauri/Cargo.toml` once a released version has the fix.
