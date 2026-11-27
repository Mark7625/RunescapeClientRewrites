use std::collections::VecDeque;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;

use crate::boot::GameAssets;
use crate::cache::{Archive, FileCache};
use crate::camera::Camera;
use crate::definition::item_definition;
use crate::game_object::GameObject;
use crate::gfx::{DrawingArea, GameFont, IndexedImage};
use crate::item::Item;
use crate::model::Animable;
use crate::net::Session;
use crate::net::text_class::name_to_long;
use crate::net::world::{LOCAL_PLAYER_ID, World};
use crate::projectile::Projectile;
use crate::rasterizer::Rasterizer;
use crate::region::Region;
use crate::rs_interface::RSInterface;
use crate::stationary_graphic::StationaryGraphic;

const SCROLLBAR_TRACK_COLOUR: i32 = 0x23201b;
const SCROLLBAR_GRIP_FOREGROUND: i32 = 0x4d4233;
const SCROLLBAR_GRIP_HIGHLIGHT: i32 = 0x766654;
const SCROLLBAR_GRIP_LOWLIGHT: i32 = 0x332d25;

const VIEWPORT_WIDTH: i32 = 512;
const VIEWPORT_HEIGHT: i32 = 334;

// Screen-space hit rectangles for the 14 sidebar tabs, in (x1, x2, y1, y2) order - ported
// verbatim from Client.java's processTabClick().
const TAB_RECTS: [(i32, i32, i32, i32); 14] = [
    (539, 573, 169, 205),
    (569, 599, 168, 205),
    (597, 627, 168, 205),
    (625, 669, 168, 203),
    (666, 696, 168, 205),
    (694, 724, 168, 205),
    (722, 756, 169, 205),
    (540, 574, 466, 502),
    (572, 602, 466, 503),
    (599, 629, 466, 503),
    (627, 671, 467, 502),
    (669, 699, 466, 503),
    (696, 726, 466, 503),
    (724, 758, 466, 502),
];

struct ChatMessage {
    type_: i32,
    name: Option<String>,
    text: String,
}

pub struct GameScreen {
    pub assets: GameAssets,

    cache_dir: PathBuf,
    camera: Camera,
    region: Option<Region>,
    viewport_initialised: bool,
    // lastRegionId in Java (despite the name, it tracks the plane the minimap was last rendered
    // for, not a region id) - reset to -1 on every load_region() so the first draw() after a
    // region load always repaints the minimap, same as Java's loadingStage==2 check.
    last_minimap_plane: i32,

    // Client.renderCount/tileRenderCount - dedups a boundary_dimension==1 (2x2-footprint) player/
    // NPC centered exactly on one tile so only the first one encountered that frame registers,
    // shared between render_players and render_npcs exactly as in Java.
    render_count: i32,
    tile_render_count: Vec<Vec<i32>>,
    // Player.mruNodes - memoizes a player's last-built appearance Model, keyed by appearance_offset.
    mru_nodes: std::cell::RefCell<crate::collection::Cache<crate::model::Model>>,

    // Client.spawnObjectList - deferred object spawn/respawn requests, driven once per tick by
    // spawn_game_objects (see its own doc comment).
    spawn_object_list: Vec<crate::game_object::GameObjectSpawnRequest>,

    viewport: DrawingArea,
    tab_image_producer: DrawingArea,
    chatbox_image_producer: DrawingArea,
    top_side_icon_image_producer: DrawingArea,
    bottom_side_icon_image_producer: DrawingArea,
    chat_setting_image_producer: DrawingArea,

    font_small: GameFont,
    font_plain: GameFont,
    font_bold: GameFont,
    // Java's fontFancy (q8_full, monospace) - the 4th entry of the `fonts` array RSInterface
    // components can select via their own `font` index (0..3), alongside font_small/plain/bold.
    // See draw_interface's own doc comment for why this needed adding.
    font_fancy: GameFont,

    pub tick: i32,
    current_tab_id: i32,
    // Last-seen World::current_tab_id, used purely to detect when the SERVER changes tabs
    // (opcode 106) without stomping on a tab the user just clicked locally - see tick().
    last_world_current_tab_id: i32,
    // Same "diff against the last-seen World value, not self's own copy" pattern, for opcode
    // 206's server-pushed chat-privacy-setting echo - see tick().
    last_world_public_chat_mode: i32,
    last_world_private_chat_mode: i32,
    last_world_trade_mode: i32,
    // tabInterfaceIDs in Java - which interface id each tab shows, set by opcode 71
    // (World::set_tab_interface) and mirrored from World each frame in tick(). -1 means "no
    // interface assigned", same sentinel Java uses, and gates both icon visibility and tab
    // content (matching Java exactly - no separate "enabled" concept needed).
    tab_interface_ids: [i32; 14],
    flashing_sidebar: i32,

    chrome_drawn: bool,
    redraw_tab: bool,
    redraw_chatbox: bool,
    draw_tab_icons: bool,
    update_chat_settings: bool,

    // Mirrored from World each frame (see tick()) - all default to None until the matching
    // packet (opcodes 142/164/208/218/248) arrives.
    inventory_overlay_interface_id: Option<usize>,
    chatbox_interface_id: Option<usize>,
    dialog_id: Option<usize>,
    walkable_interface_id: Option<usize>,
    open_interface_id: Option<usize>,
    animation_time_passed: i32,

    chat_messages: VecDeque<ChatMessage>,
    // anInt1089 in Java - how far scrolled up from the newest message the default (no interface
    // active) chat log is. Mouse-wheel/scrollbar-drag input isn't wired up yet (same "no real
    // mouse-hover/drag state" limitation as drawInterface's type-2/3 hover tracking), so this
    // stays 0, which matches Java's own behaviour of always showing the latest messages until
    // the user drags the scrollbar.
    chatbox_scroll_offset: i32,
    public_chat_mode: i32,
    private_chat_mode: i32,
    trade_mode: i32,

    entered_chat_text: String,
    player_name: String,
}

impl GameScreen {
    pub fn new(cache_dir: &Path, assets: GameAssets, player_name: String) -> Self {
        let archive_title = {
            let mut cache = open_title_cache(cache_dir);
            let data = cache
                .decompress(1)
                .expect("failed to decompress title archive");
            Archive::new(data)
        };
        let font_small = GameFont::new("p11_full", &archive_title, false);
        let font_plain = GameFont::new("p12_full", &archive_title, false);
        let font_bold = GameFont::new("b12_full", &archive_title, false);
        let font_fancy = GameFont::new("q8_full", &archive_title, true);

        let mut viewport = DrawingArea::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT);
        draw_viewport_placeholder(&mut viewport);

        let mut screen = GameScreen {
            assets,
            cache_dir: cache_dir.to_path_buf(),
            camera: Camera::new(),
            region: None,
            viewport_initialised: false,
            last_minimap_plane: -1,
            render_count: 0,
            tile_render_count: vec![vec![0; 104]; 104],
            mru_nodes: std::cell::RefCell::new(crate::collection::Cache::new(260)),
            spawn_object_list: Vec::new(),
            viewport,
            tab_image_producer: DrawingArea::new(190, 261),
            chatbox_image_producer: DrawingArea::new(479, 96),
            top_side_icon_image_producer: DrawingArea::new(249, 45),
            bottom_side_icon_image_producer: DrawingArea::new(269, 37),
            chat_setting_image_producer: DrawingArea::new(496, 50),
            font_small,
            font_plain,
            font_bold,
            font_fancy,
            tick: 0,
            current_tab_id: 3,
            last_world_current_tab_id: 3,
            last_world_public_chat_mode: 0,
            last_world_private_chat_mode: 0,
            last_world_trade_mode: 0,
            tab_interface_ids: [-1; 14],
            flashing_sidebar: -1,
            chrome_drawn: false,
            redraw_tab: true,
            redraw_chatbox: true,
            draw_tab_icons: true,
            update_chat_settings: true,
            inventory_overlay_interface_id: None,
            chatbox_interface_id: None,
            dialog_id: None,
            walkable_interface_id: None,
            open_interface_id: None,
            animation_time_passed: 1,
            chat_messages: VecDeque::new(),
            chatbox_scroll_offset: 0,
            public_chat_mode: 0,
            private_chat_mode: 0,
            trade_mode: 0,
            entered_chat_text: String::new(),
            player_name,
        };
        screen.assets.minimap.setup_image_producer();
        screen.push_message("Welcome to RuneScape.".to_string(), 0, None);
        screen
    }

    // Mirrors the interface/UI state the networking layer's packet handlers wrote into World
    // (opcodes 71/99/142/164/208/218/248 - see World's set_tab_interface etc.) into GameScreen's
    // own copies, setting the matching dirty flag whenever something actually changed - the same
    // net effect as Java's packet handlers setting redrawTab/redrawChatbox/drawTabIcons directly,
    // just detected a frame later since packets land on a different thread.
    pub fn tick(&mut self, world: &mut World) {
        self.tick += 1;
        self.animation_time_passed += 1;

        // Port of Client.processGameLoop()'s `tick++` - World::tick is the same free-running
        // client-local counter Java's `tick` field is (not tied to packet arrival), advanced once
        // per real game-loop iteration. Entity/NPC position-update packets stamp tick_start/
        // tick_end relative to whatever this counter reads at the moment they arrive (see
        // World::update_players/update_npcs); process_entity_movement interpolates against it
        // every single call, matching Java calling the equivalent every processGameLoop()
        // iteration - calling it less often throttles every other player/NPC's walking-step
        // interpolation down to whatever slower cadence it's gated on instead.
        world.tick += 1;
        world.process_entity_movement(&self.assets.animation_sequences);

        // Resolves opcode 117/4's pending_projectiles/pending_stationary_graphics (see their own
        // comments on `World`) - Java constructs the real Projectile/StationaryGraphic
        // synchronously inside the packet handler using `tick` at that exact instant; this port
        // defers to here (the first point Region's floor-height data is reachable), so the `tick`
        // stamped in is whatever GameScreen::tick() is currently on instead - a frame or so later,
        // same class of harmless one-frame-late approximation as the other deferred packet effects
        // already noted throughout this module.
        if let Some(region) = &self.region {
            for p in std::mem::take(&mut world.pending_projectiles) {
                let start_z = crate::camera::get_floor_draw_height(
                    p.plane,
                    p.y,
                    p.x,
                    &region.render_rule_flags,
                    &region.vertex_heights,
                ) - p.height_start;
                let mut projectile = Projectile::new(
                    p.initial_slope,
                    p.height_end,
                    p.created_time + world.tick,
                    p.speed + world.tick,
                    p.distance_from_source,
                    p.plane,
                    start_z,
                    p.y,
                    p.x,
                    p.target_id,
                    p.graphic_id,
                );
                let end_z = crate::camera::get_floor_draw_height(
                    p.plane,
                    p.offset_y,
                    p.offset_x,
                    &region.render_rule_flags,
                    &region.vertex_heights,
                ) - p.height_end;
                projectile.track_target(p.created_time + world.tick, p.offset_y, end_z, p.offset_x);
                world.projectiles.push(projectile);
            }
            for g in std::mem::take(&mut world.pending_stationary_graphics) {
                let draw_height = crate::camera::get_floor_draw_height(
                    g.plane,
                    g.y,
                    g.x,
                    &region.render_rule_flags,
                    &region.vertex_heights,
                ) - g.draw_height;
                world.stationary_graphics.push(StationaryGraphic::new(
                    g.x,
                    g.y,
                    g.plane,
                    draw_height,
                    g.graphic_id,
                    world.tick,
                    g.delay,
                ));
            }
        }
        for (x, y) in std::mem::take(&mut world.ground_item_dirty) {
            self.spawn_ground_item(world, x, y);
        }

        // Resolves opcodes 151/101's pending_object_spawns (see PendingObjectSpawn's own comment)
        // into real create_object_spawn_request calls.
        for p in std::mem::take(&mut world.pending_object_spawns) {
            self.create_object_spawn_request(
                p.delay_until_respawn,
                p.id2,
                p.face2,
                p.type_,
                p.y,
                p.type2,
                p.z,
                p.x,
                p.delay_until_spawn,
            );
        }

        // Resolves opcode 64's respawn-un-stall half (see World::clear_region_ground_items's own
        // comment) - zeroes delayUntilRespawn for any pending spawn request inside the box.
        for (x0, y0, plane) in std::mem::take(&mut world.pending_region_clears) {
            for request in self.spawn_object_list.iter_mut() {
                if request.z == plane
                    && (x0..x0 + 8).contains(&request.x)
                    && (y0..y0 + 8).contains(&request.y)
                {
                    request.delay_until_respawn = 0;
                }
            }
        }

        // Resolves opcode 147's pending_modified_appearances (see its own comment) - only takes
        // effect once the forced object's model actually resolves, matching Java's
        // `if (model != null)` gate.
        for p in std::mem::take(&mut world.pending_modified_appearances) {
            let Some(region) = &self.region else { continue };
            let tile_height_x0y0 =
                region.vertex_heights[p.plane as usize][p.x as usize][p.y as usize];
            let tile_height_x1y0 =
                region.vertex_heights[p.plane as usize][(p.x + 1) as usize][p.y as usize];
            let tile_height_x1y1 =
                region.vertex_heights[p.plane as usize][(p.x + 1) as usize][(p.y + 1) as usize];
            let tile_height_x0y1 =
                region.vertex_heights[p.plane as usize][p.x as usize][(p.y + 1) as usize];
            let object = self
                .assets
                .game_object_definition_index
                .get_definition(p.object_id);
            let Some(model) = object.get_model_at(
                &self.assets.game_object_definition_index,
                p.object_type,
                p.object_orientation,
                tile_height_x0y0,
                tile_height_x1y0,
                tile_height_x1y1,
                tile_height_x0y1,
                -1,
            ) else {
                continue;
            };
            let (mut size_x, mut size_y) = (object.size_x, object.size_y);
            if p.object_orientation == 1 || p.object_orientation == 3 {
                std::mem::swap(&mut size_x, &mut size_y);
            }
            let an_int_1711 = p.x * 128 + size_x * 64;
            let an_int_1713 = p.y * 128 + size_y * 64;
            let draw_height = crate::camera::get_floor_draw_height(
                p.plane,
                an_int_1713,
                an_int_1711,
                &region.render_rule_flags,
                &region.vertex_heights,
            );

            self.create_object_spawn_request(
                p.duration + 1,
                -1,
                0,
                p.type_,
                p.y,
                0,
                p.plane,
                p.x,
                p.start_delay + 1,
            );

            let Some(player) = world
                .players
                .get_mut(p.target_player as usize)
                .and_then(|pl| pl.as_mut())
            else {
                continue;
            };
            player.modified_appearance_start_time = p.start_delay + world.tick;
            player.modified_appearance_end_time = p.duration + world.tick;
            player.player_model = Some(model);
            player.an_int_1711 = an_int_1711;
            player.an_int_1713 = an_int_1713;
            player.draw_height = draw_height;
            let (mut offset_x, mut tile_height) = (p.offset_x, p.tile_height);
            if offset_x > tile_height {
                std::mem::swap(&mut offset_x, &mut tile_height);
            }
            let (mut offset_y, mut tile_width) = (p.offset_y, p.tile_width);
            if offset_y > tile_width {
                std::mem::swap(&mut offset_y, &mut tile_width);
            }
            player.local_x = p.x + offset_x;
            player.player_tile_height = p.x + tile_height;
            player.local_y = p.y + offset_y;
            player.player_tile_width = p.y + tile_width;
        }

        self.spawn_game_objects(world.plane);

        // Resolves opcode 160's pending_animate_objects (see PendingAnimateObject's own comment)
        // - an in-place model/animation swap on whatever already occupies the tile, a no-op if
        // nothing of the right kind is there.
        if let Some(region) = &self.region {
            for p in std::mem::take(&mut world.pending_animate_objects) {
                let height_x0y0 =
                    region.vertex_heights[p.plane as usize][p.x as usize][p.y as usize];
                let height_x1y0 =
                    region.vertex_heights[p.plane as usize][(p.x + 1) as usize][p.y as usize];
                let height_x1y1 =
                    region.vertex_heights[p.plane as usize][(p.x + 1) as usize][(p.y + 1) as usize];
                let height_x0y1 =
                    region.vertex_heights[p.plane as usize][p.x as usize][(p.y + 1) as usize];
                let wc = &mut self.assets.world_controller;
                match p.type_ {
                    0 => {
                        if let Some(wall) = wc.get_wall_object(p.x, p.y, p.plane) {
                            let uid = (wall.uid >> 14) & 0x7fff;
                            if p.object_type == 2 {
                                let primary = GameObject::new(
                                    &self.assets.game_object_definition_index,
                                    uid,
                                    4 + p.orientation,
                                    2,
                                    height_x1y0,
                                    height_x1y1,
                                    height_x0y0,
                                    height_x0y1,
                                    p.animation_id,
                                    false,
                                    world.tick,
                                    &self.assets.animation_sequences,
                                );
                                let secondary = GameObject::new(
                                    &self.assets.game_object_definition_index,
                                    uid,
                                    (p.orientation + 1) & 3,
                                    2,
                                    height_x1y0,
                                    height_x1y1,
                                    height_x0y0,
                                    height_x0y1,
                                    p.animation_id,
                                    false,
                                    world.tick,
                                    &self.assets.animation_sequences,
                                );
                                wc.set_wall_primary(
                                    p.x,
                                    p.y,
                                    p.plane,
                                    Some(Animable::from_game_object(primary)),
                                );
                                wc.set_wall_secondary(
                                    p.x,
                                    p.y,
                                    p.plane,
                                    Some(Animable::from_game_object(secondary)),
                                );
                            } else {
                                let primary = GameObject::new(
                                    &self.assets.game_object_definition_index,
                                    uid,
                                    p.orientation,
                                    p.object_type,
                                    height_x1y0,
                                    height_x1y1,
                                    height_x0y0,
                                    height_x0y1,
                                    p.animation_id,
                                    false,
                                    world.tick,
                                    &self.assets.animation_sequences,
                                );
                                wc.set_wall_primary(
                                    p.x,
                                    p.y,
                                    p.plane,
                                    Some(Animable::from_game_object(primary)),
                                );
                            }
                        }
                    }
                    1 => {
                        if let Some(wall_decoration) = wc.get_wall_decoration(p.x, p.y, p.plane) {
                            let uid = (wall_decoration.uid >> 14) & 0x7fff;
                            let renderable = GameObject::new(
                                &self.assets.game_object_definition_index,
                                uid,
                                0,
                                4,
                                height_x1y0,
                                height_x1y1,
                                height_x0y0,
                                height_x0y1,
                                p.animation_id,
                                false,
                                world.tick,
                                &self.assets.animation_sequences,
                            );
                            wc.set_wall_decoration_renderable(
                                p.x,
                                p.y,
                                p.plane,
                                Some(Animable::from_game_object(renderable)),
                            );
                        }
                    }
                    2 => {
                        let object_type = if p.object_type == 11 {
                            10
                        } else {
                            p.object_type
                        };
                        if let Some(interactive_object) =
                            wc.get_interactive_object(p.x, p.y, p.plane)
                        {
                            let uid = (interactive_object.borrow().uid >> 14) & 0x7fff;
                            let renderable = GameObject::new(
                                &self.assets.game_object_definition_index,
                                uid,
                                p.orientation,
                                object_type,
                                height_x1y0,
                                height_x1y1,
                                height_x0y0,
                                height_x0y1,
                                p.animation_id,
                                false,
                                world.tick,
                                &self.assets.animation_sequences,
                            );
                            interactive_object.borrow_mut().renderable =
                                Some(Animable::from_game_object(renderable));
                        }
                    }
                    3 => {
                        if let Some(ground_decoration) = wc.get_ground_decoration(p.x, p.y, p.plane)
                        {
                            let uid = (ground_decoration.uid >> 14) & 0x7fff;
                            let renderable = GameObject::new(
                                &self.assets.game_object_definition_index,
                                uid,
                                p.orientation,
                                22,
                                height_x1y0,
                                height_x1y1,
                                height_x0y0,
                                height_x0y1,
                                p.animation_id,
                                false,
                                world.tick,
                                &self.assets.animation_sequences,
                            );
                            wc.set_ground_decoration_renderable(
                                p.x,
                                p.y,
                                p.plane,
                                Some(Animable::from_game_object(renderable)),
                            );
                        }
                    }
                    _ => {}
                }
            }
        }

        // Resolves opcode 166/177's deferred cutscene-camera-position/rotation snap (see
        // World::set_cutscene_camera_position/set_cutscene_camera_rotation's own comments on why
        // the floor-height lookup needs to happen here instead).
        if world.cutscene_position_snap_pending {
            world.cutscene_position_snap_pending = false;
            if let Some(region) = &self.region {
                let camera_x = world.cutscene_position_tile_x * 128 + 64;
                let camera_y = world.cutscene_position_tile_y * 128 + 64;
                let camera_z = crate::camera::get_floor_draw_height(
                    world.plane,
                    camera_y,
                    camera_x,
                    &region.render_rule_flags,
                    &region.vertex_heights,
                ) - world.cutscene_position_height_offset;
                world.camera_position_x = camera_x;
                world.camera_position_y = camera_y;
                world.camera_position_z = camera_z;
            }
        }
        if world.cutscene_rotation_snap_pending {
            world.cutscene_rotation_snap_pending = false;
            if let Some(region) = &self.region {
                let target_x = world.cutscene_rotation_tile_x * 128 + 64;
                let target_y = world.cutscene_rotation_tile_y * 128 + 64;
                let target_z = crate::camera::get_floor_draw_height(
                    world.plane,
                    target_y,
                    target_x,
                    &region.render_rule_flags,
                    &region.vertex_heights,
                ) - world.camera_offset_z;
                let distance_x = target_x - world.camera_position_x;
                let distance_z = target_z - world.camera_position_z;
                let distance_y = target_y - world.camera_position_y;
                let distance_scalar =
                    ((distance_x * distance_x + distance_y * distance_y) as f64).sqrt();
                let mut vertical =
                    ((distance_z as f64).atan2(distance_scalar) * 325.949) as i32 & 0x7ff;
                let horizontal =
                    ((distance_x as f64).atan2(distance_y as f64) * -325.949) as i32 & 0x7ff;
                if vertical < 128 {
                    vertical = 128;
                }
                if vertical > 383 {
                    vertical = 383;
                }
                world.camera_vertical_rotation = vertical;
                world.camera_horizontal_rotation = horizontal;
            }
        }

        // Resolves opcodes 196/253's pending_chat_messages (see PendingChatMessage's own comment).
        for message in std::mem::take(&mut world.pending_chat_messages) {
            self.push_message(message.text, message.type_, message.name);
        }

        // Opcode 206's server-pushed chat-privacy echo - diffed against the last-seen World
        // value (not self's own copies) so it doesn't stomp a setting the user just clicked
        // locally, same reasoning as last_world_current_tab_id below.
        if world.public_chat_mode != self.last_world_public_chat_mode
            || world.private_chat_mode != self.last_world_private_chat_mode
            || world.trade_mode != self.last_world_trade_mode
        {
            self.last_world_public_chat_mode = world.public_chat_mode;
            self.last_world_private_chat_mode = world.private_chat_mode;
            self.last_world_trade_mode = world.trade_mode;
            self.public_chat_mode = world.public_chat_mode;
            self.private_chat_mode = world.private_chat_mode;
            self.trade_mode = world.trade_mode;
            self.update_chat_settings = true;
            self.redraw_chatbox = true;
        }

        if self.tab_interface_ids != world.tab_interface_ids {
            self.tab_interface_ids = world.tab_interface_ids;
            self.redraw_tab = true;
            self.draw_tab_icons = true;
        }

        let inventory_overlay = (world.inventory_overlay_interface_id != -1)
            .then_some(world.inventory_overlay_interface_id as usize);
        if self.inventory_overlay_interface_id != inventory_overlay {
            self.inventory_overlay_interface_id = inventory_overlay;
            self.redraw_tab = true;
            self.draw_tab_icons = true;
        }

        let chatbox_interface =
            (world.chatbox_interface_id != -1).then_some(world.chatbox_interface_id as usize);
        if self.chatbox_interface_id != chatbox_interface {
            self.chatbox_interface_id = chatbox_interface;
            self.redraw_chatbox = true;
        }

        let dialog = (world.dialog_id != -1).then_some(world.dialog_id as usize);
        if self.dialog_id != dialog {
            self.dialog_id = dialog;
            self.redraw_chatbox = true;
        }

        self.walkable_interface_id =
            (world.walkable_interface_id != -1).then_some(world.walkable_interface_id as usize);
        self.open_interface_id =
            (world.open_interface_id != -1).then_some(world.open_interface_id as usize);

        // Diffed against the last-seen World value (not self.current_tab_id) so a server-forced
        // tab switch (opcode 106) is picked up without overwriting a tab the user just clicked
        // locally - see the field's own comment.
        if world.current_tab_id != self.last_world_current_tab_id {
            self.last_world_current_tab_id = world.current_tab_id;
            self.current_tab_id = world.current_tab_id;
            self.redraw_tab = true;
            self.draw_tab_icons = true;
        }
        if self.flashing_sidebar != world.flashing_sidebar {
            self.flashing_sidebar = world.flashing_sidebar;
            self.draw_tab_icons = true;
        }

        self.assets.minimap.state = world.minimap_state;

        // Port of the per-tick `if (loadingStage==2 && cutsceneActive) setCutsceneCamera();` -
        // see update_cutscene_camera's own comment.
        if world.cutscene_active {
            self.update_cutscene_camera(world);
        }

        // Port of the per-tick `for (camera=0;camera<5;camera++) unknownCameraVariable[camera]++`
        // - runs unconditionally (not gated on any channel being active), feeding opcode 35's
        // per-channel jitter sine wave in GameScreen::draw().
        for v in world.unknown_camera_variable.iter_mut() {
            *v += 1;
        }
    }

    // Port of Client.setCutsceneCamera() - glides camera_position_x/y/z and
    // camera_vertical_rotation/camera_horizontal_rotation toward opcode 166/177's targets at the
    // ease speed/progress those packets carried, re-deriving the target's floor height every
    // tick (the target tile is fixed between packets, but easing happens continuously, not just
    // once on arrival - see cutscene_position_snap_pending's own comment for the one-shot
    // immediate-cut fast path this complements). GameScreen::draw()'s render-camera setup reads
    // camera_position_x/y/z/camera_vertical_rotation/camera_horizontal_rotation straight off
    // World once cutscene_active, instead of the normal player-follow computation.
    fn update_cutscene_camera(&mut self, world: &mut World) {
        let Some(region) = &self.region else { return };
        let position_target_x = world.cutscene_position_tile_x * 128 + 64;
        let position_target_y = world.cutscene_position_tile_y * 128 + 64;
        let position_target_z = crate::camera::get_floor_draw_height(
            world.plane,
            position_target_y,
            position_target_x,
            &region.render_rule_flags,
            &region.vertex_heights,
        ) - world.cutscene_position_height_offset;
        let speed = world.cutscene_position_speed;
        let progress = world.cutscene_position_progress;
        ease_toward(
            &mut world.camera_position_x,
            position_target_x,
            speed,
            progress,
        );
        ease_toward(
            &mut world.camera_position_z,
            position_target_z,
            speed,
            progress,
        );
        ease_toward(
            &mut world.camera_position_y,
            position_target_y,
            speed,
            progress,
        );

        let rotation_target_x = world.cutscene_rotation_tile_x * 128 + 64;
        let rotation_target_y = world.cutscene_rotation_tile_y * 128 + 64;
        let rotation_target_z = crate::camera::get_floor_draw_height(
            world.plane,
            rotation_target_y,
            rotation_target_x,
            &region.render_rule_flags,
            &region.vertex_heights,
        ) - world.camera_offset_z;
        let distance_x = rotation_target_x - world.camera_position_x;
        let distance_z = rotation_target_z - world.camera_position_z;
        let distance_y = rotation_target_y - world.camera_position_y;
        let distance_scalar = ((distance_x * distance_x + distance_y * distance_y) as f64).sqrt();
        let curve_horizontal =
            (((distance_z as f64).atan2(distance_scalar) * 325.949) as i32 & 0x7ff).clamp(128, 383);
        let curve_vertical =
            ((distance_x as f64).atan2(distance_y as f64) * -325.949) as i32 & 0x7ff;

        let rot_speed = world.cutscene_rotation_speed;
        let rot_progress = world.cutscene_rotation_progress;
        ease_toward(
            &mut world.camera_vertical_rotation,
            curve_horizontal,
            rot_speed,
            rot_progress,
        );

        let mut vertical1 = curve_vertical - world.camera_horizontal_rotation;
        if vertical1 > 1024 {
            vertical1 -= 2048;
        }
        if vertical1 < -1024 {
            vertical1 += 2048;
        }
        if vertical1 > 0 {
            world.camera_horizontal_rotation =
                (world.camera_horizontal_rotation + rot_speed + (vertical1 * rot_progress) / 1000)
                    & 0x7ff;
        }
        if vertical1 < 0 {
            world.camera_horizontal_rotation =
                (world.camera_horizontal_rotation - rot_speed - (-vertical1 * rot_progress) / 1000)
                    & 0x7ff;
        }
        let mut vertical2 = curve_vertical - world.camera_horizontal_rotation;
        if vertical2 > 1024 {
            vertical2 -= 2048;
        }
        if vertical2 < -1024 {
            vertical2 += 2048;
        }
        if (vertical2 < 0 && vertical1 > 0) || (vertical2 > 0 && vertical1 < 0) {
            world.camera_horizontal_rotation = curve_vertical;
        }
    }

    pub fn push_message(&mut self, text: String, type_: i32, name: Option<String>) {
        self.chat_messages
            .push_front(ChatMessage { type_, name, text });
        self.chat_messages.truncate(100);
        self.redraw_chatbox = true;
    }

    // Port of Client.loadRegion(), including the instanced/construct-map path (opcode 241 - see
    // the `else` branch below for how this port's synchronous local-cache resolution collapses
    // Java's two-pass dedup-table-then-fetch design into one direct pass).
    fn load_region(&mut self, world: &World, region_x: i32, region_y: i32, plane: i32) {
        let base_x = (region_x - 6) * 8;
        let base_y = (region_y - 6) * 8;

        if self.region.is_none() {
            self.region = Some(Region::new(
                vec![vec![vec![0i32; 104]; 104]; 4],
                vec![vec![vec![0i32; 105]; 105]; 4],
            ));
        }
        let region = self.region.as_mut().unwrap();
        for plane_flags in region.render_rule_flags.iter_mut() {
            for column in plane_flags.iter_mut() {
                for cell in column.iter_mut() {
                    *cell = 0;
                }
            }
        }
        region.plane = plane;
        self.assets.world_controller.init_to_null();
        for collision_map in self.assets.collision_maps.iter_mut() {
            collision_map.reset();
        }
        self.last_minimap_plane = -1;

        let cosine = self.assets.rasterizer.cosine.clone();
        let mut map_cache = open_map_cache(&self.cache_dir);

        if !world.load_generated_map {
            let mut missing_blocks = Vec::new();
            for x in (region_x - 6) / 8..=(region_x + 6) / 8 {
                for y in (region_y - 6) / 8..=(region_y + 6) / 8 {
                    let block_x = x * 64 - base_x;
                    let block_y = y * 64 - base_y;
                    let terrain_id = self.assets.on_demand.get_map_id(0, x, y);
                    let data = if terrain_id != -1 {
                        map_cache.decompress(terrain_id).and_then(|d| gunzip(&d))
                    } else {
                        None
                    };
                    if let Some(data) = &data {
                        region.load_terrain_block(
                            data,
                            block_y,
                            block_x,
                            base_x,
                            base_y,
                            &mut self.assets.collision_maps,
                            &cosine,
                        );
                    } else {
                        missing_blocks.push((block_x, block_y));
                    }
                }
            }
            if region_y < 800 {
                for (block_x, block_y) in missing_blocks {
                    region.initiate_vertex_heights(block_y, 64, 64, block_x);
                }
            }

            for x in (region_x - 6) / 8..=(region_x + 6) / 8 {
                for y in (region_y - 6) / 8..=(region_y + 6) / 8 {
                    let block_x = x * 64 - base_x;
                    let block_y = y * 64 - base_y;
                    let object_id = self.assets.on_demand.get_map_id(1, x, y);
                    if object_id == -1 {
                        continue;
                    }
                    if let Some(data) = map_cache.decompress(object_id).and_then(|d| gunzip(&d)) {
                        region.load_object_block(
                            block_x,
                            &mut self.assets.collision_maps,
                            block_y,
                            &mut self.assets.world_controller,
                            &data,
                            &self.assets.game_object_definition_index,
                            &self.assets.animation_sequences,
                            self.tick,
                        );
                    }
                }
            }
        } else {
            // Port of loadRegion()'s `loadGeneratedMap` branch (instanced/construct-map regions,
            // opcode 241) - Java first builds a mapCoordinates/terrainData/objectData dedup table
            // from constructMapTiles, fetches those regions on demand, then decodes
            // constructMapTiles a second time to match each tile against that table. This port
            // resolves against the local cache synchronously (see load_object_block's own
            // simplification above), so there's no async table to dedup against - each
            // constructMapTiles entry's source region is just fetched directly instead.
            for z in 0..4usize {
                for x in 0..13usize {
                    for y in 0..13usize {
                        let data = world.construct_map_tiles[z][x][y];
                        if data == -1 {
                            continue;
                        }
                        let tile_z = (data >> 24) & 3;
                        let tile_rotation = (data >> 1) & 3;
                        let tile_x = (data >> 14) & 0x3ff;
                        let tile_y = (data >> 3) & 0x7ff;
                        let terrain_id =
                            self.assets.on_demand.get_map_id(0, tile_x / 8, tile_y / 8);
                        if terrain_id == -1 {
                            continue;
                        }
                        if let Some(terrain_data) =
                            map_cache.decompress(terrain_id).and_then(|d| gunzip(&d))
                        {
                            region.load_terrain_subblock(
                                tile_z,
                                tile_rotation,
                                &mut self.assets.collision_maps,
                                x as i32 * 8,
                                (tile_x & 7) * 8,
                                &terrain_data,
                                (tile_y & 7) * 8,
                                z as i32,
                                y as i32 * 8,
                                &cosine,
                            );
                        }
                    }
                }
            }
            for x in 0..13usize {
                for y in 0..13usize {
                    if world.construct_map_tiles[0][x][y] == -1 {
                        region.initiate_vertex_heights(y as i32 * 8, 8, 8, x as i32 * 8);
                    }
                }
            }
            for z in 0..4usize {
                for x in 0..13usize {
                    for y in 0..13usize {
                        let bits = world.construct_map_tiles[z][x][y];
                        if bits == -1 {
                            continue;
                        }
                        let tile_z = (bits >> 24) & 3;
                        let tile_rotation = (bits >> 1) & 3;
                        let tile_x = (bits >> 14) & 0x3ff;
                        let tile_y = (bits >> 3) & 0x7ff;
                        let object_id = self.assets.on_demand.get_map_id(1, tile_x / 8, tile_y / 8);
                        if object_id == -1 {
                            continue;
                        }
                        if let Some(object_data) =
                            map_cache.decompress(object_id).and_then(|d| gunzip(&d))
                        {
                            region.load_object_subblock(
                                &mut self.assets.collision_maps,
                                &mut self.assets.world_controller,
                                tile_z,
                                x as i32 * 8,
                                (tile_y & 7) * 8,
                                z as i32,
                                &object_data,
                                (tile_x & 7) * 8,
                                tile_rotation,
                                y as i32 * 8,
                                &self.assets.game_object_definition_index,
                                &self.assets.animation_sequences,
                                self.tick,
                            );
                        }
                    }
                }
            }
        }

        region.create_region(
            &mut self.assets.collision_maps,
            &mut self.assets.world_controller,
            &self.assets.floor_definitions,
            &mut self.assets.rasterizer,
        );
    }

    // Port of Client.renderPlayers() - registers every visible player (just the local player
    // when `local_player_only`, otherwise every player in World::local_players) as a
    // WorldController entity for this frame. Java's `destinationX` click-to-walk-target clearing
    // at the top of this method is also skipped - no click-to-walk pathing exists in this port.
    fn render_players(&mut self, world: &mut World, local_player_only: bool) {
        let players_to_render = if local_player_only {
            1
        } else {
            world.local_player_count
        };
        for p in 0..players_to_render {
            let (player_id, hash) = if local_player_only {
                (LOCAL_PLAYER_ID, (LOCAL_PLAYER_ID as i32) << 14)
            } else {
                (
                    world.local_players[p] as usize,
                    world.local_players[p] << 14,
                )
            };
            let Some(player) = world.players[player_id].as_mut() else {
                continue;
            };
            if !player.is_visible() {
                continue;
            }
            player.prevent_rotation = (self.assets.rasterizer.low_memory
                && world.local_player_count > 50
                || world.local_player_count > 200)
                && !local_player_only
                && player.queued_animation_id == player.stand_animation_id;
            let x = player.x >> 7;
            let y = player.y >> 7;
            if !(0..104).contains(&x) || !(0..104).contains(&y) {
                continue;
            }
            // Port of renderPlayers' modified-appearance override branch - opcode 147 (see
            // net/world.rs's `set_modified_appearance`) can temporarily force a player to render
            // under a different (server-provided) `player_model` within a tick window.
            if player.player_model.is_some()
                && world.tick >= player.modified_appearance_start_time
                && world.tick < player.modified_appearance_end_time
            {
                player.prevent_rotation = false;
                let Some(region) = &self.region else { continue };
                let draw_height = crate::camera::get_floor_draw_height(
                    world.plane,
                    player.y,
                    player.x,
                    &region.render_rule_flags,
                    &region.vertex_heights,
                );
                player.draw_height_2 = draw_height;
                let renderable = player.player_model.clone().map(Animable::from_model);
                let (local_x, local_y, world_x, world_y, rotation, tile_width, tile_height) = (
                    player.local_x,
                    player.local_y,
                    player.x,
                    player.y,
                    player.current_rotation,
                    player.player_tile_width,
                    player.player_tile_height,
                );
                self.assets.world_controller.add_entity_local_bounds(
                    local_x,
                    local_y,
                    world.plane,
                    world_x,
                    world_y,
                    draw_height,
                    rotation,
                    tile_width,
                    tile_height,
                    renderable,
                    hash,
                );
                continue;
            }
            if (player.x & 0x7f) == 64 && (player.y & 0x7f) == 64 {
                if self.tile_render_count[x as usize][y as usize] == self.render_count {
                    continue;
                }
                self.tile_render_count[x as usize][y as usize] = self.render_count;
            }
            let Some(region) = &self.region else { continue };
            let draw_height = crate::camera::get_floor_draw_height(
                world.plane,
                player.y,
                player.x,
                &region.render_rule_flags,
                &region.vertex_heights,
            );
            player.draw_height_2 = draw_height;
            let renderable = player
                .get_rotated_model(
                    &self.assets.animation_sequences,
                    &self.assets.identity_kits,
                    &self.assets.item_definition_index,
                    &self.assets.entity_definition_index,
                    &self.assets.spot_animations,
                    &self.assets.var_bits,
                    &[],
                    &self.mru_nodes,
                    self.tick,
                )
                .map(Animable::from_model);
            let (world_x, world_y, rotation, dynamic) =
                (player.x, player.y, player.current_rotation, player.dynamic);
            self.assets.world_controller.add_entity(
                world.plane,
                world_x,
                world_y,
                draw_height,
                rotation,
                renderable,
                hash,
                60,
                dynamic,
            );
        }
    }

    // Port of Client.renderNPCs() - registers every visible NPC whose definition's own `visible`
    // flag matches `flag` as a WorldController entity for this frame (draw() calls this with
    // flag=true then flag=false, together covering every NPC exactly once).
    fn render_npcs(&mut self, world: &mut World, flag: bool) {
        for n in 0..world.npc_count {
            let npc_id = world.npc_ids[n] as usize;
            let mut hash = 0x20000000 + ((npc_id as i32) << 14);
            let Some(npc) = world.npcs[npc_id].as_mut() else {
                continue;
            };
            let Some(definition_id) = npc.npc_definition else {
                continue;
            };
            let definition = self
                .assets
                .entity_definition_index
                .get_definition(definition_id);
            if !npc.is_visible() || definition.visible != flag {
                continue;
            }
            let npc_width = npc.x >> 7;
            let npc_height = npc.y >> 7;
            if !(0..104).contains(&npc_width) || !(0..104).contains(&npc_height) {
                continue;
            }
            if npc.boundary_dimension == 1 && (npc.x & 0x7f) == 64 && (npc.y & 0x7f) == 64 {
                if self.tile_render_count[npc_width as usize][npc_height as usize]
                    == self.render_count
                {
                    continue;
                }
                self.tile_render_count[npc_width as usize][npc_height as usize] = self.render_count;
            }
            if !definition.clickable {
                hash += 0x80000000u32 as i32;
            }
            let Some(region) = &self.region else { continue };
            let draw_height = crate::camera::get_floor_draw_height(
                world.plane,
                npc.y,
                npc.x,
                &region.render_rule_flags,
                &region.vertex_heights,
            );
            let renderable = npc
                .get_rotated_model(
                    &self.assets.entity_definition_index,
                    &self.assets.animation_sequences,
                    &self.assets.spot_animations,
                    &self.assets.var_bits,
                    &[],
                )
                .map(Animable::from_model);
            let (world_x, world_y, rotation, boundary_dimension, dynamic) = (
                npc.x,
                npc.y,
                npc.current_rotation,
                npc.boundary_dimension,
                npc.dynamic,
            );
            let delta = (boundary_dimension - 1) * 64 + 60;
            self.assets.world_controller.add_entity(
                world.plane,
                world_x,
                world_y,
                draw_height,
                rotation,
                renderable,
                hash,
                delta,
                dynamic,
            );
        }
    }

    // Port of Client.spawnGroundItem() - rebuilds tile (x,y)'s 3D GroundItemTile (the up-to-three
    // highest-value/most-distinct items shown stacked on a tile) after its ground_items list
    // changed. Called once per dirty tile drained from World::ground_item_dirty by tick() above.
    // Port of Client.configureSpawnRequest() - captures the object CURRENTLY occupying a newly
    // created spawn request's tile (if any), so despawn_game_object can later restore it once the
    // temporary replacement's own timer expires.
    fn configure_spawn_request(&self, request: &mut crate::game_object::GameObjectSpawnRequest) {
        let mut uid = 0;
        if request.object_type == 0 {
            uid = self
                .assets
                .world_controller
                .get_wall_object_hash(request.x, request.y, request.z);
        }
        if request.object_type == 1 {
            uid = self
                .assets
                .world_controller
                .get_wall_decoration_hash(request.x, request.y, request.z);
        }
        if request.object_type == 2 {
            uid = self
                .assets
                .world_controller
                .get_interactible_object_hash(request.x, request.y, request.z);
        }
        if request.object_type == 3 {
            uid = self
                .assets
                .world_controller
                .get_ground_decoration_hash(request.x, request.y, request.z);
        }
        let (mut id, mut type_, mut face) = (-1, 0, 0);
        if uid != 0 {
            let config = self
                .assets
                .world_controller
                .get_config(uid, request.x, request.y, request.z);
            id = uid >> 14 & 0x7fff;
            type_ = config & 0x1f;
            face = config >> 6;
        }
        request.id = id;
        request.type_ = type_;
        request.face = face;
    }

    // Port of Client.createObjectSpawnRequest() - dedups by (z,x,y,objectType) against the
    // existing queue, else builds+configures+enqueues a new request; always then (re)sets the
    // "what to spawn once delayUntilSpawn elapses" fields.
    #[allow(clippy::too_many_arguments)]
    fn create_object_spawn_request(
        &mut self,
        delay_until_respawn: i32,
        id2: i32,
        face2: i32,
        type_: i32,
        y: i32,
        type2: i32,
        z: i32,
        x: i32,
        delay_until_spawn: i32,
    ) {
        let existing = self
            .spawn_object_list
            .iter()
            .position(|r| r.z == z && r.x == x && r.y == y && r.object_type == type_);
        let index = match existing {
            Some(i) => i,
            None => {
                let mut request = crate::game_object::GameObjectSpawnRequest {
                    z,
                    object_type: type_,
                    x,
                    y,
                    ..Default::default()
                };
                self.configure_spawn_request(&mut request);
                self.spawn_object_list.push(request);
                self.spawn_object_list.len() - 1
            }
        };
        let request = &mut self.spawn_object_list[index];
        request.id2 = id2;
        request.type2 = type2;
        request.face2 = face2;
        request.delay_until_spawn = delay_until_spawn;
        request.delay_until_respawn = delay_until_respawn;
    }

    // Port of Client.despawnGameObject() - despite the name, this both tears down whatever
    // currently occupies the tile (via the WorldController remove_*/CollisionMap unmark_* calls)
    // AND spawns `object_id` there if it's >= 0, via Region::force_render_object. Called by
    // spawn_game_objects below with either the request's "original occupant" fields (restoring it
    // once a temporary replacement's timer expires) or its "new occupant" fields (the initial
    // spawn), per Java's own two call sites.
    #[allow(clippy::too_many_arguments)]
    fn despawn_game_object(
        &mut self,
        plane: i32,
        y: i32,
        z: i32,
        face: i32,
        l: i32,
        x: i32,
        object_type: i32,
        object_id: i32,
    ) {
        if !(1..=102).contains(&x) || !(1..=102).contains(&y) {
            return;
        }
        if self.assets.rasterizer.low_memory && z != plane {
            return;
        }
        let mut hash = 0;
        if object_type == 0 {
            hash = self.assets.world_controller.get_wall_object_hash(x, y, z);
        }
        if object_type == 1 {
            hash = self
                .assets
                .world_controller
                .get_wall_decoration_hash(x, y, z);
        }
        if object_type == 2 {
            hash = self
                .assets
                .world_controller
                .get_interactible_object_hash(x, y, z);
        }
        if object_type == 3 {
            hash = self
                .assets
                .world_controller
                .get_ground_decoration_hash(x, y, z);
        }
        if hash != 0 {
            let config = self.assets.world_controller.get_config(hash, x, y, z);
            let existing_object_id = hash >> 14 & 0x7fff;
            let position = config & 0x1f;
            let orientation = config >> 6;
            if object_type == 0 {
                self.assets.world_controller.remove_wall_object(x, y, z);
                let object = self
                    .assets
                    .game_object_definition_index
                    .get_definition(existing_object_id);
                if object.solid {
                    self.assets.collision_maps[z as usize].unmark_wall(
                        x,
                        y,
                        position,
                        orientation,
                        object.walkable,
                    );
                }
            }
            if object_type == 1 {
                self.assets.world_controller.remove_wall_decoration(x, y, z);
            }
            if object_type == 2 {
                self.assets
                    .world_controller
                    .remove_interactive_object(x, y, z);
                let object = self
                    .assets
                    .game_object_definition_index
                    .get_definition(existing_object_id);
                if x + object.size_x > 103
                    || y + object.size_x > 103
                    || x + object.size_y > 103
                    || y + object.size_y > 103
                {
                    return;
                }
                if object.solid {
                    self.assets.collision_maps[z as usize].unmark_solid_occupant(
                        x,
                        y,
                        object.size_x,
                        object.size_y,
                        orientation,
                        object.walkable,
                    );
                }
            }
            if object_type == 3 {
                self.assets
                    .world_controller
                    .remove_ground_decoration(x, y, z);
                let object = self
                    .assets
                    .game_object_definition_index
                    .get_definition(existing_object_id);
                if object.solid && object.has_actions {
                    self.assets.collision_maps[z as usize].unmark_concealed(x, y);
                }
            }
        }
        if object_id >= 0 {
            let mut height = z;
            if let Some(region) = &self.region {
                if height < 3 && (region.render_rule_flags[1][x as usize][y as usize] & 2) == 2 {
                    height += 1;
                }
            }
            let Some(region) = &self.region else { return };
            crate::region::force_render_object(
                &mut self.assets.world_controller,
                face,
                y,
                l,
                height,
                &mut self.assets.collision_maps[z as usize],
                &region.vertex_heights,
                x,
                object_id,
                z,
                &self.assets.game_object_definition_index,
                &self.assets.animation_sequences,
                self.tick,
            );
        }
    }

    // Port of Client.spawnGameObjects() - runs once per tick, walking spawn_object_list: when a
    // request's respawn timer elapses, restores the original object (request.id/type_/face);
    // when its spawn timer elapses, swaps in the new one (request.id2/type2/face2). Dropped once
    // the request has nothing further scheduled (id2==id==-1, or the new state matches the
    // original exactly).
    fn spawn_game_objects(&mut self, plane: i32) {
        let mut requests = std::mem::take(&mut self.spawn_object_list);
        requests.retain_mut(|request| {
            if request.delay_until_respawn > 0 {
                request.delay_until_respawn -= 1;
            }
            if request.delay_until_respawn == 0 {
                if request.id < 0
                    || crate::region::model_type_cached(
                        &self.assets.game_object_definition_index,
                        request.id,
                        request.type_,
                    )
                {
                    self.despawn_game_object(
                        plane,
                        request.y,
                        request.z,
                        request.face,
                        request.type_,
                        request.x,
                        request.object_type,
                        request.id,
                    );
                    return false;
                }
                return true;
            }
            if request.delay_until_spawn > 0 {
                request.delay_until_spawn -= 1;
            }
            if request.delay_until_spawn == 0
                && (1..=102).contains(&request.x)
                && (1..=102).contains(&request.y)
                && (request.id2 < 0
                    || crate::region::model_type_cached(
                        &self.assets.game_object_definition_index,
                        request.id2,
                        request.type2,
                    ))
            {
                self.despawn_game_object(
                    plane,
                    request.y,
                    request.z,
                    request.face2,
                    request.type2,
                    request.x,
                    request.object_type,
                    request.id2,
                );
                request.delay_until_spawn = -1;
                if request.id2 == request.id && request.id == -1 {
                    return false;
                } else if request.id2 == request.id
                    && request.face2 == request.face
                    && request.type2 == request.type_
                {
                    return false;
                }
            }
            true
        });
        self.spawn_object_list = requests;
    }

    fn spawn_ground_item(&mut self, world: &mut World, x: i32, y: i32) {
        let items = world.ground_items[world.plane as usize][x as usize][y as usize].clone();
        if items.is_empty() {
            self.assets
                .world_controller
                .remove_ground_item_tile(x, y, world.plane);
            return;
        }
        let index = &self.assets.item_definition_index;
        let mut highest_value = i64::MIN;
        let mut highest_pos = 0usize;
        for (i, &(id, count)) in items.iter().enumerate() {
            let definition = index.get_definition(id);
            let mut value = definition.value as i64;
            if definition.stackable {
                value *= (count + 1) as i64;
            }
            if value > highest_value {
                highest_value = value;
                highest_pos = i;
            }
        }
        let first = items[highest_pos];
        // Matches Java's `groundItemList.pushFront(item)` - the highest-value item is moved to
        // the front of the tile's list (not just read), since the second/third picks below (and
        // any future spawn_ground_item call for this tile) iterate in that same order.
        {
            let items_mut = &mut world.ground_items[world.plane as usize][x as usize][y as usize];
            let entry = items_mut.remove(highest_pos);
            items_mut.insert(0, entry);
        }
        let mut second: Option<(i32, i32)> = None;
        let mut third: Option<(i32, i32)> = None;
        for &(id, count) in &items {
            if id != first.0 {
                if second.is_none() {
                    second = Some((id, count));
                }
                if let Some((second_id, _)) = second {
                    if id != second_id && third.is_none() {
                        third = Some((id, count));
                    }
                }
            }
        }
        let make_animable = |id: i32, count: i32| {
            Item {
                item_id: id,
                item_count: count,
                x: 0,
                y: 0,
            }
            .get_rotated_model(index)
            .map(Animable::from_model)
        };
        let first_animable = make_animable(first.0, first.1);
        let second_animable = second
            .map(|(id, count)| make_animable(id, count))
            .unwrap_or(None);
        let third_animable = third
            .map(|(id, count)| make_animable(id, count))
            .unwrap_or(None);
        let hash = x + (y << 7) + 0x60000000;
        let Some(region) = &self.region else { return };
        let draw_height = crate::camera::get_floor_draw_height(
            world.plane,
            y * 128 + 64,
            x * 128 + 64,
            &region.render_rule_flags,
            &region.vertex_heights,
        );
        self.assets.world_controller.add_ground_item_tile(
            x,
            y,
            world.plane,
            draw_height,
            hash,
            first_animable,
            second_animable,
            third_animable,
        );
    }

    // Port of Client.renderProjectiles() - advances every in-flight projectile toward its target
    // (or its fixed destination tile, if it has no live target) and registers it as a
    // WorldController entity for this frame; drops ones that left the current plane or expired.
    fn render_projectiles(&mut self, world: &mut World) {
        let plane = world.plane;
        let tick = world.tick;
        let animation_time_passed = self.animation_time_passed;
        let mut projectiles = std::mem::take(&mut world.projectiles);
        projectiles.retain_mut(|projectile| {
            if projectile.plane != plane || tick > projectile.end_cycle {
                return false;
            }
            if tick < projectile.delay {
                return true;
            }
            if projectile.target_id > 0 {
                if let Some(npc) = world
                    .npcs
                    .get((projectile.target_id - 1) as usize)
                    .and_then(|n| n.as_ref())
                {
                    if (0..13312).contains(&npc.x) && (0..13312).contains(&npc.y) {
                        if let Some(region) = &self.region {
                            let target_z = crate::camera::get_floor_draw_height(
                                projectile.plane,
                                npc.y,
                                npc.x,
                                &region.render_rule_flags,
                                &region.vertex_heights,
                            ) - projectile.end_z;
                            projectile.track_target(tick, npc.y, target_z, npc.x);
                        }
                    }
                }
            }
            // Java also special-cases `playerId == this.playerListId` (a projectile targeting
            // yourself) to read `localPlayer` directly - not tracked in this port (see
            // World::add_ground_item_dropped's own comment on the same simplification), so a
            // self-targeted projectile just looks the target id up in `world.players` like any
            // other, same as every other untracked-playerListId case elsewhere in this port.
            if projectile.target_id < 0 {
                let player_id = (-projectile.target_id - 1) as usize;
                if let Some(player) = world.players.get(player_id).and_then(|p| p.as_ref()) {
                    if (0..13312).contains(&player.x) && (0..13312).contains(&player.y) {
                        if let Some(region) = &self.region {
                            let target_z = crate::camera::get_floor_draw_height(
                                projectile.plane,
                                player.y,
                                player.x,
                                &region.render_rule_flags,
                                &region.vertex_heights,
                            ) - projectile.end_z;
                            projectile.track_target(tick, player.y, target_z, player.x);
                        }
                    }
                }
            }
            projectile.move_(
                animation_time_passed,
                &self.assets.animation_sequences,
                &self.assets.spot_animations,
            );
            let renderable = projectile
                .get_rotated_model(
                    &self.assets.spot_animations,
                    &self.assets.animation_sequences,
                )
                .map(Animable::from_model);
            self.assets.world_controller.add_entity(
                plane,
                projectile.current_x as i32,
                projectile.current_y as i32,
                projectile.current_z as i32,
                projectile.rotation_y,
                renderable,
                -1,
                60,
                false,
            );
            true
        });
        world.projectiles = projectiles;
    }

    // Port of Client.renderStationaryGraphics() - advances every placed stationary graphic's
    // animation and registers it as a WorldController entity for this frame; drops ones that left
    // the current plane or finished their animation.
    fn render_stationary_graphics(&mut self, world: &mut World) {
        let plane = world.plane;
        let tick = world.tick;
        let animation_time_passed = self.animation_time_passed;
        let mut stationary_graphics = std::mem::take(&mut world.stationary_graphics);
        stationary_graphics.retain_mut(|graphic| {
            if graphic.z != plane || graphic.transformation_completed {
                return false;
            }
            if tick < graphic.loop_cycle {
                return true;
            }
            graphic.animation_step(
                animation_time_passed,
                &self.assets.animation_sequences,
                &self.assets.spot_animations,
            );
            if graphic.transformation_completed {
                return false;
            }
            let renderable = graphic
                .get_rotated_model(
                    &self.assets.spot_animations,
                    &self.assets.animation_sequences,
                )
                .map(Animable::from_model);
            self.assets.world_controller.add_entity(
                graphic.z,
                graphic.x,
                graphic.y,
                graphic.draw_height,
                0,
                renderable,
                -1,
                60,
                false,
            );
            true
        });
        world.stationary_graphics = stationary_graphics;
    }

    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        screen: &mut DrawingArea,
        world: &mut World,
        key_left: bool,
        key_right: bool,
        key_up: bool,
        key_down: bool,
        cursor_x: i32,
        cursor_y: i32,
    ) {
        // Port of Client.java setting `Model.cursorX`/`cursorY`/`aBoolean1684 = true`
        // unconditionally right before every `worldController.render(...)` call - see
        // WorldController::update_cursor_position's own doc comment.
        self.assets
            .world_controller
            .update_cursor_position(cursor_x, cursor_y);
        let sine = self.assets.rasterizer.sine.clone();
        let cosine = self.assets.rasterizer.cosine.clone();
        let (local_x, local_y) = {
            let local = world.local_player();
            (local.x, local.y)
        };
        // Port of Minimap's friend/team dot pick inside Client.renderGameView()'s player loop:
        // friend beats team beats plain, matching Java's `if (friend) ... else if (team) ...`.
        let local_team = world
            .local_player()
            .resolve_team(&self.assets.item_definition_index);
        let nearby_players: Vec<(i32, i32, i32)> = (0..world.local_player_count)
            .filter_map(|i| world.players[world.local_players[i] as usize].as_ref())
            .filter(|p| p.is_visible())
            .map(|p| {
                let name_hash = p.name.as_deref().map(name_to_long).unwrap_or(0);
                let is_friend = world
                    .friends
                    .iter()
                    .any(|&(hash, world_id)| hash == name_hash && world_id != 0);
                let team = p.resolve_team(&self.assets.item_definition_index);
                let dot_kind = if is_friend {
                    1
                } else if team != 0 && team == local_team {
                    2
                } else {
                    0
                };
                (p.x, p.y, dot_kind)
            })
            .collect();
        // Port of Minimap.updateImageProducer()'s NPC-dot loop own visibility/clickable filter
        // (`npc.isVisible()`, resolving childrenIDs via getChildDefinition, then
        // `definition.visibleMinimap && definition.clickable`) - resolved here (not in
        // minimap.rs) for the same reason the hint-icon section above is.
        let nearby_npcs: Vec<(i32, i32)> = (0..world.npc_count)
            .filter_map(|i| world.npcs[world.npc_ids[i] as usize].as_ref())
            .filter_map(|n| {
                if !n.is_visible() {
                    return None;
                }
                let definition = self
                    .assets
                    .entity_definition_index
                    .get_definition(n.npc_definition?);
                let definition = if definition.children_ids.is_some() {
                    definition.get_child_definition(
                        &self.assets.entity_definition_index,
                        &self.assets.var_bits,
                        &[],
                    )?
                } else {
                    definition
                };
                (definition.visible_minimap && definition.clickable).then_some((n.x, n.y))
            })
            .collect();

        if world.region_dirty {
            world.region_dirty = false;
            self.load_region(world, world.region_x, world.region_y, world.plane);
        }

        if !self.viewport_initialised {
            self.viewport_initialised = true;
            // Port of the WorldController.setupViewport call site in Client.java's startUp().
            let mut ai = [0i32; 9];
            for (i8, slot) in ai.iter_mut().enumerate() {
                let k8 = 128 + (i8 as i32) * 32 + 15;
                let l8 = 600 + k8 * 3;
                let i9 = sine[k8 as usize];
                *slot = (l8 * i9) >> 16;
            }
            self.assets.world_controller.setup_viewport(
                &sine,
                &cosine,
                500,
                800,
                VIEWPORT_WIDTH,
                VIEWPORT_HEIGHT,
                &ai,
            );
        }

        if self.region.is_some() {
            self.camera.set_standard_camera_position(
                local_x,
                local_y,
                world.plane,
                &self.region.as_ref().unwrap().render_rule_flags,
                &self.region.as_ref().unwrap().vertex_heights,
                key_left,
                key_right,
                key_up,
                key_down,
            );
            // Port of renderGameView()'s `if (!cutsceneActive) setCameraPosition(...)` gate -
            // during a cutscene the eye position/rotation come straight from opcode 166/177's
            // World fields instead of the player-follow computation, matching Java's own
            // `x=cameraPositionX; y=cameraPositionZ; z=cameraPositionY` axis remap into the
            // same x/y/z convention Camera's own fields already use (see Camera's doc comment).
            if world.cutscene_active {
                self.camera.camera_position_x = world.camera_position_x;
                self.camera.camera_position_y = world.camera_position_z;
                self.camera.camera_position_z = world.camera_position_y;
                self.camera.camera_vertical_rotation = world.camera_vertical_rotation;
                self.camera.camera_horizontal_rotation = world.camera_horizontal_rotation;
            } else {
                self.camera.update_eye_position(
                    &sine,
                    &cosine,
                    world.plane,
                    &self.region.as_ref().unwrap().render_rule_flags,
                    &self.region.as_ref().unwrap().vertex_heights,
                );
            }

            // Port of renderGameView()'s unconditional `for (i=0;i<5;i++) if
            // (customCameraActive[i]) {...}` jitter loop (opcode 35) - applied after either
            // branch above, on top of whatever position/rotation was just computed.
            for i in 0..5 {
                if !world.custom_camera_active[i] {
                    continue;
                }
                let jitter = world.camera_jitter[i];
                let randomisation =
                    (crate::rand_util::rand_f64() * (jitter * 2 + 1) as f64 - jitter as f64
                        + (world.unknown_camera_variable[i] as f64
                            * (world.camera_frequency[i] as f64 / 100.0))
                            .sin()
                            * world.camera_amplitude[i] as f64) as i32;
                match i {
                    0 => self.camera.camera_position_x += randomisation,
                    1 => self.camera.camera_position_z += randomisation,
                    2 => self.camera.camera_position_y += randomisation,
                    3 => {
                        self.camera.camera_horizontal_rotation =
                            (self.camera.camera_horizontal_rotation + randomisation) & 0x7ff;
                    }
                    4 => {
                        self.camera.camera_vertical_rotation =
                            (self.camera.camera_vertical_rotation + randomisation).clamp(128, 383);
                    }
                    _ => {}
                }
            }
            self.assets
                .rasterizer
                .set_bounds(VIEWPORT_WIDTH, VIEWPORT_HEIGHT);
            // Java's RSImageProducer constructor calls DrawingArea.initDrawingArea(), which sets
            // viewportCentreX/Y for that producer's own dimensions - but DrawingArea's bounds are
            // one shared global, so by the time renderGameView() runs, whatever UI panel drew
            // last (interfaces, the chat box, ...) may have left completely different bounds in
            // place. This port's `viewport` is its own DrawingArea, not a shared global, but
            // `DrawingArea::new`'s default sizing never sets viewport_centre_y at all (see its
            // own doc comment) - left at 0 permanently, every object's vertical frustum check in
            // Model::render_at_point (`k4/i3 <= -viewport_centre_y`/`i5/i3 >= viewport_centre_y`)
            // was comparing against 0 instead of the real half-height, culling objects based on
            // whether they happened to land above or below exact screen-center. Setting this
            // explicitly before every render() call keeps it correct regardless of what else
            // touched `self.viewport` first.
            self.viewport
                .set_drawing_area(VIEWPORT_HEIGHT, 0, VIEWPORT_WIDTH, 0);
            // Clear first - unlike Java's canvas, terrain here doesn't cover every pixel yet.
            self.viewport.clear();

            // Port of renderGameView()'s per-frame dynamic-entity rebuild: register every visible
            // player/NPC/projectile/stationary graphic as a WorldController entity before the
            // traversal, then tear them all back down right after (clear_interactive_object_cache)
            // so the next frame starts clean.
            self.render_count += 1;
            self.render_players(world, true);
            self.render_npcs(world, true);
            self.render_players(world, false);
            self.render_npcs(world, false);
            self.render_projectiles(world);
            self.render_stationary_graphics(world);

            let region = self.region.as_ref().unwrap();
            self.assets.world_controller.render(
                &mut self.assets.rasterizer,
                &mut self.viewport,
                &region.vertex_heights,
                &sine,
                &cosine,
                self.camera.camera_position_x,
                self.camera.camera_position_y,
                self.camera.camera_horizontal_rotation,
                self.camera.camera_position_z,
                world.plane,
                self.camera.camera_vertical_rotation,
                &self.assets.game_object_definition_index,
                &self.assets.animation_sequences,
                self.tick,
            );
            self.assets
                .world_controller
                .clear_interactive_object_cache();
        }

        // Matches drawGameScreen's welcomeScreenRaised branch: drawn once onto the persistent
        // screen buffer, same as Java's AWT canvas - never touched again after this.
        if !self.chrome_drawn {
            self.chrome_drawn = true;
            self.assets.back_left_ip1.blit_onto(screen, 0, 4);
            self.assets.back_left_ip2.blit_onto(screen, 0, 357);
            self.assets.back_right_ip1.blit_onto(screen, 722, 4);
            self.assets.back_right_ip2.blit_onto(screen, 743, 205);
            self.assets.back_top_ip1.blit_onto(screen, 0, 0);
            self.assets.back_vmid_ip1.blit_onto(screen, 516, 4);
            self.assets.back_vmid_ip2.blit_onto(screen, 516, 205);
            self.assets.back_vmid_ip3.blit_onto(screen, 496, 357);
            self.assets.back_vmid_ip2_2.blit_onto(screen, 0, 338);
        }

        // The 3D viewport would redraw every frame in the real client (camera/world state
        // changes constantly); kept unconditional here too even though our placeholder is static.
        self.viewport.blit_onto(screen, 4, 4);
        self.draw_3d_screen_overlay(screen, world);

        // Matches drawGameScreen: animateInterface() runs (and can dirty the flag) before the
        // dirty check for the interface it animates.
        if let Some(id) = self.inventory_overlay_interface_id {
            if animate_interface(
                world,
                &self.assets.animation_sequences,
                self.animation_time_passed,
                id,
                &self.assets.var_bits,
                &self.assets.item_definition_index,
            ) {
                self.redraw_tab = true;
            }
        }

        // Everything below only reblits onto the persistent screen when its producer actually
        // changed, matching drawTabArea()/drawChatArea() etc. each ending with their own
        // drawGraphics() call gated by the same dirty flag.
        if self.redraw_tab {
            self.draw_tab_area(world);
            self.tab_image_producer.blit_onto(screen, 553, 205);
            self.redraw_tab = false;
        }

        if let Some(id) = self.chatbox_interface_id {
            if animate_interface(
                world,
                &self.assets.animation_sequences,
                self.animation_time_passed,
                id,
                &self.assets.var_bits,
                &self.assets.item_definition_index,
            ) {
                self.redraw_chatbox = true;
            }
        }

        if self.redraw_chatbox {
            self.draw_chat_area(world);
            self.chatbox_image_producer.blit_onto(screen, 17, 357);
            self.redraw_chatbox = false;
        }

        // Port of the `loadingStage == 2 && plane != lastRegionId` check in Client.java's main
        // loop - repaints the minimap terrain whenever the plane changes, whether from a full
        // region reload (load_region() resets last_minimap_plane to -1) or a same-region
        // plane change (e.g. stairs).
        if world.plane != self.last_minimap_plane {
            self.last_minimap_plane = world.plane;
            if let Some(region) = &self.region {
                self.assets.minimap.render(
                    &self.assets.world_controller,
                    world.plane,
                    &region.render_rule_flags,
                    &self.assets.collision_maps,
                    &self.assets.game_object_definition_index,
                );
            }
        }

        // Port of Minimap.updateImageProducer()'s `hintIconType != 0 && tick % 20 < 10` section -
        // resolved here (not in minimap.rs) since it needs the npcs/players arrays and
        // regionX/regionY base this module already has, keeping Minimap itself free of any
        // World/Npc/Player dependency.
        let hint_target: Option<(i32, i32)> = if world.hint_icon_type != 0 && self.tick % 20 < 10 {
            match world.hint_icon_type {
                1 => world
                    .npcs
                    .get(world.hint_icon_npc_id as usize)
                    .and_then(|n| n.as_ref())
                    .map(|npc| (npc.x / 32 - local_x / 32, npc.y / 32 - local_y / 32)),
                2 => {
                    let base_x = (world.region_x - 6) * 8;
                    let base_y = (world.region_y - 6) * 8;
                    Some((
                        ((world.hint_icon_x - base_x) * 4 + 2) - local_x / 32,
                        ((world.hint_icon_y - base_y) * 4 + 2) - local_y / 32,
                    ))
                }
                10 => world
                    .players
                    .get(world.hint_icon_player_id as usize)
                    .and_then(|p| p.as_ref())
                    .map(|p| (p.x / 32 - local_x / 32, p.y / 32 - local_y / 32)),
                _ => None,
            }
        } else {
            None
        };

        self.assets.minimap.update_image_producer(
            self.camera.camera_horizontal_rotation,
            local_x,
            local_y,
            &nearby_players,
            &nearby_npcs,
            &world.ground_items[world.plane as usize],
            hint_target,
            // Java's destinationX/destinationY (click-to-walk target flag) - always None, since
            // this port has no doWalkTo/click-to-walk pathfinding to ever set a destination (see
            // Minimap::update_image_producer's own doc comment).
            None,
            &sine,
            &cosine,
        );
        self.assets.minimap.draw(screen);

        if self.draw_tab_icons {
            self.draw_tab_icon_strip();
            self.top_side_icon_image_producer
                .blit_onto(screen, 516, 160);
            self.bottom_side_icon_image_producer
                .blit_onto(screen, 496, 466);
            self.draw_tab_icons = false;
        }

        if self.update_chat_settings {
            self.draw_chat_settings();
            self.chat_setting_image_producer.blit_onto(screen, 0, 453);
            self.update_chat_settings = false;
        }

        self.animation_time_passed = 0;
    }

    // Port of draw3dScreen()'s interface-overlay portion (walkableInterfaceId/openInterfaceId) -
    // the rest of draw3dScreen (tooltip, right-click menu, split-private-chat) needs mouse/menu
    // state this port doesn't track yet.
    fn draw_3d_screen_overlay(&mut self, screen: &mut DrawingArea, world: &mut World) {
        let local_player_head_model = world.local_player().get_head_model(
            &self.assets.identity_kits,
            &self.assets.item_definition_index,
            &self.assets.entity_definition_index,
            &self.assets.var_bits,
            &[],
        );
        if let Some(id) = self.walkable_interface_id {
            animate_interface(
                world,
                &self.assets.animation_sequences,
                self.animation_time_passed,
                id,
                &self.assets.var_bits,
                &self.assets.item_definition_index,
            );
            if let Some(root) = world.rs_interfaces.get(id) {
                let ctx = InterfaceScriptContext {
                    world: &*world,
                    var_bits: &self.assets.var_bits,
                };
                draw_interface(
                    screen,
                    &world.rs_interfaces,
                    &self.assets.item_definition_index,
                    &self.assets.entity_definition_index,
                    &self.assets.animation_sequences,
                    &mut self.assets.rasterizer,
                    &mut self.font_small,
                    &mut self.font_plain,
                    &mut self.font_bold,
                    &mut self.font_fancy,
                    &self.assets.scroll_bar_up,
                    &self.assets.scroll_bar_down,
                    local_player_head_model.as_ref(),
                    &ctx,
                    root,
                    0,
                    4,
                    4,
                );
            }
        }
        if let Some(id) = self.open_interface_id {
            animate_interface(
                world,
                &self.assets.animation_sequences,
                self.animation_time_passed,
                id,
                &self.assets.var_bits,
                &self.assets.item_definition_index,
            );
            if let Some(root) = world.rs_interfaces.get(id) {
                let ctx = InterfaceScriptContext {
                    world: &*world,
                    var_bits: &self.assets.var_bits,
                };
                draw_interface(
                    screen,
                    &world.rs_interfaces,
                    &self.assets.item_definition_index,
                    &self.assets.entity_definition_index,
                    &self.assets.animation_sequences,
                    &mut self.assets.rasterizer,
                    &mut self.font_small,
                    &mut self.font_plain,
                    &mut self.font_bold,
                    &mut self.font_fancy,
                    &self.assets.scroll_bar_up,
                    &self.assets.scroll_bar_down,
                    local_player_head_model.as_ref(),
                    &ctx,
                    root,
                    0,
                    4,
                    4,
                );
            }
        }
    }

    fn draw_tab_area(&mut self, world: &World) {
        self.assets
            .inventory_background_image
            .draw(&mut self.tab_image_producer, 0, 0);
        let interface_id = if let Some(id) = self.inventory_overlay_interface_id {
            Some(id)
        } else if self.tab_interface_ids[self.current_tab_id as usize] != -1 {
            Some(self.tab_interface_ids[self.current_tab_id as usize] as usize)
        } else {
            None
        };
        if let Some(interface_id) = interface_id {
            if let Some(root) = world.rs_interfaces.get(interface_id) {
                let local_player_head_model = world.local_player().get_head_model(
                    &self.assets.identity_kits,
                    &self.assets.item_definition_index,
                    &self.assets.entity_definition_index,
                    &self.assets.var_bits,
                    &[],
                );
                let ctx = InterfaceScriptContext {
                    world,
                    var_bits: &self.assets.var_bits,
                };
                draw_interface(
                    &mut self.tab_image_producer,
                    &world.rs_interfaces,
                    &self.assets.item_definition_index,
                    &self.assets.entity_definition_index,
                    &self.assets.animation_sequences,
                    &mut self.assets.rasterizer,
                    &mut self.font_small,
                    &mut self.font_plain,
                    &mut self.font_bold,
                    &mut self.font_fancy,
                    &self.assets.scroll_bar_up,
                    &self.assets.scroll_bar_down,
                    local_player_head_model.as_ref(),
                    &ctx,
                    root,
                    0,
                    0,
                    0,
                );
            }
        }
    }

    fn draw_chat_area(&mut self, world: &World) {
        self.assets
            .chat_background_image
            .draw(&mut self.chatbox_image_producer, 0, 0);

        // Port of drawChatArea()'s inputDialogState branches (opcodes 27/187 - see
        // World::handle_dialog_character for the matching keyboard-input side). messagePromptRaised
        // and clickToContinueString aren't ported (nothing in this port's opcode handling ever
        // sets them), so those two higher-priority Java branches are skipped.
        if world.input_dialog_state == 1 {
            self.font_bold.draw_centred_text(
                &mut self.chatbox_image_producer,
                "Enter amount:",
                239,
                40,
                0,
            );
            self.font_bold.draw_centred_text(
                &mut self.chatbox_image_producer,
                &format!("{}*", world.amount_or_name_input),
                239,
                60,
                128,
            );
            return;
        }
        if world.input_dialog_state == 2 {
            self.font_bold.draw_centred_text(
                &mut self.chatbox_image_producer,
                "Enter name:",
                239,
                40,
                0,
            );
            self.font_bold.draw_centred_text(
                &mut self.chatbox_image_producer,
                &format!("{}*", world.amount_or_name_input),
                239,
                60,
                128,
            );
            return;
        }

        let interface_id = self.chatbox_interface_id.or(self.dialog_id);
        if let Some(interface_id) = interface_id {
            if let Some(root) = world.rs_interfaces.get(interface_id) {
                let local_player_head_model = world.local_player().get_head_model(
                    &self.assets.identity_kits,
                    &self.assets.item_definition_index,
                    &self.assets.entity_definition_index,
                    &self.assets.var_bits,
                    &[],
                );
                let ctx = InterfaceScriptContext {
                    world,
                    var_bits: &self.assets.var_bits,
                };
                draw_interface(
                    &mut self.chatbox_image_producer,
                    &world.rs_interfaces,
                    &self.assets.item_definition_index,
                    &self.assets.entity_definition_index,
                    &self.assets.animation_sequences,
                    &mut self.assets.rasterizer,
                    &mut self.font_small,
                    &mut self.font_plain,
                    &mut self.font_bold,
                    &mut self.font_fancy,
                    &self.assets.scroll_bar_up,
                    &self.assets.scroll_bar_down,
                    local_player_head_model.as_ref(),
                    &ctx,
                    root,
                    0,
                    0,
                    0,
                );
            }
            return;
        }

        let mut row_count = 0;
        self.chatbox_image_producer.set_drawing_area(77, 0, 463, 0);
        for message in &self.chat_messages {
            let y = 70 - row_count * 14 + self.chatbox_scroll_offset;
            if !(0..110).contains(&y) {
                if message.type_ == 0 || message.type_ == 1 || message.type_ == 2 {
                    row_count += 1;
                }
                continue;
            }
            match message.type_ {
                0 => {
                    self.font_plain.draw_text(
                        &mut self.chatbox_image_producer,
                        &message.text,
                        4,
                        y,
                        0,
                    );
                    row_count += 1;
                }
                1 | 2 => {
                    let name = message.name.as_deref().unwrap_or("");
                    let x = 4;
                    self.font_plain.draw_text(
                        &mut self.chatbox_image_producer,
                        &format!("{name}:"),
                        x,
                        y,
                        0,
                    );
                    let x = x + self.font_plain.get_text_displayed_width(name) + 8;
                    self.font_plain.draw_text(
                        &mut self.chatbox_image_producer,
                        &message.text,
                        x,
                        y,
                        255,
                    );
                    row_count += 1;
                }
                _ => {}
            }
        }
        self.chatbox_image_producer.default_drawing_area_size();

        let mut chatbox_scroll_max = row_count * 14 + 7;
        if chatbox_scroll_max < 78 {
            chatbox_scroll_max = 78;
        }
        render_chat_interface(
            &mut self.chatbox_image_producer,
            &self.assets.scroll_bar_up,
            &self.assets.scroll_bar_down,
            463,
            0,
            77,
            chatbox_scroll_max - self.chatbox_scroll_offset - 77,
            chatbox_scroll_max,
        );

        let name = &self.player_name;
        self.font_plain.draw_text(
            &mut self.chatbox_image_producer,
            &format!("{name}:"),
            4,
            90,
            0,
        );
        let x = 6 + self
            .font_plain
            .get_text_displayed_width(&format!("{name}: "));
        self.font_plain.draw_text(
            &mut self.chatbox_image_producer,
            &format!("{}*", self.entered_chat_text),
            x,
            90,
            255,
        );
        self.chatbox_image_producer
            .draw_horizontal_line(77, 0, 479, 0);
    }

    fn draw_tab_icon_strip(&mut self) {
        let a = &self.assets;
        self.top_side_icon_image_producer.clear();
        a.back_hmid_1_image
            .draw(&mut self.top_side_icon_image_producer, 0, 0);
        if self.tab_interface_ids[self.current_tab_id as usize] != -1 {
            match self.current_tab_id {
                0 => a
                    .red_stone_1
                    .draw(&mut self.top_side_icon_image_producer, 22, 10),
                1 => a
                    .red_stone_2
                    .draw(&mut self.top_side_icon_image_producer, 54, 8),
                2 => a
                    .red_stone_2
                    .draw(&mut self.top_side_icon_image_producer, 82, 8),
                3 => a
                    .red_stone_3
                    .draw(&mut self.top_side_icon_image_producer, 110, 8),
                4 => a
                    .red_stone_2_2
                    .draw(&mut self.top_side_icon_image_producer, 153, 8),
                5 => a
                    .red_stone_2_2
                    .draw(&mut self.top_side_icon_image_producer, 181, 8),
                6 => a
                    .red_stone_1_2
                    .draw(&mut self.top_side_icon_image_producer, 209, 9),
                _ => {}
            }
        }
        const TOP_ICON_POS: [(i32, i32); 7] = [
            (29, 13),
            (53, 11),
            (82, 11),
            (115, 12),
            (153, 13),
            (180, 11),
            (208, 13),
        ];
        for (i, &(x, y)) in TOP_ICON_POS.iter().enumerate() {
            if self.tab_interface_ids[i] != -1
                && (self.flashing_sidebar != i as i32 || self.tick % 20 < 10)
            {
                if let Some(sprite) = a.side_icon_image.get(i) {
                    sprite.draw(&mut self.top_side_icon_image_producer, x, y);
                }
            }
        }

        self.bottom_side_icon_image_producer.clear();
        a.back_base_2_image
            .draw(&mut self.bottom_side_icon_image_producer, 0, 0);
        if self.tab_interface_ids[self.current_tab_id as usize] != -1 {
            match self.current_tab_id {
                7 => a
                    .red_stone_1_3
                    .draw(&mut self.bottom_side_icon_image_producer, 42, 0),
                8 => a
                    .red_stone_2_3
                    .draw(&mut self.bottom_side_icon_image_producer, 74, 0),
                9 => a
                    .red_stone_2_3
                    .draw(&mut self.bottom_side_icon_image_producer, 102, 0),
                10 => a
                    .red_stone_3_2
                    .draw(&mut self.bottom_side_icon_image_producer, 130, 1),
                11 => a
                    .red_stone_2_4
                    .draw(&mut self.bottom_side_icon_image_producer, 173, 0),
                12 => a
                    .red_stone_2_4
                    .draw(&mut self.bottom_side_icon_image_producer, 201, 0),
                13 => a
                    .red_stone_1_4
                    .draw(&mut self.bottom_side_icon_image_producer, 229, 0),
                _ => {}
            }
        }
        const BOTTOM_ICON_POS: [(i32, i32); 7] = [
            (74, 2),
            (102, 3),
            (137, 4),
            (174, 2),
            (201, 2),
            (226, 2),
            (0, 0),
        ];
        for (slot, &(x, y)) in BOTTOM_ICON_POS.iter().enumerate().take(6) {
            let tab = slot + 8;
            if self.tab_interface_ids[tab] != -1
                && (self.flashing_sidebar != tab as i32 || self.tick % 20 < 10)
            {
                if let Some(sprite) = a.side_icon_image.get(slot + 7) {
                    sprite.draw(&mut self.bottom_side_icon_image_producer, x, y);
                }
            }
        }
    }

    fn draw_chat_settings(&mut self) {
        self.assets
            .back_base_1_image
            .draw(&mut self.chat_setting_image_producer, 0, 0);
        let f = &mut self.font_plain;
        let p = &mut self.chat_setting_image_producer;
        f.draw_centred_text_with_potential_shadow(p, "Public chat", 55, 28, 0xffffff, true);
        let (text, colour) = match self.public_chat_mode {
            0 => ("On", 0x00ff00),
            1 => ("Friends", 0xffff00),
            2 => ("Off", 0xff0000),
            _ => ("Hide", 0x00ffff),
        };
        f.draw_centred_text_with_potential_shadow(p, text, 55, 41, colour, true);

        f.draw_centred_text_with_potential_shadow(p, "Private chat", 184, 28, 0xffffff, true);
        let (text, colour) = match self.private_chat_mode {
            0 => ("On", 0x00ff00),
            1 => ("Friends", 0xffff00),
            _ => ("Off", 0xff0000),
        };
        f.draw_centred_text_with_potential_shadow(p, text, 184, 41, colour, true);

        f.draw_centred_text_with_potential_shadow(p, "Trade/compete", 324, 28, 0xffffff, true);
        let (text, colour) = match self.trade_mode {
            0 => ("On", 0x00ff00),
            1 => ("Friends", 0xffff00),
            _ => ("Off", 0xff0000),
        };
        f.draw_centred_text_with_potential_shadow(p, text, 324, 41, colour, true);

        f.draw_centred_text_with_potential_shadow(p, "Report abuse", 458, 33, 0xffffff, true);
    }

    pub fn handle_click(&mut self, click_x: i32, click_y: i32, session: &Session) {
        for (tab, &(x1, x2, y1, y2)) in TAB_RECTS.iter().enumerate() {
            if click_x >= x1
                && click_x <= x2
                && click_y >= y1
                && click_y < y2
                && self.tab_interface_ids[tab] != -1
            {
                self.redraw_tab = true;
                self.current_tab_id = tab as i32;
                self.draw_tab_icons = true;
                return;
            }
        }

        if (6..=106).contains(&click_x) && (467..=499).contains(&click_y) {
            self.public_chat_mode = (self.public_chat_mode + 1) % 4;
            self.send_chat_mode_packet(session);
            return;
        }
        if (135..=235).contains(&click_x) && (467..=499).contains(&click_y) {
            self.private_chat_mode = (self.private_chat_mode + 1) % 3;
            self.send_chat_mode_packet(session);
            return;
        }
        if (273..=373).contains(&click_x) && (467..=499).contains(&click_y) {
            self.trade_mode = (self.trade_mode + 1) % 3;
            self.send_chat_mode_packet(session);
            return;
        }

        // Port of Client.java's doAction()-adjacent click handling calling
        // `this.worldController.request2DTrace(super.clickX - 4, super.clickY - 4);` for a click
        // inside the 3D viewport - arms the terrain-tile pick test for the next render() call.
        // No click-to-walk/menu-building consumes `clicked_tile()`/`pick_resource_ids()` yet (see
        // their own doc comment) - this just completes the real trigger side of the mechanism.
        if click_x >= 4
            && click_x < 4 + VIEWPORT_WIDTH
            && click_y >= 4
            && click_y < 4 + VIEWPORT_HEIGHT
        {
            self.assets
                .world_controller
                .request_2d_trace(click_x - 4, click_y - 4);
        }
    }

    // Rust-only QoL additions, not part of the original 317 client (which has no mouse-wheel
    // input at all - see client/config.txt's minimap_scroll_zoom/world_scroll_zoom to disable
    // either independently). Scrolling over the minimap zooms the minimap; scrolling over the 3D
    // viewport zooms the camera (Camera::zoom).
    pub fn handle_mouse_wheel(
        &mut self,
        cursor_x: i32,
        cursor_y: i32,
        scroll_y: f32,
        minimap_zoom_enabled: bool,
        world_zoom_enabled: bool,
    ) {
        const MINIMAP_ZOOM_STEP: i32 = 8;
        const MINIMAP_ZOOM_MIN: i32 = -150;
        const MINIMAP_ZOOM_MAX: i32 = 100;
        const WORLD_ZOOM_STEP: i32 = 32;
        const WORLD_ZOOM_MIN: i32 = -500;
        // Capped well below what it looks like it should allow: `zoom` adds straight onto
        // set_camera_position's camera-to-player distance (600 + vertical*3, already up to 1749
        // at max pitch), and every object's visibility is culled at a hard 3500-unit distance
        // from the camera (Model::render_at_point's `k2 >= 3500`, and WorldController::render's
        // matching +-25 tile window - both straight ports of the original 317 draw distance).
        // The old 1500 max let zoom alone push the camera-to-player distance past 3200+ at steep
        // pitch, leaving almost no budget before objects near the player started hitting that
        // cull distance - "objects vanish way too close" as soon as the world was zoomed out
        // much at all. 500 keeps the worst case (600 + 1149 + 500 = 2249) well clear of 3500.
        const WORLD_ZOOM_MAX: i32 = 500;

        if Self::over_minimap(cursor_x, cursor_y) {
            if minimap_zoom_enabled {
                let step = if scroll_y > 0.0 {
                    -MINIMAP_ZOOM_STEP
                } else {
                    MINIMAP_ZOOM_STEP
                };
                self.assets.minimap.zoom =
                    (self.assets.minimap.zoom + step).clamp(MINIMAP_ZOOM_MIN, MINIMAP_ZOOM_MAX);
            }
            return;
        }

        let over_viewport = cursor_x >= 4
            && cursor_x < 4 + VIEWPORT_WIDTH
            && cursor_y >= 4
            && cursor_y < 4 + VIEWPORT_HEIGHT;
        if over_viewport && world_zoom_enabled {
            let step = if scroll_y > 0.0 {
                -WORLD_ZOOM_STEP
            } else {
                WORLD_ZOOM_STEP
            };
            self.camera.zoom = (self.camera.zoom + step).clamp(WORLD_ZOOM_MIN, WORLD_ZOOM_MAX);
        }
    }

    // Rust-only QoL addition (see handle_mouse_wheel) - right-click inside the minimap resets
    // its zoom to default, since there's no on-screen zoom control to drag back to zero.
    pub fn handle_right_click(&mut self, cursor_x: i32, cursor_y: i32) {
        if Self::over_minimap(cursor_x, cursor_y) {
            self.assets.minimap.zoom = 0;
        }
    }

    fn over_minimap(cursor_x: i32, cursor_y: i32) -> bool {
        const MINIMAP_LEFT: i32 = 550;
        const MINIMAP_TOP: i32 = 4;
        const MINIMAP_WIDTH: i32 = 172;
        const MINIMAP_HEIGHT: i32 = 156;
        cursor_x >= MINIMAP_LEFT
            && cursor_x < MINIMAP_LEFT + MINIMAP_WIDTH
            && cursor_y >= MINIMAP_TOP
            && cursor_y < MINIMAP_TOP + MINIMAP_HEIGHT
    }

    fn send_chat_mode_packet(&mut self, session: &Session) {
        self.update_chat_settings = true;
        self.redraw_chatbox = true;
        session.send_chat_mode(
            self.public_chat_mode,
            self.private_chat_mode,
            self.trade_mode,
        );
    }

    // Typed chat is local-only for now: it echoes into the input line and, on Enter, into the
    // player's own chat log. The real outgoing chat packet encodes the message through
    // TextInput.writeToStream (a Huffman-style text compressor) which is its own subsystem and
    // isn't ported yet - see AGENTS.md.
    pub fn handle_character(&mut self, character: i32, world: &mut World, session: &Session) {
        // Port of manageTextInput()'s priority order: the amount/name dialogs (opcodes 27/187)
        // take over keyboard input entirely while open, ahead of normal chat typing below.
        if world.input_dialog_state != 0 {
            if let Some(action) = world.handle_dialog_character(character) {
                match action {
                    crate::net::world::DialogAction::SendBankAmount(amount) => {
                        session.send_bank_amount(amount)
                    }
                    crate::net::world::DialogAction::SendNameInput(name_as_long) => {
                        session.send_name_input(name_as_long)
                    }
                }
            }
            self.redraw_chatbox = true;
            return;
        }
        if character == 8 {
            self.entered_chat_text.pop();
        } else if character == 10 {
            if !self.entered_chat_text.is_empty() {
                let text = std::mem::take(&mut self.entered_chat_text);
                self.push_message(text, 2, Some(self.player_name.clone()));
            }
        } else if let Some(c) = char::from_u32(character as u32) {
            if self.entered_chat_text.len() < 80 && !c.is_control() {
                self.entered_chat_text.push(c);
            }
        }
        self.redraw_chatbox = true;
    }
}

// Shared symmetric ease-toward-target pattern `setCutsceneCamera()` applies three/one times over
// (cameraPositionX/Y/Z, then cameraVerticalRotation) - step by `speed`, scaled up the closer
// `progress` is to 1000 (Java's own percentage-like convention), clamped so it never overshoots.
fn ease_toward(current: &mut i32, target: i32, speed: i32, progress: i32) {
    if *current < target {
        *current += speed + ((target - *current) * progress) / 1000;
        if *current > target {
            *current = target;
        }
    }
    if *current > target {
        *current -= speed + ((*current - target) * progress) / 1000;
        if *current < target {
            *current = target;
        }
    }
}

fn open_title_cache(cache_dir: &Path) -> FileCache {
    use std::fs::OpenOptions;
    let data_file = OpenOptions::new()
        .read(true)
        .open(cache_dir.join("main_file_cache.dat"))
        .expect("cache dat missing");
    let index_file = OpenOptions::new()
        .read(true)
        .open(cache_dir.join("main_file_cache.idx0"))
        .expect("cache idx0 missing");
    FileCache::new(data_file, index_file, 1)
}

// OnDemandFetcher's dataType order is [model, anim, midi, map] (see ondemand.rs's version_names/
// crc_names) and caches[dataType+1] in Java, so maps are idx4/store5 - idx3/store4 is midi.
fn open_map_cache(cache_dir: &Path) -> FileCache {
    use std::fs::OpenOptions;
    let data_file = OpenOptions::new()
        .read(true)
        .open(cache_dir.join("main_file_cache.dat"))
        .expect("cache dat missing");
    let index_file = OpenOptions::new()
        .read(true)
        .open(cache_dir.join("main_file_cache.idx4"))
        .expect("cache idx4 missing");
    FileCache::new(data_file, index_file, 5)
}

// On-demand file types (maps included) are stored gzip-compressed on top of FileCache's own
// sector-chain layer - matches OnDemandFetcher::get_next_node's gunzip step.
fn gunzip(data: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    GzDecoder::new(data).read_to_end(&mut output).ok()?;
    Some(output)
}

fn draw_viewport_placeholder(viewport: &mut DrawingArea) {
    // Stands in for renderGameView()'s 3D world/entity rasterization, which needs the
    // Model/Rasterizer triangle pipeline (not ported - see AGENTS.md). Sky over ground is just
    // enough to make the viewport read as "a place" rather than a blank hole in the UI.
    viewport.draw_filled_rectangle(0, 0, VIEWPORT_WIDTH, VIEWPORT_HEIGHT / 2, 0x87ceeb);
    viewport.draw_filled_rectangle(
        0,
        VIEWPORT_HEIGHT / 2,
        VIEWPORT_WIDTH,
        VIEWPORT_HEIGHT / 2,
        0x3a6b2a,
    );
}

// Port of Client.animateInterface(): advances type-6 (3D model) children through their
// AnimationSequence, recursing into type-1 containers. Returns true if anything actually
// advanced a frame (the caller uses that to decide whether a redraw is needed).
fn animate_interface(
    world: &mut World,
    animations: &[crate::definition::AnimationSequence],
    time_passed: i32,
    interface_id: usize,
    var_bits: &[crate::definition::VarBit],
    items: &crate::definition::ItemDefinitionIndex,
) -> bool {
    let mut animated = false;
    let Some(target) = world.rs_interfaces.get(interface_id) else {
        return false;
    };
    let child_ids = target.children.clone();
    for child_index in child_ids {
        let child_index = child_index as usize;
        let Some(child) = world.rs_interfaces.get(child_index) else {
            continue;
        };
        if child.type_ == 1 {
            animated |=
                animate_interface(world, animations, time_passed, child_index, var_bits, items);
            continue;
        }
        if child.type_ != 6 || (child.animation_id_default == -1 && child.animation_id_active == -1)
        {
            continue;
        }
        let ctx = InterfaceScriptContext {
            world: &*world,
            var_bits,
        };
        let active = interface_is_active(child, &ctx, items);
        let animation_id = if active {
            child.animation_id_active
        } else {
            child.animation_id_default
        };
        if animation_id == -1 {
            continue;
        }
        let Some(animation) = animations.get(animation_id as usize) else {
            continue;
        };
        let frame_count = animation.frame_count;
        let frame_step = animation.frame_step;
        let child = &mut world.rs_interfaces[child_index];
        child.animation_duration += time_passed;
        while child.animation_duration > animation.get_frame_length(child.animation_frame) {
            child.animation_duration -= animation.get_frame_length(child.animation_frame) + 1;
            child.animation_frame += 1;
            if child.animation_frame >= frame_count {
                child.animation_frame -= frame_step;
                if child.animation_frame < 0 || child.animation_frame >= frame_count {
                    child.animation_frame = 0;
                }
            }
            animated = true;
        }
    }
    animated
}

// Port of Client.drawInterface(). Not ported: mouse hover/drag tracking (anInt1026/1048/1039,
// item drag-and-drop in the type-2 branch) since nothing feeds real mouse-hover state into this
// yet - hover is always treated as false, which only affects hover-highlight colours. Type 6 (3D
// model widgets) calls through to the Model stub (model.rs), and the type-2/7 item icon/name
// lookups call through to the ItemDefinition stub (item_definition.rs) - both real
// implementations need the unported 3D pipeline.
//
// Takes all 4 fonts (small/plain/bold/fancy) rather than one: each RSInterface text/item-name
// component (type 4 and 7) carries its own `font` index (0..3) into this same set, parsed at
// RSInterface::unpack time from the interface archive (`rsInterface.textDrawingAreas =
// fonts[font]` in Java) - using a single externally-chosen font for every component regardless
// of what the interface data actually specifies was a real bug (wrong font, and centred text
// measured with the wrong font's glyph widths is also mis-centred).
#[allow(clippy::too_many_arguments)]
fn draw_interface(
    target: &mut DrawingArea,
    cache: &[RSInterface],
    items: &crate::definition::ItemDefinitionIndex,
    entities: &crate::definition::EntityDefinitionIndex,
    animations: &[crate::definition::AnimationSequence],
    rasterizer: &mut Rasterizer,
    font_small: &mut GameFont,
    font_plain: &mut GameFont,
    font_bold: &mut GameFont,
    font_fancy: &mut GameFont,
    scroll_bar_up: &IndexedImage,
    scroll_bar_down: &IndexedImage,
    local_player_head_model: Option<&crate::model::Model>,
    ctx: &InterfaceScriptContext,
    rs_interface: &RSInterface,
    scroll: i32,
    x: i32,
    y: i32,
) {
    if rs_interface.type_ != 0 {
        return;
    }
    let clip = (target.top_x, target.top_y, target.bottom_x, target.bottom_y);
    target.set_drawing_area(y + rs_interface.height, x, x + rs_interface.width, y);

    for (child_id, &child_index) in rs_interface.children.iter().enumerate() {
        let Some(child) = cache.get(child_index as usize) else {
            continue;
        };
        let mut child_x = rs_interface.child_x[child_id] + x;
        let mut child_y = (rs_interface.child_y[child_id] + y) - scroll;
        child_x += child.x;
        child_y += child.y;

        if child.content_type > 0 {
            draw_friends_list_or_welcome_screen(child);
        }

        if child.type_ == 0 {
            let mut scroll_position = child.scroll_position;
            if scroll_position > child.scroll_max - child.height {
                scroll_position = child.scroll_max - child.height;
            }
            if scroll_position < 0 {
                scroll_position = 0;
            }
            draw_interface(
                target,
                cache,
                items,
                entities,
                animations,
                rasterizer,
                font_small,
                font_plain,
                font_bold,
                font_fancy,
                scroll_bar_up,
                scroll_bar_down,
                local_player_head_model,
                ctx,
                child,
                scroll_position,
                child_x,
                child_y,
            );
            if child.scroll_max > child.height {
                render_chat_interface(
                    target,
                    scroll_bar_up,
                    scroll_bar_down,
                    child_x + child.width,
                    child_y,
                    child.height,
                    scroll_position,
                    child.scroll_max,
                );
            }
        } else if child.type_ == 2 {
            // Java hardcodes fontSmall for inventory stack-size numbers here, unlike types 4/7
            // which use the component's own selected font.
            draw_inventory_grid(target, items, font_small, child, child_x, child_y);
        } else if child.type_ == 3 {
            let hover = false;
            let active = interface_is_active(child, ctx, items);
            let mut colour = if active {
                child.colour_active
            } else {
                child.colour_default
            };
            let hover_colour = if active {
                child.colour_active_hover
            } else {
                child.colour_default_hover
            };
            if hover && hover_colour != 0 {
                colour = hover_colour;
            }
            if child.alpha == 0 {
                if child.filled {
                    target.draw_filled_rectangle(
                        child_x,
                        child_y,
                        child.width,
                        child.height,
                        colour,
                    );
                } else {
                    target.draw_unfilled_rectangle(
                        child_y,
                        child.width,
                        child.height,
                        colour,
                        child_x,
                    );
                }
            } else if child.filled {
                target.draw_filled_rectangle_alpha(
                    colour,
                    child_y,
                    child.width,
                    child.height,
                    256 - (child.alpha & 0xff),
                    child_x,
                );
            } else {
                target.draw_unfilled_rectangle_alpha(
                    child_y,
                    child.height,
                    256 - (child.alpha & 0xff),
                    colour,
                    child.width,
                    child_x,
                );
            }
        } else if child.type_ == 4 {
            let font = select_font(font_small, font_plain, font_bold, font_fancy, child.font);
            draw_interface_text(target, font, child, child_x, child_y, ctx, items);
        } else if child.type_ == 5 {
            let active = interface_is_active(child, ctx, items);
            let sprite = if active {
                &child.sprite_active
            } else {
                &child.sprite_default
            };
            if let Some(sprite) = sprite {
                sprite.draw_image(target, child_x, child_y);
            }
        } else if child.type_ == 6 {
            let model_sine = (rasterizer.sine[child.model_rotation_x as usize] as i64
                * child.model_zoom as i64
                >> 16) as i32;
            let model_cosine = (rasterizer.cosine[child.model_rotation_x as usize] as i64
                * child.model_zoom as i64
                >> 16) as i32;
            let active = interface_is_active(child, ctx, items);
            let anim = if active {
                child.animation_id_active
            } else {
                child.animation_id_default
            };
            let model = if anim == -1 {
                child.get_animated_model(
                    -1,
                    -1,
                    active,
                    entities,
                    items,
                    local_player_head_model.cloned(),
                )
            } else if let Some(animation) = animations.get(anim as usize) {
                let frame = child.animation_frame as usize;
                child.get_animated_model(
                    animation.secondary_frames.get(frame).copied().unwrap_or(-1),
                    animation.primary_frames.get(frame).copied().unwrap_or(-1),
                    active,
                    entities,
                    items,
                    local_player_head_model.cloned(),
                )
            } else {
                None
            };
            if let Some(model) = model {
                // Java also swaps Rasterizer.centreX/Y to this widget's own centre for the
                // duration of the render, then restores them - the 3D preview renders around its
                // own centre point, not the main viewport's.
                let saved_centre_x = rasterizer.centre_x;
                let saved_centre_y = rasterizer.centre_y;
                rasterizer.centre_x = child_x + child.width / 2;
                rasterizer.centre_y = child_y + child.height / 2;
                model.render_single(
                    rasterizer,
                    target,
                    child.model_rotation_y,
                    0,
                    child.model_rotation_x,
                    0,
                    model_sine,
                    model_cosine,
                );
                rasterizer.centre_x = saved_centre_x;
                rasterizer.centre_y = saved_centre_y;
            }
        } else if child.type_ == 7 {
            let font = select_font(font_small, font_plain, font_bold, font_fancy, child.font);
            draw_item_names(target, items, font, child, child_x, child_y);
        }
    }

    target.set_drawing_area(clip.3, clip.0, clip.2, clip.1);
}

// Port of the `fonts[font]` lookup RSInterface::unpack does in Java (`rsInterface.
// textDrawingAreas = fonts[font]`) - done at draw time instead of unpack time here, since
// GameScreen's fonts are constructed after RSInterface::unpack runs (see draw_interface's own
// doc comment) and this avoids needing GameFont to be cloneable/shared just to cache the
// resolved reference on each RSInterface. Out-of-range indices fall back to font_plain rather
// than replicating Java's ArrayIndexOutOfBoundsException.
fn select_font<'a>(
    font_small: &'a mut GameFont,
    font_plain: &'a mut GameFont,
    font_bold: &'a mut GameFont,
    font_fancy: &'a mut GameFont,
    index: i32,
) -> &'a mut GameFont {
    match index {
        0 => font_small,
        1 => font_plain,
        2 => font_bold,
        3 => font_fancy,
        _ => font_plain,
    }
}

fn draw_interface_text(
    target: &mut DrawingArea,
    font: &mut GameFont,
    child: &RSInterface,
    x: i32,
    y: i32,
    ctx: &InterfaceScriptContext,
    items: &crate::definition::ItemDefinitionIndex,
) {
    let Some(default_text) = &child.text_default else {
        return;
    };
    let hover = false;
    let active = interface_is_active(child, ctx, items);
    let mut text = if active && child.text_active.as_ref().is_some_and(|t| !t.is_empty()) {
        child.text_active.clone().unwrap()
    } else {
        default_text.clone()
    };
    let mut colour = if active {
        child.colour_active
    } else {
        child.colour_default
    };
    let hover_colour = if active {
        child.colour_active_hover
    } else {
        child.colour_default_hover
    };
    if hover && hover_colour != 0 {
        colour = hover_colour;
    }

    // %1-%5 placeholders substitute server-tracked values (skills, varps, settings) via
    // parseInterfaceOpcode - see its own comment, now a real interpreter.
    for n in 1..=5 {
        let placeholder = format!("%{n}");
        while let Some(pos) = text.find(&placeholder) {
            let value = interface_int_to_string(parse_interface_opcode(child, n - 1, ctx, items));
            text = format!(
                "{}{}{}",
                &text[..pos],
                value,
                &text[pos + placeholder.len()..]
            );
        }
    }

    let mut y = y + font.font_height;
    while !text.is_empty() {
        let (line, rest) = match text.find("\\n") {
            Some(pos) => (text[..pos].to_string(), text[pos + 2..].to_string()),
            None => (text.clone(), String::new()),
        };
        if child.text_centred {
            font.draw_centred_text_with_potential_shadow(
                target,
                &line,
                x + child.width / 2,
                y,
                colour,
                child.text_shadowed,
            );
        } else {
            font.draw_text_with_potential_shadow(target, &line, x, y, colour, child.text_shadowed);
        }
        text = rest;
        y += font.font_height;
    }
}

fn draw_inventory_grid(
    target: &mut DrawingArea,
    items: &crate::definition::ItemDefinitionIndex,
    font: &mut GameFont,
    interface: &RSInterface,
    x: i32,
    y: i32,
) {
    let mut item = 0usize;
    for row in 0..interface.height {
        for column in 0..interface.width {
            let mut tile_x = x + column * (32 + interface.inventory_sprite_padding_column);
            let mut tile_y = y + row * (32 + interface.inventory_sprite_padding_row);
            if item < 20 {
                tile_x += interface.sprites_x.get(item).copied().unwrap_or(0);
                tile_y += interface.sprites_y.get(item).copied().unwrap_or(0);
            }
            if interface.inventory_item_id.get(item).copied().unwrap_or(0) > 0 {
                let item_id = interface.inventory_item_id[item] - 1;
                let stack_size = interface
                    .inventory_stack_size
                    .get(item)
                    .copied()
                    .unwrap_or(1);
                match item_definition::get_sprite(items, item_id, stack_size, 0) {
                    Some(sprite) => sprite.draw_image(target, tile_x, tile_y),
                    None => target.draw_filled_rectangle(tile_x, tile_y, 32, 32, 0x333333),
                }
                if stack_size != 1 {
                    font.draw_text(
                        target,
                        &get_amount_string(stack_size),
                        tile_x + 1,
                        tile_y + 10,
                        0,
                    );
                    font.draw_text(
                        target,
                        &get_amount_string(stack_size),
                        tile_x,
                        tile_y + 9,
                        0xffff00,
                    );
                }
            } else if let Some(sprite) = interface.sprites.get(item).and_then(|s| s.as_ref()) {
                sprite.draw_image(target, tile_x, tile_y);
            }
            item += 1;
        }
    }
}

fn draw_item_names(
    target: &mut DrawingArea,
    items: &crate::definition::ItemDefinitionIndex,
    font: &mut GameFont,
    interface: &RSInterface,
    x: i32,
    y: i32,
) {
    let mut slot = 0usize;
    for row in 0..interface.height {
        for column in 0..interface.width {
            if interface.inventory_item_id.get(slot).copied().unwrap_or(0) > 0 {
                let item_id = interface.inventory_item_id[slot] - 1;
                let item = items.get_definition(item_id);
                let stack_size = interface
                    .inventory_stack_size
                    .get(slot)
                    .copied()
                    .unwrap_or(1);
                let item_name = item.name.as_deref().unwrap_or("");
                let name = if item.stackable || stack_size != 1 {
                    format!("{item_name}{}", format_amount(stack_size))
                } else {
                    item_name.to_string()
                };
                let tile_x = x + column * (115 + interface.inventory_sprite_padding_column);
                let tile_y = y + row * (12 + interface.inventory_sprite_padding_row);
                if interface.text_centred {
                    font.draw_centred_text_with_potential_shadow(
                        target,
                        &name,
                        tile_x + interface.width / 2,
                        tile_y,
                        interface.colour_default,
                        interface.text_shadowed,
                    );
                } else {
                    font.draw_text_with_potential_shadow(
                        target,
                        &name,
                        tile_x,
                        tile_y,
                        interface.colour_default,
                        interface.text_shadowed,
                    );
                }
            }
            slot += 1;
        }
    }
}

// Port of Client.renderChatInterface(): the scrollbar up/down arrows plus the track/grip drawn
// next to a scrollable container.
#[allow(clippy::too_many_arguments)]
fn render_chat_interface(
    target: &mut DrawingArea,
    scroll_bar_up: &IndexedImage,
    scroll_bar_down: &IndexedImage,
    x: i32,
    y: i32,
    height: i32,
    scroll_position: i32,
    scroll_maximum: i32,
) {
    scroll_bar_up.draw(target, x, y);
    scroll_bar_down.draw(target, x, (y + height) - 16);
    target.draw_filled_rectangle(x, y + 16, 16, height - 32, SCROLLBAR_TRACK_COLOUR);
    let mut length = (height - 32) * height / scroll_maximum.max(1);
    if length < 8 {
        length = 8;
    }
    let scroll_current =
        (height - 32 - length) * scroll_position / (scroll_maximum - height).max(1);
    target.draw_filled_rectangle(
        x,
        y + 16 + scroll_current,
        16,
        length,
        SCROLLBAR_GRIP_FOREGROUND,
    );
    target.draw_vertical_line(x, y + 16 + scroll_current, length, SCROLLBAR_GRIP_HIGHLIGHT);
    target.draw_vertical_line(
        x + 1,
        y + 16 + scroll_current,
        length,
        SCROLLBAR_GRIP_HIGHLIGHT,
    );
    target.draw_horizontal_line(y + 16 + scroll_current, x, 16, SCROLLBAR_GRIP_HIGHLIGHT);
    target.draw_horizontal_line(y + 17 + scroll_current, x, 16, SCROLLBAR_GRIP_HIGHLIGHT);
    target.draw_vertical_line(
        x + 15,
        y + 16 + scroll_current,
        length,
        SCROLLBAR_GRIP_LOWLIGHT,
    );
    target.draw_vertical_line(
        x + 14,
        y + 17 + scroll_current,
        length - 1,
        SCROLLBAR_GRIP_LOWLIGHT,
    );
    target.draw_horizontal_line(
        y + 15 + scroll_current + length,
        x,
        16,
        SCROLLBAR_GRIP_LOWLIGHT,
    );
    target.draw_horizontal_line(
        y + 14 + scroll_current + length,
        x + 1,
        15,
        SCROLLBAR_GRIP_LOWLIGHT,
    );
}

// Stub - needs the friends-list/world-switcher state this port doesn't track yet (see
// AGENTS.md). Takes `&RSInterface` rather than Java's `&mut` since it's a no-op either way.
fn draw_friends_list_or_welcome_screen(_rs_interface: &RSInterface) {}

// Bundles exactly what Client.parseInterfaceOpcode() reads from World/GameAssets, so
// draw_interface/draw_interface_text/animate_interface (already sizeable argument lists) only
// gain one extra parameter apiece instead of half a dozen. `world`/`var_bits` are plain shared
// borrows - fine to pass alongside `cache: &[RSInterface]` (itself `&world.rs_interfaces`) since
// Rust allows any number of simultaneous immutable borrows.
struct InterfaceScriptContext<'a> {
    world: &'a World,
    var_bits: &'a [crate::definition::VarBit],
}

// Port of Client.BITFIELD_MAX_VALUE's static initialiser (`totalExp=2; for k in 0..32 {
// BITFIELD_MAX_VALUE[k]=totalExp-1; totalExp+=totalExp; }`) - a mask covering `index+1` bits.
// Recomputed per call since it's only ever reached from opcode 14's varbit resolution (fine,
// `index` is always a tiny bit-range difference in practice); uses wrapping ops to match Java's
// int overflow behaviour at the (unreachable in practice) high end.
fn bitfield_max_value(index: usize) -> i32 {
    let mut total_exp: i32 = 2;
    for _ in 0..index {
        total_exp = total_exp.wrapping_add(total_exp);
    }
    total_exp.wrapping_sub(1)
}

// Port of Client.parseInterfaceOpcode() - interprets the small per-condition/per-%N-placeholder
// bytecode program RSInterface::unpack already parses into `opcodes` (one program per index,
// shared between interfaceIsActive's condition checks and draw_interface_text's %1-%5
// substitution). Java wraps the whole interpreter in try/catch and returns -1 on any exception
// (e.g. an out-of-range array index) - mirrored here as bounds-checked accesses that bail out to
// -1 the same way, rather than silently defaulting to 0.
fn parse_interface_opcode(
    rs_interface: &RSInterface,
    condition_index: i32,
    ctx: &InterfaceScriptContext,
    items: &crate::definition::ItemDefinitionIndex,
) -> i32 {
    let Some(program) = rs_interface.opcodes.get(condition_index as usize) else {
        return -2;
    };
    let base_x = (ctx.world.region_x - 6) * 8;
    let base_y = (ctx.world.region_y - 6) * 8;
    let mut result: i32 = 0;
    let mut counter = 0usize;
    let mut type_ = 0i32;
    loop {
        macro_rules! next {
            () => {
                match program.get(counter) {
                    Some(&v) => {
                        counter += 1;
                        v
                    }
                    None => return -1,
                }
            };
        }
        let opcode = next!();
        let mut value = 0i32;
        let mut temp_type = 0i32;
        match opcode {
            0 => return result,
            1 => {
                let skill = next!();
                let Some(&v) = ctx.world.skill_level.get(skill as usize) else {
                    return -1;
                };
                value = v;
            }
            2 => {
                let skill = next!();
                let Some(&v) = ctx.world.skill_max_level.get(skill as usize) else {
                    return -1;
                };
                value = v;
            }
            3 => {
                let skill = next!();
                let Some(&v) = ctx.world.skill_experience.get(skill as usize) else {
                    return -1;
                };
                value = v;
            }
            4 => {
                let interface_id = next!();
                let item_id = next!();
                let Some(item_interface) = ctx.world.rs_interfaces.get(interface_id as usize)
                else {
                    return -1;
                };
                if item_id >= 0
                    && item_id < items.item_count
                    && (!items.get_definition(item_id).members_object || items.members_world)
                {
                    for slot in 0..item_interface.inventory_item_id.len() {
                        if item_interface.inventory_item_id[slot] == item_id + 1 {
                            value += item_interface.inventory_stack_size[slot];
                        }
                    }
                }
            }
            5 => {
                let setting = next!();
                let Some(&v) = ctx.world.interface_settings.get(setting as usize) else {
                    return -1;
                };
                value = v;
            }
            6 => {
                let skill = next!();
                let Some(&max_level) = ctx.world.skill_max_level.get(skill as usize) else {
                    return -1;
                };
                let table = crate::skills::experience_table();
                let Some(&v) = table.get((max_level - 1) as usize) else {
                    return -1;
                };
                value = v;
            }
            7 => {
                let setting = next!();
                let Some(&v) = ctx.world.interface_settings.get(setting as usize) else {
                    return -1;
                };
                value = (v * 100) / 46875;
            }
            8 => {
                value = ctx.world.local_player().combat_level;
            }
            9 => {
                for skill in 0..crate::skills::SKILLS_COUNT {
                    if crate::skills::SKILL_ENABLED[skill] {
                        value += ctx.world.skill_max_level[skill];
                    }
                }
            }
            10 => {
                let interface_id = next!();
                let item_id = next!() + 1;
                let Some(item_interface) = ctx.world.rs_interfaces.get(interface_id as usize)
                else {
                    return -1;
                };
                if item_id >= 0
                    && item_id < items.item_count
                    && (!items.get_definition(item_id).members_object || items.members_world)
                    && item_interface.inventory_item_id.contains(&item_id)
                {
                    value = 999999999;
                }
            }
            11 => {
                value = ctx.world.player_energy;
            }
            12 => {
                value = ctx.world.player_weight;
            }
            13 => {
                let setting = next!();
                let info = next!();
                let Some(&setting_value) = ctx.world.interface_settings.get(setting as usize)
                else {
                    return -1;
                };
                value = if setting_value & (1 << info) == 0 {
                    0
                } else {
                    1
                };
            }
            14 => {
                let var_bit_id = next!();
                let Some(var_bit) = ctx.var_bits.get(var_bit_id as usize) else {
                    return -1;
                };
                let lsb = var_bit.least_significant_bit;
                let msb = var_bit.most_significant_bit;
                let bit = bitfield_max_value((msb - lsb) as usize);
                let Some(&setting_value) =
                    ctx.world.interface_settings.get(var_bit.config_id as usize)
                else {
                    return -1;
                };
                value = (setting_value >> lsb) & bit;
            }
            15 => temp_type = 1,
            16 => temp_type = 2,
            17 => temp_type = 3,
            18 => {
                value = (ctx.world.local_player().x >> 7) + base_x;
            }
            19 => {
                value = (ctx.world.local_player().y >> 7) + base_y;
            }
            20 => {
                value = next!();
            }
            _ => {}
        }
        if temp_type == 0 {
            match type_ {
                0 => result += value,
                1 => result -= value,
                2 => {
                    if value != 0 {
                        result /= value;
                    }
                }
                3 => result *= value,
                _ => {}
            }
            type_ = 0;
        } else {
            type_ = temp_type;
        }
    }
}

fn interface_is_active(
    rs_interface: &RSInterface,
    ctx: &InterfaceScriptContext,
    items: &crate::definition::ItemDefinitionIndex,
) -> bool {
    if rs_interface.condition_type.is_empty() {
        return false;
    }
    for c in 0..rs_interface.condition_type.len() {
        let opcode = parse_interface_opcode(rs_interface, c as i32, ctx, items);
        let value = rs_interface.condition_value[c];
        let keep_active = match rs_interface.condition_type[c] {
            2 => opcode < value,
            3 => opcode > value,
            4 => opcode != value,
            _ => opcode == value,
        };
        if !keep_active {
            return false;
        }
    }
    true
}

fn interface_int_to_string(value: i32) -> String {
    if value < 999999999 {
        value.to_string()
    } else {
        "*".to_string()
    }
}

fn get_amount_string(amount: i32) -> String {
    if amount < 100000 {
        amount.to_string()
    } else if amount < 10000000 {
        format!("{}K", amount / 1000)
    } else {
        format!("{}M", amount / 1000000)
    }
}

fn format_amount(amount: i32) -> String {
    let mut formatted = amount.to_string();
    let mut i = formatted.len() as i32 - 3;
    while i > 0 {
        let cut = i as usize;
        formatted = format!("{},{}", &formatted[..cut], &formatted[cut..]);
        i -= 3;
    }
    if formatted.len() > 8 {
        format!(
            "@gre@{} million @whi@({})",
            &formatted[..formatted.len() - 8],
            formatted
        )
    } else if formatted.len() > 4 {
        format!(
            "@cya@{}K @whi@({})",
            &formatted[..formatted.len() - 4],
            formatted
        )
    } else {
        format!(" {formatted}")
    }
}
