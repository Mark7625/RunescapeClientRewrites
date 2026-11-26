use crate::cache::buffer::Buffer;

use super::npc::Npc;
use super::player::Player;

const MAX_ENTITY_COUNT: usize = 2048;
const LOCAL_PLAYER_ID: usize = 2047;
const MAX_NPC_COUNT: usize = 16384;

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
}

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
        }
    }

    pub fn local_player(&self) -> &Player {
        self.players[LOCAL_PLAYER_ID].as_ref().unwrap()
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
            if self.players[player_id].as_ref().is_some_and(|p| p.last_update_tick != self.tick) {
                self.players[player_id] = None;
            }
        }

        if stream.position as i32 != packet_size {
            eprintln!("[net] player update size mismatch - pos:{} psize:{}", stream.position, packet_size);
            return;
        }
        for p in 0..self.local_player_count {
            if self.players[self.local_players[p as usize] as usize].is_none() {
                eprintln!("[net] null entry in player list - pos:{p} size:{}", self.local_player_count);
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
            self.players[LOCAL_PLAYER_ID].as_mut().unwrap().move_(false, direction);
            if stream.read_bits(1) == 1 {
                self.observe(LOCAL_PLAYER_ID as i32);
            }
            return;
        }
        if movement_update_type == 2 {
            let last_direction = stream.read_bits(3);
            self.players[LOCAL_PLAYER_ID].as_mut().unwrap().move_(true, last_direction);
            let current_direction = stream.read_bits(3);
            self.players[LOCAL_PLAYER_ID].as_mut().unwrap().move_(true, current_direction);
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
            self.players[LOCAL_PLAYER_ID].as_mut().unwrap().set_pos(y, x, clear_waypoint_queue == 1);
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
            self.players[p_id].as_mut().unwrap().set_pos(local_x + y, local_y + x, teleported == 1);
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
        let Some(player) = self.players[player_id].as_mut() else { return };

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
            let hit_type = stream.get_byte_a();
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
            if self.npcs[npc_id].as_ref().is_some_and(|n| n.last_update_tick != self.tick) {
                self.npcs[npc_id] = None;
            }
        }

        if stream.position as i32 != packet_size {
            eprintln!("[net] npc update size mismatch - pos:{} psize:{}", stream.position, packet_size);
            return;
        }
        for n in 0..self.npc_count {
            if self.npcs[self.npc_ids[n] as usize].is_none() {
                eprintln!("[net] null entry in npc list - pos:{n} size:{}", self.npc_count);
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
            let Some(npc) = self.npcs[npc_id].as_mut() else { continue };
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
                let hit_damage = stream.get_byte_a();
                let hit_type = stream.get_unsigned_byte_c();
                npc.update_hit_data(hit_type, hit_damage, tick);
                npc.loop_cycle_status = tick + 300;
                npc.current_health = stream.get_byte_a();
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
}
