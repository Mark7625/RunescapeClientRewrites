#[cfg(target_arch = "wasm32")]
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

use crate::platform::Socket;

use crate::cache::buffer::Buffer;
use crate::mouse_detection::MouseDetection;

use super::isaac::IsaacRng;
use super::out_buffer::OutBuffer;
use super::packet_sizes::PACKET_SIZES;
use super::world::World;

pub struct Session {
    pub rights: i32,
    pub flagged: bool,
    pub world: Arc<Mutex<World>>,
    connected: Arc<AtomicBool>,
    writer: Mutex<(Socket, IsaacRng)>,
    ticks_since_packet: AtomicI32,
    // Web only: the desktop's packet reader owns its own thread and its own state.
    #[cfg(target_arch = "wasm32")]
    reader: RefCell<PacketReader>,
}

impl Session {
    pub fn new(
        stream: Socket,
        encryptor: IsaacRng,
        decryptor: IsaacRng,
        rights: i32,
        flagged: bool,
        censor_data: crate::censor::CensorData,
        animation_sequences: Vec<crate::definition::AnimationSequence>,
        item_definition_index: crate::definition::ItemDefinitionIndex,
        rs_interfaces: Vec<crate::rs_interface::RSInterface>,
    ) -> Self {
        let world = Arc::new(Mutex::new(World::new(
            censor_data,
            animation_sequences,
            item_definition_index,
            rs_interfaces,
        )));
        let connected = Arc::new(AtomicBool::new(true));

        let reader_stream = stream
            .try_clone()
            .expect("failed to clone the socket for the packet reader");
        let reader_world = world.clone();
        let reader_connected = connected.clone();

        // A thread of its own, blocking on the socket the way the original client's does.
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::thread::spawn(move || {
                read_loop(reader_stream, decryptor, reader_world, reader_connected)
            });
            Session {
                rights,
                flagged,
                world,
                connected,
                writer: Mutex::new((stream, encryptor)),
                ticks_since_packet: AtomicI32::new(0),
                #[cfg(target_arch = "wasm32")]
                reader: RefCell::new(PacketReader::new(reader_stream, decryptor)),
            }
        }
        // No thread to give it, so the packets are taken a frame at a time instead; see
        // Session::pump, which the client calls once per frame.
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (&reader_world, &reader_connected);
            Session {
                rights,
                flagged,
                world,
                connected,
                writer: Mutex::new((stream, encryptor)),
                ticks_since_packet: AtomicI32::new(0),
                reader: RefCell::new(PacketReader::new(reader_stream, decryptor)),
            }
        }
    }

    // Web only: takes whatever the bridge has delivered since the last frame and hands the
    // packets in it to the same dispatch the desktop's reader thread uses. Returns with the
    // leftovers buffered the moment there isn't a whole packet left.
    #[cfg(target_arch = "wasm32")]
    pub fn pump(&self) {
        if !self.is_connected() {
            return;
        }
        let mut reader = self.reader.borrow_mut();
        if !reader.pump(&self.world) {
            self.connected.store(false, Ordering::Relaxed);
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    pub fn send(&self, opcode: i32, build: impl FnOnce(&mut OutBuffer)) {
        let mut guard = self.writer.lock().unwrap();
        let (stream, cipher) = &mut *guard;
        let mut out = OutBuffer::new();
        out.put_opcode(cipher, opcode);
        build(&mut out);
        let _ = stream.write_all(&out.buffer[0..out.position]);
        self.ticks_since_packet.store(0, Ordering::Relaxed);
    }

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

    pub fn send_window_focus(&self, focused: bool) {
        let mut guard = self.writer.lock().unwrap();
        let (stream, cipher) = &mut *guard;
        let mut out = OutBuffer::new();
        out.put_opcode(cipher, 3);
        out.put(if focused { 1 } else { 0 });
        let _ = stream.write_all(&out.buffer[0..out.position]);
        self.ticks_since_packet.store(0, Ordering::Relaxed);
    }

    pub fn send_camera_moved(&self, camera_vertical: i32, camera_horizontal: i32) {
        let mut guard = self.writer.lock().unwrap();
        let (stream, cipher) = &mut *guard;
        let mut out = OutBuffer::new();
        out.put_opcode(cipher, 86);
        out.put_short(camera_vertical);
        out.put_short_a(camera_horizontal);
        let _ = stream.write_all(&out.buffer[0..out.position]);
        self.ticks_since_packet.store(0, Ordering::Relaxed);
    }

    pub fn send_click(&self, time_difference: i32, right_click: bool, x: i32, y: i32) {
        let y = y.clamp(0, 502);
        let x = x.clamp(0, 764);
        let pixel_offset = y * 765 + x;
        let right_click = if right_click { 1 } else { 0 };
        let mut guard = self.writer.lock().unwrap();
        let (stream, cipher) = &mut *guard;
        let mut out = OutBuffer::new();
        out.put_opcode(cipher, 241);
        out.put_int((time_difference << 20) + (right_click << 19) + pixel_offset);
        let _ = stream.write_all(&out.buffer[0..out.position]);
        self.ticks_since_packet.store(0, Ordering::Relaxed);
    }

    pub fn send_mouse_detection(
        &self,
        mouse_detection: &mut MouseDetection,
        last_click_x: &mut i32,
        last_click_y: &mut i32,
        same_click_position_counter: &mut i32,
    ) {
        let mut guard = self.writer.lock().unwrap();
        let (stream, cipher) = &mut *guard;
        let mut out = OutBuffer::new();
        out.put_opcode(cipher, 45);
        out.put(0);
        let original_offset = out.position;
        let mut coordinate_count = 0usize;
        for c in 0..mouse_detection.coords_index {
            if original_offset as i64 - out.position as i64 >= 240 {
                break;
            }
            coordinate_count += 1;
            let mut y = mouse_detection.coords_y[c].clamp(0, 502);
            let mut x = mouse_detection.coords_x[c].clamp(0, 764);
            let mut pixel_offset = y * 765 + x;
            if mouse_detection.coords_y[c] == -1 && mouse_detection.coords_x[c] == -1 {
                x = -1;
                y = -1;
                pixel_offset = 0x7FFFF;
            }
            if x == *last_click_x && y == *last_click_y {
                if *same_click_position_counter < 2047 {
                    *same_click_position_counter += 1;
                }
            } else {
                let mut difference_x = x - *last_click_x;
                *last_click_x = x;
                let mut difference_y = y - *last_click_y;
                *last_click_y = y;
                if *same_click_position_counter < 8
                    && (-32..=31).contains(&difference_x)
                    && (-32..=31).contains(&difference_y)
                {
                    difference_x += 32;
                    difference_y += 32;
                    out.put_short(
                        (*same_click_position_counter << 12) + (difference_x << 6) + difference_y,
                    );
                    *same_click_position_counter = 0;
                } else if *same_click_position_counter < 8 {
                    out.put_24_bit_int(
                        0x800000 + (*same_click_position_counter << 19) + pixel_offset,
                    );
                    *same_click_position_counter = 0;
                } else {
                    let packed = 0xc0000000i64
                        + ((*same_click_position_counter << 19) + pixel_offset) as i64;
                    out.put_int(packed as i32);
                    *same_click_position_counter = 0;
                }
            }
        }
        out.put_size_byte(out.position - original_offset);
        if coordinate_count >= mouse_detection.coords_index {
            mouse_detection.coords_index = 0;
        } else {
            mouse_detection.coords_index -= coordinate_count;
            for c in 0..mouse_detection.coords_index {
                mouse_detection.coords_x[c] = mouse_detection.coords_x[c + coordinate_count];
                mouse_detection.coords_y[c] = mouse_detection.coords_y[c + coordinate_count];
            }
        }
        let _ = stream.write_all(&out.buffer[0..out.position]);
        self.ticks_since_packet.store(0, Ordering::Relaxed);
    }

    pub fn send_public_chat(&self, effect: i32, colour: i32, encoded: &[u8]) {
        let mut guard = self.writer.lock().unwrap();
        let (stream, cipher) = &mut *guard;
        let mut out = OutBuffer::new();
        out.put_opcode(cipher, 4);
        out.put(0);
        let original_offset = out.position;
        out.put_byte_s(effect);
        out.put_byte_s(colour);
        out.put_bytes_a(0, encoded, encoded.len());
        out.put_size_byte(out.position - original_offset);
        let _ = stream.write_all(&out.buffer[0..out.position]);
        self.ticks_since_packet.store(0, Ordering::Relaxed);
    }

    pub fn send_debug_command(&self, command: &str) {
        let mut guard = self.writer.lock().unwrap();
        let (stream, cipher) = &mut *guard;
        let mut out = OutBuffer::new();
        out.put_opcode(cipher, 103);
        out.put(command.len() as i32 + 1);
        out.put_string(command);
        let _ = stream.write_all(&out.buffer[0..out.position]);
        self.ticks_since_packet.store(0, Ordering::Relaxed);
    }

    pub fn send_walk_path(
        &self,
        opcode: i32,
        path: &[(i32, i32)],
        base_x: i32,
        base_y: i32,
        run: bool,
        extra_len: usize,
        write_extra: impl FnOnce(&mut OutBuffer),
    ) {
        let max_path_size = path.len().min(25);
        if max_path_size == 0 {
            return;
        }
        let mut index = path.len() - 1;
        let (x, y) = path[index];
        let mut guard = self.writer.lock().unwrap();
        let (stream, cipher) = &mut *guard;
        let mut out = OutBuffer::new();
        out.put_opcode(cipher, opcode);
        out.put((max_path_size * 2 + 3 + extra_len) as i32);
        out.put_le_short_a(x + base_x);
        for _ in 1..max_path_size {
            index -= 1;
            out.put(path[index].0 - x);
            out.put(path[index].1 - y);
        }
        out.put_le_short(y + base_y);
        out.put_byte_c(if run { 1 } else { 0 });
        write_extra(&mut out);
        let _ = stream.write_all(&out.buffer[0..out.position]);
        self.ticks_since_packet.store(0, Ordering::Relaxed);
    }

    pub fn send_bank_amount(&self, amount: i32) {
        let mut guard = self.writer.lock().unwrap();
        let (stream, cipher) = &mut *guard;
        let mut out = OutBuffer::new();
        out.put_opcode(cipher, 208);
        out.put_int(amount);
        let _ = stream.write_all(&out.buffer[0..out.position]);
        self.ticks_since_packet.store(0, Ordering::Relaxed);
    }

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

// Web only: the desktop's reader keeps its place in the stream on its own stack, parked in a
// blocking read. With no thread to park, that place has to be kept somewhere, which is here.
#[cfg(target_arch = "wasm32")]
pub struct PacketReader {
    stream: Socket,
    decryptor: IsaacRng,
    pending: std::collections::VecDeque<u8>,
    scratch: Vec<u8>,
    // Where the reader had got to when the bytes ran out. The cipher advances exactly once per
    // packet, when its first byte is taken, so what it decoded has to be kept until the rest of
    // the packet turns up.
    opcode: Option<i32>,
    length: Option<i32>,
}

#[cfg(target_arch = "wasm32")]
impl PacketReader {
    fn new(stream: Socket, decryptor: IsaacRng) -> Self {
        PacketReader {
            stream,
            decryptor,
            pending: std::collections::VecDeque::new(),
            scratch: vec![0u8; 8192],
            opcode: None,
            length: None,
        }
    }

    // False once the connection is finished with, for whatever reason.
    fn pump(&mut self, world: &Arc<Mutex<World>>) -> bool {
        loop {
            match self.stream.read_available(&mut self.scratch) {
                Ok(0) => break,
                Ok(read) => self.pending.extend(&self.scratch[..read]),
                Err(_) => return false,
            }
        }

        loop {
            // The opcode, which is also what says how long the rest of the packet is.
            let opcode = match self.opcode {
                Some(opcode) => opcode,
                None => {
                    let Some(first) = self.pending.pop_front() else {
                        return true;
                    };
                    let opcode = ((first as i32).wrapping_sub(self.decryptor.value())) & 0xff;
                    self.opcode = Some(opcode);
                    opcode
                }
            };
            let Some(&table_length) = PACKET_SIZES.get(opcode as usize) else {
                crate::client_log!("[net] opcode {opcode} out of PACKET_SIZES range, disconnecting");
                return false;
            };

            // A packet split across two of the bridge's messages simply waits here for the rest.
            let length = match self.length {
                Some(length) => length,
                None => {
                    let length = match table_length {
                        -1 => {
                            if self.pending.is_empty() {
                                return true;
                            }
                            self.pending.pop_front().unwrap_or(0) as i32
                        }
                        -2 => {
                            if self.pending.len() < 2 {
                                return true;
                            }
                            let high = self.pending.pop_front().unwrap_or(0) as i32;
                            let low = self.pending.pop_front().unwrap_or(0) as i32;
                            (high << 8) + low
                        }
                        fixed => fixed,
                    };
                    self.length = Some(length);
                    length
                }
            };
            if self.pending.len() < length as usize {
                return true;
            }

            let payload: Vec<u8> = self.pending.drain(..length as usize).collect();
            self.opcode = None;
            self.length = None;
            // Opcode 109 is the server logging the client out.
            if opcode == 109 {
                return false;
            }
            let mut buffer = Buffer::new(&payload);
            let mut world = world.lock().unwrap();
            dispatch(opcode, length, &mut buffer, &mut world);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_loop(
    mut stream: Socket,
    mut decryptor: IsaacRng,
    world: Arc<Mutex<World>>,
    connected: Arc<AtomicBool>,
) {
    loop {
        let mut opcode_byte = [0u8; 1];
        if crate::platform::block_on(stream.read_exact(&mut opcode_byte)).is_err() {
            break;
        }
        let opcode = ((opcode_byte[0] as i32).wrapping_sub(decryptor.value())) & 0xff;

        let Some(&table_length) = PACKET_SIZES.get(opcode as usize) else {
            crate::client_log!("[net] opcode {opcode} out of PACKET_SIZES range, disconnecting");
            break;
        };

        let length = if table_length == -1 {
            let mut len_byte = [0u8; 1];
            if crate::platform::block_on(stream.read_exact(&mut len_byte)).is_err() {
                break;
            }
            len_byte[0] as i32
        } else if table_length == -2 {
            let mut len_bytes = [0u8; 2];
            if crate::platform::block_on(stream.read_exact(&mut len_bytes)).is_err() {
                break;
            }
            ((len_bytes[0] as i32) << 8) + len_bytes[1] as i32
        } else {
            table_length
        };

        let mut payload = vec![0u8; length as usize];
        if !payload.is_empty()
            && crate::platform::block_on(stream.read_exact(&mut payload)).is_err()
        {
            break;
        }

        // Opcode 109: server logout - ends this thread's read loop instead of Java's `return false`.
        if opcode == 109 {
            break;
        }
        let mut buffer = Buffer::new(&payload);
        let mut world = world.lock().unwrap();
        dispatch(opcode, length, &mut buffer, &mut world);
    }
    connected.store(false, Ordering::Relaxed);
}

// World::tick is advanced in GameScreen::tick(), not here.
fn dispatch(opcode: i32, length: i32, buffer: &mut Buffer, world: &mut World) {
    {
        match opcode {
            81 => {
                world.update_players(length, buffer);
            }
            65 => world.update_npcs(length, buffer),
            71 => world.set_tab_interface(buffer),
            99 => world.set_minimap_state(buffer),
            4 => world.add_stationary_graphic(buffer),
            117 => world.add_projectile(buffer),
            151 => world.add_object(buffer),
            101 => world.remove_object(buffer),
            147 => world.set_modified_appearance(buffer),
            84 => world.set_ground_item_count(buffer),
            44 => world.add_ground_item(buffer),
            215 => world.add_ground_item_dropped(buffer),
            156 => world.remove_ground_item(buffer),
            254 => world.set_hint_icon(buffer),
            50 => world.update_friend(buffer),
            142 => world.open_overlay_interface(buffer),
            164 => world.open_chatbox_interface(buffer),
            208 => world.set_walkable_interface(buffer),
            218 => world.set_dialog(buffer),
            248 => world.open_interface(buffer),
            97 => world.open_viewport_interface(buffer),
            219 => world.close_all_interfaces(),
            106 => world.set_current_tab(buffer),
            24 => world.set_flashing_sidebar(buffer),
            126 => world.set_interface_text(buffer),
            79 => world.set_interface_scroll(buffer),
            171 => world.set_interface_hover_only(buffer),
            122 => world.set_interface_colour(buffer),
            8 => world.set_interface_model(buffer),
            75 => world.set_interface_secondary_model(buffer),
            230 => world.set_interface_model_transform(buffer),
            200 => world.set_interface_animation(buffer),
            246 => world.set_interface_item_model(buffer),
            53 => world.set_interface_items(buffer),
            34 => world.update_interface_items(buffer, length),
            73 => world.set_region(buffer),
            241 => world.set_construct_map(buffer),
            1 => world.reset_animations(),
            27 => world.open_amount_input_dialog(),
            35 => world.set_camera_shake(buffer),
            36 => world.set_interface_config_byte(buffer),
            60 => world.parse_batch_packet(buffer, length),
            61 => world.set_multicombat_zone(buffer),
            64 => world.clear_region_ground_items(buffer),
            68 => world.reset_interface_defaults(),
            70 => world.reposition_interface(buffer),
            72 => world.clear_interface_inventory_slots(buffer),
            74 => world.change_music_track(buffer),
            78 => world.cancel_walk_destination(),
            85 => world.set_player_local_position(buffer),
            87 => world.set_interface_config_int(buffer),
            104 => world.set_player_action_text(buffer),
            105 => world.add_track_effect(buffer),
            107 => world.end_cutscene(),
            // Opcode 109 is the server logging the client out, and is handled by whichever
            // reader got here rather than by a packet handler.
            110 => world.update_run_energy(buffer),
            114 => world.set_system_update_timer(buffer),
            121 => world.queue_music_track(buffer),
            134 => world.update_skill(buffer),
            160 => world.animate_object(buffer),
            166 => world.set_cutscene_camera_position(buffer),
            174 => world.add_sound_effect(buffer),
            176 => world.set_recovery_status(buffer),
            177 => world.set_cutscene_camera_rotation(buffer),
            185 => world.set_self_appearance_model(buffer),
            187 => world.open_name_input_dialog(),
            196 => world.add_private_chat_message(buffer, length),
            206 => world.set_chat_privacy_settings(buffer),
            214 => world.load_ignore_list(buffer, length),
            221 => world.set_friend_list_status(buffer),
            240 => world.update_weight(buffer),
            249 => world.set_membership_status(buffer),
            253 => world.add_public_chat_message(buffer),
            _ => {}
        }
    }
}
