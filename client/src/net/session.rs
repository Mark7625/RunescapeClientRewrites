use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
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
}

impl Session {
    pub fn new(stream: TcpStream, encryptor: IsaacRng, decryptor: IsaacRng, rights: i32, flagged: bool) -> Self {
        let world = Arc::new(Mutex::new(World::new()));
        let connected = Arc::new(AtomicBool::new(true));

        let reader_stream = stream.try_clone().expect("failed to clone socket for the packet-reader thread");
        let reader_world = world.clone();
        let reader_connected = connected.clone();
        thread::spawn(move || read_loop(reader_stream, decryptor, reader_world, reader_connected));

        Session { rights, flagged, world, connected, writer: Mutex::new((stream, encryptor)) }
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    // Opcode 202, zero payload - Client.java fires this once super.idleTime exceeds 4500 frames
    // of no input, purely to stop the server's 5-second read-timeout from dropping the
    // connection (see AGENTS.md networking notes). The idle-frame counting itself lives in the
    // main render loop, which is what actually observes user input.
    pub fn send_idle_keepalive(&self) {
        let mut guard = self.writer.lock().unwrap();
        let (stream, cipher) = &mut *guard;
        let mut out = OutBuffer::new();
        out.put_opcode(cipher, 202);
        let _ = stream.write_all(&out.buffer[0..out.position]);
    }
}

fn read_loop(mut stream: TcpStream, mut decryptor: IsaacRng, world: Arc<Mutex<World>>, connected: Arc<AtomicBool>) {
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
        // Client.java's `tick` is a client-local counter advanced once per game-loop iteration,
        // not tied to packet arrival - but without a full game loop yet, the player-update packet
        // (sent once per server tick during normal play) is the closest available proxy.
        match opcode {
            81 => {
                world.tick += 1;
                world.update_players(length, &mut buffer);
            }
            65 => world.update_npcs(length, &mut buffer),
            _ => {}
        }
    }
    connected.store(false, Ordering::Relaxed);
}
