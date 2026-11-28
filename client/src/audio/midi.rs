// Windows MCI-based MIDI playback, replacing Java's signlink.midisave -> native OS MIDI player.
#[cfg(windows)]
mod imp {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicI32, Ordering};

    use windows_sys::Win32::Media::Multimedia::mciSendStringW;

    pub struct MidiPlayer {
        path: PathBuf,
        // MCI volume range is 0-1000; stored so play() can reapply it after reopening the device.
        volume: AtomicI32,
    }

    impl MidiPlayer {
        pub fn new() -> Self {
            MidiPlayer {
                path: std::env::temp_dir().join("rs_music.mid"),
                volume: AtomicI32::new(1000),
            }
        }

        pub fn play(&self, data: &[u8]) {
            if std::fs::write(&self.path, data).is_err() {
                return;
            }
            let Some(path) = self.path.to_str() else {
                return;
            };
            send("close rsmusic");
            send(&format!("open \"{path}\" type sequencer alias rsmusic"));
            send(&format!(
                "set rsmusic volume to {}",
                self.volume.load(Ordering::Relaxed)
            ));
            send("play rsmusic");
        }

        pub fn stop(&self) {
            send("stop rsmusic");
            send("close rsmusic");
        }

        // Converts centibels to MCI's 0-1000 volume range.
        pub fn set_volume(&self, centibels: i32) {
            let level = super::centibels_to_mci_volume(centibels);
            self.volume.store(level, Ordering::Relaxed);
            send(&format!("set rsmusic volume to {level}"));
        }
    }

    fn send(command: &str) {
        let wide: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            mciSendStringW(wide.as_ptr(), std::ptr::null_mut(), 0, std::ptr::null_mut());
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct MidiPlayer;

    impl MidiPlayer {
        pub fn new() -> Self {
            MidiPlayer
        }

        pub fn play(&self, _data: &[u8]) {}

        pub fn stop(&self) {}

        pub fn set_volume(&self, _centibels: i32) {}
    }
}

pub use imp::MidiPlayer;

fn centibels_to_mci_volume(centibels: i32) -> i32 {
    (super::centibels_to_linear_gain(centibels) * 1000.0)
        .round()
        .clamp(0.0, 1000.0) as i32
}
