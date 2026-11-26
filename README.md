# RunescapeClientRust - 317

Rust rewrite of the 317 RuneScape client. First test revision used to prove out the overall approach (see the root project's [AGENTS.md](AGENTS.md) for priorities and conventions).

## Reference

Logic and structure are being ported with reference to [Jameskmonger/317refactor](https://github.com/Jameskmonger/317refactor/), a cleaned-up Java refactor of the original 317 client.

The original decompiled Java client lives in [`reference-java`](reference-java) (run via `reference-java/run.cmd`). A working 317 test server, [dozmus/runesource](https://github.com/dozmus/runesource), is vendored in [`server`](server) so the client has something to log in to.

## Screenshots

<!-- screenshots go here -->

## Benchmarks

Collected with the in-client bench tools (automatic boot-to-login-screen CSV, and F9 for a 50-frame in-game capture - see `AGENTS.md`). Boot numbers are from a release build (`cargo build --release`); in-game numbers are still TBD since the Rust port hasn't reached in-game rendering yet.

| Metric | Java (reference client) | Rust |
|---|---|---|
| Boot time to login screen | 2070 ms (2.07 s) | 125 ms (0.125 s) |
| Boot peak heap | 62.1 MB | 42.9 MB |
| In-game avg frame time | 20.1 ms (0.0201 s) | TBD |
| In-game avg FPS | 50 | TBD |
| In-game avg memory | 39.9 MB | TBD |

## Disclaimer

Educational purposes only. Not affiliated with or endorsed by Jagex Ltd. RuneScape is a trademark of Jagex Ltd.
