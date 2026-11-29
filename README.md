# RunescapeClientRust - 317

Rust rewrite of the 317 RuneScape client. First test revision used to prove out the overall approach (see the root project's [AGENTS.md](AGENTS.md) for priorities and conventions).

## Reference

Logic and structure are being ported with reference to [Jameskmonger/317refactor](https://github.com/Jameskmonger/317refactor/), a cleaned-up Java refactor of the original 317 client.

The original decompiled Java client lives in [`reference-java`](reference-java) (run via `reference-java/run.cmd`). A working 317 test server, [dozmus/runesource](https://github.com/dozmus/runesource), is vendored in [`server`](server) so the client has something to log in to.

| Directory | What it is |
|---|---|
| [`client`](client) | The client itself. Builds for the desktop and for wasm. |
| [`bridge`](bridge) | Serves the web client and carries its WebSocket into the game server's TCP port. See [Web client](#web-client). |
| [`web`](web) | The page the web client is loaded by, and the script that builds it. |
| [`server`](server) | The vendored test server. |
| [`reference-java`](reference-java) | The decompiled Java client this is ported from. |

## Rendering backends

The client picks a renderer at startup, trying each in turn until one works: primary GPU, then secondary GPU, then the software blitter.

| Mode | API | Notes |
|---|---|---|
| Primary | Vulkan / Metal / DX12 | Default when available. |
| Secondary | OpenGL / DX11 | Fallback. |
| Software | CPU blit via `softbuffer` | Always available. No debug overlay, since it draws through wgpu. |

Switch at runtime from the **F12** debug overlay, or force one at startup with `--force-primary`, `--force-secondary`, `--force-software`.

## Debug overlay

**F12** toggles it. Shows FPS, process working set and the active backend, and offers live controls for VSync, the frame rate cap, draw distance and the renderer. On software it re-enables a GPU backend first, since the overlay itself renders through wgpu.

## Command line

| Flag | Effect |
|---|---|
| `--force-primary` / `--force-secondary` / `--force-software` | Pick the renderer at startup. |
| `--lowmem` | Low memory mode: 64px textures instead of 128px. |
| `--bench` | Write a boot timing CSV to `bench-results/`. |

In game, **F9** captures 50 frames of frame time and working set, also to `bench-results/`.

## config.txt

Lives next to the executable. The table lists the value used when a key is absent, which is not always what the shipped `config.txt` sets.

| Key | Default | Effect |
|---|---|---|
| `fps_limit` | `0` | Frame rate cap, `0` for unlimited. Only caps drawing; game logic and animation always run at the original 50Hz tick. |
| `vsync` | `false` | Wait for the display refresh before presenting. |
| `extended_map_chunks` | `0` | Load extra map beyond the normal 104 tile scene, `0`-`5`. Scene becomes `104 + chunks * 16` tiles, so `5` gives 184, matching the reference client's extended scene. Purely visual - the server still only knows the central 104, and walking is confined to it. |
| `draw_distance` | `0` | Draw distance in tiles, `0` to derive it from `extended_map_chunks` (`25 + chunks * 8`). Capped at 200, but above half the scene size it buys nothing. |
| `minimap_scroll_zoom` | `true` | Scroll wheel zooms the minimap. Not in the original client. |
| `world_scroll_zoom` | `true` | Scroll wheel zooms the 3D camera. Not in the original client. |
| `hide_roofs` | `false` | Always cull roofs using the player's plane instead of tracing toward the camera. Not in the original client. The shipped `config.txt` turns this on. |
| `on_demand` | `false` | Stream missing cache files over the network instead of skipping them. |

With `extended_map_chunks=0` and `draw_distance=0` the renderer reproduces the original client exactly: 104 tile scene, 25 tile draw distance, 3500 unit far clip. This is covered by tests in `client/src/config.rs`.

Draw distance costs real frame time once it is raised, because it is the number of tiles actually walked and drawn. Use the F12 slider to find a balance.

## Screenshots

| SD | GPU | GPU Enhanced |
|---|---|---|
| ![SD](sd.png) | ![GPU](hd.png) | ![GPU Enhanced](gpu2.png) |

## Benchmarks

Collected with the in-client bench tools (automatic boot-to-login-screen CSV via `--bench`, and F9 for a 50-frame in-game capture). Both are release builds, both run in `highmem` mode, and both memory figures are the real OS process working set (`GetProcessMemoryInfo` on Rust, `tasklist` on Java) rather than the JVM's self-reported managed-heap figure, which excludes the JVM runtime/class loading/native libraries and understates Java's actual footprint.

| Metric | Java (reference client) | Rust Software | Rust GPU |
|---|---|---|---|
| Boot time to login screen | 2324 ms (2.324 s) | 278 ms (0.278 s) | 238 ms (0.238 s) |
| Boot peak working set | 207.1 MB | 62.1 MB | 111.8 MB |
| In-game avg frame time | 20.62 ms (0.02062 s) | 20.00 ms (0.02000 s) | 2.22 ms (0.00222 s) |
| In-game avg FPS | 48.5 | 50 | 450.5 |
| In-game avg working set | 198.3 MB | 92.4 MB | 146.6 MB |

Java and the software renderer draw once per 50 Hz game tick, so those frame time rows are the
tick period rather than the real cost of a frame. The GPU capture was taken uncapped, so its
frame time is the real cost and its FPS is not comparable with the other two columns. The GPU
backend carries the Vulkan device, swapchain and texture arrays, so it holds more memory than
the software blitter despite drawing faster. All runs used `extended_map_chunks=0` and
`draw_distance=0`.

## Web client

The same client crate, compiled to wasm and run in a browser. It logs in and plays.

A browser cannot open the raw TCP socket the 317 protocol is spoken over, and it cannot read the
cache off disk either, so [`bridge`](bridge) stands in for both. It is a small Rust server that
serves the page, the wasm and the cache over HTTP, and carries a WebSocket byte for byte into a
TCP connection to the game server. It understands nothing about the protocol: a WebSocket message
is a chunk of the byte stream and nothing more.

Build it once:

```
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130   # match the wasm-bindgen in client/Cargo.lock
web/build.sh
```

Then serve it, with the game server running as usual:

```
cargo run --manifest-path bridge/Cargo.toml --release
```

and open <http://localhost:8080>. `--port`, `--game-host`, `--game-port`, `--web-dir` and
`--cache-dir` all override the defaults.

`web/check.mjs` loads the page in a headless browser, reports what it logged and leaves a
screenshot, which is how the web build is checked without a person at a keyboard. It will drive
a login and click into the world too:

```
node web/check.mjs http://localhost:8080 20 --login myname mypassword --world
```

### What differs from the desktop build

| | Desktop | Web |
|---|---|---|
| Renderer | Vulkan/Metal/DX12, then GL/DX11, then the software blitter | WebGPU where the browser has it, WebGL2 otherwise. No software blitter. |
| Cache | Read from `client/cache` as the client asks for it | Fetched whole over HTTP before the client starts, 13 MB, held in memory |
| Asset loading | Decoded across several threads | Decoded on the one thread a browser gives you |
| Sound | The OS audio device | Web Audio, which a browser only unmutes once the page has been clicked on |
| Networking | TCP, on a thread of its own that blocks on the socket | A WebSocket to the bridge, read a frame at a time off the client's own loop |
| Frame pixels | BGRA, uploaded as they are | RGBA, since WebGL2 has no BGRA format |

The F12 overlay works the same on both, bar the renderer list: the browser offers WebGPU and
WebGL and no software blitter, and switching between them builds a new canvas, because a canvas
gives out one drawing context and never a second.

## Disclaimer

Educational purposes only. Not affiliated with or endorsed by Jagex Ltd. RuneScape is a trademark of Jagex Ltd.
