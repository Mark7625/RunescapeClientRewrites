use std::time::Instant;

pub struct BootTimer {
    start: Instant,
    rows: Vec<(i32, String, u128, u64)>,
}

impl BootTimer {
    pub fn new() -> Self {
        BootTimer { start: Instant::now(), rows: Vec::new() }
    }

    pub fn record(&mut self, stage_percent: i32, label: &str) {
        let elapsed_ms = self.start.elapsed().as_millis();
        let memory_kb = working_set_kb();
        println!("[bench] {label}: {elapsed_ms}ms, {memory_kb}KB working set");
        self.rows.push((stage_percent, label.to_string(), elapsed_ms, memory_kb));
    }

    pub fn write_csv(&self) {
        let mut csv = String::from("stage_percent,stage_label,elapsed_ms,memory_kb\n");
        for (percent, label, elapsed_ms, memory_kb) in &self.rows {
            csv.push_str(&format!("{percent},{label},{elapsed_ms},{memory_kb}\n"));
        }

        if let Err(e) = std::fs::create_dir_all("bench-results") {
            eprintln!("[bench] failed to create bench-results: {e}");
            return;
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        let file = format!("bench-results/boot-{now}.csv");
        match std::fs::write(&file, csv) {
            Ok(()) => println!("[bench] wrote boot timeline to {file}"),
            Err(e) => eprintln!("[bench] failed to write {file}: {e}"),
        }
    }
}

#[cfg(windows)]
fn working_set_kb() -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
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
fn working_set_kb() -> u64 {
    0
}
