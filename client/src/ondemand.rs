use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use crate::platform::{SystemTime, UNIX_EPOCH};

use flate2::read::GzDecoder;

use crate::cache::buffer::Buffer;
use crate::cache::{Archive, FileCache};
use crate::ondemand_data::OnDemandData;

pub struct OnDemandFetcher {
    pub versions: Vec<Vec<i32>>,
    pub crcs: Vec<Vec<i32>>,
    pub model_indices: Vec<u8>,
    // The ID (coordinates) of the mapsquares.
    pub map_square_ids: Vec<i32>,
    // The file containing the terrain for a mapsquare.
    pub terrain_map_indices: Vec<i32>,
    // The file containing the objects for a mapsquare.
    pub object_map_indices: Vec<i32>,
    // If this value is not 0, the mapsquare will be preloaded.
    pub should_preload_map: Vec<i32>,
    pub frames: Vec<i32>,
    pub music_priorities: Vec<i32>,

    total_files: i32,
    requested: Vec<OnDemandData>,
    highest_priority: i32,
    pub status_string: String,
    write_loop_cycle: i32,
    last_request_time: i64,
    payload: [u8; 500],
    pub on_demand_cycle: i32,
    file_priorities: [Vec<u8>; 4],
    passive_requests: VecDeque<OnDemandData>,
    completed_size: i32,
    expected_size: i32,
    pub failed_requests: i32,
    files_loaded: i32,
    running: bool,
    waiting: bool,
    complete: VecDeque<OnDemandData>,
    node_sub_list: Vec<(i32, i32)>,
    socket: Option<TcpStream>,
    uncompleted_count: i32,
    completed_count: i32,
    unrequested: VecDeque<OnDemandData>,
    current: Option<usize>,
    mandatory_requests: VecDeque<OnDemandData>,
    loop_cycle: i32,

    caches: [Option<FileCache>; 5],
    pub logged_in: bool,
    port_offset: i32,
    // Java hardcodes signlink.hostname; this takes the caller's actual host instead.
    host: String,
}

impl OnDemandFetcher {
    pub fn start(archive: &Archive, host: &str) -> Self {
        let version_names = [
            "model_version",
            "anim_version",
            "midi_version",
            "map_version",
        ];
        let mut versions = Vec::with_capacity(4);
        let mut file_priorities_vec = Vec::with_capacity(4);
        for name in version_names {
            let bytes = archive.decompress_file(name).unwrap();
            let count = bytes.len() / 2;
            let mut buffer = Buffer::new(&bytes);
            let mut values = vec![0i32; count];
            for value in values.iter_mut() {
                *value = buffer.get_unsigned_le_short();
            }
            file_priorities_vec.push(vec![0u8; count]);
            versions.push(values);
        }
        let file_priorities: [Vec<u8>; 4] = file_priorities_vec.try_into().unwrap();

        let crc_names = ["model_crc", "anim_crc", "midi_crc", "map_crc"];
        let mut crcs = Vec::with_capacity(4);
        for name in crc_names {
            let bytes = archive.decompress_file(name).unwrap();
            let count = bytes.len() / 4;
            let mut buffer = Buffer::new(&bytes);
            let mut values = vec![0i32; count];
            for value in values.iter_mut() {
                *value = buffer.get_int();
            }
            crcs.push(values);
        }

        let model_index = archive.decompress_file("model_index").unwrap();
        let model_count = versions[0].len();
        let mut model_indices = vec![0u8; model_count];
        for (i, slot) in model_indices.iter_mut().enumerate() {
            *slot = if i < model_index.len() {
                model_index[i]
            } else {
                0
            };
        }

        let map_index = archive.decompress_file("map_index").unwrap();
        let map_count = map_index.len() / 7;
        let mut buffer = Buffer::new(&map_index);
        let mut map_square_ids = vec![0i32; map_count];
        let mut terrain_map_indices = vec![0i32; map_count];
        let mut object_map_indices = vec![0i32; map_count];
        let mut should_preload_map = vec![0i32; map_count];
        for i in 0..map_count {
            map_square_ids[i] = buffer.get_unsigned_le_short();
            terrain_map_indices[i] = buffer.get_unsigned_le_short();
            object_map_indices[i] = buffer.get_unsigned_le_short();
            should_preload_map[i] = buffer.get_unsigned_byte();
        }

        let anim_index = archive.decompress_file("anim_index").unwrap();
        let mut anim_buffer = Buffer::new(&anim_index);
        let anim_count = anim_index.len() / 2;
        let mut frames = vec![0i32; anim_count];
        for value in frames.iter_mut() {
            *value = anim_buffer.get_unsigned_le_short();
        }

        let midi_index = archive.decompress_file("midi_index").unwrap();
        let music_priorities = midi_index.iter().map(|&b| b as i32).collect();

        OnDemandFetcher {
            versions,
            crcs,
            model_indices,
            map_square_ids,
            terrain_map_indices,
            object_map_indices,
            should_preload_map,
            frames,
            music_priorities,
            total_files: 0,
            requested: Vec::new(),
            highest_priority: 0,
            status_string: String::new(),
            write_loop_cycle: 0,
            last_request_time: 0,
            payload: [0u8; 500],
            on_demand_cycle: 0,
            file_priorities,
            passive_requests: VecDeque::new(),
            completed_size: 0,
            expected_size: 0,
            failed_requests: 0,
            files_loaded: 0,
            running: true,
            waiting: false,
            complete: VecDeque::new(),
            node_sub_list: Vec::new(),
            socket: None,
            uncompleted_count: 0,
            completed_count: 0,
            unrequested: VecDeque::new(),
            current: None,
            mandatory_requests: VecDeque::new(),
            loop_cycle: 0,
            caches: [None, None, None, None, None],
            logged_in: false,
            port_offset: 0,
            host: host.to_string(),
        }
    }

    // Placeholder used by boot.rs until start() runs - never the final value.
    pub fn empty() -> Self {
        OnDemandFetcher {
            versions: vec![Vec::new(), Vec::new(), Vec::new(), Vec::new()],
            crcs: vec![Vec::new(), Vec::new(), Vec::new(), Vec::new()],
            model_indices: Vec::new(),
            map_square_ids: Vec::new(),
            terrain_map_indices: Vec::new(),
            object_map_indices: Vec::new(),
            should_preload_map: Vec::new(),
            frames: Vec::new(),
            music_priorities: Vec::new(),
            total_files: 0,
            requested: Vec::new(),
            highest_priority: 0,
            status_string: String::new(),
            write_loop_cycle: 0,
            last_request_time: 0,
            payload: [0u8; 500],
            on_demand_cycle: 0,
            file_priorities: [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
            passive_requests: VecDeque::new(),
            completed_size: 0,
            expected_size: 0,
            failed_requests: 0,
            files_loaded: 0,
            running: false,
            waiting: false,
            complete: VecDeque::new(),
            node_sub_list: Vec::new(),
            socket: None,
            uncompleted_count: 0,
            completed_count: 0,
            unrequested: VecDeque::new(),
            current: None,
            mandatory_requests: VecDeque::new(),
            loop_cycle: 0,
            caches: [None, None, None, None, None],
            logged_in: false,
            port_offset: 0,
            host: String::new(),
        }
    }

    pub fn model_count(&self) -> usize {
        self.versions[0].len()
    }

    pub fn get_model_id(&self, i: usize) -> i32 {
        self.model_indices[i] as i32
    }

    pub fn get_map_id(&self, map_type: i32, map_x: i32, map_y: i32) -> i32 {
        let coordinates = (map_x << 8) + map_y;
        for i in 0..self.map_square_ids.len() {
            if self.map_square_ids[i] == coordinates {
                return if map_type == 0 {
                    self.terrain_map_indices[i]
                } else {
                    self.object_map_indices[i]
                };
            }
        }
        -1
    }

    pub fn file_count(&self, data_type: usize) -> i32 {
        self.versions[data_type].len() as i32
    }

    pub fn get_anim_count(&self) -> usize {
        self.frames.len()
    }

    pub fn midi_id_equals_one(&self, i: usize) -> bool {
        self.music_priorities[i] == 1
    }

    pub fn object_map_contains(&self, i: i32) -> bool {
        self.object_map_indices.contains(&i)
    }

    pub fn disable(&mut self) {
        self.running = false;
    }

    pub fn clear_passive_requests(&mut self) {
        self.passive_requests.clear();
    }

    pub fn immediate_request_count(&self) -> usize {
        self.node_sub_list.len()
    }

    fn check_received(&mut self) {
        while let Some(mut request) = self.mandatory_requests.pop_front() {
            self.waiting = true;
            let mut data: Option<Vec<u8>> = None;
            if self.caches[0].is_some() {
                data = self.caches[request.data_type as usize + 1]
                    .as_mut()
                    .and_then(|c| c.decompress(request.id));
            }
            let version = self.versions[request.data_type as usize][request.id as usize];
            let checksum = self.crcs[request.data_type as usize][request.id as usize];
            if !crc_matches(version, checksum, data.as_deref()) {
                data = None;
            }
            if data.is_none() {
                self.unrequested.push_back(request);
            } else {
                request.buffer = data;
                self.complete.push_back(request);
            }
        }
    }

    fn handle_failed(&mut self) {
        self.uncompleted_count = 0;
        self.completed_count = 0;
        for item in &self.requested {
            if item.incomplete {
                self.uncompleted_count += 1;
            } else {
                self.completed_count += 1;
            }
        }

        while self.uncompleted_count < 10 {
            let Some(item) = self.unrequested.pop_front() else {
                break;
            };
            if self.file_priorities[item.data_type as usize][item.id as usize] != 0 {
                self.files_loaded += 1;
            }
            self.file_priorities[item.data_type as usize][item.id as usize] = 0;
            self.uncompleted_count += 1;
            self.close_request(item.data_type, item.id, item.incomplete);
            self.waiting = true;
            self.requested.push(item);
        }
    }

    fn close_request(&mut self, data_type: i32, id: i32, incomplete: bool) {
        if self.try_close_request(data_type, id, incomplete).is_err() {
            self.socket = None;
            self.expected_size = 0;
            self.failed_requests += 1;
        }
    }

    fn try_close_request(
        &mut self,
        data_type: i32,
        id: i32,
        incomplete: bool,
    ) -> std::io::Result<()> {
        if self.socket.is_none() {
            let now = now_millis();
            if now - self.last_request_time < 4000 {
                return Ok(());
            }
            self.last_request_time = now;
            let mut stream =
                TcpStream::connect((self.host.as_str(), (43594 + self.port_offset) as u16))?;
            stream.set_nonblocking(true)?;
            stream.write_all(&[15])?;
            let mut discard = [0u8; 1];
            for _ in 0..8 {
                read_exact_nonblocking(&mut stream, &mut discard)?;
            }
            self.socket = Some(stream);
            self.loop_cycle = 0;
        }

        self.payload[0] = data_type as u8;
        self.payload[1] = (id >> 8) as u8;
        self.payload[2] = id as u8;
        self.payload[3] = if incomplete {
            2
        } else if !self.logged_in {
            1
        } else {
            0
        };
        let payload = self.payload;
        let stream = self.socket.as_mut().unwrap();
        stream.write_all(&payload[0..4])?;
        self.write_loop_cycle = 0;
        self.failed_requests = -10000;
        Ok(())
    }

    fn drain_priority_requests(&mut self) {
        while self.uncompleted_count == 0 && self.completed_count < 10 {
            if self.highest_priority == 0 {
                break;
            }
            while let Some(item) = self.passive_requests.pop_front() {
                if self.file_priorities[item.data_type as usize][item.id as usize] != 0 {
                    self.file_priorities[item.data_type as usize][item.id as usize] = 0;
                    self.close_request(item.data_type, item.id, item.incomplete);
                    self.waiting = true;
                    if self.files_loaded < self.total_files {
                        self.files_loaded += 1;
                    }
                    self.status_string = format!(
                        "Loading extra files - {}%",
                        (self.files_loaded * 100) / self.total_files
                    );
                    self.requested.push(item);
                    self.completed_count += 1;
                    if self.completed_count == 10 {
                        return;
                    }
                }
            }
            for j in 0..4usize {
                let len = self.file_priorities[j].len();
                for l in 0..len {
                    if self.file_priorities[j][l] == self.highest_priority as u8 {
                        self.file_priorities[j][l] = 0;
                        let item = OnDemandData {
                            data_type: j as i32,
                            id: l as i32,
                            incomplete: false,
                            ..Default::default()
                        };
                        self.close_request(item.data_type, item.id, item.incomplete);
                        self.waiting = true;
                        if self.files_loaded < self.total_files {
                            self.files_loaded += 1;
                        }
                        self.status_string = format!(
                            "Loading extra files - {}%",
                            (self.files_loaded * 100) / self.total_files
                        );
                        self.requested.push(item);
                        self.completed_count += 1;
                        if self.completed_count == 10 {
                            return;
                        }
                    }
                }
            }
            self.highest_priority -= 1;
        }
    }

    pub fn passive_request(&mut self, id: i32, data_type: i32) {
        if self.caches[0].is_none() {
            return;
        }
        if self.versions[data_type as usize][id as usize] == 0 {
            return;
        }
        if self.file_priorities[data_type as usize][id as usize] == 0 {
            return;
        }
        if self.highest_priority == 0 {
            return;
        }
        self.passive_requests.push_back(OnDemandData {
            data_type,
            id,
            incomplete: false,
            ..Default::default()
        });
    }

    pub fn preload_map_squares(&mut self, flag: bool) {
        for i in 0..self.map_square_ids.len() {
            if flag || self.should_preload_map[i] != 0 {
                self.set_priority(2, 3, self.object_map_indices[i]);
                self.set_priority(2, 3, self.terrain_map_indices[i]);
            }
        }
    }

    fn available(&mut self) -> usize {
        let Some(stream) = self.socket.as_mut() else {
            return 0;
        };
        let mut probe = [0u8; 4096];
        stream.peek(&mut probe).unwrap_or(0)
    }

    fn read_data(&mut self) {
        let available = self.available();
        if self.try_read_data(available).is_err() {
            self.socket = None;
            self.expected_size = 0;
        }
    }

    fn try_read_data(&mut self, available: usize) -> std::io::Result<()> {
        if self.expected_size == 0 && available >= 6 {
            self.waiting = true;
            {
                let mut header = [0u8; 6];
                read_exact_nonblocking(self.socket.as_mut().unwrap(), &mut header)?;
                self.payload[0..6].copy_from_slice(&header);
            }
            let l = self.payload[0] as i32;
            let j1 = ((self.payload[1] as i32) << 8) + self.payload[2] as i32;
            let l1 = ((self.payload[3] as i32) << 8) + self.payload[4] as i32;
            let i2 = self.payload[5] as i32;

            self.current = None;
            for (idx, item) in self.requested.iter_mut().enumerate() {
                if item.data_type == l && item.id == j1 {
                    self.current = Some(idx);
                }
                if self.current.is_some() {
                    item.loop_cycle = 0;
                }
            }

            if let Some(idx) = self.current {
                self.loop_cycle = 0;
                if l1 == 0 {
                    crate::client_log!("Rej: {l},{j1}");
                    self.requested[idx].buffer = None;
                    if self.requested[idx].incomplete {
                        let item = self.requested.remove(idx);
                        self.complete.push_back(item);
                    } else {
                        self.requested.remove(idx);
                    }
                    self.current = None;
                } else {
                    if self.requested[idx].buffer.is_none() && i2 == 0 {
                        self.requested[idx].buffer = Some(vec![0u8; l1 as usize]);
                    }
                    if self.requested[idx].buffer.is_none() && i2 != 0 {
                        return Err(std::io::Error::other("missing start of file"));
                    }
                }
            }
            self.completed_size = i2 * 500;
            self.expected_size = 500.min(l1 - i2 * 500);
        }

        if self.expected_size > 0 && available >= self.expected_size as usize {
            self.waiting = true;
            match self.current {
                Some(idx) => {
                    let completed_size = self.completed_size as usize;
                    let expected = self.expected_size as usize;
                    {
                        let stream = self.socket.as_mut().unwrap();
                        let buf = self.requested[idx].buffer.as_mut().unwrap();
                        read_exact_nonblocking(
                            stream,
                            &mut buf[completed_size..completed_size + expected],
                        )?;
                    }
                    let total_len = self.requested[idx].buffer.as_ref().unwrap().len();
                    if (self.expected_size + self.completed_size) as usize >= total_len {
                        if self.caches[0].is_some() {
                            let data_type = self.requested[idx].data_type;
                            let id = self.requested[idx].id;
                            let buffer = self.requested[idx].buffer.as_ref().unwrap().clone();
                            if let Some(cache) = self.caches[data_type as usize + 1].as_mut() {
                                cache.put(id, &buffer);
                            }
                        }
                        if !self.requested[idx].incomplete && self.requested[idx].data_type == 3 {
                            self.requested[idx].incomplete = true;
                            self.requested[idx].data_type = 93;
                        }
                        if self.requested[idx].incomplete {
                            let item = self.requested.remove(idx);
                            self.complete.push_back(item);
                        } else {
                            self.requested.remove(idx);
                        }
                        self.current = None;
                    }
                }
                None => {
                    let mut discard = vec![0u8; self.expected_size as usize];
                    let stream = self.socket.as_mut().unwrap();
                    read_exact_nonblocking(stream, &mut discard)?;
                }
            }
            self.expected_size = 0;
        }
        Ok(())
    }

    pub fn request(&mut self, id: i32) {
        self.request_with_type(0, id);
    }

    // Java overloads `request`; Rust has no overloading, so this keeps its own name.
    pub fn request_with_type(&mut self, data_type: i32, id: i32) {
        // Unlike Java's `>` (which lets `id == len` through to an exception), this uses `>=` -
        // a poisoned Mutex here would cascade panics across every thread sharing this fetcher.
        if data_type < 0
            || data_type as usize >= self.versions.len()
            || id < 0
            || id as usize >= self.versions[data_type as usize].len()
        {
            return;
        }
        if self.versions[data_type as usize][id as usize] == 0 {
            return;
        }
        if self
            .node_sub_list
            .iter()
            .any(|&(t, i)| t == data_type && i == id)
        {
            return;
        }
        self.mandatory_requests.push_back(OnDemandData {
            data_type,
            id,
            incomplete: true,
            ..Default::default()
        });
        self.node_sub_list.push((data_type, id));
    }

    pub fn set_priority(&mut self, priority: u8, data_type: i32, index: i32) {
        if self.caches[0].is_none() {
            return;
        }
        if self.versions[data_type as usize][index as usize] == 0 {
            return;
        }
        let data = self.caches[data_type as usize + 1]
            .as_mut()
            .and_then(|c| c.decompress(index));
        if crc_matches(
            self.versions[data_type as usize][index as usize],
            self.crcs[data_type as usize][index as usize],
            data.as_deref(),
        ) {
            return;
        }
        self.file_priorities[data_type as usize][index as usize] = priority;
        if priority as i32 > self.highest_priority {
            self.highest_priority = priority as i32;
        }
        self.total_files += 1;
    }

    pub fn get_next_node(&mut self) -> Option<OnDemandData> {
        let mut on_demand_data = self.complete.pop_front()?;
        self.node_sub_list
            .retain(|&(t, i)| !(t == on_demand_data.data_type && i == on_demand_data.id));
        let Some(buffer) = on_demand_data.buffer.take() else {
            return Some(on_demand_data);
        };
        let mut decoder = GzDecoder::new(&buffer[..]);
        let mut output = Vec::new();
        decoder.read_to_end(&mut output).expect("error unzipping");
        on_demand_data.buffer = Some(output);
        Some(on_demand_data)
    }

}

// A free function - the fetcher is shared via Mutex with request()/get_next_node() callers,
// and the lock is released between bursts of work.
pub fn run(fetcher: &Mutex<OnDemandFetcher>) {
    loop {
        let sleep_ms = {
            let f = fetcher.lock().unwrap();
            if !f.running {
                return;
            }
            if f.highest_priority == 0 && f.caches[0].is_some() {
                50
            } else {
                20
            }
        };
        std::thread::sleep(std::time::Duration::from_millis(sleep_ms));

        let mut f = fetcher.lock().unwrap();
        f.on_demand_cycle += 1;
        f.waiting = true;
        for j in 0..100 {
            if !f.waiting {
                break;
            }
            f.waiting = false;
            f.check_received();
            f.handle_failed();
            if f.uncompleted_count == 0 && j >= 5 {
                break;
            }
            f.drain_priority_requests();
            if f.socket.is_some() {
                f.read_data();
            }
        }

        let mut flag = false;
        for i in 0..f.requested.len() {
            if f.requested[i].incomplete {
                flag = true;
                f.requested[i].loop_cycle += 1;
                if f.requested[i].loop_cycle > 50 {
                    f.requested[i].loop_cycle = 0;
                    let (dt, id, inc) = (
                        f.requested[i].data_type,
                        f.requested[i].id,
                        f.requested[i].incomplete,
                    );
                    f.close_request(dt, id, inc);
                }
            }
        }

        if !flag {
            for i in 0..f.requested.len() {
                flag = true;
                f.requested[i].loop_cycle += 1;
                if f.requested[i].loop_cycle > 50 {
                    f.requested[i].loop_cycle = 0;
                    let (dt, id, inc) = (
                        f.requested[i].data_type,
                        f.requested[i].id,
                        f.requested[i].incomplete,
                    );
                    f.close_request(dt, id, inc);
                }
            }
        }

        if flag {
            f.loop_cycle += 1;
            if f.loop_cycle > 750 {
                f.socket = None;
                f.expected_size = 0;
            }
        } else {
            f.loop_cycle = 0;
            f.status_string.clear();
        }

        if f.logged_in
            && f.socket.is_some()
            && (f.highest_priority > 0 || f.caches[0].is_none())
        {
            f.write_loop_cycle += 1;
            if f.write_loop_cycle > 500 {
                f.write_loop_cycle = 0;
                f.payload[0] = 0;
                f.payload[1] = 0;
                f.payload[2] = 0;
                f.payload[3] = 10;
                let payload = f.payload;
                if let Some(stream) = f.socket.as_mut() {
                    if stream.write_all(&payload[0..4]).is_err() {
                        f.loop_cycle = 5000;
                    }
                }
            }
        }
    }
}

pub fn spawn(fetcher: Arc<Mutex<OnDemandFetcher>>) {
    std::thread::spawn(move || run(&fetcher));
}

// Rust-only: shared handle to the one live fetcher, so deep call sites can queue/poll without
// threading a parameter through every call. Mutex rather than OnceLock so a reconnect can replace it.
static GLOBAL: Mutex<Option<Arc<Mutex<OnDemandFetcher>>>> = Mutex::new(None);

pub fn set_global(fetcher: Arc<Mutex<OnDemandFetcher>>) {
    let mut slot = GLOBAL.lock().unwrap();
    if let Some(previous) = slot.take() {
        previous.lock().unwrap().disable();
    }
    *slot = Some(fetcher);
}

pub fn global() -> Option<Arc<Mutex<OnDemandFetcher>>> {
    GLOBAL.lock().unwrap().clone()
}

// Rust-only: blocks the calling thread until a specific on-demand item arrives or `timeout`
// elapses. A model arrival seen while waiting is installed; any other stray arrival is dropped.
pub fn fetch_blocking(data_type: i32, id: i32, timeout: std::time::Duration) -> Option<Vec<u8>> {
    let fetcher = global()?;
    fetcher.lock().unwrap().request_with_type(data_type, id);
    let deadline = crate::platform::Instant::now() + timeout;
    loop {
        let item = fetcher.lock().unwrap().get_next_node();
        match item {
            Some(node) if node.data_type == data_type && node.id == id => return node.buffer,
            Some(node) => {
                if node.data_type == 0 {
                    crate::model::install_model_header(node.id, node.buffer);
                }
            }
            None => {
                if crate::platform::Instant::now() >= deadline {
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
    }
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn read_exact_nonblocking(stream: &mut TcpStream, buf: &mut [u8]) -> std::io::Result<()> {
    let mut filled = 0;
    while filled < buf.len() {
        match stream.read(&mut buf[filled..]) {
            Ok(0) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "EOF",
                ));
            }
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn crc_matches(cache_version: i32, cache_checksum: i32, data: Option<&[u8]>) -> bool {
    let Some(data) = data else { return false };
    if data.len() < 2 {
        return false;
    }
    let length = data.len() - 2;
    let version = ((data[length] as i32) << 8) + data[length + 1] as i32;
    let checksum = crc32(&data[..length]) as i32;
    version == cache_version && checksum == cache_checksum
}

// java.util.zip.CRC32 - the standard reflected CRC-32/ISO-HDLC algorithm (same as zlib's crc32).
fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFFFFFF;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB88320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_known_vectors() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(
            crc32(b"The quick brown fox jumps over the lazy dog"),
            0x414FA339
        );
    }

    #[test]
    fn crc_matches_checks_trailing_version_and_checksum() {
        let payload = b"hello world";
        let checksum = crc32(payload) as i32;
        let version = 7;
        let mut data = payload.to_vec();
        data.push((version >> 8) as u8);
        data.push(version as u8);

        assert!(crc_matches(version, checksum, Some(&data)));
        assert!(!crc_matches(version + 1, checksum, Some(&data)));
        assert!(!crc_matches(version, checksum + 1, Some(&data)));
        assert!(!crc_matches(version, checksum, None));
        assert!(!crc_matches(version, checksum, Some(&[0u8])));
    }

    #[test]
    fn request_with_type_dedups_against_node_sub_list() {
        let mut fetcher = OnDemandFetcher {
            versions: vec![vec![1, 1], vec![], vec![], vec![]],
            crcs: vec![vec![], vec![], vec![], vec![]],
            model_indices: Vec::new(),
            map_square_ids: Vec::new(),
            terrain_map_indices: Vec::new(),
            object_map_indices: Vec::new(),
            should_preload_map: Vec::new(),
            frames: Vec::new(),
            music_priorities: Vec::new(),
            total_files: 0,
            requested: Vec::new(),
            highest_priority: 0,
            status_string: String::new(),
            write_loop_cycle: 0,
            last_request_time: 0,
            payload: [0u8; 500],
            on_demand_cycle: 0,
            file_priorities: [vec![0; 2], vec![], vec![], vec![]],
            passive_requests: VecDeque::new(),
            completed_size: 0,
            expected_size: 0,
            failed_requests: 0,
            files_loaded: 0,
            running: true,
            waiting: false,
            complete: VecDeque::new(),
            node_sub_list: Vec::new(),
            socket: None,
            uncompleted_count: 0,
            completed_count: 0,
            unrequested: VecDeque::new(),
            current: None,
            mandatory_requests: VecDeque::new(),
            loop_cycle: 0,
            caches: [None, None, None, None, None],
            logged_in: false,
            port_offset: 0,
            host: String::new(),
        };

        fetcher.request(0);
        fetcher.request(0);
        assert_eq!(fetcher.immediate_request_count(), 1);
        assert_eq!(fetcher.mandatory_requests.len(), 1);
    }
}
