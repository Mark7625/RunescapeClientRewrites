# How a revision gets ported

Written after taking [`317`](https://github.com/Mark7625/RunescapeClientRewrites/tree/317-rust)
from nothing to a client that logs in, renders the world, and runs in a browser. It is the order
the work wants to happen in, the conventions that held up, and the mistakes that cost real time,
so the next revision doesn't pay for them again.

Nothing here is tied to a target language, and nothing is tied to one revision. Where a pitfall
depends on how a language differs from Java, it says what to decide rather than which keyword to
type. The concrete numbers and bugs behind each phase are in the [appendix](#appendix---where-this-came-from).

Read [AGENTS.md](AGENTS.md) first for the project's standing rules. This document is the
sequence; that one is the policy.

## The phases

| # | Phase | Done when |
|---:|---|---|
| 0 | Ground truth | The original client and a server for the revision both run on your machine |
| 1 | Map the protocol | Every incoming and outgoing opcode is named and listed |
| 2 | Boot to the login screen | The login screen is up and fully drawn from a cold start |
| 3 | Log in | The handshake succeeds and the entity update packets decode without desync |
| 4 | Definitions and interfaces | The UI draws real server state |
| 5 | The completeness pass | Every class under the size threshold is ported method-for-method |
| 6 | Terrain and the 3D pipeline | The world renders, and entities move through it |
| 7 | Modernize | Only now: uncapped frame rate, GPU backend, memory work |
| 8 | Web | The same codebase, built for the browser, logs in and plays |

Don't start a phase before the one above it works end to end. Jumping from "login screen draws"
to "let's render the world" is the most expensive mistake available here, because every bug you
then hit has two possible causes instead of one.

## Phase 0 - ground truth

- The revision's decompiled client, vendored, with a script that compiles and runs it. You will
  read it constantly and run it beside yours more often than you expect.
- A server that works with the revision. A client you cannot connect to cannot be verified, and
  "it compiles" is not a milestone.
- Benchmark tooling, and the original's baseline recorded: boot time, peak memory, frame time.

**Measure the OS process memory, not a managed runtime's self-reported heap**, which leaves out
the runtime itself and understates the original badly. Take the baseline before you have any
investment in your own numbers.

## Phase 1 - map the protocol

- The packet size table: one entry per opcode, a non-negative value being a fixed payload size
  and the negative sentinels meaning one or two further bytes carry the real length. This alone
  lets you read the stream without understanding a single packet in it.
- Every incoming opcode the packet loop handles and every outgoing one the client writes, each
  with a name and an empty handler. Expect on the order of seventy each way on an early revision,
  more as they get later.

**The opcode list is the revision's feature surface.** Each one names a subsystem - interfaces,
ground items, skills, chat, region load, camera - so the list is your scope definition and your
checklist at the same time. Name them: a handler called `set_interface_text` teaches you
something, `case 126` does not.

**Do not defer the dispatch table until after the renderer.** Terrain on screen feels like
progress and a list of named stubs does not, but in that order the interface work lands late as
a scramble, and your packet bugs compete with renderer bugs for the blame.

## Phase 2 - boot to the login screen

In order:

1. The cache format, the decompressors, the archives.
2. Fonts, sprites, the title screen and whatever animation it carries.
3. A window with mouse and keyboard input.
4. The client's startup sequence in full - archives, scene arrays, definition tables, textures,
   sound effects, the interface tree, the word filter, and whatever the revision streams from the
   cache on demand.

Then stop, and make it fast. Boot is embarrassingly parallel - decompression, sprite decoding,
config and texture unpacking all fan out - and the original's per-stage pacing stall exists only
because an applet had to yield to its UI toolkit.

**Pitfall: every field in Java holds a reference, and a literal translation into a language with
value semantics stores it inline instead.** Across a large, mostly-empty table that reserves
megabytes of zeroed storage for entries that do not exist. Store indirectly whatever the original
stored indirectly; this is matching its semantics, not optimizing.

## Phase 3 - log in

- The handshake, the key exchange, the login block, the stream cipher, every response code.
- The player and NPC update blocks, with their bit-level list-and-mask encoding. Everything else
  on the wire is simple by comparison.

**Verify the cipher bit-exactly against the original with a known seed before trusting anything
downstream.** Same for any dependency on the platform's seeded RNG, which some text effects need
the exact output of. A subtly wrong cipher presents as the stream stopping making sense dozens of
packets in, which is miserable to debug from the far end.

**Pitfall: Java's integer arithmetic wraps silently, and your target may not agree.** Some trap
on overflow in debug builds, some leave signed overflow undefined. Ciphers and audio synthesis
rely on wraparound as real behaviour rather than merely tolerating it, so decide once how you are
getting it - a build setting or explicit wrapping operations - and apply it everywhere.

## Phase 4 - definitions and interfaces

- Item, object and NPC definitions, parsed in full.
- The interface tree, the font renderer, the 2D drawing surface, sprites, the minimap.
- The interface packets from phase 1, so the UI draws live server state.

**Check which interface system the revision uses before planning this phase, because the two are
very different amounts of work.**

- **CS1**, the early system. The tree is parsed from the cache once, and each component carries a
  few tiny stack programs inside its own definition, with condition arrays deciding whether it
  draws at all. The opcode set is small and fixed - skill levels, experience, item counts,
  settings, varbits, constants, arithmetic, comparison - and that is what makes something like a
  level display update itself. The server drives everything else with per-field packets. Port the
  evaluator along with the definition; it is an afternoon, not a subsystem.
- **CS2**, the later one, inverts that. The scripts are their own cache entries behind a real
  instruction set, with a stack, a calling convention, typed values and component hooks, and the
  UI logic lives in them instead of in packets. Here the phase *is* porting an interpreter, and
  the phase 1 opcode map needs a second table in it for the script opcodes.

**Port each method whole and let it bottom out on a stub leaf** - the model loader returning
nothing - rather than leaving it unwritten. The chain around the leaf is then finished work that
switches on the moment the leaf is real, and a method left unwritten is a method nobody audits.

## Phase 5 - the completeness pass

Build a table of every class in the reference: line count, ported file, status, and the specific
missing methods. Pick a size threshold, port everything at or under it, and list the giants
separately.

- **Ported means every method exists.** Anything else is partial, with the gap written down.
- **Audit by reading the original's method list**, not by recalling what you wrote. Classes
  assumed finished are exactly where the gaps turn out to be.
- **Port the render-only and audio-only methods too**, even with no caller yet. They are the ones
  that otherwise never get audited, and a smoke test over real cache data is the only thing that
  catches their bugs before a player does.
- **Platform glue is superseded rather than ported - but verify the replacement, don't assert
  it.** Old UI toolkits compensate for things modern libraries handle natively, and checking is
  the only way to know yours is equivalent.

## Phase 6 - terrain and the 3D pipeline

Order: triangle fill, then the scene graph's camera, traversal and culling, then the terrain
loader, then the model parser, then object and wall placement. Wire the region-load packet and
get terrain on screen before you touch models. Then the real follow camera, and then the per-tick
entity position update - both are easy to miss, and both present as "rendering is broken".

**Expect this phase's bugs to render wrong rather than crash.** Cache data is layered: a file can
be compressed twice over, and file-type ordering can differ between the fetcher and the client's
own array. Wrong bytes parse into plausible garbage.

**When geometry comes out wrong but alive, dump the raw bytes at the parser boundary and look at
them.** A magic number identifies a mis-routed or still-compressed file instantly; reading code
to find the same thing takes days.

**Make sanity checks assert content, not presence.** A check that only asks "did I get something"
will happily validate the wrong file indefinitely.

**Guard where the original would throw and die, and say so.** Real caches contain truncated data,
and stopping early beats crashing.

## Phase 7 - modernize, and not before

Everything up to here is fidelity. Only now is it safe to change behaviour, because only now is
there something correct to compare against.

- **Uncap the frame rate** by splitting the loop: logic, animation and packets on a fixed tick
  accumulator, rendering and camera per frame, with camera integrators taking a delta so motion
  speed is unchanged.
- **Move work to the GPU in the original's own terms.** Hand the shader the colour format the
  client already has and let it project from world space, instead of converting and projecting on
  the CPU first.
- **Reproduce the original's ordering contract rather than a plausible-sounding one.** An early
  renderer with no depth buffer sorts deliberately, priority overrides included, so bolting on
  depth testing fights it. Write the test that asserts the real contract.
- **Memory work is mostly about matching the original's sharing.** Put rarely-used slots behind a
  pointer, hand out reference-counted models instead of a copy per placement, and make geometry
  arrays copy-on-write. That is closer to the original's semantics than the naive version, as
  well as far smaller.
- **Raising draw distance needs real culling**, because a precomputed visibility table only
  covers the original's own window and everything outside it reads as visible.
- **Write headless GPU tests that build the real pipeline.** Layout and padding mismatches fail
  every draw, and nothing short of constructing the actual pipeline catches them.

Keep a configuration knob for every deviation, defaulting to the original's behaviour, and test
that the defaults still reproduce it exactly.

## Phase 8 - web

Build the same codebase for the browser. Do not write a second client.

- A platform layer with a desktop half and a browser half - time, logging, threading, cache
  access, the socket - and nothing else in the client knowing which one it got.
- A bridge process for what a browser cannot do: a socket relayed byte for byte into the game
  server's port, and the cache served over HTTP. It should understand nothing about the protocol.
- An asynchronous handshake, so the same code runs where blocking is fine and where it is not,
  and one packet dispatch shared between a blocking loop and a per-frame pump.
- A headless browser driving the real thing, login and all, so the web build can be checked
  without a person at a keyboard.

**The browser exposes real bugs rather than merely being awkward.** Error handling that relies on
catching a fault has nothing to catch there, and its graphics APIs reject shader constructs the
desktop accepts silently. Fix both properly - they are latent everywhere else.

## Conventions worth keeping

- **Keep the original's names and structure.** Split a class only where your language forces it -
  a buffer the original reads and writes through one object may have to become two halves - and
  say so.
- **Note every deviation inline and in the commit message**, with the reason. Future you will
  want to know whether a difference was considered or accidental.
- **Don't reproduce the god object.** The original's client class runs to five figures of lines;
  fan it out into focused modules by subsystem. This is the one place to deliberately not mirror
  it.
- **Replace shared static scratch state with passed-in or call-local storage** where the usage is
  sequential and single-threaded. Behaviourally identical, and no global mutable state.
- **Distribute abstract base classes onto their concrete types** rather than retrofitting a shared
  interface nothing needs.
- **Commit the status table and update it every pass.** It is the only thing that keeps a port
  this size honest about what is finished.

## Appendix - where this came from

The first port, of 317, in the numbers and bugs the phases above are generalised from.

**Boot** went from the original's 2324 ms and 207 MB peak to roughly 240 ms and 62 MB. A sound
effect type holding ten instruments, each holding eight envelopes, inline rather than by
reference cost tens of megabytes across a 5000-slot table with a few hundred live entries.

**The completeness pass** used a 900-line threshold and found real gaps in classes assumed
finished - the byte buffer alone was missing about fifteen methods. The audio synthesis engine
had no caller at all; a smoke test running every effect in the cache through it found two genuine
bugs.

**Four terrain bugs**, none of which crashed:

- On-demand file types are gzip-compressed on top of the cache's sector reassembly, so the
  terrain parser was reading gzip headers as tile opcodes. `1F 8B 08` in a byte dump found it.
- Two cache indices were swapped, so music was being read as maps. `MThd` in a byte dump found
  that one.
- Entity pixel positions never advanced, because the original updates them in a separate per-tick
  method that nothing in the port called, and its position setter deliberately leaves them alone.
  The camera sat frozen after the first step.
- A sanity check that only tested whether a file opened validated the wrong one for weeks.

**The GPU pass** added a depth buffer, reversed its range to fix precision, then removed the
attachment entirely once it was clear submission order was already correct and depth was fighting
the renderer's deliberate ordering. A uniform struct whose padding made it 96 bytes against an
80 byte buffer failed every draw until a headless test caught it. Boxing the optional per-tile
slots took a tile from 600 to 184 bytes and an 81 MB array to 1 MB; sharing models and making
their geometry arrays copy-on-write took the placed renderables from 76 MB to 14 MB.

**The web build** surfaced two faults nothing else had: a sprite loader that counted images by
reading past the end of an archive and catching the fault, which that target cannot do, and a
shader sampling a texture from non-uniform control flow, which the desktop and WebGL2 accepted
and WebGPU rejected outright - an invalid pipeline and a black screen from a shader that worked
everywhere else.

## Disclaimer

Educational purposes only. Not affiliated with or endorsed by Jagex Ltd. RuneScape is a
trademark of Jagex Ltd.
