# RunescapeClientRewrites

Rewriting old RuneScape private server clients in Rust/C++, aiming to run on desktop, mobile, and web from one codebase.

## Goals

- Rewrite historical RSPS clients in Rust
- Keep behavior as close to the original revision as possible
- Modernize rendering (e.g. Vulkan) instead of the original software/OpenGL renderer
- Take advantage of multiple CPU cores / multithreading where the original was single-threaded
- Target desktop, mobile, and web (WASM) from the same codebase

## Branches

Each revision is developed on its own branch, named after the client's revision number.

- [`317`](../../tree/317) - first test revision, a small and simple early client, used to prove out the approach

## Status

Early / experimental. Expect things to be incomplete and change often.

## Disclaimer

This project is for educational purposes only. It is not affiliated with or endorsed by Jagex Ltd. RuneScape is a trademark of Jagex Ltd. Do not use this project to infringe on Jagex's intellectual property or to run unauthorized commercial servers.
