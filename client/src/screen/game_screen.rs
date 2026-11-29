use std::collections::VecDeque;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use flate2::read::GzDecoder;

use crate::boot::GameAssets;
use crate::config::BASE_SCENE_SIZE;
use crate::cache::{Archive, FileCache};
use crate::camera::Camera;
use crate::definition::item_definition;
use crate::game_object::GameObject;
use crate::gfx::{DrawingArea, GameFont, IndexedImage, Sprite};
use crate::item::Item;
use crate::menu::Menu;
use crate::model::Animable;
use crate::mouse_detection::MouseDetection;
use crate::net::Session;
use crate::net::entity::Entity;
use crate::net::npc::Npc;
use crate::net::player::Player;
use crate::net::text_class::{format_name, long_to_name, name_to_long};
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

pub(crate) const VIEWPORT_WIDTH: i32 = 512;
pub(crate) const VIEWPORT_HEIGHT: i32 = 334;

const SPOKEN_TEXT_COLOURS: [i32; 6] = [0xFFFF00, 0xFF0000, 0x00FF00, 0x00FFFF, 0xFF00FF, 0xFFFFFF];

// Rust-only: defers a World mutation scroll_interface wants until draw(), since the borrow that found it is still held.
struct PendingScroll {
    interface_id: usize,
    i: i32,
    j: i32,
    k: i32,
    l: i32,
    i1: i32,
    j1: i32,
}

const APPEARANCE_COLOURS: [&[i32]; 5] = [
    &[
        6798, 107, 10283, 16, 4797, 7744, 5799, 4634, 33697, 22433, 2983, 54193,
    ],
    &[
        8741, 12, 64030, 43162, 7735, 8404, 1701, 38430, 24094, 10153, 56621, 4783, 1341, 16578,
        35003, 25239,
    ],
    &[
        25238, 8742, 12, 64030, 43162, 7735, 8404, 1701, 38430, 24094, 10153, 56621, 4783, 1341,
        16578, 35003,
    ],
    &[4626, 11146, 6439, 12, 4758, 10270],
    &[4550, 4537, 5681, 5673, 5790, 6806, 8076, 4574],
];
const BEARD_COLOURS: [i32; 16] = [
    9104, 10275, 7595, 3610, 7975, 8526, 918, 38802, 24466, 10145, 58654, 5027, 1457, 16565, 34991,
    25486,
];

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

#[derive(Clone)]
struct ChatMessage {
    type_: i32,
    name: Option<String>,
    text: String,
}

pub struct GameScreen {
    pub assets: GameAssets,

    cache_dir: PathBuf,
    camera: Camera,
    menu: Menu,
    region: Option<Region>,
    viewport_initialised: bool,
    last_minimap_plane: i32,

    render_count: i32,
    tile_render_count: Vec<Vec<i32>>,
    scene_size: i32,
    scene_offset: i32,
    gpu_triangle_buffer: Vec<crate::gfx::GpuVertex>,
    gpu_texture_generation: Vec<u32>,
    camera_shake_roll: [f64; 5],
    mru_nodes: std::cell::RefCell<crate::collection::Cache<crate::model::Model>>,
    rs_interface_model_cache: std::cell::RefCell<crate::collection::Cache<crate::model::Model>>,
    // Rust-only addition - see ClientConfig::hide_roofs's own comment.
    hide_roofs: bool,
    // Rust-only: only the ground blending part is read here, but the whole set is kept so a
    // changed setting can be compared against the one the current scene was built with.
    gpu_settings: crate::config::GpuSettings,
    // Ground blending gives a tile corners of different hues, and the software rasterizer
    // interpolates the packed hsl index itself rather than the colour it stands for - across two
    // hues that sweeps through unrelated palette entries, and can run the index out of the
    // palette altogether. The gpu shader converts each vertex to rgb before interpolating, so
    // only it can draw a blended tile, and only it gets one built.
    gpu_renderer_active: bool,
    // Set when a setting that is baked into the scene changes, so the next tick rebuilds it.
    rebuild_scene: bool,

    spawn_object_list: Vec<crate::game_object::GameObjectSpawnRequest>,

    viewport: DrawingArea,
    gpu_texture_snapshot: Vec<(usize, Vec<i32>, usize)>,
    tab_image_producer: DrawingArea,
    chatbox_image_producer: DrawingArea,
    top_side_icon_image_producer: DrawingArea,
    bottom_side_icon_image_producer: DrawingArea,
    chat_setting_image_producer: DrawingArea,

    font_small: GameFont,
    font_plain: GameFont,
    font_bold: GameFont,
    font_fancy: GameFont,

    pub tick: i32,
    current_tab_id: i32,
    // Last-seen World::current_tab_id, used to detect server-driven tab changes (opcode 106) without stomping a local click - see tick().
    last_world_current_tab_id: i32,
    // Same diff-against-World pattern, for opcode 206's chat-privacy echo - see tick().
    last_world_public_chat_mode: i32,
    last_world_private_chat_mode: i32,
    last_world_trade_mode: i32,
    camera_moved_write: bool,
    camera_moved_write_delay: i32,
    minimap_randomisation_counter: i32,
    randomisation_minimap_rotation: i32,
    randomisation_minimap_zoom: i32,
    cross_type: i32,
    cross_x: i32,
    cross_y: i32,
    cross_index: i32,
    // Client's super.clickX/clickY - this port has no `super`, so do_action sets these itself.
    last_click_x: i32,
    last_click_y: i32,
    // Always 0 here (no toggle interface yet); draw_split_private_chat's logic is kept but inert.
    split_private_chat: i32,
    hovered_widget_id: i32,
    hovered_widget_viewport_id: i32,
    hovered_widget_tab_id: i32,
    hovered_widget_chatbox_id: i32,
    // Client.continuedDialogue - reset once per tick() here instead of per-packet (see tick()).
    continued_dialogue: bool,
    spell_selected: bool,
    selected_spell_id: i32,
    spell_usable_on: i32,
    spell_tooltip: String,
    item_selected: bool,
    last_item_selected_slot: i32,
    last_item_selected_interface: i32,
    use_item_id: i32,
    selected_item_name: String,
    at_inventory_loop_cycle: i32,
    at_inventory_interface: i32,
    at_inventory_index: i32,
    at_inventory_interface_type: i32,
    arbitrary_destination: i32,
    mouse_click_counter: i32,
    current_walking_queue_size: i32,
    loaded_regions: i32,
    // drag_start_instant replaces Java's per-tick lastItemDragTime, using real elapsed time instead.
    active_interface_type: i32,
    move_item_interface_id: i32,
    move_item_slot_start: i32,
    last_mouse_x: i32,
    last_mouse_y: i32,
    drag_start_instant: std::time::Instant,
    move_item_slot_end: i32,
    last_active_inventory_interface: i32,
    bank_insert_mode: i32,
    one_mouse_button: i32,
    character_edit_identity_kits: [i32; 7],
    character_edit_colours: [i32; 5],
    character_edit_change_gender: bool,
    character_model_changed: bool,
    character_preview_model: Option<crate::model::Model>,
    character_edit_button_default: Option<Arc<Sprite>>,
    character_edit_button_active: Option<Arc<Sprite>>,
    // Samples cursor once per frame (see sample_mouse) instead of Java's separate 50ms thread.
    mouse_detection: MouseDetection,
    audio_output: Option<crate::audio::AudioOutput>,
    midi_player: crate::audio::MidiPlayer,
    last_requested_song: i32,
    scroll_hold_ticks: i32,
    // No GameShell `super` here, so this port sets its own left-button state from winit's handlers.
    pub left_mouse_held: bool,
    pub ctrl_held: bool,
    pending_click_type: i32,
    mouse_detection_last_x: i32,
    mouse_detection_last_y: i32,
    same_click_position_counter: i32,
    tab_interface_ids: [i32; 14],
    flashing_sidebar: i32,

    chrome_drawn: bool,
    redraw_tab: bool,
    redraw_chatbox: bool,
    draw_tab_icons: bool,
    update_chat_settings: bool,

    // Mirrored from World each frame; default None until the matching packet (opcodes 142/164/208/218/248) arrives.
    inventory_overlay_interface_id: Option<usize>,
    chatbox_interface_id: Option<usize>,
    dialog_id: Option<usize>,
    walkable_interface_id: Option<usize>,
    open_interface_id: Option<usize>,
    animation_time_passed: i32,

    chat_messages: VecDeque<ChatMessage>,
    chatbox_scroll_offset: i32,
    public_chat_mode: i32,
    private_chat_mode: i32,
    trade_mode: i32,
    chat_effects_disabled: i32,

    entered_chat_text: String,
    player_name: String,
}


impl GameScreen {
    pub fn new(
        cache_dir: &Path,
        assets: GameAssets,
        player_name: String,
        hide_roofs: bool,
        extended_map_chunks: u32,
        draw_distance: i32,
        gpu_settings: crate::config::GpuSettings,
    ) -> Self {
        let scene_size = crate::config::scene_size(extended_map_chunks);
        let scene_offset = crate::config::scene_offset(extended_map_chunks);
        let mut assets = assets;
        assets.world_controller.set_draw_distance(draw_distance);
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
            menu: Menu::new(),
            region: None,
            viewport_initialised: false,
            last_minimap_plane: -1,
            render_count: 0,
            tile_render_count: vec![vec![0; scene_size as usize]; scene_size as usize],
            scene_size,
            scene_offset,
            gpu_triangle_buffer: Vec::new(),
            gpu_texture_generation: vec![u32::MAX; 50],
            camera_shake_roll: [0.0; 5],
            mru_nodes: std::cell::RefCell::new(crate::collection::Cache::new(260)),
            rs_interface_model_cache: std::cell::RefCell::new(crate::collection::Cache::new(30)),
            hide_roofs,
            gpu_settings,
            gpu_renderer_active: false,
            rebuild_scene: false,
            spawn_object_list: Vec::new(),
            viewport,
            gpu_texture_snapshot: Vec::new(),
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
            camera_moved_write: false,
            camera_moved_write_delay: 0,
            minimap_randomisation_counter: 0,
            randomisation_minimap_rotation: 2,
            randomisation_minimap_zoom: 1,
            cross_type: 0,
            cross_x: 0,
            cross_y: 0,
            cross_index: 0,
            last_click_x: 0,
            last_click_y: 0,
            split_private_chat: 0,
            hovered_widget_id: 0,
            hovered_widget_viewport_id: 0,
            hovered_widget_tab_id: 0,
            hovered_widget_chatbox_id: 0,
            continued_dialogue: false,
            spell_selected: false,
            selected_spell_id: 0,
            spell_usable_on: 0,
            spell_tooltip: String::new(),
            item_selected: false,
            last_item_selected_slot: 0,
            last_item_selected_interface: 0,
            use_item_id: 0,
            selected_item_name: String::new(),
            at_inventory_loop_cycle: 0,
            at_inventory_interface: 0,
            at_inventory_index: 0,
            at_inventory_interface_type: 0,
            arbitrary_destination: 0,
            mouse_click_counter: 0,
            current_walking_queue_size: 0,
            loaded_regions: 0,
            active_interface_type: 0,
            move_item_interface_id: 0,
            move_item_slot_start: 0,
            last_mouse_x: 0,
            last_mouse_y: 0,
            drag_start_instant: std::time::Instant::now(),
            move_item_slot_end: 0,
            last_active_inventory_interface: -1,
            bank_insert_mode: 0,
            one_mouse_button: 0,
            character_edit_identity_kits: [-1; 7],
            character_edit_colours: [0; 5],
            character_edit_change_gender: true,
            character_model_changed: false,
            character_preview_model: None,
            character_edit_button_default: None,
            character_edit_button_active: None,
            mouse_detection: MouseDetection::new(),
            audio_output: crate::audio::AudioOutput::new(),
            midi_player: crate::audio::MidiPlayer::new(),
            last_requested_song: 0,
            scroll_hold_ticks: 0,
            left_mouse_held: false,
            ctrl_held: false,
            pending_click_type: 0,
            mouse_detection_last_x: 0,
            mouse_detection_last_y: 0,
            same_click_position_counter: 0,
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
            chat_effects_disabled: 0,
            entered_chat_text: String::new(),
            player_name,
        };
        screen.assets.minimap.setup_image_producer();
        screen.change_gender();
        screen
    }

    // Rust-only: the ground blending settings are baked into the scene when it is built, so a
    // change to one of them has to reload the region before it shows.
    pub fn set_gpu_settings(&mut self, settings: crate::config::GpuSettings) {
        let previous = self.ground_blend();
        self.gpu_settings = settings;
        self.rebuild_scene |= self.ground_blend() != previous;
    }

    // Rust-only: see gpu_renderer_active. Swapping to or from the software blitter changes what
    // the scene has to be built as, hence the reload.
    pub fn set_gpu_renderer_active(&mut self, active: bool) {
        if active == self.gpu_renderer_active {
            return;
        }
        let previous = self.ground_blend();
        self.gpu_renderer_active = active;
        self.rebuild_scene |= self.ground_blend() != previous;
    }

    fn ground_blend(&self) -> crate::config::GroundBlend {
        if self.gpu_renderer_active {
            self.gpu_settings.ground_blend()
        } else {
            crate::config::GroundBlend::default()
        }
    }

    pub fn set_draw_distance(&mut self, draw_distance: i32) {
        if draw_distance == self.assets.world_controller.draw_distance() {
            return;
        }
        self.assets.world_controller.set_draw_distance(draw_distance);
        self.viewport_initialised = false;
    }

    pub fn stop_midi(&self) {
        self.midi_player.stop();
    }

    pub fn tick(&mut self, world: &mut World, session: &Session, cursor_x: i32, cursor_y: i32) {
        self.tick += 1;
        self.animation_time_passed += 1;

        if self.menu.open && self.pending_click_type != 1 {
            let (mut x, mut y) = (cursor_x, cursor_y);
            match self.menu.screen_area {
                0 => {
                    x -= 4;
                    y -= 4;
                }
                1 => {
                    x -= 553;
                    y -= 205;
                }
                2 => {
                    x -= 17;
                    y -= 357;
                }
                _ => {}
            }
            if x < self.menu.offset_x - 10
                || x > self.menu.offset_x + self.menu.width + 10
                || y < self.menu.offset_y - 10
                || y > self.menu.offset_y + self.menu.height + 10
            {
                self.menu.open = false;
                if self.menu.screen_area == 1 {
                    self.redraw_tab = true;
                }
                if self.menu.screen_area == 2 {
                    self.redraw_chatbox = true;
                }
            }
        }

        if self.left_mouse_held || self.pending_click_type == 1 {
            self.scroll_hold_ticks += 1;
        }

        if world.friends_list_dirty {
            world.friends_list_dirty = false;
            self.redraw_tab = true;
        }

        world.tick += 1;
        self.sync_npc_definition_fields(world);
        world.process_entity_movement(
            &self.assets.animation_sequences,
            &self.assets.spot_animations,
        );
        world.cycle_entity_spoken_text();

        if session.flagged {
            if self.pending_click_type != 0 || self.mouse_detection.coords_index >= 40 {
                session.send_mouse_detection(
                    &mut self.mouse_detection,
                    &mut self.mouse_detection_last_x,
                    &mut self.mouse_detection_last_y,
                    &mut self.same_click_position_counter,
                );
            }
        } else {
            self.mouse_detection.coords_index = 0;
        }
        self.pending_click_type = 0;

        if let Some((x, y)) = self.assets.world_controller.consume_clicked_tile() {
            let player_waypoint_x = world.local_player().waypoint_x[0];
            let player_waypoint_y = world.local_player().waypoint_y[0];
            self.do_walk_to(
                world,
                session,
                0,
                0,
                0,
                0,
                player_waypoint_y,
                0,
                0,
                y,
                player_waypoint_x,
                true,
                x,
                1,
                None,
            );
        }

        // Constructed here (first point Region's heights are reachable) rather than synchronously in the packet handler.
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

        for message in std::mem::take(&mut world.pending_chat_messages) {
            self.push_message(message.text, message.type_, message.name);
        }

        // Opcode 206's server-pushed chat-privacy echo, diffed against the last-seen World value so it doesn't stomp a local click.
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

        if world.tab_text_redraw_pending {
            world.tab_text_redraw_pending = false;
            self.redraw_tab = true;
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

        // Diffed against the last-seen World value so a server-forced tab switch (opcode 106) doesn't overwrite a local click.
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
        // Checked here instead of draw() since tick() has Session access.
        if self.draw_tab_icons
            && self.flashing_sidebar != -1
            && self.flashing_sidebar == self.current_tab_id
        {
            self.flashing_sidebar = -1;
            let current_tab_id = self.current_tab_id;
            session.send(120, |out| out.put(current_tab_id));
        }

        self.assets.minimap.state = world.minimap_state;

        if world.cutscene_active {
            self.update_cutscene_camera(world);
        }

        for v in world.unknown_camera_variable.iter_mut() {
            *v += 1;
        }

        for roll in self.camera_shake_roll.iter_mut() {
            *roll = crate::rand_util::rand_f64();
        }

        if world.system_update_time > 1 {
            world.system_update_time -= 1;
        }

        self.camera.update_afk_wobble();
        self.update_minimap_afk_wobble();

        if self.cross_type != 0 {
            self.cross_index += 20;
            if self.cross_index >= 400 {
                self.cross_type = 0;
            }
        }

        if self.at_inventory_interface_type != 0 {
            self.at_inventory_loop_cycle += 1;
            if self.at_inventory_loop_cycle >= 15 {
                if self.at_inventory_interface_type == 2 {
                    self.redraw_tab = true;
                }
                if self.at_inventory_interface_type == 3 {
                    self.redraw_chatbox = true;
                }
                self.at_inventory_interface_type = 0;
            }
        }

        // Client.continuedDialogue is reset per-packet in Java; reset once per tick here instead.
        self.continued_dialogue = false;

        self.handle_music(world);

        for (setting_id, from_config_opcode) in std::mem::take(&mut world.changed_interface_settings)
        {
            self.handle_interface_setting(world, setting_id, from_config_opcode);
        }
    }

    fn handle_music(&mut self, world: &mut World) {
        let mut track = 0;
        while track < world.track_count {
            if world.track_delay[track] <= 0 {
                if let Some(wav) = self
                    .assets
                    .effect_table
                    .data(world.track_loop[track], world.track_ids[track] as usize)
                {
                    if let Some(audio) = &self.audio_output {
                        audio.play_wav(wav);
                    }
                }
                world.track_count -= 1;
                for i in track..world.track_count {
                    world.track_ids[i] = world.track_ids[i + 1];
                    world.track_loop[i] = world.track_loop[i + 1];
                    world.track_delay[i] = world.track_delay[i + 1];
                }
            } else {
                world.track_delay[track] -= 1;
                track += 1;
            }
        }

        if world.prev_song > 0 {
            world.prev_song -= 20;
            if world.prev_song < 0 {
                world.prev_song = 0;
            }
            if world.prev_song == 0 && world.music_enabled {
                world.next_song = world.current_song;
                world.song_changing = true;
            }
        }

        if world.next_song != self.last_requested_song {
            self.last_requested_song = world.next_song;
            let data = open_midi_cache(&self.cache_dir)
                .decompress(world.next_song)
                .and_then(|d| gunzip(&d))
                .or_else(|| {
                    crate::ondemand::fetch_blocking(
                        2,
                        world.next_song,
                        std::time::Duration::from_secs(5),
                    )
                });
            if let Some(data) = data {
                self.midi_player.play(&data);
            }
        }
    }

    fn handle_interface_setting(&mut self, world: &mut World, setting_id: usize, from_config_opcode: bool) {
        let Some(varp) = self.assets.varps.get(setting_id) else {
            return;
        };
        let opcode = varp.type_;
        if opcode == 0 {
            return;
        }
        let setting = world.interface_settings[setting_id];
        if opcode == 1 {
            // Brightness - no sprite cache to invalidate in this port, so only the palette recalc/redraw carry over.
            let brightness = match setting {
                1 => Some(0.9),
                2 => Some(0.8),
                3 => Some(0.7),
                4 => Some(0.6),
                _ => None,
            };
            if let Some(brightness) = brightness {
                self.assets.rasterizer.calculate_palette(brightness);
            }
            self.chrome_drawn = false;
        }
        if opcode == 3 {
            // Music volume
            let original_music_enabled = world.music_enabled;
            match setting {
                0 => {
                    self.midi_player.set_volume(0);
                    world.music_enabled = true;
                }
                1 => {
                    self.midi_player.set_volume(-400);
                    world.music_enabled = true;
                }
                2 => {
                    self.midi_player.set_volume(-800);
                    world.music_enabled = true;
                }
                3 => {
                    self.midi_player.set_volume(-1200);
                    world.music_enabled = true;
                }
                4 => world.music_enabled = false,
                _ => {}
            }
            if world.music_enabled != original_music_enabled && !self.assets.rasterizer.low_memory {
                if world.music_enabled {
                    world.next_song = world.current_song;
                    world.song_changing = true;
                    self.last_requested_song = -1;
                } else {
                    self.midi_player.stop();
                }
                world.prev_song = 0;
            }
        }
        if opcode == 4 {
            let centibels = match setting {
                0 => Some(0),
                1 => Some(-400),
                2 => Some(-800),
                3 => Some(-1200),
                _ => None,
            };
            if let Some(centibels) = centibels {
                world.effects_enabled = true;
                if let Some(audio) = &self.audio_output {
                    audio.set_volume(crate::audio::centibels_to_linear_gain(centibels));
                }
            } else if setting == 4 {
                world.effects_enabled = false;
            }
        }
        if opcode == 5 {
            self.one_mouse_button = setting;
        }
        if opcode == 6 {
            self.chat_effects_disabled = setting;
        }
        if opcode == 8 {
            self.split_private_chat = setting;
            self.redraw_chatbox = true;
        }
        if opcode == 9 {
            self.bank_insert_mode = setting;
        }
        if from_config_opcode {
            self.redraw_tab = true;
            if world.dialog_id != -1 {
                self.redraw_chatbox = true;
            }
        }
    }

    // Deferred here since World (network thread) has no EntityDefinitionIndex to resolve it with.
    fn sync_npc_definition_fields(&self, world: &mut World) {
        for i in 0..world.npc_count {
            let id = world.npc_ids[i] as usize;
            let Some(npc) = world.npcs[id].as_mut() else {
                continue;
            };
            if npc.npc_definition.is_none() || npc.npc_definition == npc.synced_definition_id {
                continue;
            }
            let definition = self
                .assets
                .entity_definition_index
                .get_definition(npc.npc_definition.unwrap());
            npc.boundary_dimension = definition.boundary_dimension as i32;
            npc.degrees_to_turn = definition.degrees_to_turn;
            npc.walk_animation_id = definition.walk_animation_id;
            npc.turn_about_animation_id = definition.turn_about_animation_id;
            npc.turn_right_animation_id = definition.turn_right_animation_id;
            npc.turn_left_animation_id = definition.turn_left_animation_id;
            npc.stand_animation_id = definition.stand_animation_id;
            npc.synced_definition_id = npc.npc_definition;
        }
    }

    fn update_minimap_afk_wobble(&mut self) {
        self.minimap_randomisation_counter += 1;
        if self.minimap_randomisation_counter > 500 {
            self.minimap_randomisation_counter = 0;
            let kind = (crate::rand_util::rand_f64() * 8.0) as i32;
            if kind & 1 == 1 {
                self.assets.minimap.rotation += self.randomisation_minimap_rotation;
            }
            if kind & 2 == 2 {
                self.assets.minimap.zoom += self.randomisation_minimap_zoom;
            }
        }
        if self.assets.minimap.rotation < -60 {
            self.randomisation_minimap_rotation = 2;
        }
        if self.assets.minimap.rotation > 60 {
            self.randomisation_minimap_rotation = -2;
        }
        if self.assets.minimap.zoom < -20 {
            self.randomisation_minimap_zoom = 1;
        }
        if self.assets.minimap.zoom > 10 {
            self.randomisation_minimap_zoom = -1;
        }
    }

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

    fn load_region(
        &mut self,
        world: &World,
        region_x: i32,
        region_y: i32,
        plane: i32,
        session: &Session,
    ) {
        let base_x = (region_x - 6) * 8 - self.scene_offset;
        let base_y = (region_y - 6) * 8 - self.scene_offset;
        let block_min_x = base_x.div_euclid(64);
        let block_max_x = (base_x + self.scene_size - 1).div_euclid(64);
        let block_min_y = base_y.div_euclid(64);
        let block_max_y = (base_y + self.scene_size - 1).div_euclid(64);

        // Read before `region` is borrowed out of self below.
        let ground_blend = self.ground_blend();
        if self.region.is_none() {
            self.region = Some(Region::new(
                vec![vec![vec![0i32; self.scene_size as usize]; self.scene_size as usize]; 4],
                vec![
                    vec![vec![0i32; self.scene_size as usize + 1]; self.scene_size as usize + 1];
                    4
                ],
                self.assets.rasterizer.low_memory,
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
        region.reset();
        region.plane = plane;
        self.assets.rasterizer.clear_texture_cache();
        self.assets.rasterizer.reset_textures();
        self.assets.world_controller.init_to_null();
        for collision_map in self.assets.collision_maps.iter_mut() {
            collision_map.reset();
        }
        self.last_minimap_plane = -1;

        let cosine = self.assets.rasterizer.cosine.clone();
        let mut map_cache = open_map_cache(&self.cache_dir);

        if !world.load_generated_map {
            let centre_x = (region_x - 6) * 8 + BASE_SCENE_SIZE / 2;
            let centre_y = (region_y - 6) * 8 + BASE_SCENE_SIZE / 2;
            let mut blocks: Vec<MapBlock> = Vec::new();
            for x in block_min_x..=block_max_x {
                for y in block_min_y..=block_max_y {
                    let (terrain_id, object_id) = {
                        let on_demand = self.assets.on_demand.lock().unwrap();
                        (on_demand.get_map_id(0, x, y), on_demand.get_map_id(1, x, y))
                    };
                    let distance_x = x * 64 + 32 - centre_x;
                    let distance_y = y * 64 + 32 - centre_y;
                    blocks.push(MapBlock {
                        block_x: x * 64 - base_x,
                        block_y: y * 64 - base_y,
                        terrain_id,
                        object_id,
                        distance: distance_x * distance_x + distance_y * distance_y,
                    });
                }
            }
            blocks.sort_by_key(|block| block.distance);

            let fetched = fetch_map_blocks(&self.cache_dir, &blocks);

            let mut missing_blocks = Vec::new();
            for (block, data) in blocks.iter().zip(fetched.iter()) {
                if let Some(data) = &data.0 {
                    region.load_terrain_block(
                        data,
                        block.block_y,
                        block.block_x,
                        base_x,
                        base_y,
                        &mut self.assets.collision_maps,
                        &cosine,
                    );
                } else {
                    missing_blocks.push((block.block_x, block.block_y));
                }
            }
            if region_y < 800 {
                for (block_x, block_y) in missing_blocks {
                    region.initiate_vertex_heights(block_y, 64, 64, block_x);
                }
            }

            for (block, data) in blocks.iter().zip(fetched.iter()) {
                if let Some(data) = &data.1 {
                    region.load_object_block(
                        block.block_x,
                        &mut self.assets.collision_maps,
                        block.block_y,
                        &mut self.assets.world_controller,
                        data,
                        &self.assets.game_object_definition_index,
                        &self.assets.animation_sequences,
                        self.tick,
                    );
                }
            }
        } else {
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
                        let terrain_id = self
                            .assets
                            .on_demand
                            .lock()
                            .unwrap()
                            .get_map_id(0, tile_x / 8, tile_y / 8);
                        if terrain_id == -1 {
                            continue;
                        }
                        let terrain_data = map_cache
                            .decompress(terrain_id)
                            .and_then(|d| gunzip(&d))
                            .or_else(|| {
                                crate::ondemand::fetch_blocking(
                                    3,
                                    terrain_id,
                                    std::time::Duration::from_secs(5),
                                )
                            });
                        if let Some(terrain_data) = terrain_data {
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
                        let object_id = self
                            .assets
                            .on_demand
                            .lock()
                            .unwrap()
                            .get_map_id(1, tile_x / 8, tile_y / 8);
                        if object_id == -1 {
                            continue;
                        }
                        let object_data = map_cache
                            .decompress(object_id)
                            .and_then(|d| gunzip(&d))
                            .or_else(|| {
                                crate::ondemand::fetch_blocking(
                                    3,
                                    object_id,
                                    std::time::Duration::from_secs(5),
                                )
                            });
                        if let Some(object_data) = object_data {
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
            ground_blend,
        );

        self.loaded_regions += 1;
        if self.loaded_regions > 98 {
            self.loaded_regions = 0;
            session.send(150, |_| {});
        }
        session.send(210, |out| out.put_int(0x3f008eddu32 as i32));
        session.send(121, |_| {});
        self.clear_object_spawn_requests();
    }

    fn clear_object_spawn_requests(&mut self) {
        let mut requests = std::mem::take(&mut self.spawn_object_list);
        for request in requests.iter_mut() {
            if request.delay_until_respawn == -1 {
                request.delay_until_spawn = 0;
                self.configure_spawn_request(request);
            }
        }
        requests.retain(|r| r.delay_until_respawn == -1);
        self.spawn_object_list = requests;
    }

    fn render_players(&mut self, world: &mut World, local_player_only: bool) {
        if world.local_player().x >> 7 == world.destination_x
            && world.local_player().y >> 7 == world.destination_y
        {
            world.destination_x = 0;
        }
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
            if !(0..self.scene_size).contains(&x) || !(0..self.scene_size).contains(&y) {
                continue;
            }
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
                let renderable = player
                    .player_model
                    .clone()
                    .map(Animable::from_model);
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
                    &world.interface_settings,
                    &self.mru_nodes,
                    self.tick,
                )
                .map(|m| Animable::from_model(std::sync::Arc::new(m)));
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
            if !(0..self.scene_size).contains(&npc_width)
                || !(0..self.scene_size).contains(&npc_height)
            {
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
                    &world.interface_settings,
                )
                .map(|m| Animable::from_model(std::sync::Arc::new(m)));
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
                let limit = self.scene_size - 1;
                if x + object.size_x > limit
                    || y + object.size_x > limit
                    || x + object.size_y > limit
                    || y + object.size_y > limit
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
            .map(|m| Animable::from_model(std::sync::Arc::new(m)))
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
            // Java special-cases a self-targeted projectile via playerListId; this port just looks it up in world.players like any other.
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
                .map(|m| Animable::from_model(std::sync::Arc::new(m)));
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
                .map(|m| Animable::from_model(std::sync::Arc::new(m)));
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
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    #[cfg(test)]
    pub fn gpu_triangles(&self) -> &[crate::gfx::GpuVertex] {
        &self.gpu_triangle_buffer
    }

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
        player_rights: i32,
        fps: i32,
        session: &Session,
        gpu_active: bool,
        delta_ticks: f64,
    ) {
        self.assets
            .world_controller
            .update_cursor_position(cursor_x, cursor_y);
        let sine = self.assets.rasterizer.sine.clone();
        let cosine = self.assets.rasterizer.cosine.clone();
        let (local_x, local_y) = {
            let local = world.local_player();
            (local.x, local.y)
        };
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
                        &world.interface_settings,
                    )?
                } else {
                    definition
                };
                (definition.visible_minimap && definition.clickable).then_some((n.x, n.y))
            })
            .collect();

        if world.region_dirty || self.rebuild_scene {
            world.region_dirty = false;
            self.rebuild_scene = false;
            self.load_region(world, world.region_x, world.region_y, world.plane, session);
        }

        if !self.viewport_initialised {
            self.viewport_initialised = true;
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
                delta_ticks,
            );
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
                    world.custom_camera_active[4],
                    world.camera_amplitude[4],
                );
            }

            for i in 0..5 {
                if !world.custom_camera_active[i] {
                    continue;
                }
                let jitter = world.camera_jitter[i];
                let randomisation = (self.camera_shake_roll[i] * (jitter * 2 + 1) as f64
                    - jitter as f64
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
            crate::config::set_active_far_clip(
                self.assets.world_controller.draw_distance(),
                self.camera.zoom,
            );
            self.assets.world_controller.set_zoom(self.camera.zoom);
            self.assets
                .rasterizer
                .set_bounds(VIEWPORT_WIDTH, VIEWPORT_HEIGHT);
            // DrawingArea::new never sets viewport_centre_y, so it must be set explicitly before every render() call or Model::render_at_point's frustum check culls against 0 instead of the real half-height.
            self.viewport
                .set_drawing_area(VIEWPORT_HEIGHT, 0, VIEWPORT_WIDTH, 0);
            // Clear first - unlike Java's canvas, terrain here doesn't cover every pixel yet.
            self.viewport.clear();
            self.viewport.gpu_triangles = gpu_active.then(|| {
                let mut buffer = std::mem::take(&mut self.gpu_triangle_buffer);
                buffer.clear();
                buffer
            });
            if gpu_active {
                self.viewport.pixels.fill(crate::gpu::GPU_VIEWPORT_UNDRAWN);
            }

            self.render_count += 1;
            self.render_players(world, true);
            self.render_npcs(world, true);
            self.render_players(world, false);
            self.render_npcs(world, false);
            self.render_projectiles(world);
            self.render_stationary_graphics(world);

            let region = self.region.as_ref().unwrap();
            let camera_plane = if self.hide_roofs {
                world.plane
            } else if world.cutscene_active {
                crate::camera::get_camera_plane_cutscene(
                    world.plane,
                    self.camera.camera_position_x,
                    self.camera.camera_position_y,
                    self.camera.camera_position_z,
                    &region.render_rule_flags,
                    &region.vertex_heights,
                )
            } else {
                crate::camera::get_world_draw_plane(
                    world.plane,
                    self.camera.camera_position_x,
                    self.camera.camera_position_y,
                    self.camera.camera_vertical_rotation,
                    world.local_player().x,
                    world.local_player().y,
                    &region.render_rule_flags,
                )
            };
            let texture_id_snapshot = self.assets.rasterizer.texture_get_count;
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
                camera_plane,
                self.camera.camera_vertical_rotation,
                &self.assets.game_object_definition_index,
                &self.assets.animation_sequences,
                self.tick,
                &self.assets.var_bits,
                &world.interface_settings,
            );
            self.assets
                .world_controller
                .clear_interactive_object_cache();
            self.update_entities(world);
            self.draw_head_icon(world);
            if gpu_active {
                let snapshot = self.texel_textures_snapshot();
                self.gpu_texture_snapshot = snapshot;
            }
            self.animate_texture(texture_id_snapshot);
            if let Some(buffer) = self.viewport.gpu_triangles.take() {
                self.gpu_triangle_buffer = buffer;
            }
        }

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
        self.draw_3d_screen_overlay(screen, world, cursor_x, cursor_y, player_rights, fps);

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

        if self.at_inventory_interface_type == 2 {
            self.redraw_tab = true;
        }
        if self.active_interface_type == 2 {
            self.redraw_tab = true;
        }
        if self.menu.open && self.menu.screen_area == 1 {
            self.redraw_tab = true;
        }
        if self.redraw_tab {
            self.draw_tab_area(world, cursor_x, cursor_y);
            self.tab_image_producer.blit_onto(screen, 553, 205);
            self.redraw_tab = false;
        }

        if self.chatbox_interface_id.is_none() {
            let chatbox_scroll_max = self.chatbox_scroll_max();
            let mut scroll_position = chatbox_scroll_max - self.chatbox_scroll_offset - 77;
            if cursor_x > 448 && cursor_x < 560 && cursor_y > 332 {
                self.scroll_interface(
                    463,
                    77,
                    cursor_x - 17,
                    cursor_y - 357,
                    &mut scroll_position,
                    0,
                    false,
                    chatbox_scroll_max,
                );
            }
            let offset = (chatbox_scroll_max - 77 - scroll_position).clamp(0, chatbox_scroll_max - 77);
            if self.chatbox_scroll_offset != offset {
                self.chatbox_scroll_offset = offset;
                self.redraw_chatbox = true;
            }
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

        if self.at_inventory_interface_type == 3 {
            self.redraw_chatbox = true;
        }
        if self.active_interface_type == 3 {
            self.redraw_chatbox = true;
        }
        if self.menu.open && self.menu.screen_area == 2 {
            self.redraw_chatbox = true;
        }
        if self.redraw_chatbox {
            self.draw_chat_area(world, cursor_x, cursor_y);
            self.chatbox_image_producer.blit_onto(screen, 17, 357);
            self.redraw_chatbox = false;
        }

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

        let hint_target: Option<(i32, i32)> = if world.hint_icon_type != 0 && self.tick % 20 < 10 {
            match world.hint_icon_type {
                1 => world
                    .npcs
                    .get(world.hint_icon_npc_id as usize)
                    .and_then(|n| n.as_ref())
                    .map(|npc| (npc.x / 32 - local_x / 32, npc.y / 32 - local_y / 32)),
                2 => {
                    let base_x = (world.region_x - 6) * 8 - self.scene_offset;
                    let base_y = (world.region_y - 6) * 8 - self.scene_offset;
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

        let destination_target = (world.destination_x != 0).then(|| {
            (
                world.destination_x * 4 + 2 - local_x / 32,
                world.destination_y * 4 + 2 - local_y / 32,
            )
        });

        self.assets.minimap.update_image_producer(
            self.camera.camera_horizontal_rotation,
            local_x,
            local_y,
            &nearby_players,
            &nearby_npcs,
            &world.ground_items[world.plane as usize],
            hint_target,
            destination_target,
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
        self.scroll_hold_ticks = 0;
    }

    pub fn palette_brightness(&self) -> f32 {
        self.assets.rasterizer.palette_brightness
    }

    pub fn viewport_triangles(&self) -> &[crate::gfx::GpuVertex] {
        &self.gpu_triangle_buffer
    }

    pub fn texel_textures(&mut self) -> Vec<(usize, Vec<i32>, usize)> {
        std::mem::take(&mut self.gpu_texture_snapshot)
    }

    fn texel_textures_snapshot(&mut self) -> Vec<(usize, Vec<i32>, usize)> {
        let mut changed = Vec::new();
        for id in 0..50 {
            let generation = self.assets.rasterizer.texture_generation(id);
            if generation == self.gpu_texture_generation[id] {
                continue;
            }
            self.gpu_texture_generation[id] = generation;
            if let Some((texels, size)) = self.assets.rasterizer.texel_rgba(id) {
                changed.push((id, texels.to_vec(), size));
            }
        }
        changed
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_3d_screen_overlay(
        &mut self,
        screen: &mut DrawingArea,
        world: &mut World,
        cursor_x: i32,
        cursor_y: i32,
        player_rights: i32,
        fps: i32,
    ) {
        self.draw_split_private_chat(screen, world);

        if self.cross_type == 1 {
            let sprite = self.assets.crosses.get(self.cross_index as usize / 100);
            if let Some(sprite) = sprite {
                sprite.draw_image(screen, self.cross_x - 8 - 4, self.cross_y - 8 - 4);
            }
        }
        if self.cross_type == 2 {
            let sprite = self.assets.crosses.get(4 + self.cross_index as usize / 100);
            if let Some(sprite) = sprite {
                sprite.draw_image(screen, self.cross_x - 8 - 4, self.cross_y - 8 - 4);
            }
        }

        let local_player_head_model = world.local_player().get_head_model(
            &self.assets.identity_kits,
            &self.assets.item_definition_index,
            &self.assets.entity_definition_index,
            &self.assets.var_bits,
            &world.interface_settings,
        );
        if self.walkable_interface_id.is_some() || self.open_interface_id.is_some() {
            self.assets.rasterizer.set_default_bounds(screen);
        }
        if let Some(id) = self.walkable_interface_id {
            animate_interface(
                world,
                &self.assets.animation_sequences,
                self.animation_time_passed,
                id,
                &self.assets.var_bits,
                &self.assets.item_definition_index,
            );
            self.update_content_type_widgets(world, id as i32);
            if let Some(root) = world.rs_interfaces.get(id) {
                let ctx = InterfaceScriptContext {
                    world: &*world,
                    var_bits: &self.assets.var_bits,
                    at_inventory: (
                        self.at_inventory_interface_type,
                        self.at_inventory_interface,
                        self.at_inventory_index,
                    ),
                    hovered_viewport_id: self.hovered_widget_viewport_id,
                    hovered_tab_id: self.hovered_widget_tab_id,
                    item_selected: self.item_selected,
                    last_item_selected_slot: self.last_item_selected_slot,
                    last_item_selected_interface: self.last_item_selected_interface,
                    active_interface_type: self.active_interface_type,
                    move_item_interface_id: self.move_item_interface_id,
                    move_item_slot_start: self.move_item_slot_start,
                    cursor_x,
                    cursor_y,
                    last_mouse_x: self.last_mouse_x,
                    last_mouse_y: self.last_mouse_y,
                    drag_ticks: self.drag_start_instant.elapsed().as_millis() as i64 / 20,
                    hovered_chatbox_id: self.hovered_widget_chatbox_id,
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
                    self.character_preview_model.as_ref(),
                    &self.rs_interface_model_cache,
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
            self.update_content_type_widgets(world, id as i32);
            if let Some(root) = world.rs_interfaces.get(id) {
                let ctx = InterfaceScriptContext {
                    world: &*world,
                    var_bits: &self.assets.var_bits,
                    at_inventory: (
                        self.at_inventory_interface_type,
                        self.at_inventory_interface,
                        self.at_inventory_index,
                    ),
                    hovered_viewport_id: self.hovered_widget_viewport_id,
                    hovered_tab_id: self.hovered_widget_tab_id,
                    item_selected: self.item_selected,
                    last_item_selected_slot: self.last_item_selected_slot,
                    last_item_selected_interface: self.last_item_selected_interface,
                    active_interface_type: self.active_interface_type,
                    move_item_interface_id: self.move_item_interface_id,
                    move_item_slot_start: self.move_item_slot_start,
                    cursor_x,
                    cursor_y,
                    last_mouse_x: self.last_mouse_x,
                    last_mouse_y: self.last_mouse_y,
                    drag_ticks: self.drag_start_instant.elapsed().as_millis() as i64 / 20,
                    hovered_chatbox_id: self.hovered_widget_chatbox_id,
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
                    self.character_preview_model.as_ref(),
                    &self.rs_interface_model_cache,
                    &ctx,
                    root,
                    0,
                    4,
                    4,
                );
            }
        }

        world.check_tutorial_island();

        if !self.menu.open {
            let pending_scrolls = self.process_right_click(world, cursor_x, cursor_y, player_rights);
            self.apply_pending_scrolls(world, pending_scrolls);
            self.draw_tooltip(screen);
        } else if self.menu.screen_area == 0 {
            self.draw_menu(screen, cursor_x, cursor_y);
        }

        if world.multi_combat_zone {
            if let Some(sprite) = self.assets.head_icons.get(1).and_then(|s| s.as_ref()) {
                sprite.draw_image(screen, 472, 296);
            }
        }

        // memory uses the real process working-set size instead of JVM heap stats.
        if world.display_fps_and_memory {
            let x = 507;
            let mut y = 20;
            let colour = if fps < 15 { 0xff0000 } else { 0xffff00 };
            self.font_plain
                .draw_text_left(screen, &format!("Fps:{fps}"), x, y, colour);
            y += 15;
            let memory = crate::bench::working_set_kb();
            let colour = if memory > 0x2000000 && self.assets.rasterizer.low_memory {
                0xff0000
            } else {
                0xffff00
            };
            self.font_plain
                .draw_text_left(screen, &format!("Mem:{memory}k"), x, y, colour);
        }

        if world.system_update_time != 0 {
            let mut seconds = world.system_update_time / 50;
            let minutes = seconds / 60;
            seconds %= 60;
            let text = if seconds < 10 {
                format!("System update in: {minutes}:0{seconds}")
            } else {
                format!("System update in: {minutes}:{seconds}")
            };
            self.font_plain.draw_text(screen, &text, 4, 329, 0xffff00);
        }
    }

    fn calculate_entity_screen_position(
        &self,
        world: &World,
        x: i32,
        y: i32,
        height: i32,
    ) -> Option<(i32, i32)> {
        let region = self.region.as_ref()?;
        crate::camera::calculate_screen_position(
            world.plane,
            x,
            height,
            y,
            self.camera.camera_position_x,
            self.camera.camera_position_y,
            self.camera.camera_position_z,
            self.camera.camera_vertical_rotation,
            self.camera.camera_horizontal_rotation,
            self.assets.rasterizer.centre_x,
            self.assets.rasterizer.centre_y,
            &self.assets.rasterizer.sine,
            &self.assets.rasterizer.cosine,
            &region.render_rule_flags,
            &region.vertex_heights,
        )
    }

    fn update_entities(&mut self, world: &World) {
        enum Target<'a> {
            Player(&'a Player),
            Npc(&'a Npc),
        }

        struct OverheadMessage {
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            colour: i32,
            effect: i32,
            cycle: i32,
            message: String,
        }
        let mut overheads: Vec<OverheadMessage> = Vec::new();

        let total = world.local_player_count as i32 + world.npc_count as i32;
        for entity in -1..total {
            let is_player = entity < world.local_player_count as i32;
            let target = if is_player {
                let id = if entity == -1 {
                    LOCAL_PLAYER_ID
                } else {
                    world.local_players[entity as usize] as usize
                };
                let Some(player) = world.players[id].as_ref() else {
                    continue;
                };
                Target::Player(player)
            } else {
                let id = world.npc_ids[(entity - world.local_player_count as i32) as usize] as usize;
                let Some(npc) = world.npcs[id].as_ref() else {
                    continue;
                };
                Target::Npc(npc)
            };
            let (entity_ref, visible): (&Entity, bool) = match &target {
                Target::Player(p) => (p, p.is_visible()),
                Target::Npc(n) => (n, n.is_visible()),
            };
            if !visible {
                continue;
            }

            let npc_definition = if let Target::Npc(npc) = &target {
                let Some(definition_id) = npc.npc_definition else {
                    continue;
                };
                let definition = self
                    .assets
                    .entity_definition_index
                    .get_definition(definition_id);
                if definition.children_ids.is_some()
                    && definition
                        .get_child_definition(
                            &self.assets.entity_definition_index,
                            &self.assets.var_bits,
                            &world.interface_settings,
                        )
                        .is_none()
                {
                    continue;
                }
                Some(definition)
            } else {
                None
            };

            if is_player {
                let player = match &target {
                    Target::Player(p) => p,
                    Target::Npc(_) => unreachable!(),
                };
                let mut height = 30;
                if player.head_icon != 0 {
                    if let Some((sx, sy)) =
                        self.calculate_entity_screen_position(world, player.x, player.y, player.height + 15)
                    {
                        for icon in 0..8 {
                            if player.head_icon & (1 << icon) != 0 {
                                if let Some(sprite) =
                                    self.assets.head_icons.get(icon).and_then(|s| s.as_ref())
                                {
                                    sprite.draw_image(&mut self.viewport, sx - 12, sy - height);
                                }
                                height -= 25;
                            }
                        }
                    }
                }
                if entity >= 0
                    && world.hint_icon_type == 10
                    && world.hint_icon_player_id == world.local_players[entity as usize]
                {
                    if let Some((sx, sy)) =
                        self.calculate_entity_screen_position(world, player.x, player.y, player.height + 15)
                    {
                        if let Some(sprite) = self.assets.head_icons.get(7).and_then(|s| s.as_ref()) {
                            sprite.draw_image(&mut self.viewport, sx - 12, sy - height);
                        }
                    }
                }
            } else {
                let npc = match &target {
                    Target::Npc(n) => n,
                    Target::Player(_) => unreachable!(),
                };
                let definition = npc_definition.as_ref().unwrap();
                if definition.head_icon >= 0
                    && (definition.head_icon as usize) < self.assets.head_icons.len()
                {
                    if let Some((sx, sy)) =
                        self.calculate_entity_screen_position(world, npc.x, npc.y, npc.height + 15)
                    {
                        if let Some(sprite) = self
                            .assets
                            .head_icons
                            .get(definition.head_icon as usize)
                            .and_then(|s| s.as_ref())
                        {
                            sprite.draw_image(&mut self.viewport, sx - 12, sy - 30);
                        }
                    }
                }
                let npc_id = world.npc_ids[(entity - world.local_player_count as i32) as usize];
                if world.hint_icon_type == 1 && world.hint_icon_npc_id == npc_id && self.tick % 20 < 10
                {
                    if let Some((sx, sy)) =
                        self.calculate_entity_screen_position(world, npc.x, npc.y, npc.height + 15)
                    {
                        if let Some(sprite) = self.assets.head_icons.get(2).and_then(|s| s.as_ref()) {
                            sprite.draw_image(&mut self.viewport, sx - 12, sy - 28);
                        }
                    }
                }
            }

            if let Some(message) = &entity_ref.overhead_text_message {
                let show = match &target {
                    Target::Npc(_) => true,
                    Target::Player(p) => {
                        self.public_chat_mode == 0
                            || self.public_chat_mode == 3
                            || (self.public_chat_mode == 1
                                && p.name
                                    .as_deref()
                                    .is_some_and(|n| self.is_friend_or_self(world, n)))
                    }
                };
                if show {
                    if let Some((sx, sy)) = self.calculate_entity_screen_position(
                        world,
                        entity_ref.x,
                        entity_ref.y,
                        entity_ref.height,
                    ) {
                        if overheads.len() < 50 {
                            let mut width = self.font_bold.get_text_width(message) / 2;
                            let mut height = self.font_bold.font_height;
                            let mut y = sy;
                            // Java applies these chatEffect tweaks after an off-by-one slot-index increment; applied to the right slot here instead.
                            if self.chat_effects_disabled == 0 && (1..=3).contains(&entity_ref.chat_effect)
                            {
                                height += 10;
                                y += 5;
                            }
                            if self.chat_effects_disabled == 0 && entity_ref.chat_effect == 4 {
                                width = 60;
                            }
                            if self.chat_effects_disabled == 0 && entity_ref.chat_effect == 5 {
                                height += 5;
                            }
                            overheads.push(OverheadMessage {
                                x: sx,
                                y,
                                width,
                                height,
                                colour: entity_ref.chat_colour,
                                effect: entity_ref.chat_effect,
                                cycle: entity_ref.text_cycle,
                                message: message.clone(),
                            });
                        }
                    }
                }
            }

            if entity_ref.loop_cycle_status > self.tick {
                if let Some((sx, sy)) =
                    self.calculate_entity_screen_position(world, entity_ref.x, entity_ref.y, entity_ref.height + 15)
                {
                    let mut percentage = (entity_ref.current_health * 30) / entity_ref.max_health.max(1);
                    if percentage > 30 {
                        percentage = 30;
                    }
                    self.viewport
                        .draw_filled_rectangle(sx - 15, sy - 3, percentage, 5, 0x00FF00);
                    self.viewport.draw_filled_rectangle(
                        (sx - 15) + percentage,
                        sy - 3,
                        30 - percentage,
                        5,
                        0xFF0000,
                    );
                }
            }
            for hit in 0..4 {
                if entity_ref.hits_loop_cycle[hit] > self.tick {
                    if let Some((mut sx, mut sy)) = self.calculate_entity_screen_position(
                        world,
                        entity_ref.x,
                        entity_ref.y,
                        entity_ref.height / 2,
                    ) {
                        if hit == 1 {
                            sy -= 20;
                        }
                        if hit == 2 {
                            sx -= 15;
                            sy -= 10;
                        }
                        if hit == 3 {
                            sx += 15;
                            sy -= 10;
                        }
                        if let Some(sprite) = self
                            .assets
                            .hit_mark_image
                            .get(entity_ref.hit_mark_types[hit] as usize)
                            .and_then(|s| s.as_ref())
                        {
                            sprite.draw_image(&mut self.viewport, sx - 12, sy - 12);
                        }
                        let text = entity_ref.hit_array[hit].to_string();
                        self.font_small
                            .draw_centred_text(&mut self.viewport, &text, sx, sy + 4, 0);
                        self.font_small.draw_centred_text(
                            &mut self.viewport,
                            &text,
                            sx - 1,
                            sy + 3,
                            0xFFFFFF,
                        );
                    }
                }
            }
        }

        for (m, msg) in overheads.iter().enumerate() {
            let mut y = msg.y;
            let mut shifted = true;
            while shifted {
                shifted = false;
                for other in &overheads[..m] {
                    if y + 2 > other.y - other.height
                        && y - msg.height < other.y + 2
                        && msg.x - msg.width < other.x + other.width
                        && msg.x + msg.width > other.x - other.width
                        && other.y - other.height < y
                    {
                        y = other.y - other.height;
                        shifted = true;
                    }
                }
            }
            let x = msg.x;
            if self.chat_effects_disabled == 0 {
                let mut colour = 0xFFFF00;
                if msg.colour < 6 {
                    colour = SPOKEN_TEXT_COLOURS[msg.colour as usize];
                }
                if msg.colour == 6 {
                    colour = if self.tick % 20 >= 10 {
                        0xFFFF00
                    } else {
                        0xFF0000
                    };
                }
                if msg.colour == 7 {
                    colour = if self.tick % 20 >= 10 {
                        0x00FFFF
                    } else {
                        0x0000FF
                    };
                }
                if msg.colour == 8 {
                    colour = if self.tick % 20 >= 10 {
                        0x80FF80
                    } else {
                        0x00B000
                    };
                }
                if msg.colour == 9 {
                    let cycle = 150 - msg.cycle;
                    if cycle < 50 {
                        colour = 0xFF0000 + 0x000500 * cycle;
                    } else if cycle < 100 {
                        colour = 0xFFFF00 - 0x050000 * (cycle - 50);
                    } else if cycle < 150 {
                        colour = 0x00FF00 + 0x000005 * (cycle - 100);
                    }
                }
                if msg.colour == 10 {
                    let cycle = 150 - msg.cycle;
                    if cycle < 50 {
                        colour = 0xFF0000 + 5 * cycle;
                    } else if cycle < 100 {
                        colour = 0xFFFF00 - 0x050000 * (cycle - 50);
                    } else if cycle < 150 {
                        colour = (0x0000FF + 0x050000 * (cycle - 100)) - 5 * (cycle - 100);
                    }
                }
                if msg.colour == 11 {
                    let cycle = 150 - msg.cycle;
                    if cycle < 50 {
                        colour = 0xFFFFFF - 0x050005 * cycle;
                    } else if cycle < 100 {
                        colour = 0x00FF00 + 0x050005 * (cycle - 50);
                    } else if cycle < 150 {
                        colour = 0xFFFFFF - 0x050000 * (cycle - 100);
                    }
                }
                match msg.effect {
                    0 => {
                        self.font_bold
                            .draw_centred_text(&mut self.viewport, &msg.message, x, y + 1, 0);
                        self.font_bold
                            .draw_centred_text(&mut self.viewport, &msg.message, x, y, colour);
                    }
                    1 => {
                        self.font_bold.draw_vertical_sine_wave_text(
                            &mut self.viewport,
                            &msg.message,
                            x,
                            y + 1,
                            0,
                            self.render_count,
                        );
                        self.font_bold.draw_vertical_sine_wave_text(
                            &mut self.viewport,
                            &msg.message,
                            x,
                            y,
                            colour,
                            self.render_count,
                        );
                    }
                    2 => {
                        self.font_bold.draw_vertical_horizontal_sine_wave_text(
                            &mut self.viewport,
                            &msg.message,
                            x,
                            y + 1,
                            0,
                            self.render_count,
                        );
                        self.font_bold.draw_vertical_horizontal_sine_wave_text(
                            &mut self.viewport,
                            &msg.message,
                            x,
                            y,
                            colour,
                            self.render_count,
                        );
                    }
                    3 => {
                        self.font_bold.draw_shaking_text(
                            &mut self.viewport,
                            &msg.message,
                            x,
                            y + 1,
                            0,
                            150 - msg.cycle,
                            self.render_count,
                        );
                        self.font_bold.draw_shaking_text(
                            &mut self.viewport,
                            &msg.message,
                            x,
                            y,
                            colour,
                            150 - msg.cycle,
                            self.render_count,
                        );
                    }
                    4 => {
                        let width = self.font_bold.get_text_width(&msg.message);
                        let offset_x = ((150 - msg.cycle) * (width + 100)) / 150;
                        self.viewport.set_drawing_area(334, x - 50, x + 50, 0);
                        self.font_bold.draw_text(
                            &mut self.viewport,
                            &msg.message,
                            (x + 50) - offset_x,
                            y + 1,
                            0,
                        );
                        self.font_bold.draw_text(
                            &mut self.viewport,
                            &msg.message,
                            (x + 50) - offset_x,
                            y,
                            colour,
                        );
                        self.viewport.default_drawing_area_size();
                    }
                    5 => {
                        let cycle = 150 - msg.cycle;
                        let mut offset_y = 0;
                        if cycle < 25 {
                            offset_y = cycle - 25;
                        } else if cycle > 125 {
                            offset_y = cycle - 125;
                        }
                        self.viewport.set_drawing_area(
                            y + 5,
                            0,
                            512,
                            y - self.font_bold.font_height - 1,
                        );
                        self.font_bold.draw_centred_text(
                            &mut self.viewport,
                            &msg.message,
                            x,
                            y + 1 + offset_y,
                            0,
                        );
                        self.font_bold.draw_centred_text(
                            &mut self.viewport,
                            &msg.message,
                            x,
                            y + offset_y,
                            colour,
                        );
                        self.viewport.default_drawing_area_size();
                    }
                    _ => {}
                }
            } else {
                self.font_bold
                    .draw_centred_text(&mut self.viewport, &msg.message, x, y + 1, 0);
                self.font_bold
                    .draw_centred_text(&mut self.viewport, &msg.message, x, y, 0xFFFF00);
            }
        }
    }

    fn draw_head_icon(&mut self, world: &World) {
        if world.hint_icon_type != 2 {
            return;
        }
        let Some(region) = &self.region else { return };
        let base_x = (world.region_x - 6) * 8 - self.scene_offset;
        let base_y = (world.region_y - 6) * 8 - self.scene_offset;
        let x = ((world.hint_icon_x - base_x) << 7) + world.hint_icon_draw_tile_x;
        let y = ((world.hint_icon_y - base_y) << 7) + world.hint_icon_draw_tile_y;
        let projected = crate::camera::calculate_screen_position(
            world.plane,
            x,
            world.hint_icon_draw_height * 2,
            y,
            self.camera.camera_position_x,
            self.camera.camera_position_y,
            self.camera.camera_position_z,
            self.camera.camera_vertical_rotation,
            self.camera.camera_horizontal_rotation,
            self.assets.rasterizer.centre_x,
            self.assets.rasterizer.centre_y,
            &self.assets.rasterizer.sine,
            &self.assets.rasterizer.cosine,
            &region.render_rule_flags,
            &region.vertex_heights,
        );
        if let Some((sprite_draw_x, sprite_draw_y)) = projected {
            if self.tick % 20 < 10 {
                if let Some(sprite) = self.assets.head_icons.get(2).and_then(|s| s.as_ref()) {
                    sprite.draw_image(&mut self.viewport, sprite_draw_x - 12, sprite_draw_y - 28);
                }
            }
        }
    }

    // Inert by default since split_private_chat is always 0.
    fn draw_split_private_chat(&mut self, screen: &mut DrawingArea, world: &World) {
        if self.split_private_chat == 0 {
            return;
        }
        let mut updating: i32 = if world.system_update_time != 0 { 1 } else { 0 };
        for message in self.chat_messages.clone().iter() {
            let mut chat_name = message.name.clone();
            let mut player_rights = 0;
            if let Some(name) = &chat_name {
                if let Some(stripped) = name.strip_prefix("@cr1@") {
                    chat_name = Some(stripped.to_string());
                    player_rights = 1;
                } else if let Some(stripped) = name.strip_prefix("@cr2@") {
                    chat_name = Some(stripped.to_string());
                    player_rights = 2;
                }
            }
            let is_shown_recipient = chat_name
                .as_deref()
                .is_some_and(|n| self.is_friend_or_self(world, n));
            if (message.type_ == 3 || message.type_ == 7)
                && (message.type_ == 7
                    || self.private_chat_mode == 0
                    || (self.private_chat_mode == 1 && is_shown_recipient))
            {
                let y = 329 - updating * 13;
                let mut x = 4;
                let name = chat_name.clone().unwrap_or_default();
                self.font_plain.draw_text(screen, "From", x, y, 0);
                self.font_plain
                    .draw_text(screen, "From", x, y - 1, 0x00ffff);
                x += self.font_plain.get_text_displayed_width("From ");
                if player_rights == 1 {
                    if let Some(icon) = self.assets.mod_icons.first() {
                        icon.draw(screen, x, y - 12);
                    }
                    x += 14;
                }
                if player_rights == 2 {
                    if let Some(icon) = self.assets.mod_icons.get(1) {
                        icon.draw(screen, x, y - 12);
                    }
                    x += 14;
                }
                let line = format!("{name}: {}", message.text);
                self.font_plain.draw_text(screen, &line, x, y, 0);
                self.font_plain.draw_text(screen, &line, x, y - 1, 0x00ffff);
                updating += 1;
                if updating >= 5 {
                    return;
                }
            }
            if message.type_ == 5 && self.private_chat_mode < 2 {
                let y = 329 - updating * 13;
                self.font_plain.draw_text(screen, &message.text, 4, y, 0);
                self.font_plain
                    .draw_text(screen, &message.text, 4, y - 1, 0x00ffff);
                updating += 1;
                if updating >= 5 {
                    return;
                }
            }
            if message.type_ == 6 && self.private_chat_mode < 2 {
                let y = 329 - updating * 13;
                let name = chat_name.clone().unwrap_or_default();
                let line = format!("To {name}: {}", message.text);
                self.font_plain.draw_text(screen, &line, 4, y, 0);
                self.font_plain.draw_text(screen, &line, 4, y - 1, 0x00ffff);
                updating += 1;
                if updating >= 5 {
                    return;
                }
            }
        }
    }

    fn draw_tooltip(&mut self, screen: &mut DrawingArea) {
        if self.menu.row_count() < 2 && !self.item_selected && !self.spell_selected {
            return;
        }
        let mut text = if self.item_selected && self.menu.row_count() < 2 {
            format!("Use {} with...", self.selected_item_name)
        } else if self.spell_selected && self.menu.row_count() < 2 {
            format!("{}...", self.spell_tooltip)
        } else {
            self.menu.action_name[self.menu.row_count() - 1].clone()
        };
        if self.menu.row_count() > 2 {
            text = format!("{text}@whi@ / {} more options", self.menu.row_count() - 2);
        }
        let tick = self.tick;
        self.font_bold
            .draw_alpha_text_with_shadow(screen, &text, 4, 15, 0xffffff, tick / 1000);
    }

    fn draw_menu(&mut self, screen: &mut DrawingArea, cursor_x: i32, cursor_y: i32) {
        draw_menu_into(&self.menu, &mut self.font_bold, screen, cursor_x, cursor_y);
    }

    fn animate_texture(&mut self, texture_id: i32) {
        if self.assets.rasterizer.low_memory {
            return;
        }
        if self.animation_time_passed == 0 {
            return;
        }
        for id in [17usize, 24, 34] {
            if self.assets.rasterizer.texture_last_used[id] < texture_id {
                continue;
            }
            let Some(image) = self.assets.rasterizer.texture_images[id].as_mut() else {
                continue;
            };
            let area = image.width * image.height - 1;
            let difference = image.width * self.animation_time_passed * 2;
            let mut shifted = vec![0i8; (area + 1) as usize];
            for (pixel, slot) in shifted.iter_mut().enumerate() {
                let source = (pixel as i32 - difference) & area;
                *slot = image.pixels[source as usize];
            }
            image.pixels = shifted;
            self.assets.rasterizer.reset_texture(id);
        }
    }

    fn process_right_click(
        &mut self,
        world: &World,
        cursor_x: i32,
        cursor_y: i32,
        player_rights: i32,
    ) -> Vec<PendingScroll> {
        if self.active_interface_type != 0 {
            return Vec::new();
        }
        let mut pending_scrolls = Vec::new();
        self.menu.reset();
        self.build_split_private_chat_menu(world, cursor_x, cursor_y, player_rights);
        self.hovered_widget_id = 0;
        if cursor_x > 4 && cursor_y > 4 && cursor_x < 516 && cursor_y < 338 {
            if let Some(id) = self.open_interface_id {
                self.build_interface_menu(
                    world,
                    4,
                    id as i32,
                    cursor_x,
                    4,
                    cursor_y,
                    0,
                    &mut pending_scrolls,
                );
            } else {
                self.build_3d_screen_menu(world, cursor_x, cursor_y);
            }
        }
        self.hovered_widget_viewport_id = self.hovered_widget_id;
        self.hovered_widget_id = 0;
        if cursor_x > 553 && cursor_y > 205 && cursor_x < 743 && cursor_y < 466 {
            let interface_id = self.inventory_overlay_interface_id.or(self
                .tab_interface_ids
                .get(self.current_tab_id as usize)
                .and_then(|&id| (id != -1).then_some(id as usize)));
            if let Some(id) = interface_id {
                self.build_interface_menu(
                    world,
                    553,
                    id as i32,
                    cursor_x,
                    205,
                    cursor_y,
                    0,
                    &mut pending_scrolls,
                );
            }
        }
        if self.hovered_widget_id != self.hovered_widget_tab_id {
            self.redraw_tab = true;
            self.hovered_widget_tab_id = self.hovered_widget_id;
        }
        self.hovered_widget_id = 0;
        if cursor_x > 17 && cursor_y > 357 && cursor_x < 496 && cursor_y < 453 {
            if let Some(id) = self.chatbox_interface_id {
                self.build_interface_menu(
                    world,
                    17,
                    id as i32,
                    cursor_x,
                    357,
                    cursor_y,
                    0,
                    &mut pending_scrolls,
                );
            } else if cursor_y < 434 && cursor_x < 426 {
                self.build_chatbox_menu(world, cursor_y - 357, player_rights);
            }
        }
        if self.chatbox_interface_id.is_some()
            && self.hovered_widget_id != self.hovered_widget_chatbox_id
        {
            self.redraw_chatbox = true;
            self.hovered_widget_chatbox_id = self.hovered_widget_id;
        }
        self.menu.sort();
        pending_scrolls
    }

    // Applies the scroll_interface calls build_interface_menu queued (see PendingScroll), now that a real &mut World is available again.
    fn apply_pending_scrolls(&mut self, world: &mut World, pending_scrolls: Vec<PendingScroll>) {
        for scroll in pending_scrolls {
            let Some(mut scroll_position) = world
                .rs_interfaces
                .get(scroll.interface_id)
                .map(|i| i.scroll_position)
            else {
                continue;
            };
            self.scroll_interface(
                scroll.i,
                scroll.j,
                scroll.k,
                scroll.l,
                &mut scroll_position,
                scroll.i1,
                true,
                scroll.j1,
            );
            if let Some(rs_interface) = world.rs_interfaces.get_mut(scroll.interface_id) {
                rs_interface.scroll_position = scroll_position;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_interface_menu(
        &mut self,
        world: &World,
        i: i32,
        interface_id: i32,
        k: i32,
        l: i32,
        i1: i32,
        j1: i32,
        pending_scrolls: &mut Vec<PendingScroll>,
    ) {
        let Some(rs_interface) = world.rs_interfaces.get(interface_id as usize) else {
            return;
        };
        if rs_interface.type_ != 0 || rs_interface.children.is_empty() || rs_interface.hover_only {
            return;
        }
        if k < i || i1 < l || k > i + rs_interface.width || i1 > l + rs_interface.height {
            return;
        }
        for child in 0..rs_interface.children.len() {
            let mut i2 = rs_interface.child_x[child] + i;
            let mut j2 = (rs_interface.child_y[child] + l) - j1;
            let child_id = rs_interface.children[child];
            let Some(child_interface) = world.rs_interfaces.get(child_id as usize) else {
                continue;
            };
            i2 += child_interface.x;
            j2 += child_interface.y;
            let inside = k >= i2
                && i1 >= j2
                && k < i2 + child_interface.width
                && i1 < j2 + child_interface.height;
            if (child_interface.hovered_popup >= 0 || child_interface.colour_default_hover != 0)
                && inside
            {
                self.hovered_widget_id = if child_interface.hovered_popup >= 0 {
                    child_interface.hovered_popup
                } else {
                    child_interface.id
                };
            }
            if child_interface.type_ == 0 {
                // draw_interface only clamps a local copy (never writes back to world.rs_interfaces), so the clamp is re-applied here to match what was drawn.
                let mut scroll_position = child_interface.scroll_position;
                if scroll_position > child_interface.scroll_max - child_interface.height {
                    scroll_position = child_interface.scroll_max - child_interface.height;
                }
                if scroll_position < 0 {
                    scroll_position = 0;
                }
                self.build_interface_menu(
                    world,
                    i2,
                    child_id,
                    k,
                    j2,
                    i1,
                    scroll_position,
                    pending_scrolls,
                );
                if child_interface.scroll_max > child_interface.height {
                    pending_scrolls.push(PendingScroll {
                        interface_id: child_id as usize,
                        i: i2 + child_interface.width,
                        j: child_interface.height,
                        k,
                        l: i1,
                        i1: j2,
                        j1: child_interface.scroll_max,
                    });
                }
            } else {
                if child_interface.action_type == 1 && inside {
                    let mut handled = false;
                    if child_interface.content_type != 0 {
                        handled = self.build_friends_list_menu(child_interface, world);
                    }
                    if !handled {
                        let tooltip = child_interface.tooltip.clone().unwrap_or_default();
                        self.menu.push(
                            &format!("{tooltip}, {}", child_interface.id),
                            315,
                            0,
                            0,
                            child_interface.id,
                        );
                    }
                }
                if child_interface.action_type == 2 && !self.spell_selected && inside {
                    let full_action_name = child_interface
                        .selected_action_name
                        .clone()
                        .unwrap_or_default();
                    let action_name = full_action_name.split(' ').next().unwrap_or("");
                    let spell_name = child_interface.spell_name.clone().unwrap_or_default();
                    self.menu.push(
                        &format!("{action_name} @gre@{spell_name}"),
                        626,
                        0,
                        0,
                        child_interface.id,
                    );
                }
                if child_interface.action_type == 3 && inside {
                    self.menu.push("Close", 200, 0, 0, child_interface.id);
                }
                if child_interface.action_type == 4 && inside {
                    let tooltip = child_interface.tooltip.clone().unwrap_or_default();
                    self.menu.push(
                        &format!("{tooltip}, {}", child_interface.id),
                        169,
                        0,
                        0,
                        child_interface.id,
                    );
                }
                if child_interface.action_type == 5 && inside {
                    let tooltip = child_interface.tooltip.clone().unwrap_or_default();
                    self.menu.push(
                        &format!("{tooltip}, {}", child_interface.id),
                        646,
                        0,
                        0,
                        child_interface.id,
                    );
                }
                if child_interface.action_type == 6 && !self.continued_dialogue && inside {
                    let tooltip = child_interface.tooltip.clone().unwrap_or_default();
                    self.menu.push(
                        &format!("{tooltip}, {}", child_interface.id),
                        679,
                        0,
                        0,
                        child_interface.id,
                    );
                }
                if child_interface.type_ == 2 {
                    let mut slot = 0usize;
                    for row in 0..child_interface.height {
                        for column in 0..child_interface.width {
                            let mut j3 = i2
                                + column * (32 + child_interface.inventory_sprite_padding_column);
                            let mut k3 =
                                j2 + row * (32 + child_interface.inventory_sprite_padding_row);
                            if slot < 20 {
                                j3 += child_interface.sprites_x.get(slot).copied().unwrap_or(0);
                                k3 += child_interface.sprites_y.get(slot).copied().unwrap_or(0);
                            }
                            if k >= j3 && i1 >= k3 && k < j3 + 32 && i1 < k3 + 32 {
                                self.move_item_slot_end = slot as i32;
                                self.last_active_inventory_interface = child_interface.id;
                                self.push_inventory_slot_actions(child_interface, slot);
                            }
                            slot += 1;
                        }
                    }
                }
            }
        }
    }

    fn push_inventory_slot_actions(&mut self, child_interface: &RSInterface, slot: usize) {
        let Some(&item_id_plus_1) = child_interface.inventory_item_id.get(slot) else {
            return;
        };
        if item_id_plus_1 <= 0 {
            return;
        }
        let item_def = self
            .assets
            .item_definition_index
            .get_definition(item_id_plus_1 - 1);
        let item_name = item_def.name.clone().unwrap_or_default();
        if self.item_selected && child_interface.inventory {
            if child_interface.id != self.last_item_selected_interface
                || slot as i32 != self.last_item_selected_slot
            {
                self.menu.push(
                    &format!("Use {} with @lre@{item_name}", self.selected_item_name),
                    870,
                    item_id_plus_1 - 1,
                    slot as i32,
                    child_interface.id,
                );
            }
            return;
        }
        if self.spell_selected && child_interface.inventory {
            if self.spell_usable_on & 0x10 == 16 {
                self.menu.push(
                    &format!("{} @lre@{item_name}", self.spell_tooltip),
                    543,
                    item_id_plus_1 - 1,
                    slot as i32,
                    child_interface.id,
                );
            }
            return;
        }
        if child_interface.inventory {
            for l3 in (3..=4).rev() {
                let action = item_def.actions.as_ref().and_then(|a| a[l3].clone());
                if let Some(action) = action {
                    let id = if l3 == 3 { 493 } else { 847 };
                    self.menu.push(
                        &format!("{action} @lre@{item_name}"),
                        id,
                        item_id_plus_1 - 1,
                        slot as i32,
                        child_interface.id,
                    );
                } else if l3 == 4 {
                    self.menu.push(
                        &format!("Drop @lre@{item_name}"),
                        847,
                        item_id_plus_1 - 1,
                        slot as i32,
                        child_interface.id,
                    );
                }
            }
        }
        if child_interface.usable_item_interface {
            self.menu.push(
                &format!("Use @lre@{item_name}"),
                447,
                item_id_plus_1 - 1,
                slot as i32,
                child_interface.id,
            );
        }
        if child_interface.inventory {
            for i4 in (0..=2).rev() {
                let action = item_def.actions.as_ref().and_then(|a| a[i4].clone());
                if let Some(action) = action {
                    let id = match i4 {
                        0 => 74,
                        1 => 454,
                        _ => 539,
                    };
                    self.menu.push(
                        &format!("{action} @lre@{item_name}"),
                        id,
                        item_id_plus_1 - 1,
                        slot as i32,
                        child_interface.id,
                    );
                }
            }
        }
        for j4 in (0..=4).rev() {
            if let Some(action) = child_interface.actions.get(j4).and_then(|a| a.clone()) {
                let id = match j4 {
                    0 => 632,
                    1 => 78,
                    2 => 867,
                    3 => 431,
                    _ => 53,
                };
                self.menu.push(
                    &format!("{action} @lre@{item_name}"),
                    id,
                    item_id_plus_1 - 1,
                    slot as i32,
                    child_interface.id,
                );
            }
        }
        self.menu.push(
            &format!(
                "Examine @lre@{item_name} @gre@(@whi@{}@gre@)",
                item_id_plus_1 - 1
            ),
            1125,
            item_id_plus_1 - 1,
            slot as i32,
            child_interface.id,
        );
    }

    fn build_friends_list_menu(&mut self, rs_interface: &RSInterface, world: &World) -> bool {
        let mut type_ = rs_interface.content_type;
        if (1..=200).contains(&type_) || (701..=900).contains(&type_) {
            if type_ >= 801 {
                type_ -= 701;
            } else if type_ >= 701 {
                type_ -= 601;
            } else if type_ >= 101 {
                type_ -= 101;
            } else {
                type_ -= 1;
            }
            let name = world
                .friends
                .get(type_ as usize)
                .map(|&(hash, _)| format_name(&long_to_name(hash)))
                .unwrap_or_default();
            self.menu.push(&format!("Remove @whi@{name}"), 792, 0, 0, 0);
            self.menu
                .push(&format!("Message @whi@{name}"), 639, 0, 0, 0);
            return true;
        }
        if (401..=500).contains(&type_) {
            let name = rs_interface.text_default.clone().unwrap_or_default();
            self.menu.push(&format!("Remove @whi@{name}"), 322, 0, 0, 0);
            return true;
        }
        false
    }

    // Always inert since split_private_chat is never toggled on.
    fn build_split_private_chat_menu(
        &mut self,
        world: &World,
        cursor_x: i32,
        cursor_y: i32,
        player_rights: i32,
    ) {
        if self.split_private_chat == 0 {
            return;
        }
        let mut line = if world.system_update_time != 0 { 1 } else { 0 };
        for message in self.chat_messages.clone().iter() {
            let mut chat_name = message.name.clone();
            if let Some(name) = &chat_name {
                if let Some(stripped) = name
                    .strip_prefix("@cr1@")
                    .or_else(|| name.strip_prefix("@cr2@"))
                {
                    chat_name = Some(stripped.to_string());
                }
            }
            let is_shown_recipient = chat_name
                .as_deref()
                .is_some_and(|n| self.is_friend_or_self(world, n));
            if (message.type_ == 3 || message.type_ == 7)
                && (message.type_ == 7
                    || self.private_chat_mode == 0
                    || (self.private_chat_mode == 1 && is_shown_recipient))
            {
                let height = 329 - line * 13;
                if cursor_x > 4 && cursor_y - 4 > height - 10 && cursor_y - 4 <= height + 3 {
                    let name = chat_name.clone().unwrap_or_default();
                    let mut width = self
                        .font_plain
                        .get_text_displayed_width(&format!("From:  {name}{}", message.text))
                        + 25;
                    if width > 450 {
                        width = 450;
                    }
                    if cursor_x < 4 + width {
                        if player_rights >= 1 {
                            self.menu
                                .push(&format!("Report abuse @whi@{name}"), 2606, 0, 0, 0);
                        }
                        self.menu
                            .push(&format!("Add ignore @whi@{name}"), 2042, 0, 0, 0);
                        self.menu
                            .push(&format!("Add friend @whi@{name}"), 2337, 0, 0, 0);
                    }
                }
                line += 1;
                if line >= 5 {
                    return;
                }
            }
            if (message.type_ == 5 || message.type_ == 6) && self.private_chat_mode < 2 {
                line += 1;
                if line >= 5 {
                    return;
                }
            }
        }
    }

    fn set_at_inventory_flash(&mut self, world: &World, interface_id: i32, slot: i32) {
        self.at_inventory_loop_cycle = 0;
        self.at_inventory_interface = interface_id;
        self.at_inventory_index = slot;
        self.at_inventory_interface_type = 2;
        if let Some(iface) = world.rs_interfaces.get(interface_id as usize) {
            if iface.parent_id == world.open_interface_id {
                self.at_inventory_interface_type = 1;
            }
            if iface.parent_id == world.chatbox_interface_id {
                self.at_inventory_interface_type = 3;
            }
        }
    }

    fn build_3d_screen_menu(&mut self, world: &World, cursor_x: i32, cursor_y: i32) {
        if !self.item_selected && !self.spell_selected {
            self.menu.push("Walk here", 516, 0, cursor_x, cursor_y);
        }
        let resource_ids = self.assets.world_controller.pick_resource_ids().to_vec();
        let mut original_hash = -1;
        for hash in resource_ids {
            let x = hash & 0x7f;
            let y = (hash >> 7) & 0x7f;
            let type_ = (hash >> 29) & 3;
            let object_id = (hash >> 14) & 0x7fff;
            if hash == original_hash {
                continue;
            }
            original_hash = hash;
            if type_ == 2
                && self
                    .assets
                    .world_controller
                    .get_config(hash, x, y, world.plane)
                    >= 0
            {
                let object = self
                    .assets
                    .game_object_definition_index
                    .get_definition(object_id);
                let object = if object.child_ids.is_some() {
                    let Some(child) = object.get_child_definition(
                        &self.assets.game_object_definition_index,
                        &self.assets.var_bits,
                        &world.interface_settings,
                    ) else {
                        continue;
                    };
                    child
                } else {
                    object
                };
                let object_name = object.name.clone().unwrap_or_default();
                if self.item_selected {
                    self.menu.push(
                        &format!("Use {} with @cya@{object_name}", self.selected_item_name),
                        62,
                        hash,
                        x,
                        y,
                    );
                } else if self.spell_selected {
                    if self.spell_usable_on & 4 == 4 {
                        self.menu.push(
                            &format!("{} @cya@{object_name}", self.spell_tooltip),
                            956,
                            hash,
                            x,
                            y,
                        );
                    }
                } else {
                    if let Some(actions) = &object.actions {
                        for action in (0..=4).rev() {
                            if let Some(action_name) = &actions[action] {
                                let id = match action {
                                    0 => 502,
                                    1 => 900,
                                    2 => 113,
                                    3 => 872,
                                    _ => 1062,
                                };
                                self.menu.push(
                                    &format!("{action_name} @cya@{object_name}"),
                                    id,
                                    hash,
                                    x,
                                    y,
                                );
                            }
                        }
                    }
                    let base_x = (world.region_x - 6) * 8 - self.scene_offset;
                    let base_y = (world.region_y - 6) * 8 - self.scene_offset;
                    self.menu.push(
                        &format!(
                            "Examine @cya@{object_name} @gre@(@whi@{object_id}@gre@) (@whi@{},{}@gre@)",
                            x + base_x,
                            y + base_y
                        ),
                        1226,
                        object.id << 14,
                        x,
                        y,
                    );
                }
            }
            if type_ == 1 {
                let Some(npc) = world.npcs[object_id as usize].as_ref() else {
                    continue;
                };
                let Some(npc_definition_id) = npc.npc_definition else {
                    continue;
                };
                if npc.boundary_dimension == 1 && (npc.x & 0x7f) == 64 && (npc.y & 0x7f) == 64 {
                    for n in 0..world.npc_count {
                        let id2 = world.npc_ids[n] as usize;
                        if id2 == object_id as usize {
                            continue;
                        }
                        let Some(npc2) = world.npcs[id2].as_ref() else {
                            continue;
                        };
                        let Some(npc2_definition_id) = npc2.npc_definition else {
                            continue;
                        };
                        if npc2.boundary_dimension == 1 && npc2.x == npc.x && npc2.y == npc.y {
                            self.build_menu_for_npc(world, npc2_definition_id, id2 as i32, y, x);
                        }
                    }
                    for p in 0..world.local_player_count {
                        let id2 = world.local_players[p] as usize;
                        let Some(player) = world.players[id2].as_ref() else {
                            continue;
                        };
                        if player.x == npc.x && player.y == npc.y {
                            self.build_menu_for_player(world, x, id2 as i32, player, y);
                        }
                    }
                }
                self.build_menu_for_npc(world, npc_definition_id, object_id, y, x);
            }
            if type_ == 0 {
                let Some(player) = world.players[object_id as usize].as_ref() else {
                    continue;
                };
                if (player.x & 0x7f) == 64 && (player.y & 0x7f) == 64 {
                    for n in 0..world.npc_count {
                        let id2 = world.npc_ids[n] as usize;
                        let Some(npc) = world.npcs[id2].as_ref() else {
                            continue;
                        };
                        let Some(npc_definition_id) = npc.npc_definition else {
                            continue;
                        };
                        if npc.boundary_dimension == 1 && npc.x == player.x && npc.y == player.y {
                            self.build_menu_for_npc(world, npc_definition_id, id2 as i32, y, x);
                        }
                    }
                    for p in 0..world.local_player_count {
                        let id2 = world.local_players[p] as usize;
                        if id2 == object_id as usize {
                            continue;
                        }
                        let Some(player2) = world.players[id2].as_ref() else {
                            continue;
                        };
                        if player2.x == player.x && player2.y == player.y {
                            self.build_menu_for_player(world, x, id2 as i32, player2, y);
                        }
                    }
                }
                self.build_menu_for_player(world, x, object_id, player, y);
            }
            if type_ == 3 {
                let plane = world.plane as usize;
                let items = world.ground_items[plane][x as usize][y as usize].clone();
                for (item_id, _item_count) in items.into_iter().rev() {
                    let definition = self.assets.item_definition_index.get_definition(item_id);
                    let item_name = definition.name.clone().unwrap_or_default();
                    if self.item_selected {
                        self.menu.push(
                            &format!("Use {} with @lre@{item_name}", self.selected_item_name),
                            511,
                            item_id,
                            x,
                            y,
                        );
                        continue;
                    }
                    if self.spell_selected {
                        if self.spell_usable_on & 1 == 1 {
                            self.menu.push(
                                &format!("{} @lre@{item_name}", self.spell_tooltip),
                                94,
                                item_id,
                                x,
                                y,
                            );
                        }
                        continue;
                    }
                    if let Some(ground_actions) = &definition.ground_actions {
                        for a in (0..=4).rev() {
                            if let Some(action_name) = &ground_actions[a] {
                                let id = match a {
                                    0 => 652,
                                    1 => 567,
                                    2 => 234,
                                    3 => 244,
                                    _ => 213,
                                };
                                self.menu.push(
                                    &format!("{action_name} @lre@{item_name}"),
                                    id,
                                    item_id,
                                    x,
                                    y,
                                );
                            } else if a == 2 {
                                self.menu.push(
                                    &format!("Take @lre@{item_name}"),
                                    234,
                                    item_id,
                                    x,
                                    y,
                                );
                            }
                        }
                    } else {
                        self.menu
                            .push(&format!("Take @lre@{item_name}"), 234, item_id, x, y);
                    }
                    self.menu.push(
                        &format!("Examine @lre@{item_name} @gre@(@whi@{item_id}@gre@)"),
                        1448,
                        item_id,
                        x,
                        y,
                    );
                }
            }
        }
    }

    fn build_menu_for_npc(
        &mut self,
        world: &World,
        npc_definition_id: i32,
        data1: i32,
        data3: i32,
        data2: i32,
    ) {
        if self.menu.row_count() >= 400 {
            return;
        }
        let definition = self
            .assets
            .entity_definition_index
            .get_definition(npc_definition_id);
        let definition = if definition.children_ids.is_some() {
            let Some(child) = definition.get_child_definition(
                &self.assets.entity_definition_index,
                &self.assets.var_bits,
                &world.interface_settings,
            ) else {
                return;
            };
            child
        } else {
            definition
        };
        if !definition.clickable {
            return;
        }
        let mut display_name = definition.name.clone().unwrap_or_default();
        if definition.combat_level != 0 {
            display_name = format!(
                "{display_name}{} (level-{})",
                combat_level_difference_colour(
                    world.local_player().combat_level,
                    definition.combat_level
                ),
                definition.combat_level
            );
        }
        if self.item_selected {
            self.menu.push(
                &format!("Use {} with @yel@{display_name}", self.selected_item_name),
                582,
                data1,
                data2,
                data3,
            );
            return;
        }
        if self.spell_selected {
            if self.spell_usable_on & 2 == 2 {
                self.menu.push(
                    &format!("{} @yel@{display_name}", self.spell_tooltip),
                    413,
                    data1,
                    data2,
                    data3,
                );
            }
            return;
        }
        if let Some(actions) = &definition.actions {
            for a in (0..=4).rev() {
                if let Some(action_name) = &actions[a] {
                    if action_name.eq_ignore_ascii_case("attack") {
                        continue;
                    }
                    let id = match a {
                        0 => 20,
                        1 => 412,
                        2 => 225,
                        3 => 965,
                        _ => 478,
                    };
                    self.menu.push(
                        &format!("{action_name} @yel@{display_name}"),
                        id,
                        data1,
                        data2,
                        data3,
                    );
                }
            }
            for a in (0..=4).rev() {
                if let Some(action_name) = &actions[a] {
                    if !action_name.eq_ignore_ascii_case("attack") {
                        continue;
                    }
                    let modifier = if definition.combat_level > world.local_player().combat_level {
                        2000
                    } else {
                        0
                    };
                    let id = match a {
                        0 => 20,
                        1 => 412,
                        2 => 225,
                        3 => 965,
                        _ => 478,
                    } + modifier;
                    self.menu.push(
                        &format!("{action_name} @yel@{display_name}"),
                        id,
                        data1,
                        data2,
                        data3,
                    );
                }
            }
        }
        self.menu.push(
            &format!("Examine @yel@{display_name} @gre@(@whi@{npc_definition_id}@gre@)"),
            1025,
            data1,
            data2,
            data3,
        );
    }

    fn build_menu_for_player(
        &mut self,
        world: &World,
        data2: i32,
        data1: i32,
        player: &Player,
        data3: i32,
    ) {
        if data1 == LOCAL_PLAYER_ID as i32 {
            return;
        }
        if self.menu.row_count() >= 400 {
            return;
        }
        let display_name = if player.skill == 0 {
            format!(
                "{}{} (level-{})",
                player.name.clone().unwrap_or_default(),
                combat_level_difference_colour(
                    world.local_player().combat_level,
                    player.combat_level
                ),
                player.combat_level
            )
        } else {
            format!(
                "{} (skill-{})",
                player.name.clone().unwrap_or_default(),
                player.skill
            )
        };
        if self.item_selected {
            self.menu.push(
                &format!("Use {} with @whi@{display_name}", self.selected_item_name),
                491,
                data1,
                data2,
                data3,
            );
        } else if self.spell_selected {
            if self.spell_usable_on & 8 == 8 {
                self.menu.push(
                    &format!("{} @whi@{display_name}", self.spell_tooltip),
                    365,
                    data1,
                    data2,
                    data3,
                );
            }
        } else {
            for a in (0..=4).rev() {
                if let Some(action_name) = &world.player_action_text[a] {
                    let mut modifier = 0;
                    if action_name.eq_ignore_ascii_case("attack") {
                        if player.combat_level > world.local_player().combat_level {
                            modifier = 2000;
                        }
                        if world.local_player().team != 0 && player.team != 0 {
                            modifier = if world.local_player().team == player.team {
                                2000
                            } else {
                                0
                            };
                        }
                    } else if world.player_action_unpinned[a] {
                        modifier = 2000;
                    }
                    let id = match a {
                        0 => 561,
                        1 => 779,
                        2 => 27,
                        3 => 577,
                        _ => 729,
                    } + modifier;
                    self.menu.push(
                        &format!("{action_name} @whi@{display_name}"),
                        id,
                        data1,
                        data2,
                        data3,
                    );
                }
            }
        }
        for a in 0..self.menu.row_count() {
            if self.menu.action_id[a] == 516 {
                self.menu.action_name[a] = format!("Walk here @whi@{display_name}");
                return;
            }
        }
    }

    fn is_friend_or_self(&self, world: &World, name: &str) -> bool {
        let hash = name_to_long(name);
        world.friends.iter().any(|&(h, _)| h == hash)
            || name.eq_ignore_ascii_case(&self.player_name)
    }

    fn build_chatbox_menu(&mut self, world: &World, y: i32, player_rights: i32) {
        let mut row_count = 0;
        for message in self.chat_messages.clone().iter() {
            let row_y = (70 - row_count * 14) + self.chatbox_scroll_offset + 4;
            if row_y < -20 {
                break;
            }
            let mut chat_name = message.name.clone();
            if let Some(name) = &chat_name {
                if let Some(stripped) = name.strip_prefix("@cr1@") {
                    chat_name = Some(stripped.to_string());
                } else if let Some(stripped) = name.strip_prefix("@cr2@") {
                    chat_name = Some(stripped.to_string());
                }
            }
            match message.type_ {
                0 => row_count += 1,
                1 | 2 => {
                    let is_self = chat_name.as_deref() == Some(self.player_name.as_str());
                    if self.public_chat_mode == 0
                        || (self.public_chat_mode == 1
                            && chat_name
                                .as_deref()
                                .is_some_and(|n| self.is_friend_or_self(world, n)))
                    {
                        if y > row_y - 14 && y <= row_y && !is_self {
                            if let Some(name) = &chat_name {
                                if player_rights >= 1 {
                                    self.menu.push(
                                        &format!("Report abuse @whi@{name}"),
                                        606,
                                        0,
                                        0,
                                        0,
                                    );
                                }
                                self.menu
                                    .push(&format!("Add ignore @whi@{name}"), 42, 0, 0, 0);
                                self.menu
                                    .push(&format!("Add friend @whi@{name}"), 337, 0, 0, 0);
                            }
                        }
                    }
                    row_count += 1;
                }
                3 | 7 => {
                    if message.type_ == 7
                        || self.private_chat_mode == 0
                        || (self.private_chat_mode == 1
                            && chat_name
                                .as_deref()
                                .is_some_and(|n| self.is_friend_or_self(world, n)))
                    {
                        if y > row_y - 14 && y <= row_y {
                            if let Some(name) = &chat_name {
                                if player_rights >= 1 {
                                    self.menu.push(
                                        &format!("Report abuse @whi@{name}"),
                                        606,
                                        0,
                                        0,
                                        0,
                                    );
                                }
                                self.menu
                                    .push(&format!("Add ignore @whi@{name}"), 42, 0, 0, 0);
                                self.menu
                                    .push(&format!("Add friend @whi@{name}"), 337, 0, 0, 0);
                            }
                        }
                    }
                    row_count += 1;
                }
                4 => {
                    if self.trade_mode == 0
                        || (self.trade_mode == 1
                            && chat_name
                                .as_deref()
                                .is_some_and(|n| self.is_friend_or_self(world, n)))
                    {
                        if y > row_y - 14 && y <= row_y {
                            if let Some(name) = &chat_name {
                                self.menu
                                    .push(&format!("Accept trade @whi@{name}"), 484, 0, 0, 0);
                            }
                        }
                    }
                    row_count += 1;
                }
                5 | 6 => {
                    if self.private_chat_mode < 2 {
                        row_count += 1;
                    }
                }
                8 => {
                    if self.trade_mode == 0
                        || (self.trade_mode == 1
                            && chat_name
                                .as_deref()
                                .is_some_and(|n| self.is_friend_or_self(world, n)))
                    {
                        if y > row_y - 14 && y <= row_y {
                            if let Some(name) = &chat_name {
                                self.menu.push(
                                    &format!("Accept challenge @whi@{name}"),
                                    6,
                                    0,
                                    0,
                                    0,
                                );
                            }
                        }
                    }
                    row_count += 1;
                }
                _ => {}
            }
        }
    }

    fn click_interactive_object(
        &mut self,
        world: &mut World,
        session: &Session,
        hash: i32,
        y: i32,
        x: i32,
    ) -> bool {
        let object_id = (hash >> 14) & 0x7fff;
        let config = self
            .assets
            .world_controller
            .get_config(hash, x, y, world.plane);
        if config == -1 {
            return false;
        }
        let type_ = config & 0x1f;
        let rotation = (config >> 6) & 3;
        let start_x = world.local_player().waypoint_x[0];
        let start_y = world.local_player().waypoint_y[0];
        if type_ == 10 || type_ == 11 || type_ == 22 {
            let object = self
                .assets
                .game_object_definition_index
                .get_definition(object_id);
            let (size_x, size_y) = if rotation == 0 || rotation == 2 {
                (object.size_x, object.size_y)
            } else {
                (object.size_y, object.size_x)
            };
            let mut surroundings = object.face;
            if rotation != 0 {
                surroundings =
                    ((surroundings << rotation) & 0xf) + (surroundings >> (4 - rotation));
            }
            self.do_walk_to(
                world,
                session,
                2,
                0,
                size_y,
                0,
                start_y,
                size_x,
                surroundings,
                y,
                start_x,
                false,
                x,
                2,
                None,
            );
        } else {
            self.do_walk_to(
                world,
                session,
                2,
                rotation,
                0,
                type_ + 1,
                start_y,
                0,
                0,
                y,
                start_x,
                false,
                x,
                2,
                None,
            );
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn do_walk_to(
        &mut self,
        world: &mut World,
        session: &Session,
        click_type: i32,
        object_rotation: i32,
        object_size_y: i32,
        object_type: i32,
        start_y: i32,
        object_size_x: i32,
        target_surroundings: i32,
        end_y: i32,
        start_x: i32,
        allow_nearest: bool,
        end_x: i32,
        cross_type: i32,
        minimap_click: Option<(i32, i32)>,
    ) -> bool {
        let size = self.scene_size as usize;
        let walk_min = self.scene_offset;
        let walk_max = self.scene_offset + crate::config::BASE_SCENE_SIZE - 1;
        if !(walk_min..=walk_max).contains(&start_x) || !(walk_min..=walk_max).contains(&start_y) {
            return false;
        }
        let end_x = end_x.clamp(walk_min, walk_max);
        let end_y = end_y.clamp(walk_min, walk_max);
        let mut way_points = vec![vec![0i32; size]; size];
        let mut distance_values = vec![vec![0x5f5e0ffi32; size]; size];
        way_points[start_x as usize][start_y as usize] = 99;
        distance_values[start_x as usize][start_y as usize] = 0;
        let collision_map = &self.assets.collision_maps[world.plane as usize];
        let mut queue: std::collections::VecDeque<(i32, i32)> = std::collections::VecDeque::new();
        queue.push_back((start_x, start_y));
        let mut found_destination = false;
        let (mut current_x, mut current_y) = (start_x, start_y);
        while let Some((cx, cy)) = queue.pop_front() {
            current_x = cx;
            current_y = cy;
            if current_x == end_x && current_y == end_y {
                found_destination = true;
                break;
            }
            if object_type != 0 {
                if (object_type < 5 || object_type == 10)
                    && collision_map.reached_wall(
                        current_x,
                        current_y,
                        end_x,
                        end_y,
                        object_type - 1,
                        object_rotation,
                    )
                {
                    found_destination = true;
                    break;
                }
                if object_type < 10
                    && collision_map.reached_wall_decoration(
                        current_x,
                        current_y,
                        end_x,
                        end_y,
                        object_type - 1,
                        object_rotation,
                    )
                {
                    found_destination = true;
                    break;
                }
            }
            if object_size_x != 0
                && object_size_y != 0
                && collision_map.reached_facing_object(
                    current_x,
                    current_y,
                    end_x,
                    end_y,
                    object_size_x,
                    object_size_y,
                    target_surroundings,
                )
            {
                found_destination = true;
                break;
            }
            let new_distance = distance_values[current_x as usize][current_y as usize] + 1;
            let cd = &collision_map.clipping_data;
            if current_x > walk_min
                && way_points[(current_x - 1) as usize][current_y as usize] == 0
                && (cd[(current_x - 1) as usize][current_y as usize] & 0x1280108) == 0
            {
                queue.push_back((current_x - 1, current_y));
                way_points[(current_x - 1) as usize][current_y as usize] = 2;
                distance_values[(current_x - 1) as usize][current_y as usize] = new_distance;
            }
            if current_x < walk_max
                && way_points[(current_x + 1) as usize][current_y as usize] == 0
                && (cd[(current_x + 1) as usize][current_y as usize] & 0x1280180) == 0
            {
                queue.push_back((current_x + 1, current_y));
                way_points[(current_x + 1) as usize][current_y as usize] = 8;
                distance_values[(current_x + 1) as usize][current_y as usize] = new_distance;
            }
            if current_y > walk_min
                && way_points[current_x as usize][(current_y - 1) as usize] == 0
                && (cd[current_x as usize][(current_y - 1) as usize] & 0x1280102) == 0
            {
                queue.push_back((current_x, current_y - 1));
                way_points[current_x as usize][(current_y - 1) as usize] = 1;
                distance_values[current_x as usize][(current_y - 1) as usize] = new_distance;
            }
            if current_y < walk_max
                && way_points[current_x as usize][(current_y + 1) as usize] == 0
                && (cd[current_x as usize][(current_y + 1) as usize] & 0x1280120) == 0
            {
                queue.push_back((current_x, current_y + 1));
                way_points[current_x as usize][(current_y + 1) as usize] = 4;
                distance_values[current_x as usize][(current_y + 1) as usize] = new_distance;
            }
            if current_x > walk_min
                && current_y > walk_min
                && way_points[(current_x - 1) as usize][(current_y - 1) as usize] == 0
                && (cd[(current_x - 1) as usize][(current_y - 1) as usize] & 0x128010e) == 0
                && (cd[(current_x - 1) as usize][current_y as usize] & 0x1280108) == 0
                && (cd[current_x as usize][(current_y - 1) as usize] & 0x1280102) == 0
            {
                queue.push_back((current_x - 1, current_y - 1));
                way_points[(current_x - 1) as usize][(current_y - 1) as usize] = 3;
                distance_values[(current_x - 1) as usize][(current_y - 1) as usize] = new_distance;
            }
            if current_x < walk_max
                && current_y > walk_min
                && way_points[(current_x + 1) as usize][(current_y - 1) as usize] == 0
                && (cd[(current_x + 1) as usize][(current_y - 1) as usize] & 0x1280183) == 0
                && (cd[(current_x + 1) as usize][current_y as usize] & 0x1280180) == 0
                && (cd[current_x as usize][(current_y - 1) as usize] & 0x1280102) == 0
            {
                queue.push_back((current_x + 1, current_y - 1));
                way_points[(current_x + 1) as usize][(current_y - 1) as usize] = 9;
                distance_values[(current_x + 1) as usize][(current_y - 1) as usize] = new_distance;
            }
            if current_x > walk_min
                && current_y < walk_max
                && way_points[(current_x - 1) as usize][(current_y + 1) as usize] == 0
                && (cd[(current_x - 1) as usize][(current_y + 1) as usize] & 0x1280138) == 0
                && (cd[(current_x - 1) as usize][current_y as usize] & 0x1280108) == 0
                && (cd[current_x as usize][(current_y + 1) as usize] & 0x1280120) == 0
            {
                queue.push_back((current_x - 1, current_y + 1));
                way_points[(current_x - 1) as usize][(current_y + 1) as usize] = 6;
                distance_values[(current_x - 1) as usize][(current_y + 1) as usize] = new_distance;
            }
            if current_x < walk_max
                && current_y < walk_max
                && way_points[(current_x + 1) as usize][(current_y + 1) as usize] == 0
                && (cd[(current_x + 1) as usize][(current_y + 1) as usize] & 0x12801e0) == 0
                && (cd[(current_x + 1) as usize][current_y as usize] & 0x1280180) == 0
                && (cd[current_x as usize][(current_y + 1) as usize] & 0x1280120) == 0
            {
                queue.push_back((current_x + 1, current_y + 1));
                way_points[(current_x + 1) as usize][(current_y + 1) as usize] = 12;
                distance_values[(current_x + 1) as usize][(current_y + 1) as usize] = new_distance;
            }
        }
        self.arbitrary_destination = 0;
        if !found_destination && allow_nearest {
            let mut max_steps_non_inclusive = 100;
            'deviation: for deviation in 1..2 {
                for deviation_x in (end_x - deviation)..=(end_x + deviation) {
                    for deviation_y in (end_y - deviation)..=(end_y + deviation) {
                        if deviation_x >= walk_min
                            && deviation_y >= walk_min
                            && deviation_x <= walk_max
                            && deviation_y <= walk_max
                            && distance_values[deviation_x as usize][deviation_y as usize]
                                < max_steps_non_inclusive
                        {
                            max_steps_non_inclusive =
                                distance_values[deviation_x as usize][deviation_y as usize];
                            current_x = deviation_x;
                            current_y = deviation_y;
                            self.arbitrary_destination = 1;
                            found_destination = true;
                        }
                    }
                }
                if found_destination {
                    break 'deviation;
                }
            }
            if !found_destination {
                return false;
            }
        } else if !found_destination {
            return false;
        }

        let mut path = vec![(current_x, current_y)];
        let mut initial_skip_check = way_points[current_x as usize][current_y as usize];
        while current_x != start_x || current_y != start_y {
            let waypoint = way_points[current_x as usize][current_y as usize];
            if waypoint != initial_skip_check {
                initial_skip_check = waypoint;
                path.push((current_x, current_y));
            }
            if waypoint & 2 != 0 {
                current_x += 1;
            } else if waypoint & 8 != 0 {
                current_x -= 1;
            }
            if waypoint & 1 != 0 {
                current_y += 1;
            } else if waypoint & 4 != 0 {
                current_y -= 1;
            }
        }

        if path.is_empty() {
            return click_type != 1;
        }
        let base_x = (world.region_x - 6) * 8 - self.scene_offset;
        let base_y = (world.region_y - 6) * 8 - self.scene_offset;
        self.current_walking_queue_size += path.len().min(25) as i32;
        if self.current_walking_queue_size >= 92 {
            session.send(36, |out| out.put_int(0));
            self.current_walking_queue_size = 0;
        }
        let opcode = match click_type {
            0 => 164,
            1 => 248,
            _ => 98,
        };
        if let Some((i, j)) = minimap_click {
            let camera_horizontal = self.camera.camera_horizontal_rotation;
            let minimap_rotation = self.assets.minimap.rotation;
            let minimap_zoom = self.assets.minimap.zoom;
            let local_player_x = world.local_player().x;
            let local_player_y = world.local_player().y;
            let arbitrary_destination = self.arbitrary_destination;
            session.send_walk_path(opcode, &path, base_x, base_y, self.ctrl_held, 14, |out| {
                out.put(i);
                out.put(j);
                out.put_short(camera_horizontal);
                out.put(57);
                out.put(minimap_rotation);
                out.put(minimap_zoom);
                out.put(89);
                out.put_short(local_player_x);
                out.put_short(local_player_y);
                out.put(arbitrary_destination);
                out.put(63);
            });
        } else {
            session.send_walk_path(opcode, &path, base_x, base_y, self.ctrl_held, 0, |_| {});
        }
        world.destination_x = path[0].0;
        world.destination_y = path[0].1;
        if cross_type != 0 {
            self.cross_x = self.last_click_x;
            self.cross_y = self.last_click_y;
            self.cross_type = cross_type;
            self.cross_index = 0;
        }
        true
    }

    fn change_gender(&mut self) {
        self.character_model_changed = true;
        for type_ in 0..7usize {
            self.character_edit_identity_kits[type_] = -1;
            let target_part_id = type_ as i32
                + if self.character_edit_change_gender {
                    0
                } else {
                    7
                };
            for (kit_id, kit) in self.assets.identity_kits.iter().enumerate() {
                if kit.widget_displayed || kit.part_id != target_part_id {
                    continue;
                }
                self.character_edit_identity_kits[type_] = kit_id as i32;
                break;
            }
        }
    }

    fn prompt_user_for_input(
        &mut self,
        world: &mut World,
        session: &Session,
        interface_id: i32,
    ) -> bool {
        let Some(content_type) = world
            .rs_interfaces
            .get(interface_id as usize)
            .map(|i| i.content_type)
        else {
            return false;
        };
        if world.friend_list_status == 2 {
            if content_type == 201 {
                self.redraw_chatbox = true;
                world.input_dialog_state = 0;
                world.message_prompt_raised = true;
                world.prompt_input = String::new();
                world.friends_list_action = 1;
                world.chatbox_input_needed_string =
                    Some("Enter name of friend to add to list".to_string());
            }
            if content_type == 202 {
                self.redraw_chatbox = true;
                world.input_dialog_state = 0;
                world.message_prompt_raised = true;
                world.prompt_input = String::new();
                world.friends_list_action = 2;
                world.chatbox_input_needed_string =
                    Some("Enter name of friend to delete from list".to_string());
            }
        }
        if content_type == 205 {
            // Client.idleLogout lives on main.rs's RenderState, unreachable from here - only the opcode-185 skip is ported.
            return true;
        }
        if content_type == 501 {
            self.redraw_chatbox = true;
            world.input_dialog_state = 0;
            world.message_prompt_raised = true;
            world.prompt_input = String::new();
            world.friends_list_action = 4;
            world.chatbox_input_needed_string =
                Some("Enter name of player to add to list".to_string());
        }
        if content_type == 502 {
            self.redraw_chatbox = true;
            world.input_dialog_state = 0;
            world.message_prompt_raised = true;
            world.prompt_input = String::new();
            world.friends_list_action = 5;
            world.chatbox_input_needed_string =
                Some("Enter name of player to delete from list".to_string());
        }
        if (300..=313).contains(&content_type) {
            let type_ = ((content_type - 300) / 2) as usize;
            let direction = content_type & 1;
            let mut current_id = self.character_edit_identity_kits[type_];
            if current_id != -1 {
                let count = self.assets.identity_kits.len() as i32;
                let target_part_id = type_ as i32
                    + if self.character_edit_change_gender {
                        0
                    } else {
                        7
                    };
                loop {
                    if direction == 0 {
                        current_id -= 1;
                        if current_id < 0 {
                            current_id = count - 1;
                        }
                    }
                    if direction == 1 {
                        current_id += 1;
                        if current_id >= count {
                            current_id = 0;
                        }
                    }
                    let kit = &self.assets.identity_kits[current_id as usize];
                    if !kit.widget_displayed && kit.part_id == target_part_id {
                        break;
                    }
                }
                self.character_edit_identity_kits[type_] = current_id;
                self.character_model_changed = true;
            }
        }
        if (314..=323).contains(&content_type) {
            let type_ = ((content_type - 314) / 2) as usize;
            let direction = content_type & 1;
            let count = APPEARANCE_COLOURS[type_].len() as i32;
            let mut current_id = self.character_edit_colours[type_];
            if direction == 0 {
                current_id -= 1;
                if current_id < 0 {
                    current_id = count - 1;
                }
            }
            if direction == 1 {
                current_id += 1;
                if current_id >= count {
                    current_id = 0;
                }
            }
            self.character_edit_colours[type_] = current_id;
            self.character_model_changed = true;
        }
        if content_type == 324 && !self.character_edit_change_gender {
            self.character_edit_change_gender = true;
            self.change_gender();
        }
        if content_type == 325 && self.character_edit_change_gender {
            self.character_edit_change_gender = false;
            self.change_gender();
        }
        if content_type == 326 {
            let gender_byte = if self.character_edit_change_gender {
                0
            } else {
                1
            };
            let identity_kits = self.character_edit_identity_kits;
            let colours = self.character_edit_colours;
            session.send(101, |out| {
                out.put(gender_byte);
                for kit in identity_kits {
                    out.put(kit);
                }
                for colour in colours {
                    out.put(colour);
                }
            });
            return true;
        }
        if content_type == 613 {
            world.report_abuse_mute = !world.report_abuse_mute;
        }
        if (601..=612).contains(&content_type) {
            session.send(130, |_| {});
            let (cleared_tab, cleared_chatbox) = world.clear_top_interfaces();
            if cleared_tab {
                self.redraw_tab = true;
                self.continued_dialogue = false;
                self.draw_tab_icons = true;
            }
            if cleared_chatbox {
                self.redraw_chatbox = true;
                self.continued_dialogue = false;
            }
            if !world.report_abuse_input.is_empty() {
                let name = world.report_abuse_input.clone();
                let mute = world.report_abuse_mute;
                session.send(218, |out| {
                    out.put_long(name_to_long(&name));
                    out.put(content_type - 601);
                    out.put(if mute { 1 } else { 0 });
                });
            }
        }
        false
    }

    fn update_content_type_widgets(&mut self, world: &mut World, interface_id: i32) {
        let Some(rs_interface) = world.rs_interfaces.get(interface_id as usize) else {
            return;
        };
        if rs_interface.type_ != 0 {
            return;
        }
        let children = rs_interface.children.clone();
        let report_abuse_input = world.report_abuse_input.clone();
        let stand_animation_id = world.local_player().stand_animation_id;
        let friends_visible = if world.friend_list_status == 2 {
            world.friends.len()
        } else {
            0
        };
        let ignore_visible = if world.friend_list_status != 0 {
            world.ignore_list.len()
        } else {
            0
        };
        for child_id in children {
            let Some(content_type) = world
                .rs_interfaces
                .get(child_id as usize)
                .map(|c| c.content_type)
            else {
                continue;
            };
            if content_type > 0 {
                match content_type {
                    327 | 324 | 325 | 600 => {
                        if let Some(child) = world.rs_interfaces.get_mut(child_id as usize) {
                            match content_type {
                                327 => self.update_character_preview(child, stand_animation_id),
                                324 | 325 => self.update_gender_button_sprite(child, content_type),
                                600 => self.update_report_abuse_text(child, &report_abuse_input),
                                _ => {}
                            }
                        }
                    }
                    1..=100 | 701..=800 => {
                        if content_type == 1 && world.friend_list_status == 0 {
                            set_widget_text(world, child_id, "Loading friend list", 0);
                        } else if content_type == 1 && world.friend_list_status == 1 {
                            set_widget_text(world, child_id, "Connecting to friendserver", 0);
                        } else if content_type == 2 && world.friend_list_status != 2 {
                            set_widget_text(world, child_id, "Please wait...", 0);
                        } else {
                            let row = (if content_type > 700 {
                                content_type - 601
                            } else {
                                content_type - 1
                            }) as usize;
                            if row >= friends_visible {
                                set_widget_text(world, child_id, "", 0);
                            } else {
                                let name = format_name(&long_to_name(world.friends[row].0));
                                set_widget_text(world, child_id, &name, 1);
                            }
                        }
                    }
                    101..=200 | 801..=900 => {
                        let row = (if content_type > 800 {
                            content_type - 701
                        } else {
                            content_type - 101
                        }) as usize;
                        if row >= friends_visible {
                            set_widget_text(world, child_id, "", 0);
                        } else {
                            let friend_world_id = world.friends[row].1;
                            let text = if friend_world_id == 0 {
                                "@red@Offline".to_string()
                            } else if friend_world_id == world.local_world_id {
                                format!("@gre@World-{}", friend_world_id - 9)
                            } else {
                                format!("@yel@World-{}", friend_world_id - 9)
                            };
                            set_widget_text(world, child_id, &text, 1);
                        }
                    }
                    203 => {
                        if let Some(child) = world.rs_interfaces.get_mut(child_id as usize) {
                            child.scroll_max =
                                (friends_visible as i32 * 15 + 20).max(child.height + 1);
                        }
                    }
                    401..=500 => {
                        let offset = content_type - 401;
                        if offset == 0 && world.friend_list_status == 0 {
                            set_widget_text(world, child_id, "Loading ignore list", 0);
                        } else if offset == 1 && world.friend_list_status == 0 {
                            set_widget_text(world, child_id, "Please wait...", 0);
                        } else {
                            let row = offset as usize;
                            if row >= ignore_visible {
                                set_widget_text(world, child_id, "", 0);
                            } else {
                                let name = format_name(&long_to_name(world.ignore_list[row]));
                                set_widget_text(world, child_id, &name, 1);
                            }
                        }
                    }
                    503 => {
                        if let Some(child) = world.rs_interfaces.get_mut(child_id as usize) {
                            child.scroll_max =
                                (ignore_visible as i32 * 15 + 20).max(child.height + 1);
                        }
                    }
                    _ => {}
                }
            }
            if world.rs_interfaces.get(child_id as usize).map(|c| c.type_) == Some(0) {
                self.update_content_type_widgets(world, child_id);
            }
        }
    }

    fn update_character_preview(
        &mut self,
        rs_interface: &mut RSInterface,
        stand_animation_id: i32,
    ) {
        rs_interface.model_rotation_x = 150;
        rs_interface.model_rotation_y = (((self.tick as f64 / 40.0).sin() * 256.0) as i32) & 0x7ff;
        if !self.character_model_changed {
            return;
        }
        for &kit in &self.character_edit_identity_kits {
            if kit >= 0 && !self.assets.identity_kits[kit as usize].body_model_cached() {
                return;
            }
        }
        self.character_model_changed = false;
        let mut body_models: Vec<Option<crate::model::Model>> = Vec::with_capacity(7);
        for &kit in &self.character_edit_identity_kits {
            if kit >= 0 {
                body_models.push(self.assets.identity_kits[kit as usize].get_body_model());
            }
        }
        let mut model = crate::model::Model::new_merged(&body_models);
        for colour in 0..5usize {
            let selected = self.character_edit_colours[colour] as usize;
            if selected != 0 {
                model.recolour(
                    APPEARANCE_COLOURS[colour][0],
                    APPEARANCE_COLOURS[colour][selected],
                );
                if colour == 1 {
                    model.recolour(BEARD_COLOURS[0], BEARD_COLOURS[selected]);
                }
            }
        }
        model.create_bones();
        if let Some(animation) = self
            .assets
            .animation_sequences
            .get(stand_animation_id as usize)
        {
            if let Some(&frame_id) = animation.primary_frames.first() {
                model.apply_transformation(frame_id);
            }
        }
        model.apply_lighting(64, 850, -30, -50, -30, true);
        rs_interface.model_type_default = 5;
        rs_interface.model_id_default = 0;
        self.character_preview_model = Some(model);
    }

    fn update_gender_button_sprite(&mut self, rs_interface: &mut RSInterface, content_type: i32) {
        if self.character_edit_button_default.is_none() {
            self.character_edit_button_default = rs_interface.sprite_default.clone();
            self.character_edit_button_active = rs_interface.sprite_active.clone();
        }
        rs_interface.sprite_default = if (content_type == 324) == self.character_edit_change_gender
        {
            self.character_edit_button_active.clone()
        } else {
            self.character_edit_button_default.clone()
        };
    }

    fn update_report_abuse_text(
        &mut self,
        rs_interface: &mut RSInterface,
        report_abuse_input: &str,
    ) {
        let caret = if self.tick % 20 < 10 { "|" } else { " " };
        rs_interface.text_default = Some(format!("{report_abuse_input}{caret}"));
    }

    fn do_action(
        &mut self,
        row: usize,
        click_x: i32,
        click_y: i32,
        world: &mut World,
        session: &Session,
    ) {
        if row >= self.menu.row_count() {
            return;
        }
        self.last_click_x = click_x;
        self.last_click_y = click_y;
        let info2 = self.menu.action_data2[row];
        let info1 = self.menu.action_data3[row];
        let action_target = self.menu.action_data1[row];
        let mut action = self.menu.action_id[row];
        if action >= 2000 {
            action -= 2000;
        }
        let base_x = (world.region_x - 6) * 8 - self.scene_offset;
        let base_y = (world.region_y - 6) * 8 - self.scene_offset;
        let player_waypoint_x = world.local_player().waypoint_x[0];
        let player_waypoint_y = world.local_player().waypoint_y[0];
        match action {
            20 | 412 | 225 | 965 | 478 => {
                if let Some(npc) = world.npcs[action_target as usize].as_ref() {
                    let (npc_x, npc_y) = (npc.waypoint_x[0], npc.waypoint_y[0]);
                    self.do_walk_to(
                        world,
                        session,
                        2,
                        0,
                        1,
                        0,
                        player_waypoint_y,
                        1,
                        0,
                        npc_y,
                        player_waypoint_x,
                        false,
                        npc_x,
                        2,
                        None,
                    );
                    match action {
                        20 => session.send(155, |out| out.put_le_short(action_target)),
                        412 => session.send(72, |out| out.put_short_a(action_target)),
                        225 => session.send(17, |out| out.put_le_short_a(action_target)),
                        965 => session.send(21, |out| out.put_short(action_target)),
                        _ => session.send(18, |out| out.put_le_short(action_target)),
                    }
                }
            }
            582 | 413 => {
                if let Some(npc) = world.npcs[action_target as usize].as_ref() {
                    let (npc_x, npc_y) = (npc.waypoint_x[0], npc.waypoint_y[0]);
                    self.do_walk_to(
                        world,
                        session,
                        2,
                        0,
                        1,
                        0,
                        player_waypoint_y,
                        1,
                        0,
                        npc_y,
                        player_waypoint_x,
                        false,
                        npc_x,
                        2,
                        None,
                    );
                    if action == 582 {
                        let last_slot = self.last_item_selected_slot;
                        let last_interface = self.last_item_selected_interface;
                        let use_item_id = self.use_item_id;
                        session.send(57, |out| {
                            out.put_short_a(use_item_id);
                            out.put_short_a(action_target);
                            out.put_le_short(last_slot);
                            out.put_short_a(last_interface);
                        });
                    } else {
                        let selected_spell_id = self.selected_spell_id;
                        session.send(131, |out| {
                            out.put_le_short_a(action_target);
                            out.put_short_a(selected_spell_id);
                        });
                    }
                }
            }
            1025 => {
                if let Some(npc) = world.npcs[action_target as usize].as_ref() {
                    if let Some(definition_id) = npc.npc_definition {
                        let definition = self
                            .assets
                            .entity_definition_index
                            .get_definition(definition_id);
                        let definition = if definition.children_ids.is_some() {
                            definition.get_child_definition(
                                &self.assets.entity_definition_index,
                                &self.assets.var_bits,
                                &world.interface_settings,
                            )
                        } else {
                            Some(definition)
                        };
                        if let Some(definition) = definition {
                            let name = definition.name.clone().unwrap_or_default();
                            let description = definition
                                .description
                                .as_ref()
                                .map(|d| String::from_utf8_lossy(d).into_owned())
                                .unwrap_or_else(|| format!("It's a {name}."));
                            self.push_message(description, 0, None);
                        }
                    }
                }
            }
            561 | 779 | 27 | 577 | 729 => {
                if let Some(player) = world.players[action_target as usize].as_ref() {
                    let (player_x, player_y) = (player.waypoint_x[0], player.waypoint_y[0]);
                    self.do_walk_to(
                        world,
                        session,
                        2,
                        0,
                        1,
                        0,
                        player_waypoint_y,
                        1,
                        0,
                        player_y,
                        player_waypoint_x,
                        false,
                        player_x,
                        2,
                        None,
                    );
                    match action {
                        561 => session.send(128, |out| out.put_short(action_target)),
                        779 => session.send(153, |out| out.put_le_short(action_target)),
                        27 => session.send(73, |out| out.put_le_short(action_target)),
                        577 => session.send(139, |out| out.put_le_short(action_target)),
                        _ => session.send(39, |out| out.put_le_short(action_target)),
                    }
                }
            }
            491 | 365 => {
                if let Some(player) = world.players[action_target as usize].as_ref() {
                    let (player_x, player_y) = (player.waypoint_x[0], player.waypoint_y[0]);
                    self.do_walk_to(
                        world,
                        session,
                        2,
                        0,
                        1,
                        0,
                        player_waypoint_y,
                        1,
                        0,
                        player_y,
                        player_waypoint_x,
                        false,
                        player_x,
                        2,
                        None,
                    );
                    if action == 491 {
                        let last_slot = self.last_item_selected_slot;
                        let last_interface = self.last_item_selected_interface;
                        let use_item_id = self.use_item_id;
                        session.send(14, |out| {
                            out.put_short_a(last_interface);
                            out.put_short(action_target);
                            out.put_short(use_item_id);
                            out.put_le_short(last_slot);
                        });
                    } else {
                        let selected_spell_id = self.selected_spell_id;
                        session.send(249, |out| {
                            out.put_short_a(action_target);
                            out.put_le_short(selected_spell_id);
                        });
                    }
                }
            }
            502 | 900 | 113 | 872 | 1062 => {
                self.click_interactive_object(world, session, action_target, info1, info2);
                let object_id = (action_target >> 14) & 0x7fff;
                match action {
                    502 => session.send(132, |out| {
                        out.put_le_short_a(info2 + base_x);
                        out.put_short(object_id);
                        out.put_short_a(info1 + base_y);
                    }),
                    900 => session.send(252, |out| {
                        out.put_le_short_a(object_id);
                        out.put_le_short(info1 + base_y);
                        out.put_short_a(info2 + base_x);
                    }),
                    113 => session.send(70, |out| {
                        out.put_le_short(info2 + base_x);
                        out.put_short(info1 + base_y);
                        out.put_le_short_a(object_id);
                    }),
                    872 => session.send(234, |out| {
                        out.put_le_short_a(info2 + base_x);
                        out.put_short_a(object_id);
                        out.put_le_short_a(info1 + base_y);
                    }),
                    _ => session.send(228, |out| {
                        out.put_short_a(object_id);
                        out.put_short_a(info1 + base_y);
                        out.put_short(info2 + base_x);
                    }),
                }
            }
            62 | 956 => {
                if self.click_interactive_object(world, session, action_target, info1, info2) {
                    let object_id = (action_target >> 14) & 0x7fff;
                    if action == 62 {
                        let last_slot = self.last_item_selected_slot;
                        let last_interface = self.last_item_selected_interface;
                        let use_item_id = self.use_item_id;
                        session.send(192, |out| {
                            out.put_short(last_interface);
                            out.put_le_short(object_id);
                            out.put_le_short_a(info1 + base_y);
                            out.put_le_short(last_slot);
                            out.put_le_short_a(info2 + base_x);
                            out.put_short(use_item_id);
                        });
                    } else {
                        let selected_spell_id = self.selected_spell_id;
                        session.send(35, |out| {
                            out.put_le_short(info2 + base_x);
                            out.put_short_a(selected_spell_id);
                            out.put_short_a(info1 + base_y);
                            out.put_le_short(object_id);
                        });
                    }
                }
            }
            567 | 213 | 652 | 244 => {
                if !self.do_walk_to(
                    world,
                    session,
                    2,
                    0,
                    0,
                    0,
                    player_waypoint_y,
                    0,
                    0,
                    info1,
                    player_waypoint_x,
                    false,
                    info2,
                    2,
                    None,
                ) {
                    self.do_walk_to(
                        world,
                        session,
                        2,
                        0,
                        1,
                        0,
                        player_waypoint_y,
                        1,
                        0,
                        info1,
                        player_waypoint_x,
                        false,
                        info2,
                        2,
                        None,
                    );
                }
                match action {
                    567 => session.send(23, |out| {
                        out.put_le_short(info1 + base_y);
                        out.put_le_short(action_target);
                        out.put_le_short(info2 + base_x);
                    }),
                    213 => session.send(79, |out| {
                        out.put_le_short(info1 + base_y);
                        out.put_short(action_target);
                        out.put_short_a(info2 + base_x);
                    }),
                    652 => session.send(156, |out| {
                        out.put_short_a(info2 + base_x);
                        out.put_le_short(info1 + base_y);
                        out.put_le_short_a(action_target);
                    }),
                    _ => session.send(253, |out| {
                        out.put_le_short(info2 + base_x);
                        out.put_le_short_a(info1 + base_y);
                        out.put_short_a(action_target);
                    }),
                }
            }
            511 | 94 => {
                if !self.do_walk_to(
                    world,
                    session,
                    2,
                    0,
                    0,
                    0,
                    player_waypoint_y,
                    0,
                    0,
                    info1,
                    player_waypoint_x,
                    false,
                    info2,
                    2,
                    None,
                ) {
                    self.do_walk_to(
                        world,
                        session,
                        2,
                        0,
                        1,
                        0,
                        player_waypoint_y,
                        1,
                        0,
                        info1,
                        player_waypoint_x,
                        false,
                        info2,
                        2,
                        None,
                    );
                }
                if action == 511 {
                    let last_slot = self.last_item_selected_slot;
                    let last_interface = self.last_item_selected_interface;
                    let use_item_id = self.use_item_id;
                    session.send(25, |out| {
                        out.put_le_short(last_interface);
                        out.put_short_a(use_item_id);
                        out.put_short(action_target);
                        out.put_short_a(info1 + base_y);
                        out.put_le_short_a(last_slot);
                        out.put_short(info2 + base_x);
                    });
                } else {
                    let selected_spell_id = self.selected_spell_id;
                    session.send(181, |out| {
                        out.put_le_short(info1 + base_y);
                        out.put_short(action_target);
                        out.put_le_short(info2 + base_x);
                        out.put_short_a(selected_spell_id);
                    });
                }
            }
            1226 => {
                let object_id = (action_target >> 14) & 0x7fff;
                let object = self
                    .assets
                    .game_object_definition_index
                    .get_definition(object_id);
                let name = object.name.clone().unwrap_or_default();
                let description = object
                    .description
                    .as_ref()
                    .map(|d| String::from_utf8_lossy(d).into_owned())
                    .unwrap_or_else(|| format!("It's a {name}."));
                self.push_message(description, 0, None);
            }
            234 => {
                if !self.do_walk_to(
                    world,
                    session,
                    2,
                    0,
                    0,
                    0,
                    player_waypoint_y,
                    0,
                    0,
                    info1,
                    player_waypoint_x,
                    false,
                    info2,
                    2,
                    None,
                ) {
                    self.do_walk_to(
                        world,
                        session,
                        2,
                        0,
                        1,
                        0,
                        player_waypoint_y,
                        1,
                        0,
                        info1,
                        player_waypoint_x,
                        false,
                        info2,
                        2,
                        None,
                    );
                }
                session.send(236, |out| {
                    out.put_le_short(info1 + base_y);
                    out.put_short(action_target);
                    out.put_le_short(info2 + base_x);
                });
            }
            1448 => {
                let definition = self
                    .assets
                    .item_definition_index
                    .get_definition(action_target);
                let name = definition.name.clone().unwrap_or_default();
                let description = definition
                    .description
                    .as_ref()
                    .map(|d| String::from_utf8_lossy(d).into_owned())
                    .unwrap_or_else(|| format!("It's a {name}."));
                self.push_message(description, 0, None);
            }
            // Walk here - arms the terrain-tile pick; the walk send is deferred to tick()'s consume_clicked_tile() check.
            516 => {
                self.last_click_x = info2;
                self.last_click_y = info1;
                self.assets
                    .world_controller
                    .request_2d_trace(info2 - 4, info1 - 4);
            }
            337 | 42 | 792 | 322 => {
                let name = self.menu.action_name[row].clone();
                if let Some(position) = name.find("@whi@") {
                    let target_name = name[position + 5..].trim().to_string();
                    let target_hash = name_to_long(&target_name);
                    if target_hash != 0 {
                        match action {
                            337 => {
                                if world.friends.iter().any(|&(h, _)| h == target_hash) {
                                    self.push_message(
                                        format!("{target_name} is already on your friend list"),
                                        0,
                                        None,
                                    );
                                } else if world.ignore_list.iter().any(|&h| h == target_hash) {
                                    self.push_message(
                                        format!(
                                            "Please remove {target_name} from your ignore list first"
                                        ),
                                        0,
                                        None,
                                    );
                                } else if !target_name.eq_ignore_ascii_case(&self.player_name) {
                                    session.send(188, |out| out.put_long(target_hash));
                                }
                            }
                            42 => {
                                if world.ignore_list.iter().any(|&h| h == target_hash) {
                                    self.push_message(
                                        format!("{target_name} is already on your ignore list"),
                                        0,
                                        None,
                                    );
                                } else if world.friends.iter().any(|&(h, _)| h == target_hash) {
                                    self.push_message(
                                        format!(
                                            "Please remove {target_name} from your friend list first"
                                        ),
                                        0,
                                        None,
                                    );
                                } else {
                                    session.send(133, |out| out.put_long(target_hash));
                                }
                            }
                            792 => {
                                if world.friends.iter().any(|&(h, _)| h == target_hash) {
                                    session.send(215, |out| out.put_long(target_hash));
                                }
                            }
                            _ => {
                                if world.ignore_list.iter().any(|&h| h == target_hash) {
                                    session.send(74, |out| out.put_long(target_hash));
                                }
                            }
                        }
                    }
                }
            }
            484 | 6 => {
                let name = self.menu.action_name[row].clone();
                if let Some(position) = name.find("@whi@") {
                    let target_name = name[position + 5..].trim().to_string();
                    let mut target: Option<(i32, i32, i32)> = None;
                    for p in 0..world.local_player_count {
                        let index = world.local_players[p];
                        let Some(player) = world.players[index as usize].as_ref() else {
                            continue;
                        };
                        if player
                            .name
                            .as_deref()
                            .is_some_and(|n| n.eq_ignore_ascii_case(&target_name))
                        {
                            target = Some((index, player.waypoint_x[0], player.waypoint_y[0]));
                            break;
                        }
                    }
                    if let Some((index, player_x, player_y)) = target {
                        self.do_walk_to(
                            world,
                            session,
                            2,
                            0,
                            1,
                            0,
                            player_waypoint_y,
                            1,
                            0,
                            player_y,
                            player_waypoint_x,
                            false,
                            player_x,
                            2,
                            None,
                        );
                        if action == 484 {
                            session.send(139, |out| out.put_le_short(index));
                        } else {
                            session.send(128, |out| out.put_short(index));
                        }
                    } else {
                        self.push_message(format!("Unable to find {target_name}"), 0, None);
                    }
                }
            }
            74 => {
                session.send(122, |out| {
                    out.put_le_short_a(info1);
                    out.put_short_a(info2);
                    out.put_le_short(action_target);
                });
                self.set_at_inventory_flash(world, info1, info2);
            }
            454 => {
                session.send(41, |out| {
                    out.put_short(action_target);
                    out.put_short_a(info2);
                    out.put_short_a(info1);
                });
                self.set_at_inventory_flash(world, info1, info2);
            }
            539 => {
                session.send(16, |out| {
                    out.put_short_a(action_target);
                    out.put_le_short_a(info2);
                    out.put_le_short_a(info1);
                });
                self.set_at_inventory_flash(world, info1, info2);
            }
            632 => {
                session.send(145, |out| {
                    out.put_short_a(info1);
                    out.put_short_a(info2);
                    out.put_short_a(action_target);
                });
                self.set_at_inventory_flash(world, info1, info2);
            }
            78 => {
                session.send(117, |out| {
                    out.put_le_short_a(info1);
                    out.put_le_short_a(action_target);
                    out.put_le_short(info2);
                });
                self.set_at_inventory_flash(world, info1, info2);
            }
            867 => {
                session.send(43, |out| {
                    out.put_le_short(info1);
                    out.put_short_a(action_target);
                    out.put_short_a(info2);
                });
                self.set_at_inventory_flash(world, info1, info2);
            }
            431 => {
                session.send(129, |out| {
                    out.put_short_a(info2);
                    out.put_short(info1);
                    out.put_short_a(action_target);
                });
                self.set_at_inventory_flash(world, info1, info2);
            }
            53 => {
                session.send(135, |out| {
                    out.put_le_short(info2);
                    out.put_short_a(info1);
                    out.put_le_short(action_target);
                });
                self.set_at_inventory_flash(world, info1, info2);
            }
            493 => {
                session.send(75, |out| {
                    out.put_le_short_a(info1);
                    out.put_le_short(info2);
                    out.put_short_a(action_target);
                });
                self.set_at_inventory_flash(world, info1, info2);
            }
            870 => {
                let last_slot = self.last_item_selected_slot;
                let last_interface = self.last_item_selected_interface;
                let use_item_id = self.use_item_id;
                session.send(53, |out| {
                    out.put_short(info2);
                    out.put_short_a(last_slot);
                    out.put_le_short_a(action_target);
                    out.put_short(last_interface);
                    out.put_le_short(use_item_id);
                    out.put_short(info1);
                });
                self.set_at_inventory_flash(world, info1, info2);
            }
            847 => {
                session.send(87, |out| {
                    out.put_short_a(action_target);
                    out.put_short(info1);
                    out.put_short_a(info2);
                });
                self.set_at_inventory_flash(world, info1, info2);
            }
            543 => {
                let selected_spell_id = self.selected_spell_id;
                session.send(237, |out| {
                    out.put_short(info2);
                    out.put_short_a(action_target);
                    out.put_short(info1);
                    out.put_short_a(selected_spell_id);
                });
                self.set_at_inventory_flash(world, info1, info2);
            }
            1125 => {
                let item_def = self
                    .assets
                    .item_definition_index
                    .get_definition(action_target);
                let name = item_def.name.clone().unwrap_or_default();
                let stack_size = world
                    .rs_interfaces
                    .get(info1 as usize)
                    .and_then(|iface| iface.inventory_stack_size.get(info2 as usize).copied());
                let description = if stack_size.is_some_and(|size| size >= 0x186a0) {
                    format!("{} x {name}", stack_size.unwrap())
                } else if let Some(description) = &item_def.description {
                    String::from_utf8_lossy(description).into_owned()
                } else {
                    format!("It's a {name}.")
                };
                self.push_message(description, 0, None);
            }
            200 => {
                session.send(130, |_| {});
                let (cleared_tab, cleared_chatbox) = world.clear_top_interfaces();
                if cleared_tab {
                    self.redraw_tab = true;
                    self.continued_dialogue = false;
                    self.draw_tab_icons = true;
                }
                if cleared_chatbox {
                    self.redraw_chatbox = true;
                    self.continued_dialogue = false;
                }
            }
            679 => {
                if !self.continued_dialogue {
                    session.send(40, |out| out.put_short(info1));
                    self.continued_dialogue = true;
                }
            }
            169 => {
                session.send(185, |out| out.put_short(info1));
                let setting = world.rs_interfaces.get(info1 as usize).and_then(|iface| {
                    let program = iface.opcodes.first()?;
                    (program.first() == Some(&5)).then(|| program[1] as usize)
                });
                if let Some(setting) = setting {
                    world.interface_settings[setting] = 1 - world.interface_settings[setting];
                    self.redraw_tab = true;
                }
            }
            646 => {
                session.send(185, |out| out.put_short(info1));
                let setting_and_value = world.rs_interfaces.get(info1 as usize).and_then(|iface| {
                    let program = iface.opcodes.first()?;
                    let value = *iface.condition_value.first()?;
                    (program.first() == Some(&5)).then_some((program[1] as usize, value))
                });
                if let Some((setting, value)) = setting_and_value {
                    if world.interface_settings[setting] != value {
                        world.interface_settings[setting] = value;
                        self.redraw_tab = true;
                    }
                }
            }
            315 => {
                let content_type = world
                    .rs_interfaces
                    .get(info1 as usize)
                    .map(|i| i.content_type)
                    .unwrap_or(0);
                let send_packet = if content_type > 0 {
                    self.prompt_user_for_input(world, session, info1)
                } else {
                    true
                };
                if send_packet {
                    session.send(185, |out| out.put_short(info1));
                }
            }
            626 => {
                if let Some(iface) = world.rs_interfaces.get(info1 as usize) {
                    self.spell_selected = true;
                    self.selected_spell_id = info1;
                    self.spell_usable_on = iface.spell_usable_on;
                    self.redraw_tab = true;
                    let full_name = iface.selected_action_name.clone().unwrap_or_default();
                    let spell_name = iface.spell_name.clone().unwrap_or_default();
                    let (name_part_one, name_part_two) = match full_name.find(' ') {
                        Some(space) => (
                            full_name[..space].to_string(),
                            full_name[space + 1..].to_string(),
                        ),
                        None => (full_name.clone(), String::new()),
                    };
                    self.spell_tooltip = format!("{name_part_one} {spell_name} {name_part_two}");
                    if self.spell_usable_on == 16 {
                        self.redraw_tab = true;
                        self.current_tab_id = 3;
                        self.draw_tab_icons = true;
                    }
                }
                return;
            }
            606 => {
                let name = self.menu.action_name[row].clone();
                if let Some(position) = name.find("@whi@") {
                    let target_name = name[position + 5..].trim().to_string();
                    if world.open_interface_id == -1 {
                        session.send(130, |_| {});
                        world.clear_top_interfaces();
                        world.report_abuse_input = target_name;
                        world.report_abuse_mute = false;
                        if let Some(parent_id) = world
                            .rs_interfaces
                            .iter()
                            .find(|iface| iface.content_type == 600)
                            .map(|iface| iface.parent_id)
                        {
                            world.report_abuse_interface_id = parent_id;
                            world.open_interface_id = parent_id;
                        }
                    } else {
                        self.push_message(
                            "Please close the interface you have open before using 'report abuse'"
                                .to_string(),
                            0,
                            None,
                        );
                    }
                }
            }
            639 => {
                let name = self.menu.action_name[row].clone();
                if let Some(position) = name.find("@whi@") {
                    let target_name = name[position + 5..].trim().to_string();
                    let target_hash = name_to_long(&target_name);
                    if let Some(&(hash, found_world_id)) =
                        world.friends.iter().find(|&&(h, _)| h == target_hash)
                    {
                        if found_world_id > 0 {
                            self.redraw_chatbox = true;
                            world.input_dialog_state = 0;
                            world.message_prompt_raised = true;
                            world.prompt_input = String::new();
                            world.friends_list_action = 3;
                            world.private_message_target = hash;
                            world.chatbox_input_needed_string =
                                Some(format!("Enter message to send to {target_name}"));
                        }
                    }
                }
            }
            447 => {
                self.item_selected = true;
                self.last_item_selected_slot = info2;
                self.last_item_selected_interface = info1;
                self.use_item_id = action_target;
                self.selected_item_name = self
                    .assets
                    .item_definition_index
                    .get_definition(action_target)
                    .name
                    .clone()
                    .unwrap_or_default();
                self.spell_selected = false;
                self.redraw_tab = true;
                return;
            }
            _ => {}
        }
        self.item_selected = false;
        self.spell_selected = false;
        self.redraw_tab = true;
    }

    fn draw_tab_area(&mut self, world: &mut World, cursor_x: i32, cursor_y: i32) {
        self.assets
            .rasterizer
            .set_default_bounds(&self.tab_image_producer);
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
            self.update_content_type_widgets(world, interface_id as i32);
            if let Some(root) = world.rs_interfaces.get(interface_id) {
                let local_player_head_model = world.local_player().get_head_model(
                    &self.assets.identity_kits,
                    &self.assets.item_definition_index,
                    &self.assets.entity_definition_index,
                    &self.assets.var_bits,
                    &world.interface_settings,
                );
                let ctx = InterfaceScriptContext {
                    world,
                    var_bits: &self.assets.var_bits,
                    at_inventory: (
                        self.at_inventory_interface_type,
                        self.at_inventory_interface,
                        self.at_inventory_index,
                    ),
                    hovered_viewport_id: self.hovered_widget_viewport_id,
                    hovered_tab_id: self.hovered_widget_tab_id,
                    item_selected: self.item_selected,
                    last_item_selected_slot: self.last_item_selected_slot,
                    last_item_selected_interface: self.last_item_selected_interface,
                    active_interface_type: self.active_interface_type,
                    move_item_interface_id: self.move_item_interface_id,
                    move_item_slot_start: self.move_item_slot_start,
                    cursor_x,
                    cursor_y,
                    last_mouse_x: self.last_mouse_x,
                    last_mouse_y: self.last_mouse_y,
                    drag_ticks: self.drag_start_instant.elapsed().as_millis() as i64 / 20,
                    hovered_chatbox_id: self.hovered_widget_chatbox_id,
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
                    self.character_preview_model.as_ref(),
                    &self.rs_interface_model_cache,
                    &ctx,
                    root,
                    0,
                    0,
                    0,
                );
            }
        }
        if self.menu.open && self.menu.screen_area == 1 {
            draw_menu_into(
                &self.menu,
                &mut self.font_bold,
                &mut self.tab_image_producer,
                cursor_x,
                cursor_y,
            );
        }
    }

    fn chatbox_scroll_max(&self) -> i32 {
        let row_count = self
            .chat_messages
            .iter()
            .filter(|m| matches!(m.type_, 0 | 1 | 2))
            .count() as i32;
        (row_count * 14 + 7).max(78)
    }

    // The grip's 32px widened-hitbox-while-dragging isn't ported (needs per-widget drag state this port doesn't track).
    fn scroll_interface(
        &mut self,
        i: i32,
        j: i32,
        k: i32,
        l: i32,
        scroll_position: &mut i32,
        i1: i32,
        redraw_tab_area: bool,
        j1: i32,
    ) {
        if k >= i && k < i + 16 && l >= i1 && l < i1 + 16 {
            *scroll_position -= self.scroll_hold_ticks * 4;
            if redraw_tab_area {
                self.redraw_tab = true;
            }
        } else if k >= i && k < i + 16 && l >= (i1 + j) - 16 && l < i1 + j {
            *scroll_position += self.scroll_hold_ticks * 4;
            if redraw_tab_area {
                self.redraw_tab = true;
            }
        } else if k >= i
            && k < i + 16
            && l >= i1 + 16
            && l < (i1 + j) - 16
            && self.scroll_hold_ticks > 0
        {
            let grip_height = (((j - 32) * j) / j1.max(1)).max(8);
            let track = l - i1 - 16 - grip_height / 2;
            let range = j - 32 - grip_height;
            if range != 0 {
                *scroll_position = ((j1 - j) * track) / range;
            }
            if redraw_tab_area {
                self.redraw_tab = true;
            }
        }
    }

    fn draw_chat_area(&mut self, world: &mut World, cursor_x: i32, cursor_y: i32) {
        self.assets
            .rasterizer
            .set_default_bounds(&self.chatbox_image_producer);
        self.assets
            .chat_background_image
            .draw(&mut self.chatbox_image_producer, 0, 0);

        // messagePromptRaised/clickToContinueString aren't ported.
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
            self.update_content_type_widgets(world, interface_id as i32);
            if let Some(root) = world.rs_interfaces.get(interface_id) {
                let local_player_head_model = world.local_player().get_head_model(
                    &self.assets.identity_kits,
                    &self.assets.item_definition_index,
                    &self.assets.entity_definition_index,
                    &self.assets.var_bits,
                    &world.interface_settings,
                );
                let ctx = InterfaceScriptContext {
                    world,
                    var_bits: &self.assets.var_bits,
                    at_inventory: (
                        self.at_inventory_interface_type,
                        self.at_inventory_interface,
                        self.at_inventory_index,
                    ),
                    hovered_viewport_id: self.hovered_widget_viewport_id,
                    hovered_tab_id: self.hovered_widget_tab_id,
                    item_selected: self.item_selected,
                    last_item_selected_slot: self.last_item_selected_slot,
                    last_item_selected_interface: self.last_item_selected_interface,
                    active_interface_type: self.active_interface_type,
                    move_item_interface_id: self.move_item_interface_id,
                    move_item_slot_start: self.move_item_slot_start,
                    cursor_x,
                    cursor_y,
                    last_mouse_x: self.last_mouse_x,
                    last_mouse_y: self.last_mouse_y,
                    drag_ticks: self.drag_start_instant.elapsed().as_millis() as i64 / 20,
                    hovered_chatbox_id: self.hovered_widget_chatbox_id,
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
                    self.character_preview_model.as_ref(),
                    &self.rs_interface_model_cache,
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

        let chatbox_scroll_max = self.chatbox_scroll_max();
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
        if self.menu.open && self.menu.screen_area == 2 {
            draw_menu_into(
                &self.menu,
                &mut self.font_bold,
                &mut self.chatbox_image_producer,
                cursor_x,
                cursor_y,
            );
        }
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

    // Driven once per rendered frame instead of a dedicated 50ms thread.
    pub fn sample_mouse(&mut self, x: i32, y: i32) {
        self.mouse_detection.sample(x, y);
    }

    fn process_minimap_click(
        &mut self,
        click_x: i32,
        click_y: i32,
        world: &mut World,
        session: &Session,
    ) {
        if self.assets.minimap.state == 0 {
            let i_raw = click_x - 25 - 550;
            let j_raw = click_y - 5 - 4;
            if (0..146).contains(&i_raw) && (0..151).contains(&j_raw) {
                let i = i_raw - 73;
                let j = j_raw - 75;
                let k = ((self.camera.camera_horizontal_rotation + self.assets.minimap.rotation)
                    & 0x7ff) as usize;
                let mut sine = self.assets.rasterizer.sine[k];
                let mut cosine = self.assets.rasterizer.cosine[k];
                sine = sine * (self.assets.minimap.zoom + 256) >> 8;
                cosine = cosine * (self.assets.minimap.zoom + 256) >> 8;
                let k1 = (j * sine + i * cosine) >> 11;
                let l1 = (j * cosine - i * sine) >> 11;
                let (local_player_x, local_player_y) = {
                    let local_player = world.local_player();
                    (local_player.x, local_player.y)
                };
                let i2 = (local_player_x + k1) >> 7;
                let j2 = (local_player_y - l1) >> 7;
                let player_waypoint_x = world.local_player().waypoint_x[0];
                let player_waypoint_y = world.local_player().waypoint_y[0];
                self.do_walk_to(
                    world,
                    session,
                    1,
                    0,
                    0,
                    0,
                    player_waypoint_y,
                    0,
                    0,
                    j2,
                    player_waypoint_x,
                    true,
                    i2,
                    0,
                    Some((i, j)),
                );
            }
        }
        self.mouse_click_counter += 1;
        if self.mouse_click_counter > 1151 {
            self.mouse_click_counter = 0;
            session.send(246, |out| {
                out.put(0);
                let original_offset = out.position;
                if (crate::rand_util::rand_f64() * 2.0) as i32 == 0 {
                    out.put(101);
                }
                out.put(197);
                out.put_short((crate::rand_util::rand_f64() * 65536.0) as i32);
                out.put((crate::rand_util::rand_f64() * 256.0) as i32);
                out.put(67);
                out.put_short(14214);
                if (crate::rand_util::rand_f64() * 2.0) as i32 == 0 {
                    out.put_short(29487);
                }
                out.put_short((crate::rand_util::rand_f64() * 65536.0) as i32);
                if (crate::rand_util::rand_f64() * 2.0) as i32 == 0 {
                    out.put(220);
                }
                out.put(180);
                out.put_size_byte(out.position - original_offset);
            });
        }
    }

    pub fn handle_click(
        &mut self,
        click_x: i32,
        click_y: i32,
        world: &mut World,
        session: &Session,
    ) {
        self.pending_click_type = 1;
        self.process_minimap_click(click_x, click_y, world, session);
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

        if self.menu.open {
            let (mut x, mut y) = (click_x, click_y);
            match self.menu.screen_area {
                0 => {
                    x -= 4;
                    y -= 4;
                }
                1 => {
                    x -= 553;
                    y -= 205;
                }
                2 => {
                    x -= 17;
                    y -= 357;
                }
                _ => {}
            }
            let menu_x = self.menu.offset_x;
            let menu_y = self.menu.offset_y;
            let width = self.menu.width;
            let row_count = self.menu.row_count();
            let mut hovered_row = None;
            for row in 0..row_count {
                let row_y = menu_y + 31 + ((row_count - 1 - row) as i32) * 15;
                if x > menu_x && x < menu_x + width && y > row_y - 13 && y < row_y + 3 {
                    hovered_row = Some(row);
                }
            }
            let screen_area = self.menu.screen_area;
            self.menu.open = false;
            if screen_area == 1 {
                self.redraw_tab = true;
            }
            if screen_area == 2 {
                self.redraw_chatbox = true;
            }
            if let Some(row) = hovered_row {
                self.do_action(row, click_x, click_y, world, session);
            }
            return;
        }

        if self.menu.row_count() > 0 {
            let row = self.menu.row_count() - 1;
            if !self.try_arm_drag(row, click_x, click_y, world) {
                let row_count = self.menu.row_count() as i32;
                if (self.one_mouse_button == 1 || self.menu_row_is_add_friend(row_count - 1))
                    && row_count > 2
                {
                    self.process_menu_hovering(click_x, click_y);
                } else {
                    self.do_action(row, click_x, click_y, world, session);
                }
            }
        }
    }

    fn try_arm_drag(&mut self, row: usize, click_x: i32, click_y: i32, world: &World) -> bool {
        let action = self.menu.action_id[row];
        if !matches!(
            action,
            632 | 78 | 867 | 431 | 53 | 74 | 454 | 539 | 493 | 847 | 447 | 1125
        ) {
            return false;
        }
        let slot = self.menu.action_data2[row];
        let interface_id = self.menu.action_data3[row];
        let Some(rs_interface) = world.rs_interfaces.get(interface_id as usize) else {
            return false;
        };
        if !rs_interface.item_swappable && !rs_interface.item_deletes_dragged {
            return false;
        }
        self.drag_start_instant = std::time::Instant::now();
        self.move_item_interface_id = interface_id;
        self.move_item_slot_start = slot;
        self.active_interface_type = 2;
        self.last_mouse_x = click_x;
        self.last_mouse_y = click_y;
        if rs_interface.parent_id == world.open_interface_id {
            self.active_interface_type = 1;
        }
        if rs_interface.parent_id == world.chatbox_interface_id {
            self.active_interface_type = 3;
        }
        true
    }

    // Handled directly from the mouse-release event instead of polling.
    pub fn handle_drag_release(
        &mut self,
        cursor_x: i32,
        cursor_y: i32,
        world: &mut World,
        session: &Session,
        player_rights: i32,
    ) {
        if self.active_interface_type == 0 {
            return;
        }
        let active_interface_type = self.active_interface_type;
        self.active_interface_type = 0;
        if active_interface_type == 2 {
            self.redraw_tab = true;
        }
        if active_interface_type == 3 {
            self.redraw_chatbox = true;
        }
        let moved = cursor_x > self.last_mouse_x + 5
            || cursor_x < self.last_mouse_x - 5
            || cursor_y > self.last_mouse_y + 5
            || cursor_y < self.last_mouse_y - 5;
        let held_ticks = self.drag_start_instant.elapsed().as_millis() / 20;
        if moved && held_ticks >= 5 {
            self.last_active_inventory_interface = -1;
            let pending_scrolls = self.process_right_click(world, cursor_x, cursor_y, player_rights);
            self.apply_pending_scrolls(world, pending_scrolls);
            if self.last_active_inventory_interface == self.move_item_interface_id
                && self.move_item_slot_end != self.move_item_slot_start
            {
                let interface_id = self.move_item_interface_id as usize;
                let Some(rs_interface) = world.rs_interfaces.get(interface_id) else {
                    return;
                };
                let item_deletes_dragged = rs_interface.item_deletes_dragged;
                let mut move_item_insertion_mode = 0;
                if self.bank_insert_mode == 1 && rs_interface.content_type == 206 {
                    move_item_insertion_mode = 1;
                }
                if rs_interface
                    .inventory_item_id
                    .get(self.move_item_slot_end as usize)
                    .copied()
                    .unwrap_or(0)
                    <= 0
                {
                    move_item_insertion_mode = 0;
                }
                let Some(rs_interface) = world.rs_interfaces.get_mut(interface_id) else {
                    return;
                };
                if item_deletes_dragged {
                    let slot_start = self.move_item_slot_start as usize;
                    let slot_end = self.move_item_slot_end as usize;
                    rs_interface.inventory_item_id[slot_end] =
                        rs_interface.inventory_item_id[slot_start];
                    rs_interface.inventory_stack_size[slot_end] =
                        rs_interface.inventory_stack_size[slot_start];
                    rs_interface.inventory_item_id[slot_start] = -1;
                    rs_interface.inventory_stack_size[slot_start] = 0;
                } else if move_item_insertion_mode == 1 {
                    let mut slot_pointer = self.move_item_slot_start;
                    let target = self.move_item_slot_end;
                    while slot_pointer != target {
                        if slot_pointer > target {
                            rs_interface.swap_inventory_items(
                                slot_pointer as usize,
                                (slot_pointer - 1) as usize,
                            );
                            slot_pointer -= 1;
                        } else {
                            rs_interface.swap_inventory_items(
                                slot_pointer as usize,
                                (slot_pointer + 1) as usize,
                            );
                            slot_pointer += 1;
                        }
                    }
                } else {
                    rs_interface.swap_inventory_items(
                        self.move_item_slot_start as usize,
                        self.move_item_slot_end as usize,
                    );
                }
                let move_item_interface_id = self.move_item_interface_id;
                let move_item_slot_start = self.move_item_slot_start;
                let move_item_slot_end = self.move_item_slot_end;
                session.send(214, |out| {
                    out.put_le_short_a(move_item_interface_id);
                    out.put_byte_c(move_item_insertion_mode);
                    out.put_le_short_a(move_item_slot_start);
                    out.put_le_short(move_item_slot_end);
                });
            }
        } else {
            let row_count = self.menu.row_count() as i32;
            if (self.one_mouse_button == 1 || self.menu_row_is_add_friend(row_count - 1))
                && row_count > 2
            {
                self.process_menu_hovering(cursor_x, cursor_y);
            } else if row_count > 0 {
                let row = self.menu.row_count() - 1;
                self.do_action(row, cursor_x, cursor_y, world, session);
            }
        }
    }

    fn menu_row_is_add_friend(&self, row: i32) -> bool {
        if row < 0 {
            return false;
        }
        let Some(&action_id) = self.menu.action_id.get(row as usize) else {
            return false;
        };
        let action_id = if action_id >= 2000 {
            action_id - 2000
        } else {
            action_id
        };
        action_id == 337
    }

    // Rust-only QoL addition: the original 317 client has no mouse-wheel input at all.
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
        const WORLD_ZOOM_MIN: i32 = crate::config::WORLD_ZOOM_MIN;
        const WORLD_ZOOM_MAX: i32 = crate::config::WORLD_ZOOM_MAX;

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

    pub fn update_camera_moved_packet(
        &mut self,
        key_left: bool,
        key_right: bool,
        key_up: bool,
        key_down: bool,
        session: &Session,
    ) {
        if self.camera_moved_write_delay > 0 {
            self.camera_moved_write_delay -= 1;
        }
        if key_left || key_right || key_up || key_down {
            self.camera_moved_write = true;
        }
        if self.camera_moved_write && self.camera_moved_write_delay <= 0 {
            self.camera_moved_write_delay = 20;
            self.camera_moved_write = false;
            session.send_camera_moved(
                self.camera.camera_vertical(),
                self.camera.camera_horizontal(),
            );
        }
    }

    // Rust-only QoL: right-click inside the minimap resets its zoom to default.
    pub fn handle_right_click(&mut self, cursor_x: i32, cursor_y: i32) {
        self.pending_click_type = 2;
        if Self::over_minimap(cursor_x, cursor_y) {
            self.assets.minimap.zoom = 0;
        }
        if self.menu.row_count() == 0 {
            return;
        }
        self.process_menu_hovering(cursor_x, cursor_y);
    }

    // Only the viewport (area 0) and chatbox (area 2) regions are handled.
    fn process_menu_hovering(&mut self, cursor_x: i32, cursor_y: i32) {
        let mut width = self.font_bold.get_text_displayed_width("Choose Option");
        for row in 0..self.menu.row_count() {
            let row_width = self
                .font_bold
                .get_text_displayed_width(&self.menu.action_name[row]);
            if row_width > width {
                width = row_width;
            }
        }
        width += 8;
        let height = 15 * self.menu.row_count() as i32 + 21;
        let menu_height = 15 * self.menu.row_count() as i32 + 22;
        if cursor_x > 4 && cursor_y > 4 && cursor_x < 516 && cursor_y < 338 {
            let mut x = cursor_x - 4 - width / 2;
            if x + width > 512 {
                x = 512 - width;
            }
            if x < 0 {
                x = 0;
            }
            let mut y = cursor_y - 4;
            if y + height > 334 {
                y = 334 - height;
            }
            if y < 0 {
                y = 0;
            }
            self.menu.open = true;
            self.menu.screen_area = 0;
            self.menu.offset_x = x;
            self.menu.offset_y = y;
            self.menu.width = width;
            self.menu.height = menu_height;
        } else if cursor_x > 553 && cursor_y > 205 && cursor_x < 743 && cursor_y < 466 {
            let mut x = cursor_x - 553 - width / 2;
            if x < 0 {
                x = 0;
            } else if x + width > 190 {
                x = 190 - width;
            }
            let mut y = cursor_y - 205;
            if y < 0 {
                y = 0;
            } else if y + height > 261 {
                y = 261 - height;
            }
            self.menu.open = true;
            self.menu.screen_area = 1;
            self.menu.offset_x = x;
            self.menu.offset_y = y;
            self.menu.width = width;
            self.menu.height = menu_height;
        } else if cursor_x > 17 && cursor_y > 357 && cursor_x < 496 && cursor_y < 453 {
            let mut x = cursor_x - 17 - width / 2;
            if x < 0 {
                x = 0;
            } else if x + width > 479 {
                x = 479 - width;
            }
            let mut y = cursor_y - 357;
            if y < 0 {
                y = 0;
            } else if y + height > 96 {
                y = 96 - height;
            }
            self.menu.open = true;
            self.menu.screen_area = 2;
            self.menu.offset_x = x;
            self.menu.offset_y = y;
            self.menu.width = width;
            self.menu.height = menu_height;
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

    pub fn handle_character(&mut self, character: i32, world: &mut World, session: &Session) {
        if world.open_interface_id != -1
            && world.open_interface_id == world.report_abuse_interface_id
        {
            world.handle_report_abuse_character(character);
            self.redraw_chatbox = true;
            return;
        }
        if world.message_prompt_raised {
            if let Some(action) = world.handle_message_prompt_character(character) {
                // Local-list mutation already ran in World::add_friend/delete_friend/add_ignore/delete_ignore - only the outgoing packet is left to send.
                match action {
                    crate::net::world::FriendsListAction::AddFriend(name_as_long) => {
                        session.send(188, |out| out.put_long(name_as_long));
                    }
                    crate::net::world::FriendsListAction::DeleteFriend(name_as_long) => {
                        session.send(215, |out| out.put_long(name_as_long));
                    }
                    crate::net::world::FriendsListAction::SendPrivateMessage(target, text) => {
                        let processed = crate::text_input::process_text(&text);
                        let target_name = format_name(&long_to_name(target));
                        let displayed = crate::censor::censor(&self.assets.censor_data, &processed);
                        self.push_message(displayed, 6, Some(target_name));
                        let encoded = crate::text_input::write_to_stream(&processed);
                        session.send(126, |out| {
                            out.put(0);
                            let original_offset = out.position;
                            out.put_long(target);
                            out.put_bytes_a(0, &encoded, encoded.len());
                            out.put_size_byte(out.position - original_offset);
                        });
                        if self.private_chat_mode == 2 {
                            self.private_chat_mode = 1;
                            self.update_chat_settings = true;
                            self.send_chat_mode_packet(session);
                        }
                    }
                    crate::net::world::FriendsListAction::AddIgnore(target) => {
                        session.send(133, |out| out.put_long(target));
                    }
                    crate::net::world::FriendsListAction::DeleteIgnore(target) => {
                        session.send(74, |out| out.put_long(target));
                    }
                }
                self.redraw_tab = true;
            }
            self.redraw_chatbox = true;
            return;
        }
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
                let mut text = std::mem::take(&mut self.entered_chat_text);
                // Only ::fpson/::fpsoff are ported locally; the rest (::clientdrop/::lag/::prefetchmusic/::noclip) aren't.
                if text.starts_with("::") {
                    if session.rights == 2 {
                        if text == "::fpson" {
                            world.display_fps_and_memory = true;
                        }
                        if text == "::fpsoff" {
                            world.display_fps_and_memory = false;
                        }
                    }
                    session.send_debug_command(&text[2..]);
                } else {
                    const COLOUR_PREFIXES: [(&str, i32); 12] = [
                        ("yellow:", 0),
                        ("red:", 1),
                        ("green:", 2),
                        ("cyan:", 3),
                        ("purple:", 4),
                        ("white:", 5),
                        ("flash1:", 6),
                        ("flash2:", 7),
                        ("flash3:", 8),
                        ("glow1:", 9),
                        ("glow2:", 10),
                        ("glow3:", 11),
                    ];
                    const EFFECT_PREFIXES: [(&str, i32); 5] = [
                        ("wave:", 1),
                        ("wave2:", 2),
                        ("shake:", 3),
                        ("scroll:", 4),
                        ("slide:", 5),
                    ];
                    let mut colour = 0;
                    let lower = text.to_lowercase();
                    for (prefix, value) in COLOUR_PREFIXES {
                        if lower.starts_with(prefix) {
                            colour = value;
                            text = text[prefix.len()..].to_string();
                            break;
                        }
                    }
                    let mut effect = 0;
                    let lower = text.to_lowercase();
                    for (prefix, value) in EFFECT_PREFIXES {
                        if lower.starts_with(prefix) {
                            effect = value;
                            text = text[prefix.len()..].to_string();
                            break;
                        }
                    }
                    let encoded = crate::text_input::write_to_stream(&text);
                    session.send_public_chat(effect, colour, &encoded);
                    let displayed = crate::censor::censor(
                        &self.assets.censor_data,
                        &crate::text_input::process_text(&text),
                    );
                    let player = world.local_player_mut();
                    player.overhead_text_message = Some(displayed.clone());
                    player.chat_colour = colour;
                    player.chat_effect = effect;
                    player.text_cycle = 150;
                    let name = match session.rights {
                        2 => format!("@cr2@{}", self.player_name),
                        1 => format!("@cr1@{}", self.player_name),
                        _ => self.player_name.clone(),
                    };
                    self.push_message(displayed, 2, Some(name));
                    if self.public_chat_mode == 2 {
                        self.public_chat_mode = 3;
                        self.update_chat_settings = true;
                        session.send_chat_mode(
                            self.public_chat_mode,
                            self.private_chat_mode,
                            self.trade_mode,
                        );
                    }
                }
            }
        } else if let Some(c) = char::from_u32(character as u32) {
            if self.entered_chat_text.len() < 80 && !c.is_control() {
                self.entered_chat_text.push(c);
            }
        }
        self.redraw_chatbox = true;
    }
}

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

// OnDemandFetcher's dataType order is [model, anim, midi, map], and caches[dataType+1] in Java, so maps are idx4/store5.
struct MapBlock {
    block_x: i32,
    block_y: i32,
    terrain_id: i32,
    object_id: i32,
    distance: i32,
}

fn load_map_file(cache: &mut FileCache, id: i32) -> Option<Vec<u8>> {
    if id == -1 {
        return None;
    }
    cache
        .decompress(id)
        .and_then(|data| gunzip(&data))
        .or_else(|| crate::ondemand::fetch_blocking(3, id, std::time::Duration::from_secs(5)))
}

type MapBlockData = (Option<Vec<u8>>, Option<Vec<u8>>);

fn fetch_map_blocks(cache_dir: &Path, blocks: &[MapBlock]) -> Vec<MapBlockData> {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    if blocks.is_empty() {
        return Vec::new();
    }
    let worker_count = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(blocks.len())
        .min(8);
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<MapBlockData>> = Mutex::new(vec![(None, None); blocks.len()]);

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| {
                let mut cache = open_map_cache(cache_dir);
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= blocks.len() {
                        break;
                    }
                    let block = &blocks[index];
                    let terrain = load_map_file(&mut cache, block.terrain_id);
                    let object = load_map_file(&mut cache, block.object_id);
                    results.lock().unwrap()[index] = (terrain, object);
                }
            });
        }
    });

    results.into_inner().unwrap()
}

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

fn open_midi_cache(cache_dir: &Path) -> FileCache {
    use std::fs::OpenOptions;
    let data_file = OpenOptions::new()
        .read(true)
        .open(cache_dir.join("main_file_cache.dat"))
        .expect("cache dat missing");
    let index_file = OpenOptions::new()
        .read(true)
        .open(cache_dir.join("main_file_cache.idx3"))
        .expect("cache idx3 missing");
    FileCache::new(data_file, index_file, 4)
}

fn set_widget_text(world: &mut World, child_id: i32, text: &str, action_type: i32) {
    if let Some(child) = world.rs_interfaces.get_mut(child_id as usize) {
        child.text_default = Some(text.to_string());
        child.action_type = action_type;
    }
}

// On-demand file types are stored gzip-compressed on top of FileCache - matches OnDemandFetcher::get_next_node's gunzip step.
fn gunzip(data: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    GzDecoder::new(data).read_to_end(&mut output).ok()?;
    Some(output)
}

fn draw_viewport_placeholder(viewport: &mut DrawingArea) {
    viewport.draw_filled_rectangle(0, 0, VIEWPORT_WIDTH, VIEWPORT_HEIGHT / 2, 0x87ceeb);
    viewport.draw_filled_rectangle(
        0,
        VIEWPORT_HEIGHT / 2,
        VIEWPORT_WIDTH,
        VIEWPORT_HEIGHT / 2,
        0x3a6b2a,
    );
}

fn draw_menu_into(
    menu: &Menu,
    font_bold: &mut GameFont,
    screen: &mut DrawingArea,
    cursor_x: i32,
    cursor_y: i32,
) {
    let offset_x = menu.offset_x;
    let offset_y = menu.offset_y;
    let width = menu.width;
    let height = menu.height;
    // Area 0 draws straight onto the full screen buffer (not a local sub-producer like the
    // other areas), so its offsets need the viewport's own (4, 4) placement added back in.
    let (draw_x, draw_y) = if menu.screen_area == 0 {
        (offset_x + 4, offset_y + 4)
    } else {
        (offset_x, offset_y)
    };
    let colour = 0x5d5447;
    screen.draw_filled_rectangle(draw_x, draw_y, width, height, colour);
    screen.draw_filled_rectangle(draw_x + 1, draw_y + 1, width - 2, 16, 0);
    screen.draw_unfilled_rectangle(draw_x + 1, width - 2, height - 19, 0, draw_y + 18);
    font_bold.draw_text(screen, "Choose Option", draw_x + 3, draw_y + 14, colour);
    let mut x = cursor_x;
    let mut y = cursor_y;
    match menu.screen_area {
        0 => {
            x -= 4;
            y -= 4;
        }
        1 => {
            x -= 553;
            y -= 205;
        }
        2 => {
            x -= 17;
            y -= 357;
        }
        _ => {}
    }
    let row_count = menu.row_count();
    for action in 0..row_count {
        let action_y = offset_y + 31 + ((row_count - 1 - action) as i32) * 15;
        let draw_action_y = draw_y + 31 + ((row_count - 1 - action) as i32) * 15;
        let action_colour =
            if x > offset_x && x < offset_x + width && y > action_y - 13 && y < action_y + 3 {
                0xffff00
            } else {
                0xffffff
            };
        let name = &menu.action_name[action];
        font_bold.draw_text_with_potential_shadow(
            screen,
            name,
            draw_x + 3,
            draw_action_y,
            action_colour,
            true,
        );
    }
}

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
            // Not read by interface_is_active (the only use of `ctx` here).
            at_inventory: (0, 0, 0),
            hovered_viewport_id: 0,
            hovered_tab_id: 0,
            hovered_chatbox_id: 0,
            item_selected: false,
            last_item_selected_slot: 0,
            last_item_selected_interface: 0,
            active_interface_type: 0,
            move_item_interface_id: 0,
            move_item_slot_start: 0,
            cursor_x: 0,
            cursor_y: 0,
            last_mouse_x: 0,
            last_mouse_y: 0,
            drag_ticks: 0,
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
    character_preview_model: Option<&crate::model::Model>,
    model_cache: &std::cell::RefCell<crate::collection::Cache<crate::model::Model>>,
    ctx: &InterfaceScriptContext,
    rs_interface: &RSInterface,
    scroll: i32,
    x: i32,
    y: i32,
) {
    if rs_interface.type_ != 0 {
        return;
    }
    if rs_interface.hover_only
        && ctx.hovered_viewport_id != rs_interface.id
        && ctx.hovered_tab_id != rs_interface.id
        && ctx.hovered_chatbox_id != rs_interface.id
    {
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
            // `cache` is only borrowed immutably here, so this clamp is local, not persisted; build_interface_menu re-applies the same clamp for its own hit-testing.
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
                character_preview_model,
                model_cache,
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
            draw_inventory_grid(
                target,
                items,
                rasterizer,
                font_small,
                child,
                child_x,
                child_y,
                ctx.at_inventory,
                ctx,
            );
        } else if child.type_ == 3 {
            let hover = ctx.hovered_viewport_id == child.id
                || ctx.hovered_tab_id == child.id
                || ctx.hovered_chatbox_id == child.id;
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
                    character_preview_model.cloned(),
                    model_cache,
                    ctx.var_bits,
                    &ctx.world.interface_settings,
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
                    character_preview_model.cloned(),
                    model_cache,
                    ctx.var_bits,
                    &ctx.world.interface_settings,
                )
            } else {
                None
            };
            if let Some(model) = model {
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

// Done at draw time instead, since GameScreen's fonts don't exist until after unpack runs.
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
    let hover = ctx.hovered_viewport_id == child.id
        || ctx.hovered_tab_id == child.id
        || ctx.hovered_chatbox_id == child.id;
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

    for n in 1..=5 {
        let placeholder = format!("%{n}");
        while let Some(pos) = text.find(&placeholder) {
            let raw = parse_interface_opcode(child, n - 1, ctx, items);
            let value = interface_int_to_string(raw);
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

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn draw_inventory_grid(
    target: &mut DrawingArea,
    items: &crate::definition::ItemDefinitionIndex,
    rasterizer: &mut Rasterizer,
    font: &mut GameFont,
    interface: &RSInterface,
    x: i32,
    y: i32,
    at_inventory: (i32, i32, i32),
    ctx: &InterfaceScriptContext,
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
                let (flash_type, flash_interface, flash_index) = at_inventory;
                let flashed = flash_type != 0
                    && flash_index == item as i32
                    && flash_interface == interface.id;
                let dragging_this = ctx.active_interface_type != 0
                    && ctx.move_item_slot_start == item as i32
                    && ctx.move_item_interface_id == interface.id;
                let outline_colour = if ctx.item_selected
                    && ctx.last_item_selected_slot == item as i32
                    && ctx.last_item_selected_interface == interface.id
                {
                    0xffffff
                } else {
                    0
                };
                let (mut difference_x, mut difference_y) = (0, 0);
                if dragging_this {
                    difference_x = ctx.cursor_x - ctx.last_mouse_x;
                    difference_y = ctx.cursor_y - ctx.last_mouse_y;
                    if (-5..5).contains(&difference_x) {
                        difference_x = 0;
                    }
                    if (-5..5).contains(&difference_y) {
                        difference_y = 0;
                    }
                    if ctx.drag_ticks < 5 {
                        difference_x = 0;
                        difference_y = 0;
                    }
                }
                let sprite =
                    item_definition::get_sprite(items, rasterizer, item_id, stack_size, outline_colour);
                match &sprite {
                    Some(sprite) if dragging_this => {
                        sprite.draw_image_alpha(target, tile_x + difference_x, tile_y + difference_y)
                    }
                    Some(sprite) if flashed => sprite.draw_image_alpha(target, tile_x, tile_y),
                    Some(sprite) => sprite.draw_image(target, tile_x, tile_y),
                    None => target.draw_filled_rectangle(tile_x, tile_y, 32, 32, 0x333333),
                }
                let stackable = sprite.is_some_and(|s| s.max_width == 33);
                if stackable || stack_size != 1 {
                    font.draw_text(
                        target,
                        &get_amount_string(stack_size),
                        tile_x + 1 + difference_x,
                        tile_y + 10 + difference_y,
                        0,
                    );
                    font.draw_text(
                        target,
                        &get_amount_string(stack_size),
                        tile_x + difference_x,
                        tile_y + 9 + difference_y,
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

// Stub - needs the friends-list/world-switcher state this port doesn't track yet.
fn draw_friends_list_or_welcome_screen(_rs_interface: &RSInterface) {}

// Bundles what Client.parseInterfaceOpcode() reads from World/GameAssets, so draw_interface/draw_interface_text/animate_interface gain one parameter apiece instead of half a dozen.
struct InterfaceScriptContext<'a> {
    world: &'a World,
    var_bits: &'a [crate::definition::VarBit],
    at_inventory: (i32, i32, i32),
    hovered_viewport_id: i32,
    hovered_tab_id: i32,
    hovered_chatbox_id: i32,
    item_selected: bool,
    last_item_selected_slot: i32,
    last_item_selected_interface: i32,
    active_interface_type: i32,
    move_item_interface_id: i32,
    move_item_slot_start: i32,
    cursor_x: i32,
    cursor_y: i32,
    last_mouse_x: i32,
    last_mouse_y: i32,
    drag_ticks: i64,
}

fn bitfield_max_value(index: usize) -> i32 {
    let mut total_exp: i32 = 2;
    for _ in 0..index {
        total_exp = total_exp.wrapping_add(total_exp);
    }
    total_exp.wrapping_sub(1)
}

// Java wraps the interpreter in try/catch and returns -1 on any exception; mirrored here as bounds-checked accesses that bail out to -1.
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

fn combat_level_difference_colour(local_level: i32, other_level: i32) -> &'static str {
    let difference = local_level - other_level;
    if difference < -9 {
        "@red@"
    } else if difference < -6 {
        "@or3@"
    } else if difference < -3 {
        "@or2@"
    } else if difference < 0 {
        "@or1@"
    } else if difference > 9 {
        "@gre@"
    } else if difference > 6 {
        "@gr3@"
    } else if difference > 3 {
        "@gr2@"
    } else if difference > 0 {
        "@gr1@"
    } else {
        "@yel@"
    }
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
