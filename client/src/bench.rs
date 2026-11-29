use crate::platform::Instant;

pub struct BootTimer {
    start: Instant,
    rows: Vec<(i32, String, u128, u64)>,
    // Gates write_csv() - only opt-in runs (the `--bench` CLI flag) dump a csv.
    enabled: bool,
}

impl BootTimer {
    pub fn new(enabled: bool) -> Self {
        BootTimer {
            start: Instant::now(),
            rows: Vec::new(),
            enabled,
        }
    }

    pub fn record(&mut self, stage_percent: i32, label: &str) {
        let elapsed_ms = self.start.elapsed().as_millis();
        let memory_kb = working_set_kb();
        crate::client_log!("[bench] {label}: {elapsed_ms}ms, {memory_kb}KB working set");
        self.rows
            .push((stage_percent, label.to_string(), elapsed_ms, memory_kb));
    }

    pub fn write_csv(&self) {
        if !self.enabled {
            return;
        }
        let mut csv = String::from("stage_percent,stage_label,elapsed_ms,memory_kb\n");
        for (percent, label, elapsed_ms, memory_kb) in &self.rows {
            csv.push_str(&format!("{percent},{label},{elapsed_ms},{memory_kb}\n"));
        }

        if let Err(e) = std::fs::create_dir_all("bench-results") {
            crate::client_log!("[bench] failed to create bench-results: {e}");
            return;
        }
        let now = crate::platform::SystemTime::now()
            .duration_since(crate::platform::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        let file = format!("bench-results/boot-{now}.csv");
        match std::fs::write(&file, csv) {
            Ok(()) => crate::client_log!("[bench] wrote boot timeline to {file}"),
            Err(e) => crate::client_log!("[bench] failed to write {file}: {e}"),
        }
    }
}

// F9-triggered: captures N in-game render frames (frame time + working set) then writes a csv,
// the in-game counterpart to BootTimer's boot-to-login-screen one.
pub struct InGameBench {
    frames: Vec<(u128, u64)>,
    target: usize,
}

impl InGameBench {
    pub fn new(target: usize) -> Self {
        InGameBench {
            frames: Vec::with_capacity(target),
            target,
        }
    }

    // Returns Some(summary) once `target` frames have been recorded.
    pub fn record(&mut self, elapsed_ms: u128) -> Option<String> {
        self.frames.push((elapsed_ms, working_set_kb()));
        if self.frames.len() < self.target {
            return None;
        }
        let count = self.frames.len() as u128;
        let total_ms: u128 = self.frames.iter().map(|(ms, _)| ms).sum();
        let avg_ms = total_ms as f64 / count as f64;
        let avg_fps = 1000.0 / avg_ms;
        let avg_memory_kb = self.frames.iter().map(|(_, kb)| *kb).sum::<u64>() / count as u64;

        let mut csv = String::from("frame_index,frame_ms,memory_kb\n");
        for (i, (ms, kb)) in self.frames.iter().enumerate() {
            csv.push_str(&format!("{i},{ms},{kb}\n"));
        }
        if std::fs::create_dir_all("bench-results").is_ok() {
            let now = crate::platform::SystemTime::now()
                .duration_since(crate::platform::UNIX_EPOCH)
                .unwrap()
                .as_millis();
            let file = format!("bench-results/ingame-{now}.csv");
            let _ = std::fs::write(&file, csv);
        }
        Some(format!(
            "[bench] {count} frames: avg {avg_ms:.2}ms/frame ({avg_fps:.1} fps), avg {avg_memory_kb}KB working set"
        ))
    }
}

#[cfg(windows)]
pub(crate) fn working_set_kb() -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) != 0 {
            counters.WorkingSetSize as u64 / 1024
        } else {
            0
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn working_set_kb() -> u64 {
    0
}
