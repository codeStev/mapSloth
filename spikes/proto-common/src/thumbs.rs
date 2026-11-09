//! Background decoding of asset images with newest-first scheduling, plus a
//! small LRU cache the UI uses for its native image handles.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    hash::Hash,
    sync::{Arc, Condvar, Mutex},
    time::Instant,
};

use bench_common::image::RgbaImage;

use crate::assets::AssetIndex;

/// A decoded image for asset `id` at `px` size.
pub struct Decoded {
    pub id: u32,
    pub px: u32,
    pub image: RgbaImage,
    pub latency_ms: f32,
}

#[derive(Default)]
struct Queue {
    /// Newest requests are served first (they're what the user looks at now).
    stack: Vec<(u32, u32, Instant)>,
    queued: HashSet<(u32, u32)>,
    done: Vec<Decoded>,
}

pub struct DecodeService {
    queue: Arc<(Mutex<Queue>, Condvar)>,
}

/// Requests older than this many entries are dropped (scrolled past).
const MAX_PENDING: usize = 512;

impl DecodeService {
    pub fn new(index: Arc<AssetIndex>) -> Self {
        let queue: Arc<(Mutex<Queue>, Condvar)> = Arc::default();
        let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).saturating_sub(2).max(2);
        for _ in 0..workers {
            let queue = queue.clone();
            let index = index.clone();
            std::thread::spawn(move || {
                loop {
                    let (id, px, at) = {
                        let (lock, cv) = &*queue;
                        let mut q = lock.lock().unwrap();
                        while q.stack.is_empty() {
                            q = cv.wait(q).unwrap();
                        }
                        q.stack.pop().unwrap()
                    };
                    let image = index.load(id, px);
                    let mut q = queue.0.lock().unwrap();
                    q.queued.remove(&(id, px));
                    q.done.push(Decoded { id, px, image, latency_ms: at.elapsed().as_secs_f32() * 1000.0 });
                }
            });
        }
        Self { queue }
    }

    /// Queues a decode unless already queued. Cheap; call freely.
    pub fn request(&self, id: u32, px: u32) {
        let (lock, cv) = &*self.queue;
        let mut q = lock.lock().unwrap();
        if !q.queued.insert((id, px)) {
            return;
        }
        q.stack.push((id, px, Instant::now()));
        if q.stack.len() > MAX_PENDING {
            let (old_id, old_px, _) = q.stack.remove(0);
            q.queued.remove(&(old_id, old_px));
        }
        cv.notify_one();
    }

    /// Takes all finished decodes.
    pub fn poll(&self) -> Vec<Decoded> {
        std::mem::take(&mut self.queue.0.lock().unwrap().done)
    }
}

/// Least-recently-used cache with a fixed capacity.
pub struct Lru<K, V> {
    map: HashMap<K, (V, u64)>,
    order: VecDeque<(K, u64)>,
    tick: u64,
    capacity: usize,
}

impl<K: Hash + Eq + Clone, V> Lru<K, V> {
    pub fn new(capacity: usize) -> Self {
        Self { map: HashMap::new(), order: VecDeque::new(), tick: 0, capacity }
    }

    pub fn get(&mut self, k: &K) -> Option<&V> {
        self.tick += 1;
        let tick = self.tick;
        let e = self.map.get_mut(k)?;
        e.1 = tick;
        self.order.push_back((k.clone(), tick));
        Some(&e.0)
    }

    pub fn insert(&mut self, k: K, v: V) {
        self.tick += 1;
        self.map.insert(k.clone(), (v, self.tick));
        self.order.push_back((k, self.tick));
        while self.map.len() > self.capacity {
            let Some((k, t)) = self.order.pop_front() else { break };
            if self.map.get(&k).is_some_and(|e| e.1 == t) {
                self.map.remove(&k);
            }
        }
        // Keep the order queue from growing without bound on repeated hits.
        if self.order.len() > self.capacity * 8 {
            let map = &self.map;
            self.order.retain(|(k, t)| map.get(k).is_some_and(|e| e.1 == *t));
        }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}
