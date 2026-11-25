# AGENTS.md

Guidance for AI agents (and contributors) working on this repo.

## Project

Rewriting historical RuneScape private server clients in Rust. See `README.md` for the overall goals and disclaimer.

## Platform priority

Work in this order, don't jump ahead:

1. **Desktop** - get it working here first.
2. **Web** - port once desktop is solid, prefer compiling natively to WASM over a separate implementation.
3. **Mobile** - last, reuse as much of the desktop/web code as possible.

Prefer a single native codebase that targets all three over platform-specific rewrites. Only reach for platform-specific code when something truly can't be shared.

## Rendering priority

1. First get the client running using whatever renderer the original revision shipped with (software rendering or early OpenGL, depending on rev). Don't skip this step.
2. Only after that works, move on to modern rendering (e.g. Vulkan). Treat this as a later, separate milestone, not something to bolt on early.

## First milestone for any revision

The first goal on any new branch is always: **get the client running to the login screen.** Don't go further (login logic, world rendering, gameplay) until that works end to end.

## Performance

Once the client reliably reaches the login screen, treat performance as a follow-up pass (not something to chase before that milestone is stable), aiming for:

- **FPS** - as high/uncapped as possible, minimal frame time.
- **Load times** - as close to instant as possible. Use multiple CPU cores / threading (e.g. parallel asset loading/decompression) to get there.
- **Memory usage** - as low as possible.

## Fidelity to the original

- Keep logic as close to the original revision's client as possible (same structure, naming, behavior) unless there's a good reason to deviate.
- Call out deviations clearly (comment or commit message) when you do change something, and explain why.

## Code quality

- Keep code clean and well-organized into packages/modules/crates - don't dump everything into one file.
- No unnecessary abstractions or speculative features. Match the scope of the actual revision being ported.
- Take advantage of Rust's concurrency (multiple CPU cores / threading) where the original was single-threaded, but only where it doesn't compromise fidelity to the original behavior.

## Branches

Each revision lives on its own branch, named after the revision number (e.g. `317`). Don't mix revisions on one branch.
