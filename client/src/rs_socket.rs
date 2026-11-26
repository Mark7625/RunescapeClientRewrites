// Port of RSSocket.java - a TCP socket wrapper with an async ring-buffered writer: write()
// enqueues bytes and (on the first call) spawns a background thread that drains the buffer to
// the real socket, so callers never block on a slow/stalled write. Java uses
// synchronized/wait/notify on `this`; ported with Mutex<WriterState> + Condvar, Rust's direct
// equivalent. No caller in this port (session.rs/login.rs talk to TcpStream directly instead -
// see AGENTS.md/README.md), but verified with a real loopback-socket test since getting
// Condvar-based producer/consumer logic subtly wrong is an easy way to deadlock or drop bytes.
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

const BUFFER_SIZE: usize = 5000;

struct WriterState {
    buffer: Vec<u8>,
    write_index: usize,
    buff_index: usize,
    is_writer: bool,
    has_io_error: bool,
}

pub struct RSSocket {
    stream: TcpStream,
    closed: bool,
    state: Arc<(Mutex<WriterState>, Condvar)>,
}

impl RSSocket {
    pub fn new(stream: TcpStream) -> std::io::Result<Self> {
        stream.set_read_timeout(Some(Duration::from_millis(30000)))?;
        stream.set_nodelay(true)?;
        Ok(RSSocket {
            stream,
            closed: false,
            state: Arc::new((Mutex::new(WriterState { buffer: Vec::new(), write_index: 0, buff_index: 0, is_writer: false, has_io_error: false }), Condvar::new())),
        })
    }

    // Rust's std TcpStream has no direct equivalent of Java's InputStream.available() (a
    // non-blocking "bytes ready without reading" count) - returning 0 rather than guessing at
    // an implementation (e.g. a background peek thread) with no caller to verify it against.
    pub fn available(&self) -> std::io::Result<usize> {
        if self.closed {
            return Ok(0);
        }
        Ok(0)
    }

    pub fn close(&mut self) {
        self.closed = true;
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
        let (lock, cvar) = &*self.state;
        let mut state = lock.lock().unwrap();
        state.is_writer = false;
        cvar.notify_all();
        state.buffer.clear();
    }

    pub fn print_debug(&self) {
        let (lock, _) = &*self.state;
        let state = lock.lock().unwrap();
        println!("dummy:{}", self.closed);
        println!("tcycl:{}", state.write_index);
        println!("tnum:{}", state.buff_index);
        println!("writer:{}", state.is_writer);
        println!("ioerror:{}", state.has_io_error);
        drop(state);
        if let Ok(available) = self.available() {
            println!("available:{available}");
        }
    }

    pub fn read(&mut self) -> std::io::Result<i32> {
        if self.closed {
            return Ok(0);
        }
        let mut buf = [0u8; 1];
        match self.stream.read(&mut buf) {
            Ok(0) => Ok(-1),
            Ok(_) => Ok(buf[0] as i32),
            Err(e) => Err(e),
        }
    }

    pub fn read_fully(&mut self, dest: &mut [u8], length: usize) -> std::io::Result<()> {
        if self.closed {
            return Ok(());
        }
        let mut read = 0;
        while read < length {
            let k = self.stream.read(&mut dest[read..length])?;
            if k == 0 {
                return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "EOF"));
            }
            read += k;
        }
        Ok(())
    }

    pub fn write(&mut self, length: usize, data: &[u8]) -> std::io::Result<()> {
        if self.closed {
            return Ok(());
        }
        let (lock, cvar) = &*self.state;
        let mut state = lock.lock().unwrap();
        if state.has_io_error {
            state.has_io_error = false;
            return Err(std::io::Error::other("Error in writer thread"));
        }
        if state.buffer.is_empty() {
            state.buffer = vec![0u8; BUFFER_SIZE];
        }
        for &byte in data.iter().take(length) {
            let index = state.buff_index;
            state.buffer[index] = byte;
            state.buff_index = (state.buff_index + 1) % BUFFER_SIZE;
            if state.buff_index == (state.write_index + 4900) % BUFFER_SIZE {
                return Err(std::io::Error::other("buffer overflow"));
            }
        }
        if !state.is_writer {
            state.is_writer = true;
            let stream_clone = self.stream.try_clone()?;
            let state_arc = Arc::clone(&self.state);
            thread::spawn(move || run_writer(stream_clone, state_arc));
        }
        cvar.notify_all();
        Ok(())
    }
}

fn run_writer(mut stream: TcpStream, state_arc: Arc<(Mutex<WriterState>, Condvar)>) {
    let (lock, cvar) = &*state_arc;
    loop {
        let (i, j) = {
            let mut state = lock.lock().unwrap();
            while state.buff_index == state.write_index && state.is_writer {
                state = cvar.wait(state).unwrap();
            }
            if !state.is_writer {
                return;
            }
            let j = state.write_index;
            let i = if state.buff_index >= state.write_index { state.buff_index - state.write_index } else { BUFFER_SIZE - state.write_index };
            (i, j)
        };
        if i > 0 {
            let chunk = {
                let state = lock.lock().unwrap();
                state.buffer[j..j + i].to_vec()
            };
            let write_failed = stream.write_all(&chunk).is_err();
            let mut state = lock.lock().unwrap();
            if write_failed {
                state.has_io_error = true;
            }
            state.write_index = (state.write_index + i) % BUFFER_SIZE;
            if state.buff_index == state.write_index && stream.flush().is_err() {
                state.has_io_error = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn writes_and_reads_over_a_real_loopback_socket() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut received = [0u8; 5];
            stream.read_exact(&mut received).unwrap();
            stream.write_all(&received).unwrap();
            received
        });

        let client_stream = TcpStream::connect(addr).unwrap();
        let mut socket = RSSocket::new(client_stream).unwrap();
        socket.write(5, &[1, 2, 3, 4, 5]).unwrap();

        let server_received = server.join().unwrap();
        assert_eq!(server_received, [1, 2, 3, 4, 5]);

        let mut echoed = [0u8; 5];
        socket.read_fully(&mut echoed, 5).unwrap();
        assert_eq!(echoed, [1, 2, 3, 4, 5]);

        socket.close();
        assert_eq!(socket.available().unwrap(), 0);
    }

    #[test]
    fn write_larger_than_one_chunk_still_arrives_in_order() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let payload: Vec<u8> = (0..2000).map(|i| (i % 256) as u8).collect();
        let expected = payload.clone();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut received = vec![0u8; 2000];
            stream.read_exact(&mut received).unwrap();
            received
        });

        let client_stream = TcpStream::connect(addr).unwrap();
        let mut socket = RSSocket::new(client_stream).unwrap();
        socket.write(payload.len(), &payload).unwrap();

        let server_received = server.join().unwrap();
        assert_eq!(server_received, expected);
    }
}
