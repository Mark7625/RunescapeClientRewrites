// Port of the collection package (Cache.java/Cacheable.java/CacheableQueue.java/
// LinkableHashMap.java/DoubleEndedQueue.java/Linkable.java) - a bounded least-recently-used
// cache keyed by a long id, used throughout the definition classes to memoize parsed
// Model/Sprite objects. Java implements this with an intrusive doubly-linked list threaded
// through the cached objects themselves (Cacheable/Linkable); that trick exists to avoid
// allocating separate list nodes, which Rust's HashMap + VecDeque gives for free, so the
// eviction behavior (bounded size, oldest-untouched-entry evicted first) is preserved without
// porting the linked-list plumbing itself.
pub struct Cache<T> {
    capacity: usize,
    entries: std::collections::HashMap<i64, T>,
    order: std::collections::VecDeque<i64>,
}

impl<T> Cache<T> {
    pub fn new(capacity: usize) -> Self {
        Cache { capacity, entries: std::collections::HashMap::new(), order: std::collections::VecDeque::new() }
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
