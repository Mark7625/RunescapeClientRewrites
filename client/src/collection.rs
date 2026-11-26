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

// Port of Linkable.java - one node of a circular doubly-linked list (used as the hash-bucket
// chain by LinkableHashMap below). Java threads this directly through the cached objects
// themselves via raw object references (`next`/`previous` fields pointing at other Linkables);
// Rust doesn't allow two struct values to hold direct mutable references to each other without
// Rc<RefCell<..>> overhead, so LinkableHashMap instead owns every node in one arena (`Vec<Node>`)
// and addresses them by index - same circular-list algorithm (self-looped sentinels, O(1)
// unlink), just index-based instead of pointer-based.
#[derive(Clone, Copy)]
struct LinkableNode {
    id: i64,
    next: usize,
    previous: usize,
}

pub struct LinkableHashMap {
    bucket_count: usize,
    nodes: Vec<LinkableNode>,
}

impl LinkableHashMap {
    pub fn new(bucket_count: usize) -> Self {
        let mut nodes = Vec::with_capacity(bucket_count);
        for i in 0..bucket_count {
            nodes.push(LinkableNode { id: 0, next: i, previous: i });
        }
        LinkableHashMap { bucket_count, nodes }
    }

    fn bucket_for(&self, key: i64) -> usize {
        (key & (self.bucket_count as i64 - 1)) as usize
    }

    // Returns the arena index of the item, if present - callers that need the item's value
    // store it themselves alongside the index (LinkableHashMap, like Java's version, only tracks
    // identity/position, not a payload).
    pub fn get(&self, key: i64) -> Option<usize> {
        let start = self.bucket_for(key);
        let mut next = self.nodes[start].next;
        while next != start {
            if self.nodes[next].id == key {
                return Some(next);
            }
            next = self.nodes[next].next;
        }
        None
    }

    // Unlinks an already-inserted item (by its arena index) from whichever bucket it's
    // currently in, same as Linkable.unlink().
    pub fn unlink(&mut self, index: usize) {
        let (previous, next) = (self.nodes[index].previous, self.nodes[index].next);
        if previous == index {
            return;
        }
        self.nodes[previous].next = next;
        self.nodes[next].previous = previous;
        self.nodes[index].next = index;
        self.nodes[index].previous = index;
    }

    // Inserts a new item, returning its arena index (the "Linkable" handle future get()/unlink()
    // calls use) - Java's put() takes an already-constructed Linkable; since nodes live in this
    // arena instead, insertion allocates the slot here instead of the caller constructing one.
    pub fn put(&mut self, key: i64) -> usize {
        let index = self.nodes.len();
        self.nodes.push(LinkableNode { id: key, next: index, previous: index });
        let bucket = self.bucket_for(key);
        let previous = self.nodes[bucket].previous;
        self.nodes[index].previous = previous;
        self.nodes[index].next = bucket;
        self.nodes[previous].next = index;
        self.nodes[bucket].previous = index;
        index
    }
}

// Port of Cacheable.java - adds a second, independent circular-list membership (the
// most-recently-used queue Cache.java threads cached objects through) on top of Linkable's
// hash-bucket membership above. Same arena-of-indices approach, kept as its own type/arena since
// it's a logically separate list from LinkableHashMap's.
pub struct CacheableQueue {
    nodes: Vec<LinkableNode>,
    sentinel: usize,
}

impl Default for CacheableQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl CacheableQueue {
    pub fn new() -> Self {
        CacheableQueue { nodes: vec![LinkableNode { id: 0, next: 0, previous: 0 }], sentinel: 0 }
    }

    pub fn push_back(&mut self, id: i64) -> usize {
        let index = self.nodes.len();
        self.nodes.push(LinkableNode { id, next: index, previous: index });
        let previous = self.nodes[self.sentinel].previous;
        self.nodes[index].previous = previous;
        self.nodes[index].next = self.sentinel;
        self.nodes[previous].next = index;
        self.nodes[self.sentinel].previous = index;
        index
    }

    pub fn pop_front(&mut self) -> Option<i64> {
        let front = self.nodes[self.sentinel].next;
        if front == self.sentinel {
            return None;
        }
        let id = self.nodes[front].id;
        self.unlink_cacheable(front);
        Some(id)
    }

    pub fn unlink_cacheable(&mut self, index: usize) {
        let (previous, next) = (self.nodes[index].previous, self.nodes[index].next);
        if previous == index {
            return;
        }
        self.nodes[previous].next = next;
        self.nodes[next].previous = previous;
        self.nodes[index].next = index;
        self.nodes[index].previous = index;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linkable_hash_map_get_put_unlink() {
        let mut map = LinkableHashMap::new(16);
        let a = map.put(5);
        let b = map.put(21); // same bucket as 5 (5 & 15 == 21 & 15 == 5)
        let c = map.put(2);

        assert_eq!(map.get(5), Some(a));
        assert_eq!(map.get(21), Some(b));
        assert_eq!(map.get(2), Some(c));
        assert_eq!(map.get(99), None);

        map.unlink(a);
        assert_eq!(map.get(5), None);
        assert_eq!(map.get(21), Some(b));
    }

    #[test]
    fn cacheable_queue_is_fifo() {
        let mut queue = CacheableQueue::new();
        queue.push_back(1);
        queue.push_back(2);
        queue.push_back(3);
        assert_eq!(queue.pop_front(), Some(1));
        assert_eq!(queue.pop_front(), Some(2));
        assert_eq!(queue.pop_front(), Some(3));
        assert_eq!(queue.pop_front(), None);
    }

    #[test]
    fn cacheable_queue_unlink_from_middle() {
        let mut queue = CacheableQueue::new();
        queue.push_back(1);
        let b = queue.push_back(2);
        queue.push_back(3);
        queue.unlink_cacheable(b);
        assert_eq!(queue.pop_front(), Some(1));
        assert_eq!(queue.pop_front(), Some(3));
        assert_eq!(queue.pop_front(), None);
    }
}
