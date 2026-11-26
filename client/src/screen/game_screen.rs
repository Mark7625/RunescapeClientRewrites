use std::collections::VecDeque;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;

use crate::boot::GameAssets;
use crate::cache::{Archive, FileCache};
use crate::camera::Camera;
use crate::definition::item_definition;
use crate::gfx::{DrawingArea, GameFont, IndexedImage};
use crate::net::world::World;
use crate::net::Session;
use crate::region::Region;
use crate::rs_interface::RSInterface;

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
    last_processed_game_tick: i32,

    viewport: DrawingArea,
    tab_image_producer: DrawingArea,
    chatbox_image_producer: DrawingArea,
    top_side_icon_image_producer: DrawingArea,
    bottom_side_icon_image_producer: DrawingArea,
    chat_setting_image_producer: DrawingArea,

    font_small: GameFont,
    font_plain: GameFont,
    font_bold: GameFont,

    pub tick: i32,
    current_tab_id: i32,
    // Last-seen World::current_tab_id, used purely to detect when the SERVER changes tabs
    // (opcode 106) without stomping on a tab the user just clicked locally - see tick().
    last_world_current_tab_id: i32,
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
            let data = cache.decompress(1).expect("failed to decompress title archive");
            Archive::new(data)
        };
        let font_small = GameFont::new("p11_full", &archive_title, false);
        let font_plain = GameFont::new("p12_full", &archive_title, false);
        let font_bold = GameFont::new("b12_full", &archive_title, false);

        let mut viewport = DrawingArea::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT);
        draw_viewport_placeholder(&mut viewport);

        let mut screen = GameScreen {
            assets,
            cache_dir: cache_dir.to_path_buf(),
            camera: Camera::new(),
            region: None,
            viewport_initialised: false,
            last_processed_game_tick: -1,
            viewport,
            tab_image_producer: DrawingArea::new(190, 261),
            chatbox_image_producer: DrawingArea::new(479, 96),
            top_side_icon_image_producer: DrawingArea::new(249, 45),
            bottom_side_icon_image_producer: DrawingArea::new(269, 37),
            chat_setting_image_producer: DrawingArea::new(496, 50),
            font_small,
            font_plain,
            font_bold,
            tick: 0,
            current_tab_id: 3,
            last_world_current_tab_id: 3,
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

        // Entity::process_walking_step's step size assumes one call per real game tick (world.tick,
        // bumped once per opcode-81 packet), not once per render frame.
        if world.tick != self.last_processed_game_tick {
            self.last_processed_game_tick = world.tick;
            world.process_entity_movement(&self.assets.animation_sequences);
        }

        if self.tab_interface_ids != world.tab_interface_ids {
            self.tab_interface_ids = world.tab_interface_ids;
            self.redraw_tab = true;
            self.draw_tab_icons = true;
        }

        let inventory_overlay = (world.inventory_overlay_interface_id != -1).then_some(world.inventory_overlay_interface_id as usize);
        if self.inventory_overlay_interface_id != inventory_overlay {
            self.inventory_overlay_interface_id = inventory_overlay;
            self.redraw_tab = true;
            self.draw_tab_icons = true;
        }

        let chatbox_interface = (world.chatbox_interface_id != -1).then_some(world.chatbox_interface_id as usize);
        if self.chatbox_interface_id != chatbox_interface {
            self.chatbox_interface_id = chatbox_interface;
            self.redraw_chatbox = true;
        }

        let dialog = (world.dialog_id != -1).then_some(world.dialog_id as usize);
        if self.dialog_id != dialog {
            self.dialog_id = dialog;
            self.redraw_chatbox = true;
        }

        self.walkable_interface_id = (world.walkable_interface_id != -1).then_some(world.walkable_interface_id as usize);
        self.open_interface_id = (world.open_interface_id != -1).then_some(world.open_interface_id as usize);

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
    }

    pub fn push_message(&mut self, text: String, type_: i32, name: Option<String>) {
        self.chat_messages.push_front(ChatMessage { type_, name, text });
        self.chat_messages.truncate(100);
        self.redraw_chatbox = true;
    }

    // Port of Client.loadRegion(), minus object/wall placement and the instanced/construct-map
    // path (opcode 241, never sent in this port).
    fn load_region(&mut self, region_x: i32, region_y: i32, plane: i32) {
        let base_x = (region_x - 6) * 8;
        let base_y = (region_y - 6) * 8;

        if self.region.is_none() {
            self.region = Some(Region::new(vec![vec![vec![0i32; 104]; 104]; 4], vec![vec![vec![0i32; 105]; 105]; 4]));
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

        let cosine = self.assets.rasterizer.cosine.clone();
        let mut map_cache = open_map_cache(&self.cache_dir);
        let mut missing_blocks = Vec::new();
        for x in (region_x - 6) / 8..=(region_x + 6) / 8 {
            for y in (region_y - 6) / 8..=(region_y + 6) / 8 {
                let block_x = x * 64 - base_x;
                let block_y = y * 64 - base_y;
                let terrain_id = self.assets.on_demand.get_map_id(0, x, y);
                let data = if terrain_id != -1 { map_cache.decompress(terrain_id).and_then(|d| gunzip(&d)) } else { None };
                if let Some(data) = &data {
                    region.load_terrain_block(data, block_y, block_x, base_x, base_y, &mut self.assets.collision_maps, &cosine);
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

        region.create_region(&mut self.assets.collision_maps, &mut self.assets.world_controller, &self.assets.floor_definitions, &mut self.assets.rasterizer);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, screen: &mut DrawingArea, world: &mut World, key_left: bool, key_right: bool, key_up: bool, key_down: bool) {
        let sine = self.assets.rasterizer.sine.clone();
        let cosine = self.assets.rasterizer.cosine.clone();
        let (local_x, local_y) = { let local = world.local_player(); (local.x, local.y) };
        let nearby_players: Vec<(i32, i32)> =
            (0..world.local_player_count).filter_map(|i| world.players[world.local_players[i] as usize].as_ref()).map(|p| (p.x, p.y)).collect();
        let nearby_npcs: Vec<(i32, i32)> =
            (0..world.npc_count).filter_map(|i| world.npcs[world.npc_ids[i] as usize].as_ref()).map(|n| (n.x, n.y)).collect();

        if world.region_dirty {
            world.region_dirty = false;
            self.load_region(world.region_x, world.region_y, world.plane);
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
            self.assets.world_controller.setup_viewport(&sine, &cosine, 500, 800, VIEWPORT_WIDTH, VIEWPORT_HEIGHT, &ai);
        }

        if let Some(region) = &self.region {
            self.camera.set_standard_camera_position(local_x, local_y, world.plane, &region.render_rule_flags, &region.vertex_heights, key_left, key_right, key_up, key_down);
            self.camera.update_eye_position(&sine, &cosine, world.plane, &region.render_rule_flags, &region.vertex_heights);
            self.assets.rasterizer.set_bounds(VIEWPORT_WIDTH, VIEWPORT_HEIGHT);
            // Clear first - unlike Java's canvas, terrain here doesn't cover every pixel yet.
            self.viewport.clear();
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
            );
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
            if animate_interface(world, &self.assets.animation_sequences, self.animation_time_passed, id) {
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
            if animate_interface(world, &self.assets.animation_sequences, self.animation_time_passed, id) {
                self.redraw_chatbox = true;
            }
        }

        if self.redraw_chatbox {
            self.draw_chat_area(world);
            self.chatbox_image_producer.blit_onto(screen, 17, 357);
            self.redraw_chatbox = false;
        }

        self.assets.minimap.update_image_producer(0, local_x, local_y, &nearby_players, &nearby_npcs, &sine, &cosine);
        self.assets.minimap.draw(screen);

        if self.draw_tab_icons {
            self.draw_tab_icon_strip();
            self.top_side_icon_image_producer.blit_onto(screen, 516, 160);
            self.bottom_side_icon_image_producer.blit_onto(screen, 496, 466);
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
        if let Some(id) = self.walkable_interface_id {
            animate_interface(world, &self.assets.animation_sequences, self.animation_time_passed, id);
            if let Some(root) = world.rs_interfaces.get(id) {
                draw_interface(screen, &world.rs_interfaces, &self.assets.item_definition_index, &self.assets.entity_definition_index, &self.assets.animation_sequences, &self.assets.rasterizer.sine, &self.assets.rasterizer.cosine, &mut self.font_plain, &self.assets.scroll_bar_up, &self.assets.scroll_bar_down, root, 0, 4, 4);
            }
        }
        if let Some(id) = self.open_interface_id {
            animate_interface(world, &self.assets.animation_sequences, self.animation_time_passed, id);
            if let Some(root) = world.rs_interfaces.get(id) {
                draw_interface(screen, &world.rs_interfaces, &self.assets.item_definition_index, &self.assets.entity_definition_index, &self.assets.animation_sequences, &self.assets.rasterizer.sine, &self.assets.rasterizer.cosine, &mut self.font_plain, &self.assets.scroll_bar_up, &self.assets.scroll_bar_down, root, 0, 4, 4);
            }
        }
    }

    fn draw_tab_area(&mut self, world: &World) {
        self.assets.inventory_background_image.draw(&mut self.tab_image_producer, 0, 0);
        let interface_id = if let Some(id) = self.inventory_overlay_interface_id {
            Some(id)
        } else if self.tab_interface_ids[self.current_tab_id as usize] != -1 {
            Some(self.tab_interface_ids[self.current_tab_id as usize] as usize)
        } else {
            None
        };
        if let Some(interface_id) = interface_id {
            if let Some(root) = world.rs_interfaces.get(interface_id) {
                draw_interface(&mut self.tab_image_producer, &world.rs_interfaces, &self.assets.item_definition_index, &self.assets.entity_definition_index, &self.assets.animation_sequences, &self.assets.rasterizer.sine, &self.assets.rasterizer.cosine, &mut self.font_plain, &self.assets.scroll_bar_up, &self.assets.scroll_bar_down, root, 0, 0, 0);
            }
        }
    }

    fn draw_chat_area(&mut self, world: &World) {
        self.assets.chat_background_image.draw(&mut self.chatbox_image_producer, 0, 0);

        let interface_id = self.chatbox_interface_id.or(self.dialog_id);
        if let Some(interface_id) = interface_id {
            if let Some(root) = world.rs_interfaces.get(interface_id) {
                draw_interface(&mut self.chatbox_image_producer, &world.rs_interfaces, &self.assets.item_definition_index, &self.assets.entity_definition_index, &self.assets.animation_sequences, &self.assets.rasterizer.sine, &self.assets.rasterizer.cosine, &mut self.font_plain, &self.assets.scroll_bar_up, &self.assets.scroll_bar_down, root, 0, 0, 0);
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
                    self.font_plain.draw_text(&mut self.chatbox_image_producer, &message.text, 4, y, 0);
                    row_count += 1;
                }
                1 | 2 => {
                    let name = message.name.as_deref().unwrap_or("");
                    let x = 4;
                    self.font_plain.draw_text(&mut self.chatbox_image_producer, &format!("{name}:"), x, y, 0);
                    let x = x + self.font_plain.get_text_displayed_width(name) + 8;
                    self.font_plain.draw_text(&mut self.chatbox_image_producer, &message.text, x, y, 255);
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
        self.font_plain.draw_text(&mut self.chatbox_image_producer, &format!("{name}:"), 4, 90, 0);
        let x = 6 + self.font_plain.get_text_displayed_width(&format!("{name}: "));
        self.font_plain.draw_text(&mut self.chatbox_image_producer, &format!("{}*", self.entered_chat_text), x, 90, 255);
        self.chatbox_image_producer.draw_horizontal_line(77, 0, 479, 0);
    }

    fn draw_tab_icon_strip(&mut self) {
        let a = &self.assets;
        self.top_side_icon_image_producer.clear();
        a.back_hmid_1_image.draw(&mut self.top_side_icon_image_producer, 0, 0);
        if self.tab_interface_ids[self.current_tab_id as usize] != -1 {
            match self.current_tab_id {
                0 => a.red_stone_1.draw(&mut self.top_side_icon_image_producer, 22, 10),
                1 => a.red_stone_2.draw(&mut self.top_side_icon_image_producer, 54, 8),
                2 => a.red_stone_2.draw(&mut self.top_side_icon_image_producer, 82, 8),
                3 => a.red_stone_3.draw(&mut self.top_side_icon_image_producer, 110, 8),
                4 => a.red_stone_2_2.draw(&mut self.top_side_icon_image_producer, 153, 8),
                5 => a.red_stone_2_2.draw(&mut self.top_side_icon_image_producer, 181, 8),
                6 => a.red_stone_1_2.draw(&mut self.top_side_icon_image_producer, 209, 9),
                _ => {}
            }
        }
        const TOP_ICON_POS: [(i32, i32); 7] = [(29, 13), (53, 11), (82, 11), (115, 12), (153, 13), (180, 11), (208, 13)];
        for (i, &(x, y)) in TOP_ICON_POS.iter().enumerate() {
            if self.tab_interface_ids[i] != -1 && (self.flashing_sidebar != i as i32 || self.tick % 20 < 10) {
                if let Some(sprite) = a.side_icon_image.get(i) {
                    sprite.draw(&mut self.top_side_icon_image_producer, x, y);
                }
            }
        }

        self.bottom_side_icon_image_producer.clear();
        a.back_base_2_image.draw(&mut self.bottom_side_icon_image_producer, 0, 0);
        if self.tab_interface_ids[self.current_tab_id as usize] != -1 {
            match self.current_tab_id {
                7 => a.red_stone_1_3.draw(&mut self.bottom_side_icon_image_producer, 42, 0),
                8 => a.red_stone_2_3.draw(&mut self.bottom_side_icon_image_producer, 74, 0),
                9 => a.red_stone_2_3.draw(&mut self.bottom_side_icon_image_producer, 102, 0),
                10 => a.red_stone_3_2.draw(&mut self.bottom_side_icon_image_producer, 130, 1),
                11 => a.red_stone_2_4.draw(&mut self.bottom_side_icon_image_producer, 173, 0),
                12 => a.red_stone_2_4.draw(&mut self.bottom_side_icon_image_producer, 201, 0),
                13 => a.red_stone_1_4.draw(&mut self.bottom_side_icon_image_producer, 229, 0),
                _ => {}
            }
        }
        const BOTTOM_ICON_POS: [(i32, i32); 7] = [(74, 2), (102, 3), (137, 4), (174, 2), (201, 2), (226, 2), (0, 0)];
        for (slot, &(x, y)) in BOTTOM_ICON_POS.iter().enumerate().take(6) {
            let tab = slot + 8;
            if self.tab_interface_ids[tab] != -1 && (self.flashing_sidebar != tab as i32 || self.tick % 20 < 10) {
                if let Some(sprite) = a.side_icon_image.get(slot + 7) {
                    sprite.draw(&mut self.bottom_side_icon_image_producer, x, y);
                }
            }
        }
    }

    fn draw_chat_settings(&mut self) {
        self.assets.back_base_1_image.draw(&mut self.chat_setting_image_producer, 0, 0);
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
            if click_x >= x1 && click_x <= x2 && click_y >= y1 && click_y < y2 && self.tab_interface_ids[tab] != -1 {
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
        }
    }

    fn send_chat_mode_packet(&mut self, session: &Session) {
        self.update_chat_settings = true;
        self.redraw_chatbox = true;
        session.send_chat_mode(self.public_chat_mode, self.private_chat_mode, self.trade_mode);
    }

    // Typed chat is local-only for now: it echoes into the input line and, on Enter, into the
    // player's own chat log. The real outgoing chat packet encodes the message through
    // TextInput.writeToStream (a Huffman-style text compressor) which is its own subsystem and
    // isn't ported yet - see AGENTS.md.
    pub fn handle_character(&mut self, character: i32) {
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

fn open_title_cache(cache_dir: &Path) -> FileCache {
    use std::fs::OpenOptions;
    let data_file = OpenOptions::new().read(true).open(cache_dir.join("main_file_cache.dat")).expect("cache dat missing");
    let index_file = OpenOptions::new().read(true).open(cache_dir.join("main_file_cache.idx0")).expect("cache idx0 missing");
    FileCache::new(data_file, index_file, 1)
}

// OnDemandFetcher's dataType order is [model, anim, midi, map] (see ondemand.rs's version_names/
// crc_names) and caches[dataType+1] in Java, so maps are idx4/store5 - idx3/store4 is midi.
fn open_map_cache(cache_dir: &Path) -> FileCache {
    use std::fs::OpenOptions;
    let data_file = OpenOptions::new().read(true).open(cache_dir.join("main_file_cache.dat")).expect("cache dat missing");
    let index_file = OpenOptions::new().read(true).open(cache_dir.join("main_file_cache.idx4")).expect("cache idx4 missing");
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
    viewport.draw_filled_rectangle(0, VIEWPORT_HEIGHT / 2, VIEWPORT_WIDTH, VIEWPORT_HEIGHT / 2, 0x3a6b2a);
}

// Port of Client.animateInterface(): advances type-6 (3D model) children through their
// AnimationSequence, recursing into type-1 containers. Returns true if anything actually
// advanced a frame (the caller uses that to decide whether a redraw is needed).
fn animate_interface(world: &mut World, animations: &[crate::definition::AnimationSequence], time_passed: i32, interface_id: usize) -> bool {
    let mut animated = false;
    let Some(target) = world.rs_interfaces.get(interface_id) else { return false };
    let child_ids = target.children.clone();
    for child_index in child_ids {
        let child_index = child_index as usize;
        let Some(child) = world.rs_interfaces.get(child_index) else { continue };
        if child.type_ == 1 {
            animated |= animate_interface(world, animations, time_passed, child_index);
            continue;
        }
        if child.type_ != 6 || (child.animation_id_default == -1 && child.animation_id_active == -1) {
            continue;
        }
        let active = interface_is_active(child);
        let animation_id = if active { child.animation_id_active } else { child.animation_id_default };
        if animation_id == -1 {
            continue;
        }
        let Some(animation) = animations.get(animation_id as usize) else { continue };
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
#[allow(clippy::too_many_arguments)]
fn draw_interface(
    target: &mut DrawingArea,
    cache: &[RSInterface],
    items: &crate::definition::ItemDefinitionIndex,
    entities: &crate::definition::EntityDefinitionIndex,
    animations: &[crate::definition::AnimationSequence],
    sine: &[i32],
    cosine: &[i32],
    font: &mut GameFont,
    scroll_bar_up: &IndexedImage,
    scroll_bar_down: &IndexedImage,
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
        let Some(child) = cache.get(child_index as usize) else { continue };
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
                sine,
                cosine,
                font,
                scroll_bar_up,
                scroll_bar_down,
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
            draw_inventory_grid(target, items, font, child, child_x, child_y);
        } else if child.type_ == 3 {
            let hover = false;
            let active = interface_is_active(child);
            let mut colour = if active { child.colour_active } else { child.colour_default };
            let hover_colour = if active { child.colour_active_hover } else { child.colour_default_hover };
            if hover && hover_colour != 0 {
                colour = hover_colour;
            }
            if child.alpha == 0 {
                if child.filled {
                    target.draw_filled_rectangle(child_x, child_y, child.width, child.height, colour);
                } else {
                    target.draw_unfilled_rectangle(child_y, child.width, child.height, colour, child_x);
                }
            } else if child.filled {
                target.draw_filled_rectangle_alpha(colour, child_y, child.width, child.height, 256 - (child.alpha & 0xff), child_x);
            } else {
                target.draw_unfilled_rectangle_alpha(child_y, child.height, 256 - (child.alpha & 0xff), colour, child.width, child_x);
            }
        } else if child.type_ == 4 {
            draw_interface_text(target, font, child, child_x, child_y);
        } else if child.type_ == 5 {
            let active = interface_is_active(child);
            let sprite = if active { &child.sprite_active } else { &child.sprite_default };
            if let Some(sprite) = sprite {
                sprite.draw_image(target, child_x, child_y);
            }
        } else if child.type_ == 6 {
            // Java also swaps Rasterizer.centreX/Y to the widget's centre and restores them
            // after rendering - skipped since nothing else reads those fields while the model
            // render itself is a no-op stub.
            let model_sine = (sine[child.model_rotation_x as usize] as i64 * child.model_zoom as i64 >> 16) as i32;
            let model_cosine = (cosine[child.model_rotation_x as usize] as i64 * child.model_zoom as i64 >> 16) as i32;
            let active = interface_is_active(child);
            let anim = if active { child.animation_id_active } else { child.animation_id_default };
            let model = if anim == -1 {
                child.get_animated_model(-1, -1, active, entities, items, None)
            } else if let Some(animation) = animations.get(anim as usize) {
                let frame = child.animation_frame as usize;
                child.get_animated_model(
                    animation.secondary_frames.get(frame).copied().unwrap_or(-1),
                    animation.primary_frames.get(frame).copied().unwrap_or(-1),
                    active,
                    entities,
                    items,
                    None,
                )
            } else {
                None
            };
            if let Some(model) = model {
                model.render_single(child.model_rotation_y, 0, child.model_rotation_x, 0, model_sine, model_cosine);
            }
        } else if child.type_ == 7 {
            draw_item_names(target, items, font, child, child_x, child_y);
        }
    }

    target.set_drawing_area(clip.3, clip.0, clip.2, clip.1);
}

fn draw_interface_text(target: &mut DrawingArea, font: &mut GameFont, child: &RSInterface, x: i32, y: i32) {
    let Some(default_text) = &child.text_default else { return };
    let hover = false;
    let active = interface_is_active(child);
    let mut text = if active && child.text_active.as_ref().is_some_and(|t| !t.is_empty()) {
        child.text_active.clone().unwrap()
    } else {
        default_text.clone()
    };
    let mut colour = if active { child.colour_active } else { child.colour_default };
    let hover_colour = if active { child.colour_active_hover } else { child.colour_default_hover };
    if hover && hover_colour != 0 {
        colour = hover_colour;
    }

    // %1-%5 placeholders substitute server-tracked values (skills, varps, settings) via
    // parseInterfaceOpcode - stubbed (see its own comment), so they always resolve to "0".
    for n in 1..=5 {
        let placeholder = format!("%{n}");
        while let Some(pos) = text.find(&placeholder) {
            let value = interface_int_to_string(parse_interface_opcode(child, n - 1));
            text = format!("{}{}{}", &text[..pos], value, &text[pos + placeholder.len()..]);
        }
    }

    let mut y = y + font.font_height;
    while !text.is_empty() {
        let (line, rest) = match text.find("\\n") {
            Some(pos) => (text[..pos].to_string(), text[pos + 2..].to_string()),
            None => (text.clone(), String::new()),
        };
        if child.text_centred {
            font.draw_centred_text_with_potential_shadow(target, &line, x + child.width / 2, y, colour, child.text_shadowed);
        } else {
            font.draw_text_with_potential_shadow(target, &line, x, y, colour, child.text_shadowed);
        }
        text = rest;
        y += font.font_height;
    }
}

fn draw_inventory_grid(target: &mut DrawingArea, items: &crate::definition::ItemDefinitionIndex, font: &mut GameFont, interface: &RSInterface, x: i32, y: i32) {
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
                let stack_size = interface.inventory_stack_size.get(item).copied().unwrap_or(1);
                match item_definition::get_sprite(items, item_id, stack_size, 0) {
                    Some(sprite) => sprite.draw_image(target, tile_x, tile_y),
                    None => target.draw_filled_rectangle(tile_x, tile_y, 32, 32, 0x333333),
                }
                if stack_size != 1 {
                    font.draw_text(target, &get_amount_string(stack_size), tile_x + 1, tile_y + 10, 0);
                    font.draw_text(target, &get_amount_string(stack_size), tile_x, tile_y + 9, 0xffff00);
                }
            } else if let Some(sprite) = interface.sprites.get(item).and_then(|s| s.as_ref()) {
                sprite.draw_image(target, tile_x, tile_y);
            }
            item += 1;
        }
    }
}

fn draw_item_names(target: &mut DrawingArea, items: &crate::definition::ItemDefinitionIndex, font: &mut GameFont, interface: &RSInterface, x: i32, y: i32) {
    let mut slot = 0usize;
    for row in 0..interface.height {
        for column in 0..interface.width {
            if interface.inventory_item_id.get(slot).copied().unwrap_or(0) > 0 {
                let item_id = interface.inventory_item_id[slot] - 1;
                let item = items.get_definition(item_id);
                let stack_size = interface.inventory_stack_size.get(slot).copied().unwrap_or(1);
                let item_name = item.name.as_deref().unwrap_or("");
                let name = if item.stackable || stack_size != 1 { format!("{item_name}{}", format_amount(stack_size)) } else { item_name.to_string() };
                let tile_x = x + column * (115 + interface.inventory_sprite_padding_column);
                let tile_y = y + row * (12 + interface.inventory_sprite_padding_row);
                if interface.text_centred {
                    font.draw_centred_text_with_potential_shadow(target, &name, tile_x + interface.width / 2, tile_y, interface.colour_default, interface.text_shadowed);
                } else {
                    font.draw_text_with_potential_shadow(target, &name, tile_x, tile_y, interface.colour_default, interface.text_shadowed);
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
    let scroll_current = (height - 32 - length) * scroll_position / (scroll_maximum - height).max(1);
    target.draw_filled_rectangle(x, y + 16 + scroll_current, 16, length, SCROLLBAR_GRIP_FOREGROUND);
    target.draw_vertical_line(x, y + 16 + scroll_current, length, SCROLLBAR_GRIP_HIGHLIGHT);
    target.draw_vertical_line(x + 1, y + 16 + scroll_current, length, SCROLLBAR_GRIP_HIGHLIGHT);
    target.draw_horizontal_line(y + 16 + scroll_current, x, 16, SCROLLBAR_GRIP_HIGHLIGHT);
    target.draw_horizontal_line(y + 17 + scroll_current, x, 16, SCROLLBAR_GRIP_HIGHLIGHT);
    target.draw_vertical_line(x + 15, y + 16 + scroll_current, length, SCROLLBAR_GRIP_LOWLIGHT);
    target.draw_vertical_line(x + 14, y + 17 + scroll_current, length - 1, SCROLLBAR_GRIP_LOWLIGHT);
    target.draw_horizontal_line(y + 15 + scroll_current + length, x, 16, SCROLLBAR_GRIP_LOWLIGHT);
    target.draw_horizontal_line(y + 14 + scroll_current + length, x + 1, 15, SCROLLBAR_GRIP_LOWLIGHT);
}

// Stub - needs the friends-list/world-switcher state this port doesn't track yet (see
// AGENTS.md). Takes `&RSInterface` rather than Java's `&mut` since it's a no-op either way.
fn draw_friends_list_or_welcome_screen(_rs_interface: &RSInterface) {}

// Stub - the real implementation resolves skill levels/varps/varbits/settings into the
// condition-check value (e.g. "is this skill >= N") - none of that game state is tracked yet
// (see AGENTS.md), so conditions always compare against 0.
fn parse_interface_opcode(_rs_interface: &RSInterface, _condition_index: i32) -> i32 {
    0
}

fn interface_is_active(rs_interface: &RSInterface) -> bool {
    if rs_interface.condition_type.is_empty() {
        return false;
    }
    for c in 0..rs_interface.condition_type.len() {
        let opcode = parse_interface_opcode(rs_interface, c as i32);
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
        format!("@gre@{} million @whi@({})", &formatted[..formatted.len() - 8], formatted)
    } else if formatted.len() > 4 {
        format!("@cya@{}K @whi@({})", &formatted[..formatted.len() - 4], formatted)
    } else {
        format!(" {formatted}")
    }
}
