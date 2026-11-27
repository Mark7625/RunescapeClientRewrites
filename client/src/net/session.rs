use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use crate::cache::buffer::Buffer;

use super::isaac::IsaacRng;
use super::out_buffer::OutBuffer;
use super::packet_sizes::PACKET_SIZES;
use super::world::World;

pub struct Session {
    pub rights: i32,
    pub flagged: bool,
    pub world: Arc<Mutex<World>>,
    connected: Arc<AtomicBool>,
    writer: Mutex<(TcpStream, IsaacRng)>,
    // idleCounter in Java - cycles since any packet was last written to the socket. Not the same
    // as idleTime/opcode 202 below (that's a pure AFK notification, fires only after ~90s): this
    // is the actual anti-timeout mechanism, since the server disconnects after 5 real seconds of
    // silence (see NetworkService's timeout check) and ordinary gameplay packets are too sporadic
    // on their own to guarantee that.
    ticks_since_packet: AtomicI32,
}

impl Session {
    pub fn new(
        stream: TcpStream,
        encryptor: IsaacRng,
        decryptor: IsaacRng,
        rights: i32,
        flagged: bool,
    ) -> Self {
        let world = Arc::new(Mutex::new(World::new()));
        let connected = Arc::new(AtomicBool::new(true));

        let reader_stream = stream
            .try_clone()
            .expect("failed to clone socket for the packet-reader thread");
        let reader_world = world.clone();
        let reader_connected = connected.clone();
        thread::spawn(move || read_loop(reader_stream, decryptor, reader_world, reader_connected));

        Session {
            rights,
            flagged,
            world,
            connected,
            writer: Mutex::new((stream, encryptor)),
            ticks_since_packet: AtomicI32::new(0),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    // Opcode 202, zero payload - Client.java fires this once super.idleTime exceeds 4500 frames
    // of no input, purely to flag the player as AFK for the idle-logout warning (see
    // AGENTS.md networking notes). The idle-frame counting itself lives in the main render loop,
    // which is what actually observes user input. This does NOT keep the connection alive by
    // itself - see tick_keepalive() for that.
    // Opcode 95: publicChatMode, privateChatMode, tradeMode as three plain bytes - matches
    // Client.java's processChatModeClick().
    pub fn send_chat_mode(&self, public_chat_mode: i32, private_chat_mode: i32, trade_mode: i32) {
        let mut guard = self.writer.lock().unwrap();
        let (stream, cipher) = &mut *guard;
        let mut out = OutBuffer::new();
        out.put_opcode(cipher, 95);
        out.put(public_chat_mode);
        out.put(private_chat_mode);
        out.put(trade_mode);
        let _ = stream.write_all(&out.buffer[0..out.position]);
        self.ticks_since_packet.store(0, Ordering::Relaxed);
    }

    // Opcode 208: the "enter amount" dialog's result (a single 4-byte int), sent on Enter -
    // matches the `this.stream.putOpcode(208); this.stream.putInt(bankAmount);` branch of
    // Client.java's manageTextInput() for inputDialogState==1. Driven by
    // World::handle_dialog_character (see its own comment).
    pub fn send_bank_amount(&self, amount: i32) {
        let mut guard = self.writer.lock().unwrap();
        let (stream, cipher) = &mut *guard;
        let mut out = OutBuffer::new();
        out.put_opcode(cipher, 208);
        out.put_int(amount);
        let _ = stream.write_all(&out.buffer[0..out.position]);
        self.ticks_since_packet.store(0, Ordering::Relaxed);
    }

    // Opcode 60: the "enter name" dialog's result (an 8-byte encoded name), sent on Enter -
    // matches the `this.stream.putOpcode(60); this.stream.putLong(TextClass.nameToLong(...));`
    // branch of Client.java's manageTextInput() for inputDialogState==2.
    pub fn send_name_input(&self, name_as_long: i64) {
        let mut guard = self.writer.lock().unwrap();
        let (stream, cipher) = &mut *guard;
        let mut out = OutBuffer::new();
        out.put_opcode(cipher, 60);
        out.put_long(name_as_long);
        let _ = stream.write_all(&out.buffer[0..out.position]);
        self.ticks_since_packet.store(0, Ordering::Relaxed);
    }

    pub fn send_idle_keepalive(&self) {
        let mut guard = self.writer.lock().unwrap();
        let (stream, cipher) = &mut *guard;
        let mut out = OutBuffer::new();
        out.put_opcode(cipher, 202);
        let _ = stream.write_all(&out.buffer[0..out.position]);
        self.ticks_since_packet.store(0, Ordering::Relaxed);
    }

    // Matches Client.java's updateGame(): idleCounter++ each cycle, and once it passes 50
    // (without a real packet having reset it first) a dummy opcode-0 packet is written just to
    // keep the socket from going quiet - the server disconnects after 5 seconds of silence, far
    // sooner than any of the real idle/AFK logic above would ever send something on its own.
    // Call this once per rendered frame from the main loop.
    pub fn tick_keepalive(&self) {
        let ticks = self.ticks_since_packet.fetch_add(1, Ordering::Relaxed) + 1;
        if ticks > 50 {
            let mut guard = self.writer.lock().unwrap();
            let (stream, cipher) = &mut *guard;
            let mut out = OutBuffer::new();
            out.put_opcode(cipher, 0);
            let _ = stream.write_all(&out.buffer[0..out.position]);
            self.ticks_since_packet.store(0, Ordering::Relaxed);
        }
    }
}

fn read_loop(
    mut stream: TcpStream,
    mut decryptor: IsaacRng,
    world: Arc<Mutex<World>>,
    connected: Arc<AtomicBool>,
) {
    loop {
        let mut opcode_byte = [0u8; 1];
        if stream.read_exact(&mut opcode_byte).is_err() {
            break;
        }
        let opcode = ((opcode_byte[0] as i32).wrapping_sub(decryptor.value())) & 0xff;

        let Some(&table_length) = PACKET_SIZES.get(opcode as usize) else {
            eprintln!("[net] opcode {opcode} out of PACKET_SIZES range, disconnecting");
            break;
        };

        let length = if table_length == -1 {
            let mut len_byte = [0u8; 1];
            if stream.read_exact(&mut len_byte).is_err() {
                break;
            }
            len_byte[0] as i32
        } else if table_length == -2 {
            let mut len_bytes = [0u8; 2];
            if stream.read_exact(&mut len_bytes).is_err() {
                break;
            }
            ((len_bytes[0] as i32) << 8) + len_bytes[1] as i32
        } else {
            table_length
        };

        let mut payload = vec![0u8; length as usize];
        if !payload.is_empty() && stream.read_exact(&mut payload).is_err() {
            break;
        }

        let mut buffer = Buffer::new(&payload);
        let mut world = world.lock().unwrap();
        // World::tick is advanced in GameScreen::tick() now, once per real game-loop iteration
        // (matching Client.java's own free-running `tick` field) - not here. It used to be bumped
        // once per opcode-81 packet (~600ms) as a stand-in, which also throttled
        // World::process_entity_movement (and so every other player/NPC's walking-step
        // interpolation) down to that same ~600ms cadence instead of the ~20ms ticks
        // Entity::process_walking_step's small per-call step size assumes - the cause of other
        // players/NPCs appearing to move in slow motion.
        match opcode {
            81 => {
                world.update_players(length, &mut buffer);
            }
            65 => world.update_npcs(length, &mut buffer),
            71 => world.set_tab_interface(&mut buffer),
            99 => world.set_minimap_state(&mut buffer),
            4 => world.add_stationary_graphic(&mut buffer),
            117 => world.add_projectile(&mut buffer),
            151 => world.add_object(&mut buffer),
            101 => world.remove_object(&mut buffer),
            147 => world.set_modified_appearance(&mut buffer),
            84 => world.set_ground_item_count(&mut buffer),
            44 => world.add_ground_item(&mut buffer),
            215 => world.add_ground_item_dropped(&mut buffer),
            156 => world.remove_ground_item(&mut buffer),
            254 => world.set_hint_icon(&mut buffer),
            50 => world.update_friend(&mut buffer),
            142 => world.open_overlay_interface(&mut buffer),
            164 => world.open_chatbox_interface(&mut buffer),
            208 => world.set_walkable_interface(&mut buffer),
            218 => world.set_dialog(&mut buffer),
            248 => world.open_interface(&mut buffer),
            97 => world.open_viewport_interface(&mut buffer),
            219 => world.close_all_interfaces(),
            106 => world.set_current_tab(&mut buffer),
            24 => world.set_flashing_sidebar(&mut buffer),
            126 => world.set_interface_text(&mut buffer),
            79 => world.set_interface_scroll(&mut buffer),
            171 => world.set_interface_hover_only(&mut buffer),
            122 => world.set_interface_colour(&mut buffer),
            8 => world.set_interface_model(&mut buffer),
            75 => world.set_interface_secondary_model(&mut buffer),
            230 => world.set_interface_model_transform(&mut buffer),
            200 => world.set_interface_animation(&mut buffer),
            246 => world.set_interface_item_model(&mut buffer),
            53 => world.set_interface_items(&mut buffer),
            34 => world.update_interface_items(&mut buffer, length),
            73 => world.set_region(&mut buffer),
            241 => world.set_construct_map(&mut buffer),
            1 => world.reset_animations(),
            27 => world.open_amount_input_dialog(),
            35 => world.set_camera_shake(&mut buffer),
            36 => world.set_interface_config_byte(&mut buffer),
            60 => world.parse_batch_packet(&mut buffer, length),
            61 => world.set_multicombat_zone(&mut buffer),
            64 => world.clear_region_ground_items(&mut buffer),
            68 => world.reset_interface_defaults(),
            70 => world.reposition_interface(&mut buffer),
            72 => world.clear_interface_inventory_slots(&mut buffer),
            74 => world.change_music_track(&mut buffer),
            78 => world.cancel_walk_destination(),
            85 => world.set_player_local_position(&mut buffer),
            87 => world.set_interface_config_int(&mut buffer),
            104 => world.set_player_action_text(&mut buffer),
            105 => world.add_track_effect(&mut buffer),
            107 => world.end_cutscene(),
            // Opcode 109: server-forced logout - Java's handler returns false to stop the
            // incoming-data read loop for that tick; the direct equivalent here is ending this
            // thread's own read loop so the connection tears down.
            109 => break,
            110 => world.update_run_energy(&mut buffer),
            114 => world.set_system_update_timer(&mut buffer),
            121 => world.queue_music_track(&mut buffer),
            134 => world.update_skill(&mut buffer),
            160 => world.animate_object(&mut buffer),
            166 => world.set_cutscene_camera_position(&mut buffer),
            174 => world.add_sound_effect(&mut buffer),
            176 => world.set_recovery_status(&mut buffer),
            177 => world.set_cutscene_camera_rotation(&mut buffer),
            185 => world.set_self_appearance_model(&mut buffer),
            187 => world.open_name_input_dialog(),
            196 => world.add_private_chat_message(&mut buffer, length),
            206 => world.set_chat_privacy_settings(&mut buffer),
            214 => world.load_ignore_list(&mut buffer, length),
            221 => world.set_friend_list_status(&mut buffer),
            240 => world.update_weight(&mut buffer),
            249 => world.set_membership_status(&mut buffer),
            253 => world.add_public_chat_message(&mut buffer),
            _ => {}
        }
    }
    connected.store(false, Ordering::Relaxed);
}
