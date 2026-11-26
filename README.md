# RunescapeClientRust - 317

Rust rewrite of the 317 RuneScape client. First test revision used to prove out the overall approach (see the root project's [AGENTS.md](AGENTS.md) for priorities and conventions).

## Reference

Logic and structure are being ported with reference to [Jameskmonger/317refactor](https://github.com/Jameskmonger/317refactor/), a cleaned-up Java refactor of the original 317 client.

The original decompiled Java client lives in [`reference-java`](reference-java) (run via `reference-java/run.cmd`). A working 317 test server, [dozmus/runesource](https://github.com/dozmus/runesource), is vendored in [`server`](server) so the client has something to log in to.

## Porting status

Tracking every class in `reference-java/com/jagex/runescape/` against its Rust equivalent, split by size per the project's own priority ordering (see `AGENTS.md`): classes at or under 900 lines are being ported 1:1, including methods that only make sense once the deferred rendering/audio engine exists (see "Classes over 900 lines" below) - those are written out in full and bottom out at stub leaf calls (`Model::get_model()`, etc.) rather than being left unwritten. A class is only marked **Ported** once every one of its methods is present; anything still missing a method is **Partial**, with the gap noted.

### Classes 900 lines or under (porting in progress)

| Class | Lines | Rust file | Status | Notes |
|---|---:|---|---|---|
| `Skills.java` | 13 | `skills.rs` | ✅ Ported | |
| `VertexNormal.java` | 13 | `model.rs` | ✅ Ported | |
| `OnDemandData.java` | 17 | `ondemand_data.rs` | ✅ Ported | Used by `OnDemandFetcher`'s live protocol (now ported, see below) |
| `collection/Cacheable.java` | 18 | `collection.rs` (as `CacheableQueue`) | ✅ Ported | Arena-of-indices instead of raw intrusive pointers (see file comment); unit-tested |
| `collection/Linkable.java` | 19 | `collection.rs` (as `LinkableHashMap`) | ✅ Ported | Same arena approach; unit-tested |
| `scene/object/GroundItemTile.java` | 19 | `scene_object.rs` | ✅ Ported | |
| `scene/object/WallDecoration.java` | 19 | `scene_object.rs` | ✅ Ported | |
| `scene/object/Wall.java` | 20 | `scene_object.rs` | ✅ Ported | |
| `scene/object/GroundDecoration.java` | 17 | `scene_object.rs` | ✅ Ported | |
| `Item.java` | 22 | `item.rs` | ✅ Ported | |
| `Animable.java` | 23 | `model.rs` | ✅ Ported | Kept as its own type for its fields/`renderAtPoint` only; `getRotatedModel` stays distributed directly on each concrete subclass (not retrofitted as a shared trait - no behavioral upside) |
| `InteractiveObject.java` | 23 | `scene_object.rs` | ✅ Ported | |
| `CullingCluster.java` | 24 | `culling_cluster.rs` | ✅ Ported | |
| `GameObjectSpawnRequest.java` | 24 | `game_object.rs` | ✅ Ported | |
| `scene/tile/PlainTile.java` | 24 | `scene_tile.rs` | ✅ Ported | |
| `ModelHeader.java` | 26 | `model.rs` | ✅ Ported | |
| `Skins.java` | 26 | `skins.rs` | ✅ Ported | Only consumer is `Animation.java` (still not started - skeletal-animation pipeline internals) |
| `RSFrame.java` | 35 | - | ✅ Verified superseded | Re-checked against `main.rs`'s winit setup: title/fixed-size/non-resizable match, and winit's `with_inner_size` already excludes window chrome natively (no need for AWT's `+8/+28` padding + `graphics.translate(4,24)` hack) - no residual gap |
| `MouseDetection.java` | 38 | `mouse_detection.rs` | ✅ Ported | Real 500-slot sampling logic, ported as a plain method a caller invokes on its own cadence instead of spawning a dedicated thread (nothing drives a timer for it - no packet sends this buffer anywhere) |
| `collection/LinkableHashMap.java` | 44 | `collection.rs` | ✅ Ported | |
| `scene/tile/Tile.java` | 44 | `scene_tile.rs` | ✅ Ported | |
| `definition/VarBit.java` | 57 | `definition/var_bit.rs` | ✅ Ported | |
| `PacketInformation.java` | 58 | `net/packet_sizes.rs` | ✅ Ported | |
| `collection/Cache.java` | 64 | `collection.rs` | 🟡 Different internals | Same get/put/clear surface; `HashMap`+`VecDeque` instead of the intrusive linked list (no behavioral difference) |
| `TiledUtils.java` | 65 | `scene_tile.rs` | ✅ Ported | |
| `definition/Varp.java` | 68 | `definition/varp.rs` | ✅ Ported | |
| `audio/Envelope.java` | 69 | `audio/envelope.rs` | ✅ Ported | |
| `collection/CacheableQueue.java` | 69 | `collection.rs` (as `CacheableQueue`) | ✅ Ported | `push`/`pop`/`peek`/`get_next`/`get_size` all present; unit-tested |
| `NPC.java` (root) | 71 | `net/npc.rs` | ✅ Ported | Methods added directly onto `net::Npc` rather than a separate wrapper type, since it already holds the data they operate on |
| `Archive.java` | 72 | `cache/archive.rs` | ✅ Ported | |
| `StationaryGraphic.java` | 80 | `stationary_graphic.rs` | ✅ Ported | |
| `RSImageProducer.java` | 86 | `rs_image_producer.rs` | ✅ Ported | Wraps a `DrawingArea` instead of AWT's `ImageProducer`/`ImageConsumer` push protocol; every method present (`addConsumer`/`isConsumer`/`removeConsumer`/`startProduction` track a trivial "has consumer" flag, `drawPixels` kept as a real-but-empty method for call-order fidelity) |
| `TextClass.java` | 96 | `net/text_class.rs` | ✅ Ported | |
| `definition/SpotAnimation.java` | 101 | `definition/spot_animation.rs` | ✅ Ported | |
| `TextInput.java` | 102 | `text_input.rs` | ✅ Ported | |
| `bzip2/Bzip2DecompressionState.java` | 102 | `cache/bzip2.rs` | ✅ Ported | |
| `GameObject.java` | 109 | `game_object.rs` | ✅ Ported | |
| `collection/DoubleEndedQueue.java` | 109 | `collection.rs` | ✅ Ported | |
| `Projectile.java` | 116 | `projectile.rs` | ✅ Ported | |
| `screen/title/FlameColours.java` | 124 | `screen/flame_colours.rs` | ✅ Ported | Re-audited method-by-method; all 5 methods present with matching logic |
| `audio/SoundFilter.java` | 136 | `audio/sound_filter.rs` | ✅ Ported | `coefficient`/`invUnity` are instance fields here instead of Java's shared statics (see file comment) - behaviorally identical for the single-threaded sequential compute-then-read usage |
| `definition/IdentityKit.java` | 143 | `definition/identity_kit.rs` | ✅ Ported | |
| `Animation.java` | 151 | `animation.rs` | ✅ Ported | Java's shared `animations`/`opaque` statics become an owning `AnimationTable`; `animationSkins` becomes `Rc<Skins>` (shared reference, not Rust-implicit). No caller yet (`Client.java`/`Model.java`, both out of scope) but ported with real logic and unit-tested against hand-built archive bytes |
| `definition/AnimationSequence.java` | 152 | `definition/animation_sequence.rs` | ✅ Ported | |
| `audio/Effect.java` | 166 | `audio/effect.rs` | ✅ Ported | |
| `RSSocket.java` | 174 | `rs_socket.rs` | ✅ Ported | Async ring-buffered writer (`Mutex<WriterState>` + `Condvar` + a drain thread) in place of Java's `synchronized`/`wait`/`notify`; verified with real loopback-socket tests. No caller in this port (`net/session.rs`/`net/login.rs` talk to `TcpStream` directly) |
| `definition/FloorDefinition.java` | 174 | `definition/floor_definition.rs` | ✅ Ported | |
| `Entity.java` | 197 | `net/entity.rs` | ✅ Ported | |
| `FileCache.java` | 208 | `cache/file_cache.rs` | ✅ Ported | `put()` (write-back) is unreachable until something opens the `File` handles read-write (`boot.rs` opens them read-only today) and actually calls it - no behavioral difference from that, just noting why it's untested at runtime |
| `isaac/ISAACRandomGenerator.java` | 240 | `net/isaac.rs` | ✅ Ported | Verified bit-exact against known reference values |
| `IndexedImage.java` | 241 | `gfx/indexed_image.rs` | ✅ Ported | |
| `scene/tile/ShapedTile.java` | 249 | `scene_tile.rs` | ✅ Ported | |
| `DrawingArea.java` | 274 | `gfx/drawing_area.rs` | ✅ Ported | |
| `sign/signlink.java` | 286 | - | ⬜ Not started / superseded | Java-applet cache-dir/socket/audio-thread glue; `boot.rs`/`login.rs` are the direct architectural equivalent |
| `definition/EntityDefinition.java` | 328 | `definition/entity_definition.rs` | ✅ Ported | |
| `audio/Instrument.java` | 329 | `audio/instrument.rs` | ✅ Ported | `output`/`phases`/`delays`/etc are call-local instead of Java's shared statics (see file comment) - same reasoning as SoundFilter above |
| `Buffer.java` | 343 | `cache/buffer.rs` + `net/out_buffer.rs` | ✅ Ported | Split into read/write halves (Rust can't alias one buffer both ways as easily as Java); every method from both present |
| `Player.java` (root) | 380 | `net/player.rs` | ✅ Ported | Methods added directly onto `net::Player`, same reasoning as `NPC.java` above |
| `RSInterface.java` | 390 | `rs_interface.rs` | ✅ Ported | |
| `definition/GameObjectDefinition.java` | 502 | `definition/game_object_definition.rs` | ✅ Ported | |
| `screen/title/TitleScreen.java` | 503 | `screen/title_screen.rs` | 🟡 Partial/Different internals | Re-audited method-by-method. Ported with real logic: `load`→`new`, `drawLoadingText`, `doFlamesDrawing`, `drawFlames`, `updateFlameStrength`, `updateFlameShape`, `drawLoginScreen`→`draw` (incl. the `originalLoginScreen`/`connecting` button-hiding branch). Intentionally not ported as separate methods: `setupImageProducers`/`clearImageProducers`/`imageProducersInitialised`/`nullLoader`/`setupSprites`/`drawTiles` - this port replaced TitleScreen's nine `RSImageProducer` tiles with two direct whole-sprite blits in `new`/`draw`, so their jobs are already done there, not left out |
| `Sprite.java` | 515 | `gfx/sprite.rs` | ✅ Ported | |
| `screen/game/Minimap.java` | 556 | `gfx/minimap.rs` | 🟡 Partial | `load`/`draw`/`update_image_producer`/`draw_sprite_clone` (incl. the masked-draw branch via `Sprite::draw_masked`) real; `drawMinimapScene`/`render`/`offsetMinimapIcons` need real `WorldController` scene data (stub only - see over-900 list); `drawTarget` (the off-screen-target arrow, `Sprite::rotate_simple`) not yet wired in |
| `CollisionMap.java` | 558 | `scene.rs` | ✅ Ported | |
| `RSApplet.java` | 607 | - | ⬜ Not started / superseded | Java Applet lifecycle; `main.rs`'s winit event loop is the architectural equivalent, not a literal port |
| `definition/ItemDefinition.java` | 610 | `definition/item_definition.rs` | ✅ Ported | |
| `bzip2/Bzip2Decompressor.java` | 612 | `cache/bzip2.rs` | ✅ Ported | |
| `OnDemandFetcher.java` | 715 | `ondemand.rs` | ✅ Ported | Every method present, including the live request/response protocol (`run`/`readData`/`closeRequest`/`checkReceived`/`handleFailed`/`method568`/`crcMatches`/`getNextNode`/`request`/`passiveRequest`/`setPriority`/`preloadMapSquares`). `clientInstance`'s `caches`/`loggedIn`/`openSocket` are inlined directly onto the struct instead of a placeholder `Client`; the five `DoubleEndedQueue`/`CacheableQueue` fields become plain `Vec`/`VecDeque<OnDemandData>` (`collection.rs`'s arena only stores a bare id, not enough to carry the full struct); `synchronized` blocks are dropped since nothing spawns `run()` as a background thread. No caller today - `boot.rs` does a one-shot bulk fetch instead of an ongoing on-demand connection - same as several other fully-ported-but-unused classes in this table |
| `definition/GameFont.java` | 888 | `gfx/game_font.rs` | ✅ Ported | |

### Classes over 900 lines (listed, not in scope for the 1:1 pass above)

| Class | Lines | Rust file | Status |
|---|---:|---|---|
| `Censor.java` | 1146 | `censor.rs` | ✅ Ported (done despite being over the threshold) |
| `Region.java` | 1517 | `region.rs` | 🟡 Partial - the terrain-loading slice is ported (constructor, `createRegion`, `loadTerrainBlock`/`Subblock`/`Tile`, `initiateVertexHeights`, the noise/HSL helpers); object/wall/NPC placement (`loadObjectBlock`, `forceRenderObject`, `renderObject`, `regionCached`, `passivelyRequestGameObjectModels`) is not |
| `Model.java` | 1978 | `model.rs` | 🟡 Stub - real method/field surface for callers, no actual 3D geometry |
| `Rasterizer.java` | 2094 | `rasterizer.rs` | 🟡 Partial - texture unpacking/palette and the gouraud triangle fill (`drawShadedTriangle`/`method375`) are ported; the textured triangle fill (`drawTexturedTriangle`/`method379`) and flat fill (`drawFlatTriangle`/`method377`, unused by terrain) are not |
| `scene/WorldController.java` | 2342 | `scene.rs` | 🟡 Partial - the full camera/render/traversal/occlusion pipeline is ported (`render`, `renderPlainTile`/`renderShapedTile`, the private `renderTile` traversal, `renderTile` terrain dispatch, `setupViewport`/`onScreen`, `createCullingCluster`/`processCulling`/`method320-324`, `applyBridgeMode`, `initToNull`, `setHeightLevel`, `setTileLogicHeight`); object/wall/entity placement (`addWall`, `addEntityB`, `addGroundDecoration`, ...) and the model-lighting half of `shadeModels` (`mergeNormals`/`method306`/`method307`) are not - every branch gated on those stays real code that's currently unreachable (nothing populates a `Tile`'s wall/entity slots yet). Mouse-tile-picking (`request2DTrace`/`isMouseWithinTriangle`) is also not ported |
| `Client.java` | 10631 | (many files) | 🟡 Partial - not a 1:1 port of the monolith, but large swaths of its logic are ported piecemeal into focused modules (`net/world.rs`, `net/session.rs`, `screen/game_screen.rs`, `main.rs`, `net/text_class.rs`, `client_constants.rs`, `camera.rs` (`setCameraPosition`/`setStandardCameraPosition` - the real player-follow camera, arrow-key yaw/pitch, terrain-height pitch booster; no CS2 camera scripting/cutscenes, this revision has no scroll-zoom input either), `region.rs`'s `GameScreen::load_region` (`loadRegion`/`initialiseRegionLoading`'s map-square-fetch loop, minus object data and the instanced/construct-map path) ...) per `AGENTS.md`'s code-quality guidance against reproducing a single god-object |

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
