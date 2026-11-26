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
            nodes.push(LinkableNode {
                id: 0,
                next: i,
                previous: i,
            });
        }
        LinkableHashMap {
            bucket_count,
            nodes,
        }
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
        self.nodes.push(LinkableNode {
            id: key,
            next: index,
            previous: index,
        });
        let bucket = self.bucket_for(key);
        let previous = self.nodes[bucket].previous;
        self.nodes[index].previous = previous;
        self.nodes[index].next = bucket;
        self.nodes[previous].next = index;
        self.nodes[bucket].previous = index;
        index
    }
}

// Port of collection/Cacheable.java + collection/CacheableQueue.java together - Cacheable is
// just a Linkable with a second, independent pair of next/previous pointers (nextCacheable/
// previousCacheable) for a second circular list (the most-recently-used queue Cache.java threads
// cached objects through); CacheableQueue is the sentinel-headed queue built on that second
// list. Same arena-of-indices approach as LinkableHashMap above, kept as its own arena since it's
// a logically separate list.
pub struct CacheableQueue {
    nodes: Vec<LinkableNode>,
    sentinel: usize,
    current: Option<usize>,
}

impl Default for CacheableQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl CacheableQueue {
    pub fn new() -> Self {
        CacheableQueue {
            nodes: vec![LinkableNode {
                id: 0,
                next: 0,
                previous: 0,
            }],
            sentinel: 0,
            current: None,
        }
    }

    pub fn get_size(&self) -> usize {
        let mut count = 0;
        let mut next = self.nodes[self.sentinel].next;
        while next != self.sentinel {
            count += 1;
            next = self.nodes[next].next;
        }
        count
    }

    pub fn push(&mut self, id: i64) -> usize {
        let index = self.nodes.len();
        self.nodes.push(LinkableNode {
            id,
            next: index,
            previous: index,
        });
        let previous = self.nodes[self.sentinel].previous;
        self.nodes[index].previous = previous;
        self.nodes[index].next = self.sentinel;
        self.nodes[previous].next = index;
        self.nodes[self.sentinel].previous = index;
        index
    }

    pub fn pop(&mut self) -> Option<i64> {
        let front = self.nodes[self.sentinel].next;
        if front == self.sentinel {
            return None;
        }
        let id = self.nodes[front].id;
        self.unlink_cacheable(front);
        Some(id)
    }

    // peek()/get_next() iterate the queue without removing anything, matching Java's
    // single-cursor (`this.current`) iteration pattern exactly - not reentrant, same as Java.
    pub fn peek(&mut self) -> Option<i64> {
        let next = self.nodes[self.sentinel].next;
        if next == self.sentinel {
            self.current = None;
            return None;
        }
        self.current = Some(self.nodes[next].next);
        Some(self.nodes[next].id)
    }

    pub fn get_next(&mut self) -> Option<i64> {
        let current = self.current?;
        if current == self.sentinel {
            self.current = None;
            return None;
        }
        self.current = Some(self.nodes[current].next);
        Some(self.nodes[current].id)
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

// Port of DoubleEndedQueue.java - a sentinel-headed circular doubly-linked queue built on
// Linkable's next/previous pair (distinct from CacheableQueue above, which is built on
// Cacheable's separate nextCacheable/previousCacheable pair) - push/pop from either end, plus a
// single-cursor (`current`) forward/backward iteration, matching Java's own field exactly.
// push_back()/push_front() always allocate a fresh arena slot rather than accepting an
// already-constructed node to re-link, same simplification as LinkableHashMap::put/
// CacheableQueue::push above (nothing needs to move an existing entry between queues).
pub struct DoubleEndedQueue {
    nodes: Vec<LinkableNode>,
    sentinel: usize,
    current: Option<usize>,
}

impl Default for DoubleEndedQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl DoubleEndedQueue {
    pub fn new() -> Self {
        DoubleEndedQueue {
            nodes: vec![LinkableNode {
                id: 0,
                next: 0,
                previous: 0,
            }],
            sentinel: 0,
            current: None,
        }
    }

    pub fn peek_front(&mut self) -> Option<i64> {
        let node = self.nodes[self.sentinel].next;
        if node == self.sentinel {
            self.current = None;
            return None;
        }
        self.current = Some(self.nodes[node].next);
        Some(self.nodes[node].id)
    }

    pub fn peek_back(&mut self) -> Option<i64> {
        let node = self.nodes[self.sentinel].previous;
        if node == self.sentinel {
            self.current = None;
            return None;
        }
        self.current = Some(self.nodes[node].previous);
        Some(self.nodes[node].id)
    }

    pub fn get_previous(&mut self) -> Option<i64> {
        let node = self.current?;
        if node == self.sentinel {
            self.current = None;
            return None;
        }
        self.current = Some(self.nodes[node].previous);
        Some(self.nodes[node].id)
    }

    pub fn get_next(&mut self) -> Option<i64> {
        let node = self.current?;
        if node == self.sentinel {
            self.current = None;
            return None;
        }
        self.current = Some(self.nodes[node].next);
        Some(self.nodes[node].id)
    }

    fn unlink(&mut self, index: usize) {
        let (previous, next) = (self.nodes[index].previous, self.nodes[index].next);
        if previous == index {
            return;
        }
        self.nodes[previous].next = next;
        self.nodes[next].previous = previous;
        self.nodes[index].next = index;
        self.nodes[index].previous = index;
    }

    pub fn push_back(&mut self, id: i64) -> usize {
        let index = self.nodes.len();
        self.nodes.push(LinkableNode {
            id,
            next: index,
            previous: index,
        });
        let previous = self.nodes[self.sentinel].previous;
        self.nodes[index].previous = previous;
        self.nodes[index].next = self.sentinel;
        self.nodes[previous].next = index;
        self.nodes[self.sentinel].previous = index;
        index
    }

    pub fn push_front(&mut self, id: i64) -> usize {
        let index = self.nodes.len();
        self.nodes.push(LinkableNode {
            id,
            next: index,
            previous: index,
        });
        let next = self.nodes[self.sentinel].next;
        self.nodes[index].previous = self.sentinel;
        self.nodes[index].next = next;
        self.nodes[self.sentinel].next = index;
        self.nodes[next].previous = index;
        index
    }

    pub fn pop_front(&mut self) -> Option<i64> {
        let next = self.nodes[self.sentinel].next;
        if next == self.sentinel {
            return None;
        }
        let id = self.nodes[next].id;
        self.unlink(next);
        Some(id)
    }

    pub fn clear(&mut self) {
        loop {
            let next = self.nodes[self.sentinel].next;
            if next == self.sentinel {
                return;
            }
            self.unlink(next);
        }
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
        queue.push(1);
        queue.push(2);
        queue.push(3);
        assert_eq!(queue.get_size(), 3);
        assert_eq!(queue.pop(), Some(1));
        assert_eq!(queue.pop(), Some(2));
        assert_eq!(queue.pop(), Some(3));
        assert_eq!(queue.pop(), None);
    }

    #[test]
    fn cacheable_queue_unlink_from_middle() {
        let mut queue = CacheableQueue::new();
        queue.push(1);
        let b = queue.push(2);
        queue.push(3);
        queue.unlink_cacheable(b);
        assert_eq!(queue.pop(), Some(1));
        assert_eq!(queue.pop(), Some(3));
        assert_eq!(queue.pop(), None);
    }

    #[test]
    fn cacheable_queue_peek_and_get_next_do_not_remove() {
        let mut queue = CacheableQueue::new();
        queue.push(1);
        queue.push(2);
        queue.push(3);
        assert_eq!(queue.peek(), Some(1));
        assert_eq!(queue.get_next(), Some(2));
        assert_eq!(queue.get_next(), Some(3));
        assert_eq!(queue.get_next(), None);
        assert_eq!(queue.get_size(), 3);
    }

    #[test]
    fn double_ended_queue_push_pop_both_ends() {
        let mut queue = DoubleEndedQueue::new();
        queue.push_back(1);
        queue.push_back(2);
        queue.push_front(0);
        assert_eq!(queue.peek_front(), Some(0));
        assert_eq!(queue.peek_back(), Some(2));
        assert_eq!(queue.pop_front(), Some(0));
        assert_eq!(queue.pop_front(), Some(1));
        assert_eq!(queue.pop_front(), Some(2));
        assert_eq!(queue.pop_front(), None);
    }

    #[test]
    fn double_ended_queue_forward_and_backward_iteration() {
        let mut queue = DoubleEndedQueue::new();
        queue.push_back(1);
        queue.push_back(2);
        queue.push_back(3);
        assert_eq!(queue.peek_front(), Some(1));
        assert_eq!(queue.get_next(), Some(2));
        assert_eq!(queue.get_next(), Some(3));
        assert_eq!(queue.get_next(), None);

        assert_eq!(queue.peek_back(), Some(3));
        assert_eq!(queue.get_previous(), Some(2));
        assert_eq!(queue.get_previous(), Some(1));
        assert_eq!(queue.get_previous(), None);
    }

    #[test]
    fn double_ended_queue_clear() {
        let mut queue = DoubleEndedQueue::new();
        queue.push_back(1);
        queue.push_back(2);
        queue.clear();
        assert_eq!(queue.pop_front(), None);
    }
}
