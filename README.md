# RunescapeClientRust - 317

Rust rewrite of the 317 RuneScape client. First test revision used to prove out the overall approach (see the root project's [AGENTS.md](AGENTS.md) for priorities and conventions).

## Reference

Logic and structure are being ported with reference to [Jameskmonger/317refactor](https://github.com/Jameskmonger/317refactor/), a cleaned-up Java refactor of the original 317 client.

The original decompiled Java client lives in [`reference-java`](reference-java) (run via `reference-java/run.cmd`). A working 317 test server, [dozmus/runesource](https://github.com/dozmus/runesource), is vendored in [`server`](server) so the client has something to log in to.

## Screenshots

| SD | GPU | GPU Enhanced |
|---|---|---|
| ![SD](sd.png) | ![GPU](sd.png) | ![GPU Enhanced](sd.png) |

## Benchmarks

Collected with the in-client bench tools (automatic boot-to-login-screen CSV via `--bench`, and F9 for a 50-frame in-game capture). Both are release builds, both run in `highmem` mode, and both memory figures are the real OS process working set (`GetProcessMemoryInfo` on Rust, `tasklist` on Java) rather than the JVM's self-reported managed-heap figure, which excludes the JVM runtime/class loading/native libraries and understates Java's actual footprint.

| Metric | Java (reference client) | Rust Software |
|---|---|---|
| Boot time to login screen | 2324 ms (2.324 s) | 293 ms (0.293 s) |
| Boot peak working set | 207.1 MB | 96.5 MB |
| In-game avg frame time | 20.62 ms (0.02062 s) | 19.98 ms (0.01998 s) |
| In-game avg FPS | 48.5 | 50 |
| In-game avg working set | 198.3 MB | 144.3 MB |

## Disclaimer

Educational purposes only. Not affiliated with or endorsed by Jagex Ltd. RuneScape is a trademark of Jagex Ltd.
