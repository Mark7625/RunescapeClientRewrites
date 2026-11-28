// A least-recently-used cache.
pub struct Cache<T> {
    capacity: usize,
    entries: std::collections::HashMap<i64, T>,
    order: std::collections::VecDeque<i64>,
}

impl<T> Cache<T> {
    pub fn new(capacity: usize) -> Self {
        Cache {
            capacity,
            entries: std::collections::HashMap::new(),
            order: std::collections::VecDeque::new(),
        }
    }

    pub fn get(&mut self, key: i64) -> Option<&T> {
        if self.entries.contains_key(&key) {
            self.order.retain(|&k| k != key);
            self.order.push_back(key);
        }
        self.entries.get(&key)
    }

    pub fn put(&mut self, key: i64, value: T) {
        if !self.entries.contains_key(&key) && self.entries.len() >= self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
        self.order.retain(|&k| k != key);
        self.order.push_back(key);
        self.entries.insert(key, value);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }
}
