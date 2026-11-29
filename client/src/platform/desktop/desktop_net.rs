// The desktop socket: a TCP connection, read the way the original client reads one.
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

pub struct Socket {
    stream: TcpStream,
}

impl Socket {
    // Async only because the browser's connect is; here it completes before it is first polled.
    pub async fn connect(host: &str, port: u16) -> std::io::Result<Self> {
        let stream = TcpStream::connect((host, port))?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(Duration::from_secs(30)))?;
        Ok(Socket { stream })
    }

    pub async fn read_exact(&mut self, buffer: &mut [u8]) -> std::io::Result<()> {
        self.stream.read_exact(buffer)
    }

    // Reads whatever has arrived, and nothing if nothing has. The desktop packet reader blocks
    // instead; this is here for the web one, which cannot.
    pub fn read_available(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self.stream.read(buffer) {
            Err(error) if error.kind() == ErrorKind::WouldBlock => Ok(0),
            other => other,
        }
    }

    pub fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.stream.write_all(bytes)
    }

    pub fn try_clone(&self) -> std::io::Result<Self> {
        Ok(Socket {
            stream: self.stream.try_clone()?,
        })
    }

    pub fn is_open(&self) -> bool {
        true
    }
}

// Async only to match the browser's, which cannot sleep the thread it is on.
pub async fn sleep(duration: Duration) {
    std::thread::sleep(duration);
}
