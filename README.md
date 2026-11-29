# RunescapeClientRust - 317

Rust rewrite of the 317 RuneScape client. First test revision used to prove out the overall approach (see the root project's [AGENTS.md](AGENTS.md) for priorities and conventions).

## Reference

Logic and structure are being ported with reference to [Jameskmonger/317refactor](https://github.com/Jameskmonger/317refactor/), a cleaned-up Java refactor of the original 317 client.

The original decompiled Java client lives in [`reference-java`](reference-java) (run via `reference-java/run.cmd`). A working 317 test server, [dozmus/runesource](https://github.com/dozmus/runesource), is vendored in [`server`](server) so the client has something to log in to.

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
| ![SD](sd.png) | ![GPU](hd.png) | ![GPU Enhanced](sd.png) |

## Benchmarks

Collected with the in-client bench tools (automatic boot-to-login-screen CSV via `--bench`, and F9 for a 50-frame in-game capture). Both are release builds, both run in `highmem` mode, and both memory figures are the real OS process working set (`GetProcessMemoryInfo` on Rust, `tasklist` on Java) rather than the JVM's self-reported managed-heap figure, which excludes the JVM runtime/class loading/native libraries and understates Java's actual footprint.

| Metric | Java (reference client) | Rust Software (50 FPS cap) | Rust Software (uncapped) |
|---|---|---|---|
| Boot time to login screen | 2324 ms (2.324 s) | 278 ms (0.278 s) | 243 ms (0.243 s) |
| Boot peak working set | 207.1 MB | 62.1 MB | 62.4 MB |
| In-game avg frame time | 20.62 ms (0.02062 s) | 19.54 ms (0.01954 s) | 3.58 ms (0.00358 s) |
| In-game avg FPS | 48.5 | 51.2 | 279.3 |
| In-game avg working set | 198.3 MB | 92.4 MB | 92.3 MB |

The Java client draws once per 50 Hz game tick, so compare it against the capped column
(`fps_limit=50`), where both are hitting the same target and the frame time is the tick period
rather than the real cost of a frame. The uncapped column (`fps_limit=0`) is what the renderer
does with the cap removed, and is the one that shows the headroom. Boot does not depend on the
cap, so the two Rust boot figures differ only by run to run variance. All runs used
`extended_map_chunks=0` and `draw_distance=0`.

## Disclaimer

Educational purposes only. Not affiliated with or endorsed by Jagex Ltd. RuneScape is a trademark of Jagex Ltd.
