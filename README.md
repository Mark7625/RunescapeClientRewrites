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
| `Animation.java` | 151 | `animation.rs` | ✅ Ported | Java's shared `animations`/`opaque` statics become an owning `AnimationTable`; `animationSkins` becomes `Arc<Skins>` (`Rc` originally, switched to `Arc` once `model.rs`'s global `ANIMATION_TABLE` static needed it `Sync`). Now has a real caller: `boot.rs`'s `FetchModels` stage decodes every fetched animation archive into one `AnimationTable` and hands it to `model::init_animations()` |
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
| `screen/game/Minimap.java` | 556 | `gfx/minimap.rs` | ✅ Ported - every method has a real Rust equivalent, cross-checked line-by-line against the Java source: `load`/`draw`/`setupImageProducer`/`update_image_producer`/`render`/`drawMinimapScene`/`offsetMinimapIcons`/`shouldMoveIcon`/`calculateSizes` (incl. the masked-draw branch via `Sprite::draw_masked`, fed by real `WorldController` wall/decoration/object data - see `scene/WorldController.java`'s row), the ground-item/player/NPC dots (`World::ground_items`, now real `(item_id, item_count)` pairs - see `Client.java`'s row - with friend/team differentiation resolved by `game_screen.rs` from `World::friends`/`Player::resolve_team`), hint-icon *targeting* (`drawTarget`/`minimap_edge_image.rotate_simple`, the flashing quest/NPC/player marker - `game_screen.rs` resolves the `tick % 20 < 10` flash gate and all three `hintIconType` cases), and `drawSprite`/`drawTarget` themselves (free functions, not methods, so callers can pass `&mut self.minimap_image_producer` alongside `&self.{sprite field}`/`&self.minimap_background_image` without the `&mut self` + `&self.field` borrow conflict a method would hit) are all real. Fixed two real gaps surfaced by a careful re-check against the Java source: the player/NPC dot loops were missing Java's own visibility/clickable filters entirely (`player.isVisible()`; `npc.isVisible()` plus resolving `childrenIDs` via `getChildDefinition` then checking `definition.visibleMinimap && definition.clickable`) - every player/NPC was getting a dot regardless, not just the ones Java would actually show. The destination flag (click-to-walk target) is real now too, as `destination_target: Option<(i32, i32)>` (pre-resolved by the caller, same pattern as `hint_target`) - always `None` today since this port has no `doWalkTo`/click-to-walk pathfinding to ever set a destination (see `AGENTS.md`), so the draw call is real but inert, same "ported but no live trigger yet" status several other pieces in this port carry. Doesn't yet replicate `World::ground_items`' own local-grid shift on a sub-region-reload move or the `playerListId` dropper-echo exclusion on opcode 215 - both are `World`'s/`Client.java`'s own scope, not Minimap's (Minimap only ever reads `items[x][y]`, it doesn't shift anything itself). `zoom` also now has a Rust-only scroll-wheel input path (`GameScreen::handle_mouse_wheel`, gated by `client/config.txt`'s `minimap_scroll_zoom` - this revision has no such input originally) |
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
| `Region.java` | 1517 | `region.rs` | ✅ Ported - every method has a real Rust equivalent, cross-checked method-by-method against the Java source: the terrain-loading slice (constructor, `createRegion`, `loadTerrainBlock`/`Subblock`/`Tile`, `initiateVertexHeights`, the noise/HSL helpers incl. `generateHSLBitset`/`getVisibilityPlane`/`mixLightnessSigned`), the static map-load object-placement slice (`loadObjectBlock`, `renderObject`, building real `Animable`s via `make_renderable` - either a static `Model` via `GameObjectDefinition::get_model_at` or a fresh `GameObject`, mirroring Java's `getModelAt(...)`/`new GameObject(...)` branch exactly per object type - including the type 10/11 solid-object `tileShadowIntensity` footprint and the type 4-8 wall-decoration `adjustToTerrain` vertex-height rotation), `regionCached`/`passivelyRequestGameObjectModels` (Buffer-walking parity checks against `GameObjectDefinition::model_cached`/`passively_request_models` - both functionally inert in this port, since models resolve synchronously against the local cache rather than Java's async on-demand fetch), `modelTypeCached` (used by `game_screen.rs::spawn_game_objects` to gate a spawn/despawn on model availability), the construct-map/opcode-241 instanced-region slice (`loadObjectSubblock`/`loadTerrainSubblock`, the latter and `TiledUtils.getRotatedLandscapeChunkX/Y` - now `get_rotated_landscape_chunk_x/y` in `scene_tile.rs` - having already existed unused from earlier work this port's own history doesn't fully capture), and `forceRenderObject` (the dynamic single-object spawn/despawn server packet - a near-duplicate of `renderObject`'s per-type dispatch, reusing `make_renderable`, but never touching `tileShadowIntensity`/`tileCullingBitsets`/the `low_memory` visibility gate/`lowest_plane` - genuine differences from `renderObject`, confirmed against the real Java source, not omissions). See `scene/WorldController.java`'s and `Client.java`'s rows for the full pipelines `forceRenderObject`/`loadObjectSubblock` feed into |
| `Model.java` | 1978 | `model.rs` | ✅ Ported - geometry decode, skeletal-animation deformation, the three merge/copy constructors, and the full render half (`applyLighting`/`handleShading`/`mixLightness`, `renderAtPoint`/`renderSingle` and their `method483`/`method485` clip+depth-sort+rasterise machinery, plus `mirror`/`recolour`/`scaleT`/`rotate90Degrees`/`rotateX`/`calculateDiagonalsAndBounds`/`replaceWithModel`) are all real now, unit-tested against the real cache (`decodes_real_model_geometry_without_panicking`, `animates_a_real_skinned_model_without_panicking`, `copy_constructors_merge_transform_and_adjust_real_models_without_panicking`, `renders_real_lit_models_without_panicking` - the latter checks real painted pixels, not just "doesn't panic", across both render entry points plus a close-range camera that forces near-plane clipping through `clip_and_rasterise`). The mouse-picking half of `renderAtPoint`/`method483`/`method486` is real now too: `method486` (a screen-space "is the cursor within this triangle" test, not a true point-in-triangle test - ported faithfully as-is) is `point_in_triangle`, and `renderAtPoint`'s own bounding-box precheck (the `aBoolean1684`/`uid`/`singleTile` branch that either records a hit directly or defers to the per-triangle test) is real too, both unit-tested (`point_in_triangle_matches_java_method486`, `render_at_point_records_a_pick_hit_under_the_cursor` - the latter hand-builds a minimal single-triangle model with a camera setup chosen to be hand-verifiable against the frustum checks, rather than reusing `renders_real_lit_models_without_panicking`'s 45-degree-pitch setup, which is only proven to keep *some* real models in frustum, not any specific hand-built one). Java's `aBoolean1684`/`cursorX`/`cursorY` statics become an explicit `Option<PickRequest>` parameter threaded through `render_at_point`/`rasterize_triangles` (and `Animable::render_at_point`) instead, with the hit `uid` (if any) returned rather than pushed onto a shared `resourceId[]`/`resourceCount` pair - a `PickRequest` is `Copy` and cheap to pass by value at every call site, which sidesteps needing a live mutable borrow of a shared accumulator alongside everything else a render traversal already borrows. Driven live now by `scene/WorldController.java`'s `request_2d_trace`/`update_cursor_position` (see that row). `nullLoader`/`resetModel` are intentionally not ported - both are pure JVM memory-pressure-relief calls (logout teardown, a low-memory-mode periodic cache eviction loop) that don't correspond to anything in this port's architecture at all: `RenderScratch` is already allocated fresh per render call rather than kept as long-lived static arrays, and the `SINE`/`COSINE`/`HSLtoRGB` tables are small fixed lookup tables this port's lazy statics are only ever better off keeping cached, never clearing - there's nothing for either Java method to have a Rust equivalent *of*. `transformFrame`/`transform_frame`'s rotate step and the render half's `method485` both need `Model.SINE`/`COSINE`/`Rasterizer.anIntArray1469` - the sine/cosine tables are independently recomputed in `model.rs`'s own lazy static (see `transformFrame`'s original note on this); `anIntArray1469` (Java's `modelIntArray4` alias) was added to `Rasterizer` itself (`an_int_array_1469`) since `clip_and_rasterise` already takes a `&Rasterizer`. One deliberate behavioral difference from `getModel`/`isCached`: resolves synchronously against the local cache instead of Java's async on-demand fetch (see `model::init`'s doc comment). The copy constructors use `.clone()` uniformly wherever Java's share-vs-copy flag would produce identical content under Rust's ownership model, while preserving the real `None`-vs-`Some` differences that matter (`triangleAlpha`, `triangleHSLA/B/C`) and `new_merged`'s oversized vertex-array-vs-`vertex_count` quirk. `Animable` (the shared `getRotatedModel`/`renderAtPoint` base) is now real too - an `AnimableKind` enum (`Model` or `GameObject`, the only two concrete types Region's static object placement ever constructs) rather than a Rust trait, since no other concrete `Animable` subtype reaches a shared field in the current call graph yet (see its own doc comment). `render_at_point`/`render_single` are now called live every frame, by `scene.rs`'s `walk_tile` and, for players/NPCs, `game_screen.rs`'s `render_players`/`render_npcs` - see those rows. Fixed a real bug surfaced by the latter: `replace_with_model` was slicing `vertices_x/y/z` down to `vertex_count`, but a merged player/NPC appearance model's `vertex_skin` (built by `create_bones` from `new_merged`'s oversized pre-dedup buffer) can reference padding indices past `vertex_count` - truncating left those indices pointing past the end of the freshly-shortened `Vec`. Fixed by cloning the vertex arrays in full instead, matching every other copy constructor's already-established "oversized buffer stays oversized" handling. Fixed a second real bug surfaced the same way (a live crash in `rasterize_triangles`, `buckets[depth as usize]` indexed with a negative depth): `new_merged` was being used for two genuinely different Java constructors - `Model(int modelCount, Model[] models)` (vertex-deduplicating, used for equipment/body-part merging) and `Model(Model[] models)` (modelCount hardcoded to 2, no dedup, copies the already-resolved `triangleHSLA/B/C` straight across, and calls `calculateDiagonals()` itself at the end). `net/npc.rs`/`net/player.rs`'s spot-animation-graphic-onto-body and modified-appearance-onto-body merges need the second constructor, not the first, but were calling `new_merged` (the first) - which never recomputes `diagonal_3d`/`diagonal_3d_above_origin` for the combined geometry (every `new_merged` caller that actually needs it recomputes it some other way downstream), leaving them at their zero default and breaking `rasterize_triangles`'s depth-bucket indexing for the merged result. Added `new_combined` as the real port of the second constructor and repointed those three call sites at it |
| `Rasterizer.java` | 2094 | `rasterizer.rs` | ✅ Ported (triangle-fill surface) - texture unpacking/palette, the gouraud triangle fill (`drawShadedTriangle`/`method375`), the flat fill (`drawFlatTriangle`/`method377`, unit-tested - two triangles tiling a rectangle with no gaps), and the textured fill (`drawTexturedTriangle`/`method379`/`getTexturePixels`, unit-tested against the real cache - per-pixel UV sampling confirmed to vary correctly, not just "doesn't panic") are all real now. `getTexturePixels`'s cache-populate half is split into its own `ensure_texture_loaded(&mut self, ...)`, called once before `draw_textured_triangle(&self, ...)`, since Rust can't prove a `&mut self` call and a long-lived `&self` borrow over the texel cache are safe at once the way Java's unchecked statics can. Also carries `anIntArray1469` (`an_int_array_1469`, a `0x10000/j` reciprocal table) for `Model::clip_and_rasterise`'s use. Real caller now: `Model`'s render pipeline (`render_at_point`/`render_single`) |
| `scene/WorldController.java` | 2342 | `scene.rs` | ✅ Ported - the full camera/render/traversal/occlusion pipeline is ported (`render`, `renderPlainTile`/`renderShapedTile`, the private `renderTile` traversal, `renderTile` terrain dispatch, `setupViewport`/`onScreen`, `createCullingCluster`/`processCulling`/`method320-324`, `applyBridgeMode`, `initToNull`, `setHeightLevel`, `setTileLogicHeight`), plus object/wall/decoration placement and its minimap-facing readers (`addWall`, `addWallDecoration`, `addGroundDecoration`, `addEntityB`/`addEntityC`, `displaceWallDecoration`, `getConfig`, `getWallObjectHash`, `getInteractibleObjectHash`, `getGroundDecorationHash`, `drawMinimapTile`) - fed by `Region::render_object`'s static map-load pass (see `Region.java`'s row). The private `renderTile(Tile,boolean)` traversal (`walk_tile`) now does real per-frame rendering too: the tile-below wall/entity pass, the main wall/wallDecoration draw with the wall-cull-direction bookkeeping (`anIntArray478-484`, ported as `AN_INT_ARRAY_478..484`), the two-sided wall-decoration "which side is the camera on" branch (`faceOffsetX2/Y2/X3/Y3`), the `flag1`-gated ground-decoration draw, the wall-cull-direction re-draw, the multi-object depth-sort (one logical `InteractiveObject` can span several tiles - `Tile`/`WorldController` hold `Rc<RefCell<InteractiveObject>>` instead of an owned value so stepping its animation or stamping its per-frame dedup generation through any one tile slot is visible through every other slot it occupies, matching Java's shared object reference), and the hide-branch's wall/wallDecoration re-draw. Verified against the real cache via `count_placed_renderables` (a test-only diagnostic - 3683 real `Wall`/`WallDecoration`/`GroundDecoration`/`InteractiveObject` renderables after one real region load in `render_game_screen_frame`). `addGroundItemTile`/`removeGroundItemTile` and the main `renderTile`'s GroundItemTile draw (second/third/first, in that order, gated on `anInt52 == 0`) are real now too - fed by `game_screen.rs`'s `spawn_ground_item` (see `Client.java`'s row for the opcode-driven World-side queue that feeds it). The common `addEntity(z, worldX, worldY, worldZ, yaw, entity, uid, delta, accountForYaw)` overload is real now too - `add_entity_c` gained the `isDynamic` flag Java always had, feeding a real `interactive_object_cache` (a growable `Vec<Rc<RefCell<InteractiveObject>>>` instead of Java's fixed 5000-slot scratch array) that `clear_interactive_object_cache` (also real now) fully detaches from every tile it occupies once per frame, right after `render()` - see `Client.java`'s row for the per-frame players/NPCs rebuild that drives it. The value-returning `getWallObject`/`getWallDecoration`/`getGroundDecoration`/`getInteractiveObject` getters are real too (parity with the existing hash-returning variants). `shadeModels`/`method306`/`method307`/`mergeNormals` are real now too - the one-time post-region-load pass (called from `Region::create_region`, matching `Region.java`'s own `shadeModels(-10,-50,-50)` call) that blends lighting normals between adjacent walls/entities/ground-decorations before resolving every `delay_shading` object's (e.g. ground decorations) final per-triangle HSL via `Model::handle_shading` - previously-missing, left those objects' HSL at their zero-initialized default (rendering solid black). Getting two independently-mutable `&mut Model`s out of the same `tile_array`/`Rc<RefCell<InteractiveObject>>` storage for `Model::merge_normals` needs a take-the-model-out-of-its-tile-slot-and-put-it-back dance around each merge call; harmless since this only ever runs once. The 11-arg `addEntity` overload (used by a player's temporary server-forced appearance override) is real now too, as `add_entity_local_bounds` - a thin wrapper over the already-real `add_entity_c`, same as the other two overloads. `removeWallObject`/`removeWallDecoration`/`removeInteractiveObject`/`removeGroundDecoration`/`getWallDecorationHash` are real now too, needed for the dynamic object add/remove/replace packets (see `Client.java`'s row) - `remove_interactive_object` reuses the existing `remove_entity` (the same per-tile detach `clear_interactive_object_cache` already used). Mouse-tile-picking is real now too, completing `Model.java`'s own render-side pick mechanism (see that row): `request2DTrace`/`isMouseWithinTriangle` are `request_2d_trace`/`is_mouse_within_triangle` - the former arms `render_plain_tile`/`render_shaped_tile`'s terrain-tile barycentric hit test (a real point-in-triangle test, unlike Model's own simplified one) for the next `render()` call only, matching Java's one-shot `clicked`/`clickedTileX/Y` fields exactly (including the `an_int_446`-driven frame-time-budget early-exit also clearing it). `update_cursor_position` matches Java's `Model.cursorX`/`cursorY`/`aBoolean1684 = true` being set unconditionally every frame right before `render()` (not one-shot like the click case) - `game_screen.rs::draw` calls it every frame with the live mouse position (threaded from `main.rs`'s own `App`/`RenderState` cursor tracking, which didn't reach the render path for any other reason before), and every `Animable::render_at_point` call in `walk_tile` passes the resulting `PickRequest` (computed once per `walk_tile` call as a plain local, not via a `&self` method call, since the method would conflict with the many `self.tile_array` borrows those call sites already need), collecting hits into `pick_resource_ids`. `handle_click` now calls `request_2d_trace` for a click inside the 3D viewport. Nothing yet consumes `clicked_tile()`/`pick_resource_ids()` downstream (no click-to-walk/right-click-menu-building system exists in this port) - same "real but not yet consumed" status several other pieces here already have |
| `Client.java` | 10631 | (many files) | 🟡 Partial - not a 1:1 port of the monolith, but large swaths of its logic are ported piecemeal into focused modules (`net/world.rs`, `net/session.rs`, `screen/game_screen.rs`, `main.rs`, `net/text_class.rs`, `client_constants.rs`, `camera.rs` (`setCameraPosition`/`setStandardCameraPosition` - the real player-follow camera, arrow-key yaw/pitch, terrain-height pitch booster, plus a Rust-only `zoom` field for scroll-wheel camera zoom - no CS2 camera scripting/cutscenes, this revision has no scroll-zoom input of its own), `region.rs`'s `GameScreen::load_region` (`loadRegion`/`initialiseRegionLoading`'s map-square-fetch loop, now including object data via `Region::load_object_block`, and now including the instanced/construct-map path too - opcode 241, `World::set_construct_map` parses the `constructMapTiles` bitfield, `load_region`'s `else` branch resolves it directly against the local cache per source tile instead of replicating Java's two-pass dedup-table-then-async-fetch design), `renderGameView`'s per-frame dynamic-entity rebuild (`game_screen.rs`'s `render_players`/`render_npcs`/`render_projectiles`/`render_stationary_graphics`, all real now, called in the same order Java's `renderGameView` does - every visible player/NPC/projectile/stationary graphic gets resolved to a real `Model` and registered through `WorldController::add_entity` before `render()`'s traversal, then torn back down right after via `clear_interactive_object_cache`, exactly matching Java's per-frame cycle). Projectiles (opcode 117) and stationary graphics (opcode 4) are real end-to-end now: `net/world.rs`'s `add_projectile`/`add_stationary_graphic` parse the packet into a `PendingProjectile`/`PendingStationaryGraphic` (Java constructs the real object synchronously inside the packet handler using `Client.getFloorDrawHeight`, which reads Client's own map fields directly - this port's networking thread has no `Region` access, so resolution is deferred to `GameScreen::tick()`, the first point `Region`'s floor-height data is reachable, and the `tick` stamped in is whatever `GameScreen::tick()` is currently on instead of the exact instant the packet arrived - a frame or so later, same class of approximation as other deferred packet effects elsewhere in this port). Ground items' real 3D render path is wired too: `World::ground_items` now tracks `(item_id, item_count)` per tile (was presence-only ids, for the minimap dot); opcodes 44/215/156 (add/add-dropped/remove) and the newly-added opcode 84 (update stack count) mark the tile dirty, and `GameScreen::spawn_ground_item` (port of `Client.spawnGroundItem`) drains dirty tiles each tick, picks the highest-value/most-distinct up-to-three items, and calls `WorldController::add_ground_item_tile`. `RSInterface::get_animated_model`'s modelType-3 case (`Client.localPlayer.getHeadModel()`) is wired too - `game_screen.rs`'s `draw_interface` resolves the real local player's head model once per call via `Player::get_head_model` and threads it through. The dynamic object add/remove/replace packets (opcodes 101/151/147) are real end-to-end now: `net/world.rs`'s `add_object`/`remove_object`/`set_modified_appearance` parse each packet into a `PendingObjectSpawn`/`PendingModifiedAppearance` (same deferred-to-`GameScreen::tick()` pattern as projectiles/stationary graphics, since `createObjectSpawnRequest`'s `WorldController` hash/config lookups and opcode 147's `GameObjectDefinition::getModelAt` both need data only `GameScreen` holds); `GameScreen` owns the real `spawn_object_list` queue and ports `configureSpawnRequest`/`createObjectSpawnRequest`/`despawnGameObject`/`spawnGameObjects` (the last called once per tick, mirroring Java's own per-tick `delayUntilRespawn`/`delayUntilSpawn` countdown-then-swap state machine). Opcode 147's player-targeting half is real too - `modifiedAppearanceStartTime/EndTime`/`playerModel`/`anInt1711`/`anInt1713`/`localX`/`localY`/`playerTileHeight/Width` are now actually written (previously only ever read), and `render_players` checks the modified-appearance window and registers through the new 11-arg `addEntity` overload exactly like Java, before falling through to the normal per-player path. All remaining incoming packets (opcodes 1-253, see the packet checklist below) are real end-to-end now too, including their downstream consumers: `parseInterfaceOpcode` is a real bytecode interpreter now (`game_screen.rs`'s `parse_interface_opcode`, threaded through `draw_interface`/`draw_interface_text`/`animate_interface` via a small `InterfaceScriptContext` bundling `World`+`var_bits`) - this makes both `interfaceIsActive`'s conditional widget visibility and the `%1`-`%5` interface text substitution (skill levels/XP, run energy, varp/varbit bits, item counts, combat level, etc.) genuinely work instead of always resolving to 0. The cutscene camera (opcodes 35/166/177) is wired into `camera.rs`'s render path: `GameScreen::draw` reads `camera_position_x/y/z`/`camera_vertical_rotation`/`camera_horizontal_rotation` straight off `World` instead of the normal player-follow computation while `cutscene_active`, `GameScreen::update_cutscene_camera` (called once per tick) ports `setCutsceneCamera()`'s continuous ease-toward-target logic for both the position and rotation targets, and the 5-channel camera-shake jitter loop from `renderGameView` runs unconditionally afterward. The amount/name input dialogs (opcodes 27/187 - note Java's own naming is backwards from what it looks like: opcode 27 is the *amount* dialog, opcode 187 is the *name* dialog, confirmed against `drawChatArea`'s literal text) are real UI now - `GameScreen::draw_chat_area` draws them, `GameScreen::handle_character` routes keyboard input to `World::handle_dialog_character` ahead of normal chat typing, and Enter sends the real outgoing opcode 208 (bank amount) or opcode 60 (name input) via two new `Session` methods. Opcode 176's recovery-popup auto-open (the `RSInterface.cache` content-type scan that opens the report-abuse/recovery-nag screen) is real too, minus the DNS hostname lookup itself (no equivalent needed - `last_address`/`decode_dns` already give a displayable address). Still inert: the audio queue opcodes (74/105/121/174) have nothing to play `track_ids` through yet - building real OS audio output is a separate, larger undertaking from anything packet-related, not attempted here. ...) per `AGENTS.md`'s code-quality guidance against reproducing a single god-object |

## Packet checklist

### Incoming (server → client)

All 73 incoming opcodes Java handles are implemented, including real downstream consumers for
the handful previously left inert: cutscene camera override (35/166/177, wired into camera.rs's
render path and the per-channel jitter/easing in GameScreen), the amount/name input dialogs
(27/187, real draw + keyboard routing, feeding outgoing opcodes 208/60), interface conditional
visibility and `%1`-`%5` stat text substitution (36/68/87/110/134, via a real
`parse_interface_opcode` interpreter), and the recovery-popup auto-open (176). Audio queue
consumption (74/105/121/174) is the one still-inert exception - it needs a real OS audio output
pipeline, a separate undertaking from anything packet-related (nothing plays `track_ids` through
a speaker yet).

| Opcode | Name | Implemented |
|---:|---|---|
| 1 | Reset Animations | Yes |
| 4 | Add Stationary Graphic | Yes |
| 8 | Set Interface Model | Yes |
| 24 | Flash Sidebar Tab | Yes |
| 27 | Open Amount Input Dialog | Yes |
| 34 | Update Interface Items | Yes |
| 35 | Camera Shake | Yes |
| 36 | Set Config (byte) | Yes |
| 44 | Add Ground Item | Yes |
| 50 | Update Friend List | Yes |
| 53 | Set Interface Items | Yes |
| 60 | Batch/Group Packet | Yes |
| 61 | Set Multicombat Zone | Yes |
| 64 | Clear Region Ground Items | Yes |
| 65 | Update NPCs | Yes |
| 68 | Reset Interface Config | Yes |
| 70 | Set Interface Position | Yes |
| 71 | Set Tab Interface | Yes |
| 72 | Clear Interface Slots | Yes |
| 73 | Set Region | Yes |
| 74 | Change Music Track | Yes (no audio mixer yet) |
| 75 | Set Interface Secondary Model | Yes |
| 78 | Clear Walk Destination | Yes (no click-to-walk yet) |
| 79 | Set Interface Scroll | Yes |
| 81 | Update Players | Yes |
| 84 | Set Ground Item Count | Yes |
| 85 | Set Player Position | Yes |
| 87 | Set Config (int) | Yes |
| 97 | Open Viewport Interface | Yes |
| 99 | Set Minimap State | Yes |
| 101 | Remove Object | Yes |
| 104 | Set Menu Action Text | Yes (no right-click menu yet) |
| 105 | Play Area Sound | Yes (no audio mixer yet) |
| 106 | Set Current Tab | Yes |
| 107 | End Cutscene | Yes |
| 109 | Logout | Yes |
| 110 | Update Run Energy | Yes |
| 114 | System Update Timer | Yes |
| 117 | Add Projectile | Yes |
| 121 | Queue Music Track | Yes (no audio mixer yet) |
| 122 | Set Interface Colour | Yes |
| 126 | Set Interface Text | Yes |
| 134 | Update Skill | Yes |
| 142 | Open Overlay Interface | Yes |
| 147 | Set Modified Appearance | Yes |
| 151 | Add Object | Yes |
| 156 | Remove Ground Item | Yes |
| 160 | Animate Object | Yes |
| 164 | Open Chatbox Interface | Yes |
| 166 | Camera Orbit | Yes |
| 171 | Set Interface Hover-Only | Yes |
| 174 | Queue Sound Effect | Yes (no audio mixer yet) |
| 176 | Recovery/Membership Info | Yes (DNS lookup skipped, auto-open popup real) |
| 177 | Move Cutscene Camera | Yes |
| 185 | Set Self Appearance Model | Yes |
| 187 | Open Name Input Dialog | Yes |
| 196 | Receive Private Chat Message | Yes |
| 200 | Set Interface Animation | Yes |
| 206 | Set Chat Mode | Yes |
| 208 | Set Walkable Interface | Yes |
| 214 | Load Ignore List | Yes |
| 215 | Add Dropped Ground Item | Yes |
| 218 | Set Dialog | Yes |
| 219 | Close All Interfaces | Yes |
| 221 | Set Friends List Status | Yes |
| 230 | Set Interface Model Transform | Yes |
| 240 | Update Weight | Yes |
| 241 | Set Construct Map | Yes |
| 246 | Set Interface Item Model | Yes |
| 248 | Open Interface | Yes |
| 249 | Set Membership Status | Yes |
| 253 | Receive Public Chat Message | Yes |
| 254 | Set Hint Icon | Yes |

### Outgoing (client → server)

| Opcode | Name | Implemented |
|---:|---|---|
| 0 | Idle Keepalive | Yes |
| 3 | Window Focus Changed | No |
| 4 | Send Public Chat | No |
| 14 | Use Item On Player | No |
| 16 | Interface/Item Click | No |
| 17 | NPC Action | No |
| 18 | NPC Action | No |
| 21 | NPC Action | No |
| 23 | Object Action | No |
| 25 | Use Item On Object | No |
| 35 | Cast Spell On Object | No |
| 36 | Walk Queue Overflow Flush | No |
| 39 | Player Action | No |
| 40 | Continue Dialogue | No |
| 41 | Interface/Item Click | No |
| 43 | Interface/Item Click | No |
| 45 | Mouse Movement Telemetry | No |
| 53 | Use Item On Item | No |
| 57 | Use Item On NPC | No |
| 60 | Name Input Submit | Yes |
| 70 | Object Action | No |
| 72 | NPC Action | No |
| 73 | Attack/Interact Player | No |
| 74 | Delete Ignore | No |
| 75 | Interface/Item Click | No |
| 79 | Object Action | No |
| 86 | Camera Moved | No |
| 87 | Interface/Item Click | No |
| 95 | Send Chat Mode | Yes |
| 98 | Walk Request (Approach) | No |
| 101 | Confirm Appearance | No |
| 103 | Debug Command | No |
| 117 | Interface/Item Click | No |
| 120 | Tab Stopped Flashing | No |
| 121 | Region Load Done | No |
| 122 | Interface/Item Click | No |
| 126 | Send Private Message | No |
| 128 | Attack/Trade Player | No |
| 129 | Interface/Item Click | No |
| 130 | Close Top Interfaces | No |
| 131 | Cast Spell On NPC | No |
| 132 | Object Action | No |
| 133 | Add Ignore | No |
| 135 | Interface/Item Click | No |
| 139 | Follow Player | No |
| 145 | Interface/Item Click | No |
| 150 | Region Load Counter Ping | No |
| 153 | NPC Action | No |
| 155 | NPC Action | No |
| 156 | Object Action | No |
| 164 | Walk Request (Ground Click) | No |
| 181 | Cast Spell On Object (Walk) | No |
| 185 | Interface Button Click | No |
| 188 | Add Friend | No |
| 192 | Use Item On Object | No |
| 202 | Idle/AFK Notice | Yes |
| 208 | Bank Amount Input | Yes |
| 210 | Region Load Sentinel | No |
| 214 | Inventory Drag Swap | No |
| 215 | Delete Friend | No |
| 218 | Report Abuse | No |
| 228 | Object Action | No |
| 234 | Object Action | No |
| 236 | Object Action | No |
| 237 | Cast Spell On Interface Item | No |
| 241 | Mouse Click Event | No |
| 246 | Anti-Bot Decoy Packet | No |
| 248 | Minimap Walk Request | No |
| 249 | Cast Spell On Player | No |
| 252 | Object Action | No |
| 253 | Object Action | No |

Login handshake (separate, pre-ISAAC code path, before the table above applies):

| Opcode | Name | Implemented |
|---:|---|---|
| 14 | Session Key Request | Yes |
| 10 | Credentials Block | Yes |
| 16 | Fresh Login | Yes |
| 18 | Reconnect Login | Yes (wire format only - no auto-reconnect-on-drop trigger yet) |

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
