use crate::cache::buffer::Buffer;
use crate::censor::CensorData;
use crate::projectile::Projectile;
use crate::rs_interface::RSInterface;
use crate::stationary_graphic::StationaryGraphic;

use super::npc::Npc;
use super::player::Player;

const MAX_ENTITY_COUNT: usize = 2048;
pub(crate) const LOCAL_PLAYER_ID: usize = 2047;
const MAX_NPC_COUNT: usize = 16384;

// Raw fields; floor-height resolution deferred to GameScreen::tick (needs Region data).
pub struct PendingProjectile {
    pub x: i32,
    pub y: i32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub target_id: i32,
    pub graphic_id: i32,
    pub height_start: i32,
    pub height_end: i32,
    pub created_time: i32,
    pub speed: i32,
    pub initial_slope: i32,
    pub distance_from_source: i32,
    pub plane: i32,
}

// Raw fields, pre-floor-height-resolution (see PendingProjectile above).
pub struct PendingStationaryGraphic {
    pub x: i32,
    pub y: i32,
    pub graphic_id: i32,
    pub draw_height: i32,
    pub delay: i32,
    pub plane: i32,
}

// Raw spawn/remove args; resolved later by GameScreen::spawn_game_objects (needs CollisionMap/Region).
pub struct PendingObjectSpawn {
    pub delay_until_respawn: i32,
    pub id2: i32,
    pub face2: i32,
    pub type_: i32,
    pub y: i32,
    pub type2: i32,
    pub z: i32,
    pub x: i32,
    pub delay_until_spawn: i32,
}

// Raw fields; deferred to GameScreen (needs GameObjectDefinition model resolution).
pub struct PendingModifiedAppearance {
    pub x: i32,
    pub y: i32,
    pub target_player: i32,
    pub tile_height: i32,
    pub start_delay: i32,
    pub tile_width: i32,
    pub duration: i32,
    pub object_type: i32,
    pub object_orientation: i32,
    pub type_: i32,
    pub offset_x: i32,
    pub object_id: i32,
    pub offset_y: i32,
    pub plane: i32,
}

// Raw fields; deferred to GameScreen (needs Region vertex heights plus
// GameObjectDefinitionIndex/AnimationSequence data).
pub struct PendingAnimateObject {
    pub x: i32,
    pub y: i32,
    pub plane: i32,
    pub object_type: i32,
    pub type_: i32,
    pub orientation: i32,
    pub animation_id: i32,
}

pub struct PendingChatMessage {
    pub text: String,
    pub type_: i32,
    pub name: Option<String>,
}

pub enum DialogAction {
    SendBankAmount(i32),
    SendNameInput(i64),
}

pub enum FriendsListAction {
    AddFriend(i64),
    DeleteFriend(i64),
    SendPrivateMessage(i64, String),
    AddIgnore(i64),
    DeleteIgnore(i64),
}

pub struct World {
    // Needed here, not just GameScreen - opcode 196's chat text is censored at decode time.
    censor_data: CensorData,

    // Needed here, not just GameScreen - move_()/set_pos() clear animations at decode time.
    animation_sequences: Vec<crate::definition::AnimationSequence>,

    // Needed here, not just GameScreen - opcode 246 reads item model rotation/zoom at decode time.
    item_definition_index: crate::definition::ItemDefinitionIndex,

    pub tick: i32,
    pub plane: i32,

    pub players: Vec<Option<Player>>,
    pub local_players: Vec<i32>,
    pub local_player_count: usize,
    pub player_appearance_data: Vec<Option<Vec<u8>>>,

    pub npcs: Vec<Option<Npc>>,
    pub npc_ids: Vec<i32>,
    pub npc_count: usize,

    players_observed: Vec<i32>,
    players_observed_count: usize,
    actors_to_update_ids: Vec<i32>,
    actors_to_update_count: usize,

    pub tab_interface_ids: [i32; 14],
    pub inventory_overlay_interface_id: i32,
    pub chatbox_interface_id: i32,
    pub dialog_id: i32,
    pub walkable_interface_id: i32,
    pub open_interface_id: i32,
    pub minimap_state: i32,
    pub current_tab_id: i32,
    pub flashing_sidebar: i32,

    // Set when a text-only update touches a widget already showing, which the tab_interface_ids
    // diff wouldn't otherwise catch.
    pub tab_text_redraw_pending: bool,

    // Passed in at construction (not moved in after) so the reader thread never sees it empty.
    pub rs_interfaces: Vec<RSInterface>,

    // region_dirty is cleared externally by whatever drives region loading.
    pub region_x: i32,
    pub region_y: i32,
    pub region_dirty: bool,

    pub construct_map_tiles: Vec<Vec<Vec<i32>>>,
    pub load_generated_map: bool,

    // Doesn't replicate Java's local-grid shift when the region base changes without a full
    // reload; items can go stale across that boundary.
    pub ground_items: Vec<Vec<Vec<Vec<(i32, i32)>>>>,

    pub ground_item_dirty: Vec<(i32, i32)>,

    pub hint_icon_type: i32,
    pub hint_icon_npc_id: i32,
    pub hint_icon_player_id: i32,
    pub hint_icon_x: i32,
    pub hint_icon_y: i32,
    pub hint_icon_draw_tile_x: i32,
    pub hint_icon_draw_tile_y: i32,
    pub hint_icon_draw_height: i32,

    pub friends: Vec<(i64, i32)>,

    pub projectiles: Vec<Projectile>,
    pub stationary_graphics: Vec<StationaryGraphic>,
    pub pending_projectiles: Vec<PendingProjectile>,
    pub pending_stationary_graphics: Vec<PendingStationaryGraphic>,

    pub pending_object_spawns: Vec<PendingObjectSpawn>,
    pub pending_modified_appearances: Vec<PendingModifiedAppearance>,

    // No name/amount-input dialog renders these yet, so they have no consumer.
    pub message_prompt_raised: bool,
    pub input_dialog_state: i32,
    pub amount_or_name_input: String,

    // menuAction 639's prompt; no consumer yet, same as above.
    pub prompt_input: String,
    pub friends_list_action: i32,
    pub private_message_target: i64,
    pub chatbox_input_needed_string: Option<String>,

    pub custom_camera_active: [bool; 5],
    pub camera_jitter: [i32; 5],
    pub camera_amplitude: [i32; 5],
    pub camera_frequency: [i32; 5],
    pub unknown_camera_variable: [i32; 5],
    pub cutscene_active: bool,

    pub interface_settings: Vec<i32>,
    pub default_settings: Vec<i32>,
    // bool is whether the triggering opcode also sets redrawTab/redrawChatbox.
    pub changed_interface_settings: Vec<(usize, bool)>,

    // Unused elsewhere in this port (every sub-opcode recomputes its own position fresh); kept
    // only for Java field parity.
    pub player_position_x: i32,
    pub player_position_y: i32,

    // Holds (x0, y0, plane) origins of the local 8x8 box to clear; resolved later by
    // GameScreen's spawn_object_list.
    pub pending_region_clears: Vec<(i32, i32, i32)>,

    pub multi_combat_zone: bool,

    pub in_tutorial: i32,

    pub display_fps_and_memory: bool,

    pub current_song: i32,
    pub next_song: i32,
    pub prev_song: i32,
    pub song_changing: bool,
    pub music_enabled: bool,
    pub effects_enabled: bool,

    pub destination_x: i32,
    pub destination_y: i32,

    pub player_action_text: [Option<String>; 5],
    pub player_action_unpinned: [bool; 5],

    pub track_ids: Vec<i32>,
    pub track_loop: Vec<i32>,
    pub track_delay: Vec<i32>,
    pub track_count: usize,

    pub player_energy: i32,

    pub system_update_time: i32,

    pub skill_experience: [i32; crate::skills::SKILLS_COUNT],
    pub skill_level: [i32; crate::skills::SKILLS_COUNT],
    pub skill_max_level: [i32; crate::skills::SKILLS_COUNT],

    pub pending_animate_objects: Vec<PendingAnimateObject>,

    pub cutscene_position_tile_x: i32,
    pub cutscene_position_tile_y: i32,
    pub cutscene_position_height_offset: i32,
    pub cutscene_position_speed: i32,
    pub cutscene_position_progress: i32,
    pub cutscene_position_snap_pending: bool,
    pub camera_position_x: i32,
    pub camera_position_y: i32,
    pub camera_position_z: i32,

    // signlink's DNS reverse-lookup side effect isn't ported (no async DNS here); fields still
    // written faithfully.
    pub days_since_recovery_change: i32,
    pub unread_messages: i32,
    pub membership: i32,
    pub last_address: i32,
    pub days_since_login: i32,
    pub report_abuse_input: String,
    pub report_abuse_mute: bool,
    pub report_abuse_interface_id: i32,

    pub cutscene_rotation_tile_x: i32,
    pub cutscene_rotation_tile_y: i32,
    pub camera_offset_z: i32,
    pub cutscene_rotation_speed: i32,
    pub cutscene_rotation_progress: i32,
    pub cutscene_rotation_snap_pending: bool,
    pub camera_vertical_rotation: i32,
    pub camera_horizontal_rotation: i32,

    pub pending_chat_messages: Vec<PendingChatMessage>,
    pub private_messages: Vec<i32>,
    pub private_message_pointer: usize,

    pub public_chat_mode: i32,
    pub private_chat_mode: i32,
    pub trade_mode: i32,

    pub ignore_list: Vec<i64>,

    pub friend_list_status: i32,
    pub friends_list_dirty: bool,
    // Always 0 - this port only connects to one fixed server, so it never matches a friend's
    // world id.
    pub local_world_id: i32,

    pub player_weight: i32,

    pub membership_status: i32,
    pub player_list_id: i32,
}

const OBJECT_TYPES: [i32; 23] = [
    0, 0, 0, 0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3,
];

impl World {
    pub fn new(
        censor_data: CensorData,
        animation_sequences: Vec<crate::definition::AnimationSequence>,
        item_definition_index: crate::definition::ItemDefinitionIndex,
        rs_interfaces: Vec<RSInterface>,
    ) -> Self {
        let mut players: Vec<Option<Player>> = Vec::with_capacity(MAX_ENTITY_COUNT);
        players.resize_with(MAX_ENTITY_COUNT, || None);
        players[LOCAL_PLAYER_ID] = Some(Player::new());

        let mut player_appearance_data: Vec<Option<Vec<u8>>> = Vec::with_capacity(MAX_ENTITY_COUNT);
        player_appearance_data.resize_with(MAX_ENTITY_COUNT, || None);

        let mut npcs: Vec<Option<Npc>> = Vec::with_capacity(MAX_NPC_COUNT);
        npcs.resize_with(MAX_NPC_COUNT, || None);

        World {
            censor_data,
            animation_sequences,
            item_definition_index,
            tick: 0,
            plane: 0,
            players,
            local_players: vec![0; MAX_ENTITY_COUNT],
            local_player_count: 0,
            player_appearance_data,
            npcs,
            npc_ids: vec![0; MAX_NPC_COUNT],
            npc_count: 0,
            players_observed: vec![0; MAX_ENTITY_COUNT],
            players_observed_count: 0,
            actors_to_update_ids: vec![0; 1000],
            actors_to_update_count: 0,
            tab_interface_ids: [-1; 14],
            inventory_overlay_interface_id: -1,
            chatbox_interface_id: -1,
            dialog_id: -1,
            walkable_interface_id: -1,
            open_interface_id: -1,
            minimap_state: 0,
            current_tab_id: 3,
            flashing_sidebar: -1,
            tab_text_redraw_pending: false,
            rs_interfaces,
            region_x: 0,
            region_y: 0,
            region_dirty: false,
            construct_map_tiles: vec![vec![vec![-1; 13]; 13]; 4],
            load_generated_map: false,
            ground_items: {
                let size = crate::config::active_scene_size() as usize;
                vec![vec![vec![Vec::new(); size]; size]; 4]
            },
            ground_item_dirty: Vec::new(),
            hint_icon_type: 0,
            hint_icon_npc_id: 0,
            hint_icon_player_id: 0,
            hint_icon_x: 0,
            hint_icon_y: 0,
            hint_icon_draw_tile_x: 0,
            hint_icon_draw_tile_y: 0,
            hint_icon_draw_height: 0,
            friends: Vec::new(),
            projectiles: Vec::new(),
            stationary_graphics: Vec::new(),
            pending_projectiles: Vec::new(),
            pending_stationary_graphics: Vec::new(),
            pending_object_spawns: Vec::new(),
            pending_modified_appearances: Vec::new(),
            message_prompt_raised: false,
            input_dialog_state: 0,
            amount_or_name_input: String::new(),
            prompt_input: String::new(),
            friends_list_action: 0,
            private_message_target: 0,
            chatbox_input_needed_string: None,
            custom_camera_active: [false; 5],
            camera_jitter: [0; 5],
            camera_amplitude: [0; 5],
            camera_frequency: [0; 5],
            unknown_camera_variable: [0; 5],
            cutscene_active: false,
            interface_settings: vec![0; 2000],
            default_settings: vec![0; 2000],
            changed_interface_settings: Vec::new(),
            player_position_x: 0,
            player_position_y: 0,
            pending_region_clears: Vec::new(),
            multi_combat_zone: false,
            in_tutorial: 0,
            display_fps_and_memory: false,
            current_song: 0,
            next_song: 0,
            prev_song: 0,
            song_changing: false,
            music_enabled: true,
            effects_enabled: true,
            destination_x: 0,
            destination_y: 0,
            player_action_text: [None, None, None, None, None],
            player_action_unpinned: [false; 5],
            track_ids: vec![0; 50],
            track_loop: vec![0; 50],
            track_delay: vec![0; 50],
            track_count: 0,
            player_energy: 0,
            system_update_time: 0,
            skill_experience: [0; crate::skills::SKILLS_COUNT],
            skill_level: [0; crate::skills::SKILLS_COUNT],
            skill_max_level: [0; crate::skills::SKILLS_COUNT],
            pending_animate_objects: Vec::new(),
            cutscene_position_tile_x: 0,
            cutscene_position_tile_y: 0,
            cutscene_position_height_offset: 0,
            cutscene_position_speed: 0,
            cutscene_position_progress: 0,
            cutscene_position_snap_pending: false,
            camera_position_x: 0,
            camera_position_y: 0,
            camera_position_z: 0,
            days_since_recovery_change: 0,
            unread_messages: 0,
            membership: 0,
            last_address: 0,
            days_since_login: 0,
            report_abuse_input: String::new(),
            report_abuse_mute: false,
            report_abuse_interface_id: -1,
            cutscene_rotation_tile_x: 0,
            cutscene_rotation_tile_y: 0,
            camera_offset_z: 0,
            cutscene_rotation_speed: 0,
            cutscene_rotation_progress: 0,
            cutscene_rotation_snap_pending: false,
            camera_vertical_rotation: 0,
            camera_horizontal_rotation: 0,
            pending_chat_messages: Vec::new(),
            private_messages: vec![0; 100],
            private_message_pointer: 0,
            public_chat_mode: 0,
            private_chat_mode: 0,
            trade_mode: 0,
            ignore_list: Vec::new(),
            friend_list_status: 0,
            friends_list_dirty: false,
            local_world_id: 0,
            player_weight: 0,
            membership_status: 0,
            player_list_id: -1,
        }
    }

    pub fn local_player(&self) -> &Player {
        self.players[LOCAL_PLAYER_ID].as_ref().unwrap()
    }

    pub fn local_player_mut(&mut self) -> &mut Player {
        self.players[LOCAL_PLAYER_ID].as_mut().unwrap()
    }

    // Driven once per GameScreen::tick(), not Java's ~600ms server update-packet cadence.
    pub fn process_entity_movement(
        &mut self,
        animation_sequences: &[crate::definition::AnimationSequence],
        spot_animations: &[crate::definition::SpotAnimation],
    ) {
        self.players[LOCAL_PLAYER_ID]
            .as_mut()
            .unwrap()
            .entity
            .process_movement(self.tick, true, animation_sequences);
        self.append_focus_destination(true, LOCAL_PLAYER_ID);
        self.players[LOCAL_PLAYER_ID]
            .as_mut()
            .unwrap()
            .entity
            .append_animation(self.tick, animation_sequences, spot_animations);
        for i in 0..self.local_player_count {
            let id = self.local_players[i] as usize;
            if self.players[id].is_some() {
                self.players[id].as_mut().unwrap().entity.process_movement(
                    self.tick,
                    false,
                    animation_sequences,
                );
                self.append_focus_destination(true, id);
                self.players[id].as_mut().unwrap().entity.append_animation(
                    self.tick,
                    animation_sequences,
                    spot_animations,
                );
            }
        }
        for i in 0..self.npc_count {
            let id = self.npc_ids[i] as usize;
            if self.npcs[id].is_some() {
                self.npcs[id].as_mut().unwrap().entity.process_movement(
                    self.tick,
                    false,
                    animation_sequences,
                );
                self.append_focus_destination(false, id);
                self.npcs[id].as_mut().unwrap().entity.append_animation(
                    self.tick,
                    animation_sequences,
                    spot_animations,
                );
            }
        }
    }

    pub fn cycle_entity_spoken_text(&mut self) {
        for p in -1..self.local_player_count as i32 {
            let id = if p == -1 {
                LOCAL_PLAYER_ID
            } else {
                self.local_players[p as usize] as usize
            };
            if let Some(player) = self.players[id].as_mut() {
                if player.text_cycle > 0 {
                    player.text_cycle -= 1;
                    if player.text_cycle == 0 {
                        player.overhead_text_message = None;
                    }
                }
            }
        }
        for n in 0..self.npc_count {
            let id = self.npc_ids[n] as usize;
            if let Some(npc) = self.npcs[id].as_mut() {
                if npc.text_cycle > 0 {
                    npc.text_cycle -= 1;
                    if npc.text_cycle == 0 {
                        npc.overhead_text_message = None;
                    }
                }
            }
        }
    }

    fn append_focus_destination(&mut self, is_player: bool, id: usize) {
        let (degrees_to_turn, interacting_entity) = {
            let entity = if is_player {
                &self.players[id].as_ref().unwrap().entity
            } else {
                &self.npcs[id].as_ref().unwrap().entity
            };
            (entity.degrees_to_turn, entity.interacting_entity)
        };
        if degrees_to_turn == 0 {
            return;
        }
        let target_position = self.resolve_focus_target(interacting_entity);
        let region_x = self.region_x;
        let region_y = self.region_y;

        let entity = if is_player {
            &mut self.players[id].as_mut().unwrap().entity
        } else {
            &mut self.npcs[id].as_mut().unwrap().entity
        };

        let mut turn_direction = entity.turn_direction;
        if let Some((target_x, target_y)) = target_position {
            let distance_x = entity.x - target_x;
            let distance_y = entity.y - target_y;
            if distance_x != 0 || distance_y != 0 {
                turn_direction =
                    ((distance_x as f64).atan2(distance_y as f64) * 325.949) as i32 & 0x7ff;
            }
        }
        if (entity.face_toward_x != 0 || entity.face_toward_y != 0)
            && (entity.waypoint_count == 0 || entity.steps_delayed > 0)
        {
            let base_x = (region_x - 6) * 8;
            let base_y = (region_y - 6) * 8;
            let distance_x = entity.x - (entity.face_toward_x - base_x - base_x) * 64;
            let distance_y = entity.y - (entity.face_toward_y - base_y - base_y) * 64;
            if distance_x != 0 || distance_y != 0 {
                turn_direction =
                    ((distance_x as f64).atan2(distance_y as f64) * 325.949) as i32 & 0x7ff;
            }
            entity.face_toward_x = 0;
            entity.face_toward_y = 0;
        }
        entity.turn_direction = turn_direction;
        let angle = (turn_direction - entity.current_rotation) & 0x7ff;
        if angle != 0 {
            if angle < degrees_to_turn || angle > 2048 - degrees_to_turn {
                entity.current_rotation = turn_direction;
            } else if angle > 1024 {
                entity.current_rotation -= degrees_to_turn;
            } else {
                entity.current_rotation += degrees_to_turn;
            }
            entity.current_rotation &= 0x7ff;
            if entity.queued_animation_id == entity.stand_animation_id
                && entity.current_rotation != turn_direction
            {
                if entity.stand_turn_animation_id != -1 {
                    entity.queued_animation_id = entity.stand_turn_animation_id;
                    return;
                }
                entity.queued_animation_id = entity.walk_animation_id;
            }
        }
    }

    // Split out from append_focus_destination to avoid borrowing self twice.
    fn resolve_focus_target(&self, interacting_entity: i32) -> Option<(i32, i32)> {
        if interacting_entity != -1 && interacting_entity < 32768 {
            self.npcs
                .get(interacting_entity as usize)
                .and_then(|n| n.as_ref())
                .map(|n| (n.entity.x, n.entity.y))
        } else if interacting_entity >= 32768 {
            let mut target_id = interacting_entity - 32768;
            if target_id == self.player_list_id {
                target_id = LOCAL_PLAYER_ID as i32;
            }
            self.players
                .get(target_id as usize)
                .and_then(|p| p.as_ref())
                .map(|p| (p.entity.x, p.entity.y))
        } else {
            None
        }
    }

    pub fn set_region(&mut self, buffer: &mut Buffer) {
        let region_x = buffer.get_unsigned_le_short_a();
        let region_y = buffer.get_unsigned_le_short();
        self.load_generated_map = false;
        if self.region_x == region_x && self.region_y == region_y {
            return;
        }
        self.region_x = region_x;
        self.region_y = region_y;
        self.region_dirty = true;
    }

    pub fn set_construct_map(&mut self, buffer: &mut Buffer) {
        let region_y = buffer.get_unsigned_le_short_a();
        buffer.init_bit_access();
        for z in 0..4 {
            for x in 0..13 {
                for y in 0..13 {
                    let tile_exists = buffer.read_bits(1);
                    self.construct_map_tiles[z][x][y] = if tile_exists == 1 {
                        buffer.read_bits(26)
                    } else {
                        -1
                    };
                }
            }
        }
        buffer.finish_bit_access();
        let region_x = buffer.get_unsigned_le_short();
        self.load_generated_map = true;
        if self.region_x == region_x && self.region_y == region_y {
            return;
        }
        self.region_x = region_x;
        self.region_y = region_y;
        self.region_dirty = true;
    }

    pub fn update_players(&mut self, packet_size: i32, stream: &mut Buffer) {
        self.actors_to_update_count = 0;
        self.players_observed_count = 0;
        self.update_local_player_movement(stream);
        self.update_other_player_movement(stream);
        self.update_player_list(stream, packet_size);
        self.update_players_block(stream);

        for p in 0..self.actors_to_update_count {
            let player_id = self.actors_to_update_ids[p] as usize;
            if self.players[player_id]
                .as_ref()
                .is_some_and(|p| p.last_update_tick != self.tick)
            {
                self.players[player_id] = None;
            }
        }

        if stream.position as i32 != packet_size {
            eprintln!(
                "[net] player update size mismatch - pos:{} psize:{}",
                stream.position, packet_size
            );
            return;
        }
        for p in 0..self.local_player_count {
            if self.players[self.local_players[p as usize] as usize].is_none() {
                eprintln!(
                    "[net] null entry in player list - pos:{p} size:{}",
                    self.local_player_count
                );
                return;
            }
        }
    }

    fn update_local_player_movement(&mut self, stream: &mut Buffer) {
        stream.init_bit_access();
        let currently_updating = stream.read_bits(1);
        if currently_updating == 0 {
            return;
        }
        let movement_update_type = stream.read_bits(2);
        if movement_update_type == 0 {
            self.observe(LOCAL_PLAYER_ID as i32);
            return;
        }
        if movement_update_type == 1 {
            let direction = stream.read_bits(3);
            self.players[LOCAL_PLAYER_ID]
                .as_mut()
                .unwrap()
                .move_(false, direction, &self.animation_sequences);
            if stream.read_bits(1) == 1 {
                self.observe(LOCAL_PLAYER_ID as i32);
            }
            return;
        }
        if movement_update_type == 2 {
            let last_direction = stream.read_bits(3);
            self.players[LOCAL_PLAYER_ID]
                .as_mut()
                .unwrap()
                .move_(true, last_direction, &self.animation_sequences);
            let current_direction = stream.read_bits(3);
            self.players[LOCAL_PLAYER_ID]
                .as_mut()
                .unwrap()
                .move_(true, current_direction, &self.animation_sequences);
            if stream.read_bits(1) == 1 {
                self.observe(LOCAL_PLAYER_ID as i32);
            }
            return;
        }
        if movement_update_type == 3 {
            self.plane = stream.read_bits(2);
            let clear_waypoint_queue = stream.read_bits(1);
            if stream.read_bits(1) == 1 {
                self.observe(LOCAL_PLAYER_ID as i32);
            }
            let x = stream.read_bits(7);
            let y = stream.read_bits(7);
            let scene_offset = crate::config::active_scene_offset();
            self.players[LOCAL_PLAYER_ID].as_mut().unwrap().set_pos(
                y + scene_offset,
                x + scene_offset,
                clear_waypoint_queue == 1,
                &self.animation_sequences,
            );
        }
    }

    fn update_other_player_movement(&mut self, stream: &mut Buffer) {
        let players_to_update = stream.read_bits(8) as usize;
        if players_to_update < self.local_player_count {
            for p in players_to_update..self.local_player_count {
                self.actors_to_update_ids[self.actors_to_update_count] = self.local_players[p];
                self.actors_to_update_count += 1;
            }
        }
        if players_to_update > self.local_player_count {
            eprintln!("[net] too many players in update");
            return;
        }
        self.local_player_count = 0;
        for p in 0..players_to_update {
            let p_id = self.local_players[p];
            let update_required = stream.read_bits(1);
            if update_required == 0 {
                self.local_players[self.local_player_count] = p_id;
                self.local_player_count += 1;
                if let Some(player) = self.players[p_id as usize].as_mut() {
                    player.last_update_tick = self.tick;
                }
                continue;
            }
            let movement_update_type = stream.read_bits(2);
            if movement_update_type == 0 {
                self.local_players[self.local_player_count] = p_id;
                self.local_player_count += 1;
                if let Some(player) = self.players[p_id as usize].as_mut() {
                    player.last_update_tick = self.tick;
                }
                self.observe(p_id);
            } else if movement_update_type == 1 {
                self.local_players[self.local_player_count] = p_id;
                self.local_player_count += 1;
                let direction = stream.read_bits(3);
                if let Some(player) = self.players[p_id as usize].as_mut() {
                    player.last_update_tick = self.tick;
                    player.move_(false, direction, &self.animation_sequences);
                }
                if stream.read_bits(1) == 1 {
                    self.observe(p_id);
                }
            } else if movement_update_type == 2 {
                self.local_players[self.local_player_count] = p_id;
                self.local_player_count += 1;
                let last_direction = stream.read_bits(3);
                let current_direction = stream.read_bits(3);
                if let Some(player) = self.players[p_id as usize].as_mut() {
                    player.last_update_tick = self.tick;
                    player.move_(true, last_direction, &self.animation_sequences);
                    player.move_(true, current_direction, &self.animation_sequences);
                }
                if stream.read_bits(1) == 1 {
                    self.observe(p_id);
                }
            } else if movement_update_type == 3 {
                self.actors_to_update_ids[self.actors_to_update_count] = p_id;
                self.actors_to_update_count += 1;
            }
        }
    }

    fn update_player_list(&mut self, stream: &mut Buffer, count: i32) {
        while stream.bit_position + 10 < (count * 8) as usize {
            let p_id = stream.read_bits(11);
            if p_id == 2047 {
                break;
            }
            let p_id = p_id as usize;
            if self.players[p_id].is_none() {
                let mut player = Player::new();
                if let Some(cached) = &self.player_appearance_data[p_id] {
                    let mut appearance_stream = Buffer::new(cached);
                    player.update_player_appearance(&mut appearance_stream);
                }
                self.players[p_id] = Some(player);
            }
            self.local_players[self.local_player_count] = p_id as i32;
            self.local_player_count += 1;

            let observed = stream.read_bits(1);
            if observed == 1 {
                self.observe(p_id as i32);
            }
            let teleported = stream.read_bits(1);
            let mut x = stream.read_bits(5);
            if x > 15 {
                x -= 32;
            }
            let mut y = stream.read_bits(5);
            if y > 15 {
                y -= 32;
            }
            let (local_x, local_y) = {
                let local_player = self.local_player();
                (local_player.waypoint_x[0], local_player.waypoint_y[0])
            };
            self.players[p_id].as_mut().unwrap().last_update_tick = self.tick;
            self.players[p_id]
                .as_mut()
                .unwrap()
                .set_pos(local_x + y, local_y + x, teleported == 1, &self.animation_sequences);
        }
        stream.finish_bit_access();
    }

    fn update_players_block(&mut self, stream: &mut Buffer) {
        for p in 0..self.players_observed_count {
            let p_id = self.players_observed[p] as usize;
            let mut update_type = stream.get_unsigned_byte();
            if (update_type & 0x40) != 0 {
                update_type += stream.get_unsigned_byte() << 8;
            }
            self.update_player(stream, update_type, p_id);
        }
    }

    fn update_player(&mut self, stream: &mut Buffer, update_type: i32, player_id: usize) {
        let tick = self.tick;
        let Some(player) = self.players[player_id].as_mut() else {
            return;
        };

        if (update_type & 0x400) != 0 {
            player.start_x = stream.get_unsigned_byte_s();
            player.start_y = stream.get_unsigned_byte_s();
            player.end_x = stream.get_unsigned_byte_s();
            player.end_y = stream.get_unsigned_byte_s();
            player.tick_start = stream.get_unsigned_short_a() + tick;
            player.tick_end = stream.get_unsigned_le_short_a() + tick;
            player.direction = stream.get_unsigned_byte_s();
            player.reset_path();
        }
        if (update_type & 0x100) != 0 {
            player.graphic_id = stream.get_unsigned_short();
            let delay = stream.get_int();
            player.graphic_height = delay >> 16;
            player.graphic_end_cycle = tick + (delay & 0xffff);
            player.current_animation_id = 0;
            player.current_animation_time_remaining = 0;
            if player.graphic_end_cycle > tick {
                player.current_animation_id = -1;
            }
            if player.graphic_id == 0xffff {
                player.graphic_id = -1;
            }
        }
        if (update_type & 0x008) != 0 {
            let mut animation_id = stream.get_unsigned_short();
            if animation_id == 0xffff {
                animation_id = -1;
            }
            let animation_delay = stream.get_unsigned_byte_c();
            // Java also checks replay mode/animation priority before interrupting - skipped,
            // matching Entity::move_.
            player.animation = animation_id;
            player.current_animation_frame = 0;
            player.current_animation_duration = 0;
            player.animation_delay = animation_delay;
            player.current_animation_loop_count = 0;
            player.steps_remaining = player.waypoint_count;
        }
        if (update_type & 0x004) != 0 {
            player.overhead_text_message = Some(stream.get_string());
            player.chat_colour = 0;
            player.chat_effect = 0;
            player.text_cycle = 150;
        }
        if (update_type & 0x080) != 0 {
            let colour_and_effect = stream.get_unsigned_short();
            let rights = stream.get_unsigned_byte();
            let message_length = stream.get_unsigned_byte_c();
            let start = stream.position;
            stream.position += message_length as usize;
            if player.name.is_some() && player.visible {
                let name_as_long =
                    super::text_class::name_to_long(player.name.as_deref().unwrap());
                let ignored =
                    rights <= 1 && self.ignore_list.iter().any(|&n| n == name_as_long);
                if !ignored && self.in_tutorial == 0 {
                    let text_len = message_length as usize;
                    let mut text = crate::text_input::read_from_stream(
                        &stream.data[start..(start + text_len).min(stream.data.len())],
                    );
                    text = crate::censor::censor(&self.censor_data, &text);
                    player.overhead_text_message = Some(text.clone());
                    player.chat_colour = colour_and_effect >> 8;
                    player.rights = rights;
                    player.chat_effect = colour_and_effect & 0xff;
                    player.text_cycle = 150;
                    let name = super::text_class::format_name(&super::text_class::long_to_name(
                        name_as_long,
                    ));
                    let (type_, display_name) = match rights {
                        2 | 3 => (1, format!("@cr2@{name}")),
                        1 => (1, format!("@cr1@{name}")),
                        _ => (2, name),
                    };
                    self.pending_chat_messages.push(PendingChatMessage {
                        text,
                        type_,
                        name: Some(display_name),
                    });
                }
            }
        }
        if (update_type & 0x001) != 0 {
            player.interacting_entity = stream.get_unsigned_short();
            if player.interacting_entity == 0xffff {
                player.interacting_entity = -1;
            }
        }
        if (update_type & 0x010) != 0 {
            let appearance_buffer_size = stream.get_unsigned_byte_c();
            let mut appearance_bytes = vec![0u8; appearance_buffer_size as usize];
            for b in appearance_bytes.iter_mut() {
                *b = stream.get_unsigned_byte() as u8;
            }
            let mut appearance_stream = Buffer::new(&appearance_bytes);
            player.update_player_appearance(&mut appearance_stream);
            self.player_appearance_data[player_id] = Some(appearance_bytes);
            return;
        }
        if (update_type & 0x002) != 0 {
            player.face_toward_x = stream.get_unsigned_short_a();
            player.face_toward_y = stream.get_unsigned_short();
        }
        if (update_type & 0x020) != 0 {
            let hit_damage = stream.get_unsigned_byte();
            let hit_type = stream.get_unsigned_byte_a();
            player.update_hit_data(hit_type, hit_damage, tick);
            player.loop_cycle_status = tick + 300;
            player.current_health = stream.get_unsigned_byte_c();
            player.max_health = stream.get_unsigned_byte();
        }
        if (update_type & 0x200) != 0 {
            let hit_damage = stream.get_unsigned_byte();
            let hit_type = stream.get_unsigned_byte_s();
            player.update_hit_data(hit_type, hit_damage, tick);
            player.loop_cycle_status = tick + 300;
            player.current_health = stream.get_unsigned_byte();
            player.max_health = stream.get_unsigned_byte_c();
        }
    }

    pub fn update_npcs(&mut self, packet_size: i32, stream: &mut Buffer) {
        self.actors_to_update_count = 0;
        self.players_observed_count = 0;
        self.update_npc_movement(stream);
        self.update_npc_list(packet_size, stream);
        self.update_npc_block(stream);

        for k in 0..self.actors_to_update_count {
            let npc_id = self.actors_to_update_ids[k] as usize;
            if self.npcs[npc_id]
                .as_ref()
                .is_some_and(|n| n.last_update_tick != self.tick)
            {
                self.npcs[npc_id] = None;
            }
        }

        if stream.position as i32 != packet_size {
            eprintln!(
                "[net] npc update size mismatch - pos:{} psize:{}",
                stream.position, packet_size
            );
            return;
        }
        for n in 0..self.npc_count {
            if self.npcs[self.npc_ids[n] as usize].is_none() {
                eprintln!(
                    "[net] null entry in npc list - pos:{n} size:{}",
                    self.npc_count
                );
                return;
            }
        }
    }

    fn update_npc_movement(&mut self, stream: &mut Buffer) {
        stream.init_bit_access();
        let npcs_to_update = stream.read_bits(8) as usize;
        if npcs_to_update < self.npc_count {
            for n in npcs_to_update..self.npc_count {
                self.actors_to_update_ids[self.actors_to_update_count] = self.npc_ids[n];
                self.actors_to_update_count += 1;
            }
        }
        if npcs_to_update > self.npc_count {
            eprintln!("[net] too many npcs in update");
            return;
        }
        self.npc_count = 0;
        for n in 0..npcs_to_update {
            let npc_id = self.npc_ids[n];
            let update_required = stream.read_bits(1);
            if update_required == 0 {
                self.npc_ids[self.npc_count] = npc_id;
                self.npc_count += 1;
                if let Some(npc) = self.npcs[npc_id as usize].as_mut() {
                    npc.last_update_tick = self.tick;
                }
                continue;
            }
            let movement_update_type = stream.read_bits(2);
            if movement_update_type == 0 {
                self.npc_ids[self.npc_count] = npc_id;
                self.npc_count += 1;
                if let Some(npc) = self.npcs[npc_id as usize].as_mut() {
                    npc.last_update_tick = self.tick;
                }
                self.observe(npc_id);
            } else if movement_update_type == 1 {
                self.npc_ids[self.npc_count] = npc_id;
                self.npc_count += 1;
                let direction = stream.read_bits(3);
                if let Some(npc) = self.npcs[npc_id as usize].as_mut() {
                    npc.last_update_tick = self.tick;
                    npc.move_(false, direction, &self.animation_sequences);
                }
                if stream.read_bits(1) == 1 {
                    self.observe(npc_id);
                }
            } else if movement_update_type == 2 {
                self.npc_ids[self.npc_count] = npc_id;
                self.npc_count += 1;
                let last_direction = stream.read_bits(3);
                let current_direction = stream.read_bits(3);
                if let Some(npc) = self.npcs[npc_id as usize].as_mut() {
                    npc.last_update_tick = self.tick;
                    npc.move_(true, last_direction, &self.animation_sequences);
                    npc.move_(true, current_direction, &self.animation_sequences);
                }
                if stream.read_bits(1) == 1 {
                    self.observe(npc_id);
                }
            } else if movement_update_type == 3 {
                self.actors_to_update_ids[self.actors_to_update_count] = npc_id;
                self.actors_to_update_count += 1;
            }
        }
    }

    fn update_npc_list(&mut self, amount: i32, stream: &mut Buffer) {
        while stream.bit_position + 21 < (amount * 8) as usize {
            let npc_id = stream.read_bits(14);
            if npc_id == 16383 {
                break;
            }
            let npc_id = npc_id as usize;
            if self.npcs[npc_id].is_none() {
                self.npcs[npc_id] = Some(Npc::new());
            }
            self.npc_ids[self.npc_count] = npc_id as i32;
            self.npc_count += 1;

            let mut y = stream.read_bits(5);
            if y > 15 {
                y -= 32;
            }
            let mut x = stream.read_bits(5);
            if x > 15 {
                x -= 32;
            }
            let clear_waypoint_queue = stream.read_bits(1);
            let npc_definition = stream.read_bits(12);
            if stream.read_bits(1) == 1 {
                self.observe(npc_id as i32);
            }

            let (local_x, local_y) = {
                let local_player = self.local_player();
                (local_player.waypoint_x[0], local_player.waypoint_y[0])
            };
            let npc = self.npcs[npc_id].as_mut().unwrap();
            npc.npc_definition = Some(npc_definition);
            npc.last_update_tick = self.tick;
            npc.set_pos(local_x + x, local_y + y, clear_waypoint_queue == 1, &self.animation_sequences);
        }
        stream.finish_bit_access();
    }

    fn update_npc_block(&mut self, stream: &mut Buffer) {
        let tick = self.tick;
        for n in 0..self.players_observed_count {
            let npc_id = self.players_observed[n] as usize;
            let Some(npc) = self.npcs[npc_id].as_mut() else {
                continue;
            };
            let update_type = stream.get_unsigned_byte();
            if (update_type & 0x10) != 0 {
                let mut animation_id = stream.get_unsigned_short();
                if animation_id == 0xffff {
                    animation_id = -1;
                }
                let animation_delay = stream.get_unsigned_byte();
                // Simplified the same way as the player animation mask bit (0x008) above.
                npc.animation = animation_id;
                npc.current_animation_frame = 0;
                npc.current_animation_duration = 0;
                npc.animation_delay = animation_delay;
                npc.current_animation_loop_count = 0;
                npc.steps_remaining = npc.waypoint_count;
            }
            if (update_type & 8) != 0 {
                let hit_damage = stream.get_unsigned_byte_a();
                let hit_type = stream.get_unsigned_byte_c();
                npc.update_hit_data(hit_type, hit_damage, tick);
                npc.loop_cycle_status = tick + 300;
                npc.current_health = stream.get_unsigned_byte_a();
                npc.max_health = stream.get_unsigned_byte();
            }
            if (update_type & 0x80) != 0 {
                npc.graphic_id = stream.get_unsigned_le_short();
                let delay = stream.get_int();
                npc.graphic_height = delay >> 16;
                npc.graphic_end_cycle = tick + (delay & 0xffff);
                npc.current_animation_id = 0;
                npc.current_animation_time_remaining = 0;
                if npc.graphic_end_cycle > tick {
                    npc.current_animation_id = -1;
                }
                if npc.graphic_id == 0xffff {
                    npc.graphic_id = -1;
                }
            }
            if (update_type & 0x20) != 0 {
                npc.interacting_entity = stream.get_unsigned_le_short();
                if npc.interacting_entity == 0xffff {
                    npc.interacting_entity = -1;
                }
            }
            if (update_type & 1) != 0 {
                npc.overhead_text_message = Some(stream.get_string());
                npc.text_cycle = 100;
            }
            if (update_type & 0x40) != 0 {
                let hit_damage = stream.get_unsigned_byte_c();
                let hit_type = stream.get_unsigned_byte_s();
                npc.update_hit_data(hit_type, hit_damage, tick);
                npc.loop_cycle_status = tick + 300;
                npc.current_health = stream.get_unsigned_byte_s();
                npc.max_health = stream.get_unsigned_byte_c();
            }
            if (update_type & 2) != 0 {
                npc.npc_definition = Some(stream.get_unsigned_short_a());
                // Java also re-derives boundaryDimension/animation ids here; deferred to
                // GameScreen::tick (needs EntityDefinitionIndex).
            }
            if (update_type & 4) != 0 {
                npc.face_toward_x = stream.get_unsigned_short();
                npc.face_toward_y = stream.get_unsigned_short();
            }
        }
    }

    fn observe(&mut self, id: i32) {
        self.players_observed[self.players_observed_count] = id;
        self.players_observed_count += 1;
    }

    pub fn set_tab_interface(&mut self, stream: &mut Buffer) {
        let mut sidebar_id = stream.get_unsigned_le_short();
        let interface_id = stream.get_unsigned_byte_a();
        if sidebar_id == 0xffff {
            sidebar_id = -1;
        }
        if let Some(slot) = self.tab_interface_ids.get_mut(interface_id as usize) {
            *slot = sidebar_id;
        }
    }

    pub fn set_minimap_state(&mut self, stream: &mut Buffer) {
        self.minimap_state = stream.get_unsigned_byte();
    }

    pub fn add_ground_item(&mut self, stream: &mut Buffer) {
        let item_id = stream.get_unsigned_short_a();
        let item_count = stream.get_unsigned_le_short();
        let position_offset = stream.get_unsigned_byte();
        self.push_ground_item(position_offset, item_id, item_count);
    }

    // Java also excludes your own drop via playerListId - not ported (harmless double-add
    // for a presence-only dot).
    pub fn add_ground_item_dropped(&mut self, stream: &mut Buffer) {
        let item_id = stream.get_unsigned_le_short_a();
        let position_offset = stream.get_unsigned_byte_s();
        let _player_id = stream.get_unsigned_le_short_a();
        let item_count = stream.get_unsigned_le_short();
        self.push_ground_item(position_offset, item_id, item_count);
    }

    fn push_ground_item(&mut self, position_offset: i32, item_id: i32, item_count: i32) {
        let player_position_x = self.local_player().x >> 7;
        let player_position_y = self.local_player().y >> 7;
        let x = player_position_x + ((position_offset >> 4) & 7);
        let y = player_position_y + (position_offset & 7);
        if (0..crate::config::active_scene_size()).contains(&x) && (0..crate::config::active_scene_size()).contains(&y) {
            self.ground_items[self.plane as usize][x as usize][y as usize]
                .push((item_id, item_count));
            self.ground_item_dirty.push((x, y));
        }
    }

    pub fn set_ground_item_count(&mut self, stream: &mut Buffer) {
        let position_offset = stream.get_unsigned_byte();
        let player_position_x = self.local_player().x >> 7;
        let player_position_y = self.local_player().y >> 7;
        let x = player_position_x + ((position_offset >> 4) & 7);
        let y = player_position_y + (position_offset & 7);
        let target_item_id = stream.get_unsigned_le_short();
        let target_item_amount = stream.get_unsigned_le_short();
        let item_count = stream.get_unsigned_le_short();
        if (0..crate::config::active_scene_size()).contains(&x) && (0..crate::config::active_scene_size()).contains(&y) {
            let items = &mut self.ground_items[self.plane as usize][x as usize][y as usize];
            if let Some(entry) = items.iter_mut().find(|&&mut (id, count)| {
                id == (target_item_id & 0x7fff) && count == target_item_amount
            }) {
                entry.1 = item_count;
            }
            self.ground_item_dirty.push((x, y));
        }
    }

    pub fn add_stationary_graphic(&mut self, stream: &mut Buffer) {
        let position_offset = stream.get_unsigned_byte();
        let player_position_x = self.local_player().x >> 7;
        let player_position_y = self.local_player().y >> 7;
        let x = player_position_x + ((position_offset >> 4) & 7);
        let y = player_position_y + (position_offset & 7);
        let graphic_id = stream.get_unsigned_le_short();
        let draw_height = stream.get_unsigned_byte();
        let delay = stream.get_unsigned_le_short();
        if (0..crate::config::active_scene_size()).contains(&x) && (0..crate::config::active_scene_size()).contains(&y) {
            self.pending_stationary_graphics
                .push(PendingStationaryGraphic {
                    x: x * 128 + 64,
                    y: y * 128 + 64,
                    graphic_id,
                    draw_height,
                    delay,
                    plane: self.plane,
                });
        }
    }

    pub fn add_object(&mut self, stream: &mut Buffer) {
        let position_offset = stream.get_unsigned_byte_a();
        let player_position_x = self.local_player().x >> 7;
        let player_position_y = self.local_player().y >> 7;
        let x = player_position_x + ((position_offset >> 4) & 7);
        let y = player_position_y + (position_offset & 7);
        let object_id = stream.get_unsigned_short();
        let data = stream.get_unsigned_byte_s();
        let object_type = data >> 2;
        let orientation = data & 3;
        let type_ = OBJECT_TYPES[object_type as usize];
        if (0..crate::config::active_scene_size()).contains(&x) && (0..crate::config::active_scene_size()).contains(&y) {
            self.pending_object_spawns.push(PendingObjectSpawn {
                delay_until_respawn: -1,
                id2: object_id,
                face2: orientation,
                type_,
                y,
                type2: object_type,
                z: self.plane,
                x,
                delay_until_spawn: 0,
            });
        }
    }

    pub fn remove_object(&mut self, stream: &mut Buffer) {
        let object_data = stream.get_unsigned_byte_c();
        let object_type = object_data >> 2;
        let face = object_data & 3;
        let type_ = OBJECT_TYPES[object_type as usize];
        let position_offset = stream.get_unsigned_byte();
        let player_position_x = self.local_player().x >> 7;
        let player_position_y = self.local_player().y >> 7;
        let x = player_position_x + ((position_offset >> 4) & 7);
        let y = player_position_y + (position_offset & 7);
        if (0..crate::config::active_scene_size()).contains(&x) && (0..crate::config::active_scene_size()).contains(&y) {
            self.pending_object_spawns.push(PendingObjectSpawn {
                delay_until_respawn: -1,
                id2: -1,
                face2: face,
                type_,
                y,
                type2: object_type,
                z: self.plane,
                x,
                delay_until_spawn: 0,
            });
        }
    }

    pub fn set_modified_appearance(&mut self, stream: &mut Buffer) {
        let position_offset = stream.get_unsigned_byte_s();
        let player_position_x = self.local_player().x >> 7;
        let player_position_y = self.local_player().y >> 7;
        let x = player_position_x + ((position_offset >> 4) & 7);
        let y = player_position_y + (position_offset & 7);
        let target_player = stream.get_unsigned_le_short();
        let tile_height = stream.get_byte_s() as i32;
        let start_delay = stream.get_unsigned_short();
        let tile_width = stream.get_byte_c() as i32;
        let duration = stream.get_unsigned_le_short();
        let object_data = stream.get_unsigned_byte_s();
        let object_type = object_data >> 2;
        let object_orientation = object_data & 3;
        let type_ = OBJECT_TYPES[object_type as usize];
        let offset_x = stream.get() as i32;
        let object_id = stream.get_unsigned_le_short();
        let offset_y = stream.get_byte_c() as i32;
        self.pending_modified_appearances
            .push(PendingModifiedAppearance {
                x,
                y,
                target_player,
                tile_height,
                start_delay,
                tile_width,
                duration,
                object_type,
                object_orientation,
                type_,
                offset_x,
                object_id,
                offset_y,
                plane: self.plane,
            });
    }

    pub fn add_projectile(&mut self, stream: &mut Buffer) {
        let angle = stream.get_unsigned_byte();
        let player_position_x = self.local_player().x >> 7;
        let player_position_y = self.local_player().y >> 7;
        let x = player_position_x + ((angle >> 4) & 7);
        let y = player_position_y + (angle & 7);
        let offset_x = x + stream.get() as i32;
        let offset_y = y + stream.get() as i32;
        let target_id = stream.get_short();
        let graphic_id = stream.get_unsigned_le_short();
        let height_start = stream.get_unsigned_byte() * 4;
        let height_end = stream.get_unsigned_byte() * 4;
        let created_time = stream.get_unsigned_le_short();
        let speed = stream.get_unsigned_le_short();
        let initial_slope = stream.get_unsigned_byte();
        let distance_from_source = stream.get_unsigned_byte();
        if (0..crate::config::active_scene_size()).contains(&x)
            && (0..crate::config::active_scene_size()).contains(&y)
            && (0..crate::config::active_scene_size()).contains(&offset_x)
            && (0..crate::config::active_scene_size()).contains(&offset_y)
            && graphic_id != 0xffff
        {
            self.pending_projectiles.push(PendingProjectile {
                x: x * 128 + 64,
                y: y * 128 + 64,
                offset_x: offset_x * 128 + 64,
                offset_y: offset_y * 128 + 64,
                target_id,
                graphic_id,
                height_start,
                height_end,
                created_time,
                speed,
                initial_slope,
                distance_from_source,
                plane: self.plane,
            });
        }
    }

    pub fn remove_ground_item(&mut self, stream: &mut Buffer) {
        let position_offset = stream.get_unsigned_byte_a();
        let item_id = stream.get_unsigned_le_short();
        let player_position_x = self.local_player().x >> 7;
        let player_position_y = self.local_player().y >> 7;
        let x = player_position_x + ((position_offset >> 4) & 7);
        let y = player_position_y + (position_offset & 7);
        if (0..crate::config::active_scene_size()).contains(&x) && (0..crate::config::active_scene_size()).contains(&y) {
            let items = &mut self.ground_items[self.plane as usize][x as usize][y as usize];
            if let Some(pos) = items.iter().position(|&(id, _)| id == (item_id & 0x7fff)) {
                items.remove(pos);
            }
            self.ground_item_dirty.push((x, y));
        }
    }

    pub fn set_hint_icon(&mut self, stream: &mut Buffer) {
        self.hint_icon_type = stream.get_unsigned_byte();
        if self.hint_icon_type == 1 {
            self.hint_icon_npc_id = stream.get_unsigned_le_short();
        }
        if (2..=6).contains(&self.hint_icon_type) {
            match self.hint_icon_type {
                2 => {
                    self.hint_icon_draw_tile_x = 64;
                    self.hint_icon_draw_tile_y = 64;
                }
                3 => {
                    self.hint_icon_draw_tile_x = 0;
                    self.hint_icon_draw_tile_y = 64;
                }
                4 => {
                    self.hint_icon_draw_tile_x = 128;
                    self.hint_icon_draw_tile_y = 64;
                }
                5 => {
                    self.hint_icon_draw_tile_x = 64;
                    self.hint_icon_draw_tile_y = 0;
                }
                6 => {
                    self.hint_icon_draw_tile_x = 64;
                    self.hint_icon_draw_tile_y = 128;
                }
                _ => {}
            }
            self.hint_icon_type = 2;
            self.hint_icon_x = stream.get_unsigned_le_short();
            self.hint_icon_y = stream.get_unsigned_le_short();
            self.hint_icon_draw_height = stream.get_unsigned_byte();
        }
        if self.hint_icon_type == 10 {
            self.hint_icon_player_id = stream.get_unsigned_le_short();
        }
    }

    pub fn update_friend(&mut self, stream: &mut Buffer) {
        let name_hash = stream.get_long();
        let world_id = stream.get_unsigned_byte();
        match self.friends.iter_mut().find(|(hash, _)| *hash == name_hash) {
            Some(entry) => {
                if entry.1 != world_id {
                    entry.1 = world_id;
                    self.friends_list_dirty = true;
                    let name = super::text_class::format_name(&super::text_class::long_to_name(
                        name_hash,
                    ));
                    if world_id > 0 {
                        self.push_system_message(&format!("{name} has logged in."));
                    } else {
                        self.push_system_message(&format!("{name} has logged out."));
                    }
                }
            }
            None => {
                self.friends.push((name_hash, world_id));
                self.friends_list_dirty = true;
            }
        }
    }

    pub fn open_overlay_interface(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_short();
        self.chatbox_interface_id = -1;
        self.dialog_id = -1;
        self.inventory_overlay_interface_id = interface_id;
        self.open_interface_id = -1;
        self.load_interface(interface_id);
    }

    pub fn open_chatbox_interface(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_short();
        self.inventory_overlay_interface_id = -1;
        self.chatbox_interface_id = interface_id;
        self.open_interface_id = -1;
        self.load_interface(interface_id);
    }

    pub fn set_walkable_interface(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_signed_le_short();
        self.walkable_interface_id = interface_id;
        if interface_id >= 0 {
            self.load_interface(interface_id);
        }
    }

    pub fn set_dialog(&mut self, stream: &mut Buffer) {
        self.dialog_id = stream.get_signed_le_short();
    }

    pub fn open_interface(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_le_short_a();
        let inventory_interface_id = stream.get_unsigned_le_short();
        self.chatbox_interface_id = -1;
        self.open_interface_id = interface_id;
        self.inventory_overlay_interface_id = inventory_interface_id;
    }

    pub fn open_viewport_interface(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_le_short();
        self.inventory_overlay_interface_id = -1;
        self.chatbox_interface_id = -1;
        self.dialog_id = -1;
        self.open_interface_id = interface_id;
        self.load_interface(interface_id);
    }

    pub fn load_interface(&mut self, id: i32) {
        let Some(children) = self.rs_interfaces.get(id as usize).map(|i| i.children.clone()) else {
            return;
        };
        for child_id in children {
            if child_id == -1 {
                break;
            }
            let Some(child) = self.rs_interfaces.get(child_id as usize) else {
                continue;
            };
            if child.type_ == 1 {
                self.load_interface(child_id);
            }
            if let Some(child) = self.rs_interfaces.get_mut(child_id as usize) {
                child.animation_frame = 0;
                child.animation_duration = 0;
            }
        }
    }

    pub fn close_all_interfaces(&mut self) {
        self.inventory_overlay_interface_id = -1;
        self.chatbox_interface_id = -1;
        self.dialog_id = -1;
        self.open_interface_id = -1;
    }

    pub fn set_current_tab(&mut self, stream: &mut Buffer) {
        self.current_tab_id = stream.get_unsigned_byte_c();
    }

    // Java also force-switches off that tab if it's the active one - skipped (needs real tab
    // assignments).
    pub fn set_flashing_sidebar(&mut self, stream: &mut Buffer) {
        self.flashing_sidebar = stream.get_unsigned_byte_s();
    }

    pub fn set_interface_text(&mut self, stream: &mut Buffer) {
        let text = stream.get_string();
        let interface_id = stream.get_unsigned_le_short_a();
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) {
            interface.text_default = Some(text);
            let parent_id = interface.parent_id;
            if let Some(&tab_interface) = self
                .tab_interface_ids
                .get(self.current_tab_id as usize)
            {
                if parent_id == tab_interface {
                    self.tab_text_redraw_pending = true;
                }
            }
        }
    }

    pub fn set_interface_scroll(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_short();
        let mut scroll_position = stream.get_unsigned_le_short_a();
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) {
            if interface.type_ == 0 {
                if scroll_position < 0 {
                    scroll_position = 0;
                }
                if scroll_position > interface.scroll_max - interface.height {
                    scroll_position = interface.scroll_max - interface.height;
                }
                interface.scroll_position = scroll_position;
            }
        }
    }

    pub fn set_interface_hover_only(&mut self, stream: &mut Buffer) {
        let hover_only = stream.get_unsigned_byte() == 1;
        let interface_id = stream.get_unsigned_le_short();
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) {
            interface.hover_only = hover_only;
        }
    }

    pub fn set_interface_colour(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_short_a();
        let rgb = stream.get_unsigned_short_a();
        let r = (rgb >> 10) & 0x1f;
        let g = (rgb >> 5) & 0x1f;
        let b = rgb & 0x1f;
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) {
            interface.colour_default = (r << 19) + (g << 11) + (b << 3);
        }
    }

    pub fn set_interface_model(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_short_a();
        let model_id = stream.get_unsigned_le_short();
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) {
            interface.model_type_default = 1;
            interface.model_id_default = model_id;
        }
    }

    pub fn set_interface_secondary_model(&mut self, stream: &mut Buffer) {
        let model_id = stream.get_unsigned_short_a();
        let interface_id = stream.get_unsigned_short_a();
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) {
            interface.model_type_default = 2;
            interface.model_id_default = model_id;
        }
    }

    pub fn set_interface_model_transform(&mut self, stream: &mut Buffer) {
        let model_zoom = stream.get_unsigned_le_short_a();
        let interface_id = stream.get_unsigned_le_short();
        let model_rotation_x = stream.get_unsigned_le_short();
        let model_rotation_y = stream.get_unsigned_short_a();
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) {
            interface.model_rotation_x = model_rotation_x;
            interface.model_rotation_y = model_rotation_y;
            interface.model_zoom = model_zoom;
        }
    }

    pub fn set_interface_animation(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_le_short();
        let animation_id = stream.get_short();
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) {
            interface.animation_id_default = animation_id;
            if animation_id == -1 {
                interface.animation_frame = 0;
                interface.animation_duration = 0;
            }
        }
    }

    pub fn set_interface_item_model(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_short();
        let item_model_zoom = stream.get_unsigned_le_short();
        let item_id = stream.get_unsigned_le_short();
        let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) else {
            return;
        };
        if item_id == 0xffff {
            interface.model_type_default = 0;
        } else {
            let item_def = self.item_definition_index.get_definition(item_id);
            interface.model_type_default = 4;
            interface.model_id_default = item_id;
            interface.model_rotation_x = item_def.model_rotation_x;
            interface.model_rotation_y = item_def.model_rotation_y;
            interface.model_zoom = (item_def.model_zoom * 100) / item_model_zoom;
        }
    }

    pub fn set_interface_items(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_le_short();
        let item_count = stream.get_unsigned_le_short();
        let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) else {
            return;
        };
        for item in 0..item_count as usize {
            let mut stack_size = stream.get_unsigned_byte();
            if stack_size == 255 {
                stack_size = stream.get_me_b_int();
            }
            let item_id = stream.get_unsigned_short_a();
            if let (Some(id_slot), Some(size_slot)) = (
                interface.inventory_item_id.get_mut(item),
                interface.inventory_stack_size.get_mut(item),
            ) {
                *id_slot = item_id;
                *size_slot = stack_size;
            }
        }
        for item in item_count as usize..interface.inventory_item_id.len() {
            interface.inventory_item_id[item] = 0;
            interface.inventory_stack_size[item] = 0;
        }
    }

    pub fn update_interface_items(&mut self, stream: &mut Buffer, packet_size: i32) {
        let interface_id = stream.get_unsigned_le_short();
        let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) else {
            return;
        };
        while (stream.position as i32) < packet_size {
            let item_slot = stream.get_smart_b();
            let item_id = stream.get_unsigned_le_short();
            let mut item_amount = stream.get_unsigned_byte();
            if item_amount == 255 {
                item_amount = stream.get_int();
            }
            if item_slot >= 0 && (item_slot as usize) < interface.inventory_item_id.len() {
                interface.inventory_item_id[item_slot as usize] = item_id;
                interface.inventory_stack_size[item_slot as usize] = item_amount;
            }
        }
    }

    pub fn check_tutorial_island(&mut self) {
        self.in_tutorial = 0;
        let base_x = (self.region_x - 6) * 8;
        let base_y = (self.region_y - 6) * 8;
        let x = (self.local_player().x >> 7) + base_x;
        let y = (self.local_player().y >> 7) + base_y;
        if (3053..=3156).contains(&x) && (3056..=3136).contains(&y) {
            self.in_tutorial = 1;
        }
        if (3072..=3118).contains(&x) && (9492..=9535).contains(&y) {
            self.in_tutorial = 1;
        }
        if self.in_tutorial == 1 && (3139..=3199).contains(&x) && (3008..=3062).contains(&y) {
            self.in_tutorial = 0;
        }
    }

    pub fn reset_animations(&mut self) {
        for player in self.players.iter_mut().flatten() {
            player.animation = -1;
        }
        for npc in self.npcs.iter_mut().flatten() {
            npc.animation = -1;
        }
    }

    pub fn open_amount_input_dialog(&mut self) {
        self.message_prompt_raised = false;
        self.input_dialog_state = 1;
        self.amount_or_name_input = String::new();
    }

    pub fn open_name_input_dialog(&mut self) {
        self.message_prompt_raised = false;
        self.input_dialog_state = 2;
        self.amount_or_name_input = String::new();
    }

    pub fn handle_dialog_character(&mut self, character: i32) -> Option<DialogAction> {
        match self.input_dialog_state {
            1 => {
                if (48..=57).contains(&character) && self.amount_or_name_input.len() < 10 {
                    self.amount_or_name_input.push(character as u8 as char);
                } else if character == 8 && !self.amount_or_name_input.is_empty() {
                    self.amount_or_name_input.pop();
                } else if character == 13 || character == 10 {
                    let action = if !self.amount_or_name_input.is_empty() {
                        let amount = self.amount_or_name_input.parse::<i32>().unwrap_or(0);
                        Some(DialogAction::SendBankAmount(amount))
                    } else {
                        None
                    };
                    self.input_dialog_state = 0;
                    return action;
                }
            }
            2 => {
                if (32..=122).contains(&character) && self.amount_or_name_input.len() < 12 {
                    self.amount_or_name_input.push(character as u8 as char);
                } else if character == 8 && !self.amount_or_name_input.is_empty() {
                    self.amount_or_name_input.pop();
                } else if character == 13 || character == 10 {
                    let action = if !self.amount_or_name_input.is_empty() {
                        let name_as_long =
                            super::text_class::name_to_long(&self.amount_or_name_input);
                        Some(DialogAction::SendNameInput(name_as_long))
                    } else {
                        None
                    };
                    self.input_dialog_state = 0;
                    return action;
                }
            }
            _ => {}
        }
        None
    }

    pub fn handle_report_abuse_character(&mut self, character: i32) {
        if character == 8 && !self.report_abuse_input.is_empty() {
            self.report_abuse_input.pop();
        } else if ((97..=122).contains(&character)
            || (65..=90).contains(&character)
            || (48..=57).contains(&character)
            || character == 32)
            && self.report_abuse_input.len() < 12
        {
            self.report_abuse_input.push(character as u8 as char);
        }
    }

    pub fn handle_message_prompt_character(&mut self, character: i32) -> Option<FriendsListAction> {
        if !self.message_prompt_raised {
            return None;
        }
        if (32..=122).contains(&character) && self.prompt_input.len() < 80 {
            self.prompt_input.push(character as u8 as char);
        } else if character == 8 && !self.prompt_input.is_empty() {
            self.prompt_input.pop();
        } else if character == 13 || character == 10 {
            self.message_prompt_raised = false;
            let name_as_long = super::text_class::name_to_long(&self.prompt_input);
            let action = match self.friends_list_action {
                1 => self.add_friend(name_as_long),
                2 => self.delete_friend(name_as_long),
                3 if !self.prompt_input.is_empty() => Some(FriendsListAction::SendPrivateMessage(
                    self.private_message_target,
                    std::mem::take(&mut self.prompt_input),
                )),
                4 => self.add_ignore(name_as_long),
                5 => self.delete_ignore(name_as_long),
                _ => None,
            };
            self.prompt_input = String::new();
            return action;
        }
        None
    }

    fn push_system_message(&mut self, text: &str) {
        self.pending_chat_messages.push(PendingChatMessage {
            text: text.to_string(),
            type_: 0,
            name: None,
        });
    }

    fn add_friend(&mut self, target_hash: i64) -> Option<FriendsListAction> {
        if target_hash == 0 {
            return None;
        }
        let max = if self.membership_status == 1 { 200 } else { 100 };
        if self.friends.len() >= max {
            self.push_system_message(
                "Your friendlist is full. Max of 100 for free users, and 200 for members",
            );
            return None;
        }
        let target_name = super::text_class::format_name(&super::text_class::long_to_name(target_hash));
        if self.friends.iter().any(|&(hash, _)| hash == target_hash) {
            self.push_system_message(&format!("{target_name} is already on your friend list"));
            return None;
        }
        if self.ignore_list.contains(&target_hash) {
            self.push_system_message(&format!(
                "Please remove {target_name} from your ignore list first"
            ));
            return None;
        }
        if self.local_player().name.as_deref() == Some(target_name.as_str()) {
            return None;
        }
        self.friends.push((target_hash, 0));
        self.friends_list_dirty = true;
        Some(FriendsListAction::AddFriend(target_hash))
    }

    fn add_ignore(&mut self, target: i64) -> Option<FriendsListAction> {
        if target == 0 {
            return None;
        }
        if self.ignore_list.len() >= 100 {
            self.push_system_message("Your ignore list is full. Max of 100 hit");
            return None;
        }
        let target_name = super::text_class::format_name(&super::text_class::long_to_name(target));
        if self.ignore_list.contains(&target) {
            self.push_system_message(&format!("{target_name} is already on your ignore list"));
            return None;
        }
        if self.friends.iter().any(|&(hash, _)| hash == target) {
            self.push_system_message(&format!(
                "Please remove {target_name} from your friend list first"
            ));
            return None;
        }
        self.ignore_list.push(target);
        self.friends_list_dirty = true;
        Some(FriendsListAction::AddIgnore(target))
    }

    fn delete_friend(&mut self, target: i64) -> Option<FriendsListAction> {
        if target == 0 {
            return None;
        }
        let before = self.friends.len();
        self.friends.retain(|&(hash, _)| hash != target);
        let removed = self.friends.len() != before;
        self.friends_list_dirty |= removed;
        removed.then(|| FriendsListAction::DeleteFriend(target))
    }

    fn delete_ignore(&mut self, target: i64) -> Option<FriendsListAction> {
        if target == 0 {
            return None;
        }
        let before = self.ignore_list.len();
        self.ignore_list.retain(|&hash| hash != target);
        let removed = self.ignore_list.len() != before;
        self.friends_list_dirty |= removed;
        removed.then(|| FriendsListAction::DeleteIgnore(target))
    }

    pub fn set_camera_shake(&mut self, stream: &mut Buffer) {
        let camera_id = stream.get_unsigned_byte() as usize;
        let jitter = stream.get_unsigned_byte();
        let amplitude = stream.get_unsigned_byte();
        let frequency = stream.get_unsigned_byte();
        self.custom_camera_active[camera_id] = true;
        self.camera_jitter[camera_id] = jitter;
        self.camera_amplitude[camera_id] = amplitude;
        self.camera_frequency[camera_id] = frequency;
        self.unknown_camera_variable[camera_id] = 0;
    }

    pub fn end_cutscene(&mut self) {
        self.cutscene_active = false;
        self.custom_camera_active = [false; 5];
    }

    pub fn set_interface_config_byte(&mut self, stream: &mut Buffer) {
        let setting_id = stream.get_unsigned_short() as usize;
        let setting_value = stream.get() as i32;
        self.default_settings[setting_id] = setting_value;
        if self.interface_settings[setting_id] != setting_value {
            self.interface_settings[setting_id] = setting_value;
            self.changed_interface_settings.push((setting_id, true));
        }
    }

    pub fn set_interface_config_int(&mut self, stream: &mut Buffer) {
        let setting_id = stream.get_unsigned_short() as usize;
        let setting_value = stream.get_me_s_int();
        self.default_settings[setting_id] = setting_value;
        if self.interface_settings[setting_id] != setting_value {
            self.interface_settings[setting_id] = setting_value;
            self.changed_interface_settings.push((setting_id, true));
        }
    }

    pub fn reset_interface_defaults(&mut self) {
        for setting in 0..self.interface_settings.len() {
            if self.interface_settings[setting] != self.default_settings[setting] {
                self.interface_settings[setting] = self.default_settings[setting];
                self.changed_interface_settings.push((setting, false));
            }
        }
    }

    pub fn set_multicombat_zone(&mut self, stream: &mut Buffer) {
        self.multi_combat_zone = stream.get_unsigned_byte() == 1;
    }

    pub fn clear_region_ground_items(&mut self, stream: &mut Buffer) {
        let x0 = stream.get_unsigned_byte_c();
        let y0 = stream.get_unsigned_byte_s();
        for x in x0..x0 + 8 {
            for y in y0..y0 + 8 {
                if (0..crate::config::active_scene_size()).contains(&x) && (0..crate::config::active_scene_size()).contains(&y) {
                    let items = &mut self.ground_items[self.plane as usize][x as usize][y as usize];
                    if !items.is_empty() {
                        items.clear();
                        self.ground_item_dirty.push((x, y));
                    }
                }
            }
        }
        self.pending_region_clears.push((x0, y0, self.plane));
    }

    pub fn reposition_interface(&mut self, stream: &mut Buffer) {
        let x = stream.get_short();
        let y = stream.get_signed_le_short();
        let interface_id = stream.get_unsigned_short() as usize;
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id) {
            interface.x = x;
            interface.y = y;
        }
    }

    pub fn clear_interface_inventory_slots(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_short() as usize;
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id) {
            for slot in interface.inventory_item_id.iter_mut() {
                *slot = 0;
            }
        }
    }

    pub fn change_music_track(&mut self, stream: &mut Buffer) {
        let mut song_id = stream.get_unsigned_short();
        if song_id == 0xffff {
            song_id = -1;
        }
        if song_id != self.current_song && self.music_enabled && self.prev_song == 0 {
            self.next_song = song_id;
            self.song_changing = true;
        }
        self.current_song = song_id;
    }

    pub fn queue_music_track(&mut self, stream: &mut Buffer) {
        let next_song = stream.get_unsigned_short_a();
        let previous_song = stream.get_unsigned_le_short_a();
        if self.music_enabled {
            self.next_song = next_song;
            self.song_changing = false;
            self.prev_song = previous_song;
        }
    }

    pub fn cancel_walk_destination(&mut self) {
        self.destination_x = 0;
    }

    pub fn clear_top_interfaces(&mut self) -> (bool, bool) {
        let mut cleared_tab = false;
        let mut cleared_chatbox = false;
        if self.inventory_overlay_interface_id != -1 {
            self.inventory_overlay_interface_id = -1;
            cleared_tab = true;
        }
        if self.chatbox_interface_id != -1 {
            self.chatbox_interface_id = -1;
            cleared_chatbox = true;
        }
        self.open_interface_id = -1;
        (cleared_tab, cleared_chatbox)
    }

    // Nothing in this port consumes these fields yet.
    pub fn set_player_local_position(&mut self, stream: &mut Buffer) {
        self.player_position_y = stream.get_unsigned_byte_c();
        self.player_position_x = stream.get_unsigned_byte_c();
    }

    pub fn set_player_action_text(&mut self, stream: &mut Buffer) {
        let action_id = stream.get_unsigned_byte_c();
        let action_at_top = stream.get_unsigned_byte_a();
        let action_text = stream.get_string();
        if (1..=5).contains(&action_id) {
            let idx = (action_id - 1) as usize;
            self.player_action_text[idx] = if action_text.eq_ignore_ascii_case("null") {
                None
            } else {
                Some(action_text)
            };
            self.player_action_unpinned[idx] = action_at_top == 0;
        }
    }

    pub fn add_track_effect(&mut self, stream: &mut Buffer) {
        let position_offset = stream.get_unsigned_byte();
        let player_position_x = self.local_player().x >> 7;
        let player_position_y = self.local_player().y >> 7;
        let x = player_position_x + ((position_offset >> 4) & 7);
        let y = player_position_y + (position_offset & 7);
        let track_id = stream.get_unsigned_le_short();
        let data = stream.get_unsigned_byte();
        let boundary_size = (data >> 4) & 0xf;
        let loop_count = data & 7;
        if (player_position_x - x).abs() <= boundary_size
            && (player_position_y - y).abs() <= boundary_size
            && self.effects_enabled
            && self.track_count < 50
        {
            self.track_ids[self.track_count] = track_id;
            self.track_loop[self.track_count] = loop_count;
            self.track_delay[self.track_count] = 0;
            self.track_count += 1;
        }
    }

    pub fn add_sound_effect(&mut self, stream: &mut Buffer) {
        let track_id = stream.get_unsigned_le_short();
        let loop_count = stream.get_unsigned_byte();
        let delay = stream.get_unsigned_le_short();
        if self.effects_enabled && self.track_count < 50 {
            self.track_ids[self.track_count] = track_id;
            self.track_loop[self.track_count] = loop_count;
            self.track_delay[self.track_count] = delay;
            self.track_count += 1;
        }
    }

    pub fn animate_object(&mut self, stream: &mut Buffer) {
        let position_offset = stream.get_unsigned_byte_s();
        let player_position_x = self.local_player().x >> 7;
        let player_position_y = self.local_player().y >> 7;
        let x = player_position_x + ((position_offset >> 4) & 7);
        let y = player_position_y + (position_offset & 7);
        let object_data = stream.get_unsigned_byte_s();
        let object_type = object_data >> 2;
        let orientation = object_data & 3;
        let type_ = OBJECT_TYPES[object_type as usize];
        let animation_id = stream.get_unsigned_le_short_a();
        if (0..crate::config::active_scene_size() - 1).contains(&x) && (0..crate::config::active_scene_size() - 1).contains(&y) {
            self.pending_animate_objects.push(PendingAnimateObject {
                x,
                y,
                plane: self.plane,
                object_type,
                type_,
                orientation,
                animation_id,
            });
        }
    }

    fn parse_group_packet(&mut self, stream: &mut Buffer, opcode: i32) {
        match opcode {
            4 => self.add_stationary_graphic(stream),
            44 => self.add_ground_item(stream),
            84 => self.set_ground_item_count(stream),
            101 => self.remove_object(stream),
            105 => self.add_track_effect(stream),
            117 => self.add_projectile(stream),
            147 => self.set_modified_appearance(stream),
            151 => self.add_object(stream),
            156 => self.remove_ground_item(stream),
            160 => self.animate_object(stream),
            215 => self.add_ground_item_dropped(stream),
            _ => {}
        }
    }

    pub fn parse_batch_packet(&mut self, stream: &mut Buffer, packet_size: i32) {
        self.player_position_y = stream.get_unsigned_byte();
        self.player_position_x = stream.get_unsigned_byte_c();
        while (stream.position as i32) < packet_size {
            let opcode = stream.get_unsigned_byte();
            self.parse_group_packet(stream, opcode);
        }
    }

    pub fn update_run_energy(&mut self, stream: &mut Buffer) {
        self.player_energy = stream.get_unsigned_byte();
    }

    pub fn set_system_update_timer(&mut self, stream: &mut Buffer) {
        self.system_update_time = stream.get_unsigned_short() * 30;
    }

    pub fn update_skill(&mut self, stream: &mut Buffer) {
        let skill_id = stream.get_unsigned_byte() as usize;
        let skill_exp = stream.get_me_s_int();
        let skill_level = stream.get_unsigned_byte();
        self.skill_experience[skill_id] = skill_exp;
        self.skill_level[skill_id] = skill_level;
        self.skill_max_level[skill_id] = 1;
        let experience_table = crate::skills::experience_table();
        for level in 0..98 {
            if skill_exp >= experience_table[level] {
                self.skill_max_level[skill_id] = level as i32 + 2;
            }
        }
    }

    // The x/y/z snap is deferred to GameScreen (needs Region floor-height data).
    pub fn set_cutscene_camera_position(&mut self, stream: &mut Buffer) {
        self.cutscene_active = true;
        self.cutscene_position_tile_x = stream.get_unsigned_byte();
        self.cutscene_position_tile_y = stream.get_unsigned_byte();
        self.cutscene_position_height_offset = stream.get_unsigned_le_short();
        self.cutscene_position_speed = stream.get_unsigned_byte();
        self.cutscene_position_progress = stream.get_unsigned_byte();
        if self.cutscene_position_progress >= 100 {
            self.cutscene_position_snap_pending = true;
        }
    }

    // The DNS reverse-lookup side effect isn't ported; the report-abuse auto-open below is.
    pub fn set_recovery_status(&mut self, stream: &mut Buffer) {
        self.days_since_recovery_change = stream.get_unsigned_byte_c();
        self.unread_messages = stream.get_unsigned_le_short_a();
        self.membership = stream.get_unsigned_byte();
        self.last_address = stream.get_me_b_int();
        self.days_since_login = stream.get_unsigned_le_short();
        if self.last_address != 0 && self.open_interface_id == -1 {
            // The outgoing opcode 130 Java also sends here isn't ported (no Session here).
            self.inventory_overlay_interface_id = -1;
            self.chatbox_interface_id = -1;
            self.open_interface_id = -1;

            let content_type = if self.days_since_recovery_change != 201 || self.membership == 1 {
                655
            } else {
                650
            };
            self.report_abuse_input = String::new();
            self.report_abuse_mute = false;
            for interface in &self.rs_interfaces {
                if interface.content_type == content_type {
                    self.open_interface_id = interface.parent_id;
                    break;
                }
            }
        }
    }

    // Same Region-floor-height deferral as set_cutscene_camera_position.
    pub fn set_cutscene_camera_rotation(&mut self, stream: &mut Buffer) {
        self.cutscene_active = true;
        self.cutscene_rotation_tile_x = stream.get_unsigned_byte();
        self.cutscene_rotation_tile_y = stream.get_unsigned_byte();
        self.camera_offset_z = stream.get_unsigned_le_short();
        self.cutscene_rotation_speed = stream.get_unsigned_byte();
        self.cutscene_rotation_progress = stream.get_unsigned_byte();
        if self.cutscene_rotation_progress >= 100 {
            self.cutscene_rotation_snap_pending = true;
        }
    }

    pub fn set_self_appearance_model(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_short_a() as usize;
        let player = self.players[LOCAL_PLAYER_ID].as_ref().unwrap();
        let model_id = if let Some(npc_id) = player.npc_appearance {
            (0x12345678i64 + npc_id as i64) as i32
        } else {
            (player.body_part_colour[0] << 25)
                + (player.body_part_colour[4] << 20)
                + (player.appearance[0] << 15)
                + (player.appearance[8] << 10)
                + (player.appearance[11] << 5)
                + player.appearance[1]
        };
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id) {
            interface.model_type_default = 3;
            interface.model_id_default = model_id;
        }
    }

    pub fn add_private_chat_message(&mut self, stream: &mut Buffer, packet_size: i32) {
        let name_as_long = stream.get_long();
        let message_id = stream.get_int();
        let player_rights = stream.get_unsigned_byte();
        let mut ignored = self.private_messages.iter().any(|&id| id == message_id);
        if player_rights <= 1 {
            ignored |= self.ignore_list.iter().any(|&name| name == name_as_long);
        }
        let text_len = (packet_size - 13).max(0) as usize;
        let start = stream.position;
        stream.position += text_len;
        if !ignored && self.in_tutorial == 0 {
            self.private_messages[self.private_message_pointer] = message_id;
            self.private_message_pointer = (self.private_message_pointer + 1) % 100;
            let mut message = crate::text_input::read_from_stream(
                &stream.data[start..(start + text_len).min(stream.data.len())],
            );
            if player_rights != 3 {
                message = crate::censor::censor(&self.censor_data, &message);
            }
            let name =
                super::text_class::format_name(&super::text_class::long_to_name(name_as_long));
            let (type_, display_name) = match player_rights {
                2 | 3 => (7, format!("@cr2@{name}")),
                1 => (7, format!("@cr1@{name}")),
                _ => (3, name),
            };
            self.pending_chat_messages.push(PendingChatMessage {
                text: message,
                type_,
                name: Some(display_name),
            });
        }
    }

    pub fn set_chat_privacy_settings(&mut self, stream: &mut Buffer) {
        self.public_chat_mode = stream.get_unsigned_byte();
        self.private_chat_mode = stream.get_unsigned_byte();
        self.trade_mode = stream.get_unsigned_byte();
    }

    pub fn load_ignore_list(&mut self, stream: &mut Buffer, packet_size: i32) {
        let count = (packet_size / 8).max(0) as usize;
        self.ignore_list = (0..count).map(|_| stream.get_long()).collect();
    }

    pub fn set_friend_list_status(&mut self, stream: &mut Buffer) {
        self.friend_list_status = stream.get_unsigned_byte();
    }

    pub fn add_public_chat_message(&mut self, stream: &mut Buffer) {
        let message = stream.get_string();
        if let Some(colon) = message.find(':') {
            let name = message[..colon].to_string();
            let name_as_long = super::text_class::name_to_long(&name);
            let ignored =
                self.ignore_list.iter().any(|&n| n == name_as_long) || self.in_tutorial != 0;
            if message.ends_with(":tradereq:") {
                if !ignored {
                    self.pending_chat_messages.push(PendingChatMessage {
                        text: "wishes to trade with you.".to_string(),
                        type_: 4,
                        name: Some(name),
                    });
                }
                return;
            } else if message.ends_with(":duelreq:") {
                if !ignored {
                    self.pending_chat_messages.push(PendingChatMessage {
                        text: "wishes to duel with you.".to_string(),
                        type_: 8,
                        name: Some(name),
                    });
                }
                return;
            } else if message.ends_with(":chalreq:") {
                if !ignored {
                    let text = message[colon + 1..message.len() - 9].to_string();
                    self.pending_chat_messages.push(PendingChatMessage {
                        text,
                        type_: 8,
                        name: Some(name),
                    });
                }
                return;
            }
        }
        self.pending_chat_messages.push(PendingChatMessage {
            text: message,
            type_: 0,
            name: None,
        });
    }

    pub fn update_weight(&mut self, stream: &mut Buffer) {
        self.player_weight = stream.get_short();
    }

    pub fn set_membership_status(&mut self, stream: &mut Buffer) {
        self.membership_status = stream.get_unsigned_byte_a();
        self.player_list_id = stream.get_unsigned_short_a();
    }
}
