use crate::cache::buffer::Buffer;
use crate::projectile::Projectile;
use crate::rs_interface::RSInterface;
use crate::stationary_graphic::StationaryGraphic;

use super::npc::Npc;
use super::player::Player;

const MAX_ENTITY_COUNT: usize = 2048;
pub(crate) const LOCAL_PLAYER_ID: usize = 2047;
const MAX_NPC_COUNT: usize = 16384;

// Opcode 117's raw fields, pre-floor-height-resolution - Java constructs the real Projectile
// synchronously inside the packet handler (Client.getFloorDrawHeight just reads Client's own
// fields there), but this port's floor-height lookup needs Region data (render_rule_flags/
// vertex_heights) that only GameScreen holds, not World/the packet-reader thread. GameScreen's
// tick() drains these each cycle and does the real construction + trackTarget call.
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

// Opcode 4's raw fields, pre-floor-height-resolution - same reasoning as PendingProjectile above.
pub struct PendingStationaryGraphic {
    pub x: i32,
    pub y: i32,
    pub graphic_id: i32,
    pub draw_height: i32,
    pub delay: i32,
    pub plane: i32,
}

// Opcodes 151 (add)/101 (remove)'s raw `createObjectSpawnRequest` args - Java calls that
// synchronously from the packet handler (it only touches WorldController hash/config getters,
// no floor-height lookup), but this port's GameObjectSpawnRequest queue lives on GameScreen (it
// needs WorldController/CollisionMap/Region together to actually spawn/despawn an object later -
// see GameScreen::spawn_game_objects), which World/the packet-reader thread can't reach either.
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

// Opcode 147's raw fields, pre-GameObjectDefinition-model-resolution - the "model != null" gate
// in Java's handler needs GameObjectDefinition::getModelAt (tile vertex heights), which needs
// Region data only GameScreen holds, so the whole handler (both the object-spawn-request half and
// the player-field-write half, which only take effect together when model != null) is deferred.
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

// Opcode 160's raw fields (standalone and via parseGroupPacket) - resolving the in-place
// model/animation swap onto an existing Wall/WallDecoration/InteractiveObject/GroundDecoration
// needs Region's vertex heights plus GameObjectDefinitionIndex/AnimationSequence data, same
// "World/the packet-reader thread can't reach Region" reasoning as every other Pending* struct.
pub struct PendingAnimateObject {
    pub x: i32,
    pub y: i32,
    pub plane: i32,
    pub object_type: i32,
    pub type_: i32,
    pub orientation: i32,
    pub animation_id: i32,
}

// Opcodes 196/253's resolved chat line, pre-filtered against the ignore list/dedupe ring buffer
// (both pure World-local state) - still deferred since pushing it into the visible chat log is
// GameScreen::push_message's job (see GameScreen::tick()).
pub struct PendingChatMessage {
    pub text: String,
    pub type_: i32,
    pub name: Option<String>,
}

// Returned by World::handle_dialog_character when Enter closes the amount/name dialog with real
// input - the caller sends the matching outgoing packet (see Session::send_bank_amount/
// send_name_input).
pub enum DialogAction {
    SendBankAmount(i32),
    SendNameInput(i64),
}

pub struct World {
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

    // Interface/UI state set by incoming packets (opcodes 71/99/142/164/208/218/248) - read and
    // mirrored into GameScreen's own copies once per frame (see GameScreen::tick), the same way
    // player/NPC positions are. -1 matches Java's "nothing assigned" sentinel for all of these.
    pub tab_interface_ids: [i32; 14],
    pub inventory_overlay_interface_id: i32,
    pub chatbox_interface_id: i32,
    pub dialog_id: i32,
    pub walkable_interface_id: i32,
    pub open_interface_id: i32,
    pub minimap_state: i32,
    pub current_tab_id: i32,
    pub flashing_sidebar: i32,

    // The same RSInterface tree GameAssets built at boot - moved here once login succeeds (see
    // main.rs's update_login) so that widget-mutating packet handlers below (SendString, set
    // items, scroll position, etc.) and GameScreen's draw/animate code both operate on the one
    // shared tree, matching Java's single static RSInterface.cache array.
    pub rs_interfaces: Vec<RSInterface>,

    // Opcode 73's regionX/regionY (8-tile-sector units). region_dirty is set only when the
    // region actually changed, and cleared by whatever drives region loading (see GameScreen).
    pub region_x: i32,
    pub region_y: i32,
    pub region_dirty: bool,

    // Opcode 241's constructMapTiles[z][x][y] (-1 or a packed 26-bit source-tile reference) and
    // the loadGeneratedMap flag it sets - read by GameScreen::load_region to pick the instanced
    // (construct-map) region-build path instead of the normal one.
    pub construct_map_tiles: Vec<Vec<Vec<i32>>>,
    pub load_generated_map: bool,

    // Java's groundArray[plane][x][y] (a DoubleEndedQueue of Item per tile) - a plain per-tile
    // Vec<(item_id, item_count)> instead, in the same front-to-back order Java's queue would
    // iterate. Feeds both the minimap's ground-item dot (presence only) and
    // GameScreen::spawn_ground_item's real value-sorted top-3-items selection (the 3D
    // GroundItemTile render - see scene.rs's add_ground_item_tile). Doesn't yet replicate
    // Client.java's local-grid shift when the loaded region's base changes without a full reload
    // (lines ~5026-5038) - items can go stale/misplaced across such a boundary cross, same class
    // of simplification as elsewhere in this port.
    pub ground_items: Vec<Vec<Vec<Vec<(i32, i32)>>>>,

    // Tiles (plane-relative x/y) whose ground_items changed since the last GameScreen::tick() -
    // drained there to call spawn_ground_item once per affected tile, mirroring every opcode
    // handler below calling Client.spawnGroundItem(x, y) directly (deferred since resolving a
    // GroundItemTile needs Region's floor-height data, which only GameScreen holds - see
    // PendingProjectile's own comment on the same split).
    pub ground_item_dirty: Vec<(i32, i32)>,

    // Opcode 254's hintIconType/NpcId/PlayerId/X/Y - only the fields Minimap.drawTarget needs
    // (the flashing quest/NPC/player marker). hintIconDrawTileX/Y/DrawHeight (the 3D in-world
    // pointer graphic's nudge/height) aren't tracked since nothing renders that yet.
    pub hint_icon_type: i32,
    pub hint_icon_npc_id: i32,
    pub hint_icon_player_id: i32,
    pub hint_icon_x: i32,
    pub hint_icon_y: i32,

    // Java's friendsListAsLongs/friendsWorldIds (opcode 50), as name_hash/world_id pairs - only
    // the minimap's friend-dot check (Minimap.updateImageProducer) needs these so far; the
    // friends-list UI tab itself isn't ported.
    pub friends: Vec<(i64, i32)>,

    // Java's projectileQueue/stationaryGraphicQueue (DoubleEndedQueue) - plain Vecs instead, same
    // "Java's reused scratch/linked structure becomes a growable Vec" simplification used
    // throughout this port. pending_* hold opcode 117/4's raw fields until GameScreen::tick() can
    // resolve them with real Region floor-height data (see PendingProjectile's own comment).
    pub projectiles: Vec<Projectile>,
    pub stationary_graphics: Vec<StationaryGraphic>,
    pub pending_projectiles: Vec<PendingProjectile>,
    pub pending_stationary_graphics: Vec<PendingStationaryGraphic>,

    // Opcodes 151/101/147's raw fields - see PendingObjectSpawn/PendingModifiedAppearance's own
    // comments on why resolving these needs deferring to GameScreen.
    pub pending_object_spawns: Vec<PendingObjectSpawn>,
    pub pending_modified_appearances: Vec<PendingModifiedAppearance>,

    // Opcodes 27/187 - Client.messagePromptRaised/inputDialogState/amountOrNameInput. No
    // name/amount-input dialog exists to render these yet (see AGENTS.md), so these are real,
    // faithfully-written fields with no consumer yet, same tier as hint_icon_type originally was.
    pub message_prompt_raised: bool,
    pub input_dialog_state: i32,
    pub amount_or_name_input: String,

    // Opcodes 35/107 - Client.customCameraActive/cameraJitter/cameraAmplitude/cameraFrequency/
    // cutsceneActive. Drives GameScreen::draw()'s per-channel jitter loop (renderGameView's
    // unconditional `for (i=0;i<5;i++) if (customCameraActive[i])` block) and
    // GameScreen::update_cutscene_camera's easing - unknown_camera_variable is incremented once
    // per tick regardless of whether any channel is active, matching Java's own unconditional
    // `unknownCameraVariable[camera]++` loop.
    pub custom_camera_active: [bool; 5],
    pub camera_jitter: [i32; 5],
    pub camera_amplitude: [i32; 5],
    pub camera_frequency: [i32; 5],
    pub unknown_camera_variable: [i32; 5],
    pub cutscene_active: bool,

    // Opcodes 36/68/87 - Client.interfaceSettings/defaultSettings (sized 2000, matching Java).
    // Real consumer: GameScreen::parse_interface_opcode's opcodes 5/7/13/14 (and opcode 14's
    // VarBit bit-extraction), which drives both interface_is_active's conditional visibility and
    // the %1-%5 interface text substitution.
    pub interface_settings: Vec<i32>,
    pub default_settings: Vec<i32>,

    // Opcodes 60/64/85 - Client.playerPositionX/Y. Every group-sub-opcode above (44/84/101/105/
    //117/147/151/156/160/215) already recomputes its own local position fresh from
    // `local_player().x >> 7` instead of reading a cached field, so nothing in this port actually
    // consumes these - kept only for Client.java field parity.
    pub player_position_x: i32,
    pub player_position_y: i32,

    // Opcode 64's un-stall-pending-respawn half - needs GameScreen's spawn_object_list (see
    // PendingObjectSpawn's own comment on why Region/GameScreen-dependent work is deferred).
    // Holds (x0, y0, plane) origins of the local 8x8 box to clear.
    pub pending_region_clears: Vec<(i32, i32, i32)>,

    // Opcode 61
    pub multi_combat_zone: bool,

    // Opcodes 74/121 - Client.currentSong/nextSong/prevSong/songChanging. Java's side effect past
    // the field writes is an OnDemandFetcher.request(2, ...) call - this port's OnDemandFetcher
    // has no live caller at all (boot.rs does a one-shot bulk fetch instead), so that part is
    // skipped, matching the rest of this port's "no ongoing on-demand connection" status.
    pub current_song: i32,
    pub next_song: i32,
    pub prev_song: i32,
    pub song_changing: bool,

    // Opcode 78 - Client.destinationX. Inert: no click-to-walk/doWalkTo pathfinding exists to read
    // a destination from yet (see AGENTS.md).
    pub destination_x: i32,

    // Opcode 104 - Client.playerActionText/playerActionUnpinned (right-click menu labels 1-5). No
    // right-click menu renderer exists yet to read these.
    pub player_action_text: [Option<String>; 5],
    pub player_action_unpinned: [bool; 5],

    // Opcodes 105/174 - Client.trackIds/trackLoop/trackDelay/trackCount (queued sound-effect
    // playback). No audio-output mixer consumes this queue yet (see AGENTS.md's audio scope note).
    pub track_ids: Vec<i32>,
    pub track_loop: Vec<i32>,
    pub track_delay: Vec<i32>,
    pub track_count: usize,

    // Opcode 110 - Client.playerEnergy (run/special energy bar). Read by
    // GameScreen::parse_interface_opcode's opcode 11 (any interface text with a `%N` placeholder
    // scripted to show it - e.g. the run-energy tab - resolves to the real value).
    pub player_energy: i32,

    // Opcode 114 - Client.systemUpdateTime (forced-disconnect countdown).
    pub system_update_time: i32,

    // Opcode 134 - Client.skillExperience/skillLevel/skillMaxLevel, sized to Skills::SKILLS_COUNT.
    // skillMaxLevel is recomputed from EXPERIENCE_TABLE every update, matching Java exactly (not
    // just bumped on a level-up). Read by GameScreen::parse_interface_opcode's opcodes 1/2/3/6/9
    // (skill level/max level/experience lookups feeding the stats tab's %N placeholders).
    pub skill_experience: [i32; crate::skills::SKILLS_COUNT],
    pub skill_level: [i32; crate::skills::SKILLS_COUNT],
    pub skill_max_level: [i32; crate::skills::SKILLS_COUNT],

    // Opcode 160's raw fields - see PendingAnimateObject's own comment.
    pub pending_animate_objects: Vec<PendingAnimateObject>,

    // Opcode 166 - Client.anInt1098/1099/1100/1101/1102: the cutscene camera's *position*
    // target tile/height-offset, plus the ease speed/progress `setCutsceneCamera()` (ported as
    // GameScreen::update_cutscene_camera, called every tick while cutscene_active) uses to glide
    // camera_position_x/y/z toward it - paired with opcode 177's *rotation* target below.
    // cutscene_position_snap_pending is Java's own "progress >= 100" immediate-cut fast path,
    // applied once on packet arrival instead of waiting for the ease to catch up.
    pub cutscene_position_tile_x: i32,
    pub cutscene_position_tile_y: i32,
    pub cutscene_position_height_offset: i32,
    pub cutscene_position_speed: i32,
    pub cutscene_position_progress: i32,
    pub cutscene_position_snap_pending: bool,
    pub camera_position_x: i32,
    pub camera_position_y: i32,
    pub camera_position_z: i32,

    // Opcode 176 - Client.daysSinceRecoveryChange/unreadMessages/membership/lastAddress/
    // daysSinceLogin. Java's side effect past the field writes (a signlink DNS lookup plus a
    // linear RSInterface.cache scan to auto-open the report-abuse/recovery-nag screen) needs
    // machinery this port doesn't have (no async DNS, no content-type-scan auto-open) - skipped,
    // fields still written faithfully.
    pub days_since_recovery_change: i32,
    pub unread_messages: i32,
    pub membership: i32,
    pub last_address: i32,
    pub days_since_login: i32,
    // Client.reportAbuseInput/reportAbuseMute - reset by the recovery-popup auto-open above. No
    // report-abuse dialog UI exists to read these yet.
    pub report_abuse_input: String,
    pub report_abuse_mute: bool,

    // Opcode 177 - Client.anInt995/996/anInt998/999/cameraOffsetZ: the cutscene camera's
    // *rotation* target tile/height-offset, plus the ease speed/progress GameScreen's
    // update_cutscene_camera recomputes every tick via atan2 and glides camera_vertical_rotation/
    // camera_horizontal_rotation toward. Same snap-pending fast-path reasoning as opcode 166.
    pub cutscene_rotation_tile_x: i32,
    pub cutscene_rotation_tile_y: i32,
    pub camera_offset_z: i32,
    pub cutscene_rotation_speed: i32,
    pub cutscene_rotation_progress: i32,
    pub cutscene_rotation_snap_pending: bool,
    pub camera_vertical_rotation: i32,
    pub camera_horizontal_rotation: i32,

    // Opcodes 196/253 - resolved chat lines waiting on GameScreen::push_message (see
    // PendingChatMessage's own comment), plus the dedupe/ignore-list state used to decide whether
    // a private message (opcode 196) even gets queued.
    pub pending_chat_messages: Vec<PendingChatMessage>,
    pub private_messages: Vec<i32>,
    pub private_message_pointer: usize,

    // Opcode 206 - Client.publicChatMode/privateChatMode/tradeMode, the server-pushed echo of chat
    // privacy settings (as opposed to GameScreen's own copies, which track the user's own clicks -
    // see GameScreen::send_chat_mode_packet). Diffed against GameScreen's copies in
    // GameScreen::tick(), same pattern as tab_interface_ids etc.
    pub public_chat_mode: i32,
    pub private_chat_mode: i32,
    pub trade_mode: i32,

    // Opcode 214 - Client.ignoreListAsLongs (a growable Vec replaces Java's fixed 100-long array +
    // separate ignoreCount, same simplification used throughout this port). Also consulted by
    // opcode 196's private-message handler.
    pub ignore_list: Vec<i64>,

    // Opcode 221 - Client.friendListStatus.
    pub friend_list_status: i32,

    // Opcode 240 - Client.playerWeight.
    pub player_weight: i32,

    // Opcode 249 - Client.membershipStatus/playerListId.
    pub membership_status: i32,
    pub player_list_id: i32,
}

// Java's Client.objectTypes - maps a raw per-tile object-type index (0-22, the `objectType` local
// variable in every opcode handler below) to the coarse wall(0)/wallDecoration(1)/entity(2)/
// groundDecoration(3) category GameObjectSpawnRequest.objectType actually stores.
const OBJECT_TYPES: [i32; 23] = [
    0, 0, 0, 0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3,
];

impl World {
    pub fn new() -> Self {
        let mut players: Vec<Option<Player>> = Vec::with_capacity(MAX_ENTITY_COUNT);
        players.resize_with(MAX_ENTITY_COUNT, || None);
        players[LOCAL_PLAYER_ID] = Some(Player::new());

        let mut player_appearance_data: Vec<Option<Vec<u8>>> = Vec::with_capacity(MAX_ENTITY_COUNT);
        player_appearance_data.resize_with(MAX_ENTITY_COUNT, || None);

        let mut npcs: Vec<Option<Npc>> = Vec::with_capacity(MAX_NPC_COUNT);
        npcs.resize_with(MAX_NPC_COUNT, || None);

        World {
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
            rs_interfaces: Vec::new(),
            region_x: 0,
            region_y: 0,
            region_dirty: false,
            construct_map_tiles: vec![vec![vec![-1; 13]; 13]; 4],
            load_generated_map: false,
            ground_items: vec![vec![vec![Vec::new(); 104]; 104]; 4],
            ground_item_dirty: Vec::new(),
            hint_icon_type: 0,
            hint_icon_npc_id: 0,
            hint_icon_player_id: 0,
            hint_icon_x: 0,
            hint_icon_y: 0,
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
            custom_camera_active: [false; 5],
            camera_jitter: [0; 5],
            camera_amplitude: [0; 5],
            camera_frequency: [0; 5],
            unknown_camera_variable: [0; 5],
            cutscene_active: false,
            interface_settings: vec![0; 2000],
            default_settings: vec![0; 2000],
            player_position_x: 0,
            player_position_y: 0,
            pending_region_clears: Vec::new(),
            multi_combat_zone: false,
            current_song: 0,
            next_song: 0,
            prev_song: 0,
            song_changing: false,
            destination_x: 0,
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
            player_weight: 0,
            membership_status: 0,
            player_list_id: -1,
        }
    }

    pub fn local_player(&self) -> &Player {
        self.players[LOCAL_PLAYER_ID].as_ref().unwrap()
    }

    // Port of Client.updateNPCInstances()/the per-tick player-movement loop - calls
    // Entity::process_movement for the local player, every tracked other player, and every
    // tracked NPC. Driven once per GameScreen::tick() call (Java's own free-running ~20ms
    // processGameLoop() cadence, not the ~600ms server update-packet cadence) -
    // Entity::process_walking_step's small per-call step size only adds up to a full tile over
    // many calls at that faster rate.
    pub fn process_entity_movement(
        &mut self,
        animation_sequences: &[crate::definition::AnimationSequence],
    ) {
        self.players[LOCAL_PLAYER_ID]
            .as_mut()
            .unwrap()
            .entity
            .process_movement(self.tick, true, animation_sequences);
        for i in 0..self.local_player_count {
            let id = self.local_players[i] as usize;
            if let Some(player) = self.players[id].as_mut() {
                player
                    .entity
                    .process_movement(self.tick, false, animation_sequences);
            }
        }
        for i in 0..self.npc_count {
            let id = self.npc_ids[i] as usize;
            if let Some(npc) = self.npcs[id].as_mut() {
                npc.entity
                    .process_movement(self.tick, false, animation_sequences);
            }
        }
    }

    // Port of the opcode 73 handler's regionX/regionY half.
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

    // Port of the opcode 241 handler's construct-map half (instanced regions - dungeons, minigame
    // instances, etc. where the server builds a custom region out of remapped 8x8 chunks from
    // elsewhere in the normal map) - reads the 4x13x13 constructMapTiles bitfield (1 bit "exists"
    // + 26-bit packed source-tile reference, else -1), then regionX, matching Java's own
    // "playerRegionY first, playerRegionX last" read order exactly.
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

    // Port of Client.updatePlayers(). `packet_size` is the decoded payload length (used only to
    // sanity-check the parse consumed exactly that many bytes, matching the reference client's
    // "size mismatch" check - logged rather than panicking, since a desynced test server
    // shouldn't take down the whole client).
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
                .move_(false, direction);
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
                .move_(true, last_direction);
            let current_direction = stream.read_bits(3);
            self.players[LOCAL_PLAYER_ID]
                .as_mut()
                .unwrap()
                .move_(true, current_direction);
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
            self.players[LOCAL_PLAYER_ID].as_mut().unwrap().set_pos(
                y,
                x,
                clear_waypoint_queue == 1,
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
                    player.move_(false, direction);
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
                    player.move_(true, last_direction);
                    player.move_(true, current_direction);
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
                .set_pos(local_x + y, local_y + x, teleported == 1);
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
            // Java compares replay mode / animation priority via AnimationSequence lookups here
            // before deciding whether to interrupt the current animation - skipped for the same
            // reason as Entity::move_ (see its comment); this always applies the new animation.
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
            let _colour_and_effect = stream.get_unsigned_short();
            let _rights = stream.get_unsigned_byte();
            let message_length = stream.get_unsigned_byte_c();
            // Java reads the (reversed-byte-order) chat text here, censors it, and pushes it to
            // the chat log; that needs TextInput/Censor wiring the networking layer doesn't do
            // yet, so this just skips over the bytes to stay in sync with the stream.
            stream.position += message_length as usize;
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

    // Port of Client.updateNPCs().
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
                    npc.move_(false, direction);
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
                    npc.move_(true, last_direction);
                    npc.move_(true, current_direction);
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
            npc.set_pos(local_x + x, local_y + y, clear_waypoint_queue == 1);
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
                // Java also re-derives boundaryDimension/animation ids from the new
                // EntityDefinition here - skipped, see npc.rs.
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

    // Opcode 71: assigns which interface a sidebar tab shows.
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

    // Opcode 99: minimap overview-map mode toggle.
    pub fn set_minimap_state(&mut self, stream: &mut Buffer) {
        self.minimap_state = stream.get_unsigned_byte();
    }

    // Opcode 44: adds a ground item, visible to everyone (no dropper-echo exclusion, unlike
    // opcode 215 below).
    pub fn add_ground_item(&mut self, stream: &mut Buffer) {
        let item_id = stream.get_unsigned_short_a();
        let item_count = stream.get_unsigned_le_short();
        let position_offset = stream.get_unsigned_byte();
        self.push_ground_item(position_offset, item_id, item_count);
    }

    // Opcode 215: adds a ground item dropped by another player. Java also excludes the case
    // `playerId == this.playerListId` (you already see your own drop another way) - not ported,
    // since nothing tracks a local playerListId; harmless double-add for a presence-only dot.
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
        if (0..104).contains(&x) && (0..104).contains(&y) {
            self.ground_items[self.plane as usize][x as usize][y as usize]
                .push((item_id, item_count));
            self.ground_item_dirty.push((x, y));
        }
    }

    // Opcode 84: updates a ground item's stack count in place, matching by (id, old count) so a
    // specific stack among several of the same item on one tile can be targeted.
    pub fn set_ground_item_count(&mut self, stream: &mut Buffer) {
        let position_offset = stream.get_unsigned_byte();
        let player_position_x = self.local_player().x >> 7;
        let player_position_y = self.local_player().y >> 7;
        let x = player_position_x + ((position_offset >> 4) & 7);
        let y = player_position_y + (position_offset & 7);
        let target_item_id = stream.get_unsigned_le_short();
        let target_item_amount = stream.get_unsigned_le_short();
        let item_count = stream.get_unsigned_le_short();
        if (0..104).contains(&x) && (0..104).contains(&y) {
            let items = &mut self.ground_items[self.plane as usize][x as usize][y as usize];
            if let Some(entry) = items.iter_mut().find(|&&mut (id, count)| {
                id == (target_item_id & 0x7fff) && count == target_item_amount
            }) {
                entry.1 = item_count;
            }
            self.ground_item_dirty.push((x, y));
        }
    }

    // Opcode 4: a stationary graphic (spot animation played at a fixed tile, e.g. a teleport
    // sparkle) - queues the raw fields for GameScreen::tick() to resolve (see
    // PendingStationaryGraphic's own comment).
    pub fn add_stationary_graphic(&mut self, stream: &mut Buffer) {
        let position_offset = stream.get_unsigned_byte();
        let player_position_x = self.local_player().x >> 7;
        let player_position_y = self.local_player().y >> 7;
        let x = player_position_x + ((position_offset >> 4) & 7);
        let y = player_position_y + (position_offset & 7);
        let graphic_id = stream.get_unsigned_le_short();
        let draw_height = stream.get_unsigned_byte();
        let delay = stream.get_unsigned_le_short();
        if (0..104).contains(&x) && (0..104).contains(&y) {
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

    // Opcode 151: a new dynamic object placed at a tile (e.g. a door opening, a tree stump
    // appearing). Queues the raw `createObjectSpawnRequest` args for GameScreen::tick() to
    // resolve (see PendingObjectSpawn's own comment).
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
        if (0..104).contains(&x) && (0..104).contains(&y) {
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

    // Opcode 101: removes a dynamic object from a tile. Same deferred-queue pattern as
    // add_object above.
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
        if (0..104).contains(&x) && (0..104).contains(&y) {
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

    // Opcode 147: temporarily forces a specific object's model onto a player (e.g. a
    // transformation effect) and replaces the object at that tile with a placeholder for the
    // duration. Queues the raw fields for GameScreen::tick() to resolve (see
    // PendingModifiedAppearance's own comment) - unlike add_object/remove_object above, Java's own
    // bounds check here is just `x>=0 && y>=0 && x<104 && y<104` implicitly via the tile lookups
    // downstream, so every parsed packet is queued unconditionally and validated when drained.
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

    // Opcode 117: a projectile (arrow, spell, etc.) fired from the local player's tile toward a
    // target tile/entity - queues the raw fields for GameScreen::tick() to resolve (see
    // PendingProjectile's own comment).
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
        if (0..104).contains(&x)
            && (0..104).contains(&y)
            && (0..104).contains(&offset_x)
            && (0..104).contains(&offset_y)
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

    // Opcode 156: removes one ground item matching itemId from its tile.
    pub fn remove_ground_item(&mut self, stream: &mut Buffer) {
        let position_offset = stream.get_unsigned_byte_a();
        let item_id = stream.get_unsigned_le_short();
        let player_position_x = self.local_player().x >> 7;
        let player_position_y = self.local_player().y >> 7;
        let x = player_position_x + ((position_offset >> 4) & 7);
        let y = player_position_y + (position_offset & 7);
        if (0..104).contains(&x) && (0..104).contains(&y) {
            let items = &mut self.ground_items[self.plane as usize][x as usize][y as usize];
            if let Some(pos) = items.iter().position(|&(id, _)| id == (item_id & 0x7fff)) {
                items.remove(pos);
            }
            self.ground_item_dirty.push((x, y));
        }
    }

    // Opcode 254: hint-icon state (type 1 = NPC, type 2 = world tile - Java folds 5 position-
    // nudge sub-variants 2..=6 into type 2 - type 10 = player).
    pub fn set_hint_icon(&mut self, stream: &mut Buffer) {
        self.hint_icon_type = stream.get_unsigned_byte();
        if self.hint_icon_type == 1 {
            self.hint_icon_npc_id = stream.get_unsigned_le_short();
        }
        if (2..=6).contains(&self.hint_icon_type) {
            self.hint_icon_type = 2;
            self.hint_icon_x = stream.get_unsigned_le_short();
            self.hint_icon_y = stream.get_unsigned_le_short();
            let _draw_height = stream.get_unsigned_byte();
        }
        if self.hint_icon_type == 10 {
            self.hint_icon_player_id = stream.get_unsigned_le_short();
        }
    }

    // Opcode 50: a friend's online-status update (also the first time we learn a name is on the
    // friends list at all, since this port doesn't track the client-managed add/remove list
    // itself - only what the server has pushed).
    pub fn update_friend(&mut self, stream: &mut Buffer) {
        let name_hash = stream.get_long();
        let world_id = stream.get_unsigned_byte();
        match self.friends.iter_mut().find(|(hash, _)| *hash == name_hash) {
            Some(entry) => entry.1 = world_id,
            None => self.friends.push((name_hash, world_id)),
        }
    }

    // Opcode 142: opens an interface in the inventory/sidebar overlay slot (e.g. a shop),
    // closing any open chatbox interface/dialog.
    pub fn open_overlay_interface(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_short();
        self.chatbox_interface_id = -1;
        self.dialog_id = -1;
        self.inventory_overlay_interface_id = interface_id;
        self.open_interface_id = -1;
    }

    // Opcode 164: opens an interface in the chatbox slot (e.g. the bank), closing any open
    // inventory overlay.
    pub fn open_chatbox_interface(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_short();
        self.inventory_overlay_interface_id = -1;
        self.chatbox_interface_id = interface_id;
        self.open_interface_id = -1;
    }

    // Opcode 208: opens an interface over the 3D viewport that the player can still walk/act
    // through (e.g. the trade/duel confirmation overlay).
    pub fn set_walkable_interface(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_signed_le_short();
        self.walkable_interface_id = interface_id;
    }

    // Opcode 218: opens a dialogue box in the chatbox slot.
    pub fn set_dialog(&mut self, stream: &mut Buffer) {
        self.dialog_id = stream.get_signed_le_short();
    }

    // Opcode 248: opens an interface over the 3D viewport together with an inventory overlay
    // (e.g. a shop's trade screen with its own inventory panel).
    pub fn open_interface(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_le_short_a();
        let inventory_interface_id = stream.get_unsigned_le_short();
        self.chatbox_interface_id = -1;
        self.open_interface_id = interface_id;
        self.inventory_overlay_interface_id = inventory_interface_id;
    }

    // Opcode 97: like set_walkable_interface, but also closes any open inventory
    // overlay/chatbox/dialog first (used when the server opens a brand new modal over the
    // viewport rather than a transient one).
    pub fn open_viewport_interface(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_le_short();
        self.inventory_overlay_interface_id = -1;
        self.chatbox_interface_id = -1;
        self.dialog_id = -1;
        self.open_interface_id = interface_id;
    }

    // Opcode 219: closes every open interface slot (inventory overlay, chatbox interface/dialog,
    // viewport overlay) at once.
    pub fn close_all_interfaces(&mut self) {
        self.inventory_overlay_interface_id = -1;
        self.chatbox_interface_id = -1;
        self.dialog_id = -1;
        self.open_interface_id = -1;
    }

    // Opcode 106: the server forcing a sidebar tab switch (e.g. after certain actions).
    pub fn set_current_tab(&mut self, stream: &mut Buffer) {
        self.current_tab_id = stream.get_unsigned_byte_c();
    }

    // Opcode 24: sets which tab (if any) should visually flash. Java also bumps the client off
    // the current tab if that's the one flashing (so the flash is visible) - skipped since it
    // needs to pick a specific landing tab (combat/skills) that depends on real tab assignments.
    pub fn set_flashing_sidebar(&mut self, stream: &mut Buffer) {
        self.flashing_sidebar = stream.get_unsigned_byte_s();
    }

    // Opcode 126 ("SendString"): sets a text-widget's default text.
    pub fn set_interface_text(&mut self, stream: &mut Buffer) {
        let text = stream.get_string();
        let interface_id = stream.get_unsigned_le_short_a();
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) {
            interface.text_default = Some(text);
        }
    }

    // Opcode 79: sets a container widget's scroll offset, clamped the same way the client clamps
    // it when the user scrolls manually.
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

    // Opcode 171: sets a widget's "hidden until hovered" flag.
    pub fn set_interface_hover_only(&mut self, stream: &mut Buffer) {
        let hover_only = stream.get_unsigned_byte() == 1;
        let interface_id = stream.get_unsigned_le_short();
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) {
            interface.hover_only = hover_only;
        }
    }

    // Opcode 122: sets a widget's default colour from a packed 5-5-5 RGB short.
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

    // Opcode 8: sets a type-6 widget's model (modelTypeDefault=1 - a plain model reference).
    pub fn set_interface_model(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_short_a();
        let model_id = stream.get_unsigned_le_short();
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) {
            interface.model_type_default = 1;
            interface.model_id_default = model_id;
        }
    }

    // Opcode 75: sets a type-6 widget's model (modelTypeDefault=2 - a second model-id slot Java
    // keeps separate from opcode 8's).
    pub fn set_interface_secondary_model(&mut self, stream: &mut Buffer) {
        let model_id = stream.get_unsigned_short_a();
        let interface_id = stream.get_unsigned_short_a();
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) {
            interface.model_type_default = 2;
            interface.model_id_default = model_id;
        }
    }

    // Opcode 230: sets a type-6 widget's model rotation/zoom.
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

    // Opcode 200: sets a type-6 widget's animation id.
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

    // Opcode 246: sets a type-6 widget to show an item's model. Java re-derives the item's real
    // rotation/zoom from ItemDefinition here - that part is skipped since ItemDefinition's own
    // per-item fields are stubbed (see item_definition.rs), so the model shows at a default pose.
    pub fn set_interface_item_model(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_short();
        let _item_model_zoom = stream.get_unsigned_le_short();
        let item_id = stream.get_unsigned_le_short();
        let Some(interface) = self.rs_interfaces.get_mut(interface_id as usize) else {
            return;
        };
        if item_id == 0xffff {
            interface.model_type_default = 0;
        } else {
            interface.model_type_default = 4;
            interface.model_id_default = item_id;
        }
    }

    // Opcode 53: replaces a container widget's whole inventory-item array (used for e.g. the
    // full inventory/bank item list sync).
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

    // Opcode 34: sparsely updates individual slots of a container widget's inventory-item array
    // (used for incremental updates instead of resending the whole array like opcode 53 does).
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

    // Opcode 1: resets every live player's and NPC's animation to -1 (force-stops all playback
    // client-wide). Zero payload.
    pub fn reset_animations(&mut self) {
        for player in self.players.iter_mut().flatten() {
            player.animation = -1;
        }
        for npc in self.npcs.iter_mut().flatten() {
            npc.animation = -1;
        }
    }

    // Opcode 27: opens the numeric "Enter amount:" dialog (inputDialogState==1 - confirmed
    // against drawChatArea()'s own text and manageTextInput()'s digit-only filter, which sends
    // outgoing opcode 208 on Enter). Zero payload.
    pub fn open_amount_input_dialog(&mut self) {
        self.message_prompt_raised = false;
        self.input_dialog_state = 1;
        self.amount_or_name_input = String::new();
    }

    // Opcode 187: opens the general "Enter name:" dialog (inputDialogState==2 - sends outgoing
    // opcode 60 on Enter). Zero payload. Same structure as opcode 27 above, just the other
    // dialog state value.
    pub fn open_name_input_dialog(&mut self) {
        self.message_prompt_raised = false;
        self.input_dialog_state = 2;
        self.amount_or_name_input = String::new();
    }

    // Port of the inputDialogState==1/==2 branches of Client.manageTextInput() - the keyboard
    // handler for the two dialogs opcodes 27/187 open. Returns the outgoing packet to send once
    // the user presses Enter (caller has the live Session this port's networking thread doesn't
    // reach from here - see main.rs's KeyboardInput handler), clearing input_dialog_state either
    // way (Enter with empty input sends nothing, matching Java's `if (...length() > 0)` guard).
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

    // Opcode 35: enables one of the 5 custom camera-shake channels.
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

    // Opcode 107: ends a cutscene, clearing all 5 custom camera-shake channels. Zero payload.
    pub fn end_cutscene(&mut self) {
        self.cutscene_active = false;
        self.custom_camera_active = [false; 5];
    }

    // Opcode 36: sets an interface config value (1-byte variant - see opcode 87 for the 4-byte
    // one). Java's handleInterfaceSetting/redrawTab/redrawChatbox side effects need an
    // interface-condition-evaluation system this port doesn't have yet (parse_interface_opcode in
    // game_screen.rs is a documented stub) - skipped, the settings arrays themselves are real.
    pub fn set_interface_config_byte(&mut self, stream: &mut Buffer) {
        let setting_id = stream.get_unsigned_short() as usize;
        let setting_value = stream.get() as i32;
        self.default_settings[setting_id] = setting_value;
        self.interface_settings[setting_id] = setting_value;
    }

    // Opcode 87: sets an interface config value (4-byte variant).
    pub fn set_interface_config_int(&mut self, stream: &mut Buffer) {
        let setting_id = stream.get_unsigned_short() as usize;
        let setting_value = stream.get_me_s_int();
        self.default_settings[setting_id] = setting_value;
        self.interface_settings[setting_id] = setting_value;
    }

    // Opcode 68: snaps every drifted interface setting back to its stored default. Zero payload.
    pub fn reset_interface_defaults(&mut self) {
        for setting in 0..self.interface_settings.len() {
            self.interface_settings[setting] = self.default_settings[setting];
        }
    }

    // Opcode 61
    pub fn set_multicombat_zone(&mut self, stream: &mut Buffer) {
        self.multi_combat_zone = stream.get_unsigned_byte() == 1;
    }

    // Opcode 64: clears every ground-item stack in the local 8x8 chunk and queues the
    // un-stall-pending-respawns half for GameScreen::tick() (needs its spawn_object_list - see
    // PendingObjectSpawn's own comment on why Region/GameScreen-dependent work is deferred).
    pub fn clear_region_ground_items(&mut self, stream: &mut Buffer) {
        let x0 = stream.get_unsigned_byte_c();
        let y0 = stream.get_unsigned_byte_s();
        for x in x0..x0 + 8 {
            for y in y0..y0 + 8 {
                if (0..104).contains(&x) && (0..104).contains(&y) {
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

    // Opcode 70: repositions an existing interface.
    pub fn reposition_interface(&mut self, stream: &mut Buffer) {
        let x = stream.get_short();
        let y = stream.get_signed_le_short();
        let interface_id = stream.get_unsigned_short() as usize;
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id) {
            interface.x = x;
            interface.y = y;
        }
    }

    // Opcode 72: wipes an interface's item-id array to 0. Java's own code double-writes each slot
    // (-1 immediately overwritten by 0) - a no-op dead write, net effect is just zeroing, which is
    // all this ports.
    pub fn clear_interface_inventory_slots(&mut self, stream: &mut Buffer) {
        let interface_id = stream.get_unsigned_short() as usize;
        if let Some(interface) = self.rs_interfaces.get_mut(interface_id) {
            for slot in interface.inventory_item_id.iter_mut() {
                *slot = 0;
            }
        }
    }

    // Opcode 74: server-driven music track switch, gated on prevSong==0 so it won't interrupt a
    // track mid-transition. Java also fires an OnDemandFetcher.request(2, ...) - skipped, nothing
    // in this port drives an ongoing on-demand connection (see field comment).
    pub fn change_music_track(&mut self, stream: &mut Buffer) {
        let mut song_id = stream.get_unsigned_short();
        if song_id == 0xffff {
            song_id = -1;
        }
        if song_id != self.current_song && self.prev_song == 0 {
            self.next_song = song_id;
            self.song_changing = true;
        }
        self.current_song = song_id;
    }

    // Opcode 121: counterpart to opcode 74 above, but explicitly sets both prev/next and clears
    // the "changing" flag rather than setting it.
    pub fn queue_music_track(&mut self, stream: &mut Buffer) {
        let next_song = stream.get_unsigned_short_a();
        let previous_song = stream.get_unsigned_le_short_a();
        self.next_song = next_song;
        self.song_changing = false;
        self.prev_song = previous_song;
    }

    // Opcode 78: stops the local player's walk queue destination. Zero payload. Inert - no
    // click-to-walk/doWalkTo pathfinding exists to read a destination from (see AGENTS.md).
    pub fn cancel_walk_destination(&mut self) {
        self.destination_x = 0;
    }

    // Opcode 85: lightweight position sync - no side effects (see field comment on why nothing in
    // this port actually consumes it).
    pub fn set_player_local_position(&mut self, stream: &mut Buffer) {
        self.player_position_y = stream.get_unsigned_byte_c();
        self.player_position_x = stream.get_unsigned_byte_c();
    }

    // Opcode 87's twin at the handler level is above; opcode 104 configures one of 5
    // right-click-menu action labels, with an "unpinned/pinned-to-top" flag.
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

    // Opcode 105 (also reachable via opcode 60's group-container loop below): a proximity-gated
    // positional sound effect - only queued if the local player is within `boundary_size` tiles of
    // the effect's tile. Distinct from opcode 174 below, which is unconditional/global. Java's
    // trackDelay also folds in Effect.effectDelays[trackId] - not threaded through here, since
    // World has no access to the loaded Effect table (see AGENTS.md's audio scope note); left at 0.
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
            && self.track_count < 50
        {
            self.track_ids[self.track_count] = track_id;
            self.track_loop[self.track_count] = loop_count;
            self.track_delay[self.track_count] = 0;
            self.track_count += 1;
        }
    }

    // Opcode 174: generic "play this sound effect id, looped N times, after this delay" - no
    // position/proximity gating at all, unlike opcode 105 above.
    pub fn add_sound_effect(&mut self, stream: &mut Buffer) {
        let track_id = stream.get_unsigned_le_short();
        let loop_count = stream.get_unsigned_byte();
        let delay = stream.get_unsigned_le_short();
        if self.track_count < 50 {
            self.track_ids[self.track_count] = track_id;
            self.track_loop[self.track_count] = loop_count;
            self.track_delay[self.track_count] = delay;
            self.track_count += 1;
        }
    }

    // Opcode 160 (also reachable via opcode 60's group-container loop below): in-place
    // model/animation swap on an object that must already exist at the tile - a no-op if it
    // doesn't. Resolving the swap needs Region/GameObjectDefinitionIndex data only GameScreen
    // holds (see PendingAnimateObject's own comment).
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
        if (0..103).contains(&x) && (0..103).contains(&y) {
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

    // Port of Client.parseGroupPacket() - the shared sub-dispatcher opcode 60's batch container
    // (and several standalone opcodes - 4/44/84/101/105/117/147/151/156/160/215) both route
    // through.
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

    // Opcode 60: a batch of group-packet sub-records (see parse_group_packet above). The leading
    // playerPositionY/X pair is read to stay byte-aligned with Java but, same as opcodes 64/85's
    // own fields, isn't consumed by anything else in this port's architecture.
    pub fn parse_batch_packet(&mut self, stream: &mut Buffer, packet_size: i32) {
        self.player_position_y = stream.get_unsigned_byte();
        self.player_position_x = stream.get_unsigned_byte_c();
        while (stream.position as i32) < packet_size {
            let opcode = stream.get_unsigned_byte();
            self.parse_group_packet(stream, opcode);
        }
    }

    // Opcode 110: run/special energy bar update.
    pub fn update_run_energy(&mut self, stream: &mut Buffer) {
        self.player_energy = stream.get_unsigned_byte();
    }

    // Opcode 114: schedules the "system update in N" countdown/disconnect timer.
    pub fn set_system_update_timer(&mut self, stream: &mut Buffer) {
        self.system_update_time = stream.get_unsigned_short() * 30;
    }

    // Opcode 134: updates one skill's level/XP and recomputes its virtual (skillcape) max level
    // from scratch every time (matching Java's EXPERIENCE_TABLE scan exactly, not just bumped on
    // a level-up).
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

    // Opcode 166: sets the cutscene camera's *position* target (paired with opcode 177's
    // *rotation* target below). The actual x/y/z snap needs Region's floor-height data (via
    // getFloorDrawHeight) only GameScreen holds, so it's deferred - see
    // cutscene_position_snap_pending's drain in GameScreen::tick().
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

    // Opcode 176: account/recovery status + unread messages. Java's side effect past the field
    // writes (a signlink DNS lookup plus a linear RSInterface.cache scan to auto-open the
    // report-abuse/recovery-nag screen) is real now (see below) except the DNS lookup itself,
    // which needs no equivalent here: `last_address`/`decode_dns` already give a displayable
    // address, and nothing in this port does a reverse-DNS hostname lookup for display.
    pub fn set_recovery_status(&mut self, stream: &mut Buffer) {
        self.days_since_recovery_change = stream.get_unsigned_byte_c();
        self.unread_messages = stream.get_unsigned_le_short_a();
        self.membership = stream.get_unsigned_byte();
        self.last_address = stream.get_me_b_int();
        self.days_since_login = stream.get_unsigned_le_short();
        if self.last_address != 0 && self.open_interface_id == -1 {
            // Port of Client.clearTopInterfaces() - the outgoing opcode 130 it also sends isn't,
            // since World (the packet-reader thread) has no Session to send through.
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

    // Opcode 177: sets the cutscene camera's *rotation* target. Same floor-height-needs-Region
    // deferral as opcode 166 above - see cutscene_rotation_snap_pending's drain in
    // GameScreen::tick().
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

    // Opcode 185: packs the local player's own appearance (or NPC-disguise id) into an
    // interface's model slot (e.g. a character-summary portrait) - reads live player state, not
    // the packet body itself beyond the target interface id.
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

    // Opcode 196: a private message, filtered against the 100-entry dedupe ring buffer and (for
    // ranks <=1) the ignore list, then queued for GameScreen::push_message to display. Message
    // length is implicit from packet_size (packet_size - 13 bytes of encoded text), not a
    // prefixed count - matches Java's TextInput.readFromStream(packetSize - 13, stream) call.
    // Java also gates on `inTutorial == 0` - skipped, no tutorial state exists in this port.
    // Java's non-rank-3 branch also runs the text through Censor.censor() - skipped, Censor's
    // word-filter algorithm isn't ported yet (CensorData only loads its lookup tables so far).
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
        if !ignored {
            self.private_messages[self.private_message_pointer] = message_id;
            self.private_message_pointer = (self.private_message_pointer + 1) % 100;
            let message = crate::text_input::read_from_stream(
                &stream.data[start..(start + text_len).min(stream.data.len())],
            );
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

    // Opcode 206: server-pushed echo of chat privacy settings (as opposed to GameScreen's own
    // copies, which track the user's own clicks) - diffed against GameScreen's copies in
    // GameScreen::tick(), same pattern as tab_interface_ids etc.
    pub fn set_chat_privacy_settings(&mut self, stream: &mut Buffer) {
        self.public_chat_mode = stream.get_unsigned_byte();
        self.private_chat_mode = stream.get_unsigned_byte();
        self.trade_mode = stream.get_unsigned_byte();
    }

    // Opcode 214: bulk-replaces the entire ignore list in one shot - length is implicit in the
    // packet size (each entry is an 8-byte long), same pattern as opcode 196's trailing text.
    pub fn load_ignore_list(&mut self, stream: &mut Buffer, packet_size: i32) {
        let count = (packet_size / 8).max(0) as usize;
        self.ignore_list = (0..count).map(|_| stream.get_long()).collect();
    }

    // Opcode 221
    pub fn set_friend_list_status(&mut self, stream: &mut Buffer) {
        self.friend_list_status = stream.get_unsigned_byte();
    }

    // Opcode 253: a public system message, or (when the text carries a magic `:tradereq:`/
    // `:duelreq:`/`:chalreq:` suffix) a trade/duel/challenge request notification - Java bakes
    // this mini-dispatch into one opcode via string-suffix sniffing rather than separate opcodes.
    // Also gates on `inTutorial == 0` in Java - skipped, no tutorial state exists in this port.
    pub fn add_public_chat_message(&mut self, stream: &mut Buffer) {
        let message = stream.get_string();
        if let Some(colon) = message.find(':') {
            let name = message[..colon].to_string();
            let name_as_long = super::text_class::name_to_long(&name);
            let ignored = self.ignore_list.iter().any(|&n| n == name_as_long);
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

    // Opcode 240: carried-weight display update.
    pub fn update_weight(&mut self, stream: &mut Buffer) {
        self.player_weight = stream.get_short();
    }

    // Opcode 249: the local player's index in the global player list, plus membership flag.
    pub fn set_membership_status(&mut self, stream: &mut Buffer) {
        self.membership_status = stream.get_unsigned_byte_a();
        self.player_list_id = stream.get_unsigned_short_a();
    }
}
