//! Background decoding of asset images with a memory-bounded cache, shared
//! by the asset browser (thumbnails) and the map renderer (textures).

use std::{
    collections::{HashMap, HashSet, VecDeque},
    panic::{self, AssertUnwindSafe},
    sync::{Arc, Condvar, Mutex},
};

use mapsloth_domain::scene::ContentHash;

use crate::ports::{AssetError, AssetImages, DecodedImage};

/// An asset at a maximum side length.
pub type ImageKey = (ContentHash, u32);

/// Requests older than this many are dropped: the user has scrolled past.
const MAX_PENDING: usize = 512;

/// What [`ImageCache::get`] knows about an image.
#[derive(Debug, Clone)]
pub enum ImageState {
    /// Decoded and cached.
    Ready(Arc<DecodedImage>),
    /// Requested; [`ImageCache::poll`] picks it up when done.
    Pending,
    /// Decoding failed (e.g. the pack is missing); tried again only after
    /// [`ImageCache::retry_failed`].
    Failed(AssetError),
}

type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Queue {
    /// Newest last; served newest first.
    stack: Vec<ImageKey>,
    queued: HashSet<ImageKey>,
    done: Vec<(ImageKey, Result<DecodedImage, AssetError>)>,
    shutdown: bool,
}

struct Shared {
    queue: Mutex<Queue>,
    work: Condvar,
    wake: Mutex<Option<Wake>>,
}

/// Decodes images on worker threads and keeps the most recently used ones.
pub struct ImageCache {
    shared: Arc<Shared>,
    ready: HashMap<ImageKey, (Arc<DecodedImage>, u64)>,
    failed: HashMap<ImageKey, AssetError>,
    order: VecDeque<(ImageKey, u64)>,
    tick: u64,
    bytes: usize,
    capacity: usize,
    workers: Vec<std::thread::JoinHandle<()>>,
}

impl ImageCache {
    /// Starts `workers` decoding threads; keeps at most `capacity_bytes` of pixels.
    pub fn new(source: Arc<dyn AssetImages>, workers: usize, capacity_bytes: usize) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::default(),
            work: Condvar::new(),
            wake: Mutex::new(None),
        });
        let workers = (0..workers.max(1))
            .map(|_| {
                let (shared, source) = (shared.clone(), source.clone());
                std::thread::spawn(move || worker(&shared, source.as_ref()))
            })
            .collect();
        Self {
            shared,
            ready: HashMap::new(),
            failed: HashMap::new(),
            order: VecDeque::new(),
            tick: 0,
            bytes: 0,
            capacity: capacity_bytes,
            workers,
        }
    }

    /// Called (from a worker thread) whenever a decode finishes, e.g. to
    /// schedule [`ImageCache::poll`] on the UI thread.
    pub fn set_wake(&self, wake: impl Fn() + Send + Sync + 'static) {
        *self.shared.wake.lock().unwrap() = Some(Arc::new(wake));
    }

    /// The image if cached; otherwise requests it.
    pub fn get(&mut self, hash: &ContentHash, max_side: u32) -> ImageState {
        let key = (hash.clone(), max_side);
        self.tick += 1;
        if let Some((image, used)) = self.ready.get_mut(&key) {
            *used = self.tick;
            let image = image.clone();
            self.order.push_back((key, self.tick));
            return ImageState::Ready(image);
        }
        if let Some(e) = self.failed.get(&key) {
            return ImageState::Failed(e.clone());
        }
        let mut q = self.shared.queue.lock().unwrap();
        if q.queued.insert(key.clone()) {
            q.stack.push(key);
            if q.stack.len() > MAX_PENDING {
                let stale = q.stack.remove(0);
                q.queued.remove(&stale);
            }
            self.shared.work.notify_one();
        }
        ImageState::Pending
    }

    /// Moves finished decodes into the cache. Returns `true` if any arrived.
    pub fn poll(&mut self) -> bool {
        let done = {
            let mut q = self.shared.queue.lock().unwrap();
            let done = std::mem::take(&mut q.done);
            for (key, _) in &done {
                q.queued.remove(key);
            }
            done
        };
        let any = !done.is_empty();
        for (key, result) in done {
            match result {
                Ok(image) => {
                    self.tick += 1;
                    self.bytes += image.rgba.len();
                    self.order.push_back((key.clone(), self.tick));
                    if let Some((old, _)) = self.ready.insert(key, (Arc::new(image), self.tick)) {
                        self.bytes -= old.rgba.len();
                    }
                }
                Err(e) => {
                    self.failed.insert(key, e);
                }
            }
        }
        self.evict();
        any
    }

    /// Forgets what failed, so it is tried again when next asked for (e.g.
    /// a missing pack was imported from its new place).
    pub fn retry_failed(&mut self) {
        self.failed.clear();
    }

    /// Bytes of cached pixels.
    pub fn cached_bytes(&self) -> usize {
        self.bytes
    }

    fn evict(&mut self) {
        while self.bytes > self.capacity {
            let Some((key, tick)) = self.order.pop_front() else {
                break;
            };
            let current = self.ready.get(&key).is_some_and(|(_, used)| *used == tick);
            if current && let Some((image, _)) = self.ready.remove(&key) {
                self.bytes -= image.rgba.len();
            }
        }
        if self.order.len() > self.ready.len() * 8 + 64 {
            let ready = &self.ready;
            self.order
                .retain(|(k, t)| ready.get(k).is_some_and(|(_, used)| used == t));
        }
    }
}

impl Drop for ImageCache {
    fn drop(&mut self) {
        self.shared.queue.lock().unwrap().shutdown = true;
        self.shared.work.notify_all();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

/// Decodes one image. Pack images are untrusted input: a decoder that
/// panics on a damaged one fails that image only, instead of ending the
/// worker and leaving the image pending forever.
fn decode(
    source: &dyn AssetImages,
    hash: &ContentHash,
    max_side: u32,
) -> Result<DecodedImage, AssetError> {
    panic::catch_unwind(AssertUnwindSafe(|| source.decode(hash, max_side))).unwrap_or_else(|_| {
        Err(AssetError::Invalid(format!(
            "{}: the image decoder failed",
            hash.as_str()
        )))
    })
}

fn worker(shared: &Shared, source: &dyn AssetImages) {
    loop {
        let key = {
            let mut q = shared.queue.lock().unwrap();
            loop {
                if q.shutdown {
                    return;
                }
                if let Some(key) = q.stack.pop() {
                    break key;
                }
                q = shared.work.wait(q).unwrap();
            }
        };
        let result = decode(source, &key.0, key.1);
        {
            // The key stays queued until `poll` takes the result over, so a
            // `get` in between doesn't decode it again.
            shared.queue.lock().unwrap().done.push((key, result));
        }
        let wake = shared.wake.lock().unwrap().clone();
        if let Some(wake) = wake {
            wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        time::{Duration, Instant},
    };

    use super::*;

    /// Fake decoder: a `side × side` image, an error for hashes starting
    /// with `sha256-f`, a panic for those starting with `sha256-e`.
    #[derive(Default)]
    struct FakeImages {
        calls: AtomicUsize,
    }

    impl AssetImages for FakeImages {
        fn decode(&self, hash: &ContentHash, max_side: u32) -> Result<DecodedImage, AssetError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            assert!(!hash.as_str().starts_with("sha256-e"), "decoder bug");
            if hash.as_str().starts_with("sha256-f") {
                return Err(AssetError::UnknownAsset(hash.clone()));
            }
            Ok(DecodedImage {
                width: max_side,
                height: max_side,
                rgba: vec![0; (max_side * max_side * 4) as usize],
            })
        }
    }

    fn hash(n: u8) -> ContentHash {
        ContentHash::parse(&format!("sha256-{n:02x}{}", "0".repeat(62))).unwrap()
    }

    fn wait_ready(cache: &mut ImageCache, h: &ContentHash, side: u32) -> ImageState {
        let start = Instant::now();
        loop {
            cache.poll();
            match cache.get(h, side) {
                ImageState::Pending if start.elapsed() < Duration::from_secs(5) => {
                    std::thread::sleep(Duration::from_millis(2))
                }
                other => return other,
            }
        }
    }

    #[test]
    fn decodes_in_the_background_and_caches() {
        let source = Arc::new(FakeImages::default());
        let mut cache = ImageCache::new(source.clone(), 2, 1 << 20);
        let woke = Arc::new(AtomicUsize::new(0));
        let w = woke.clone();
        cache.set_wake(move || {
            w.fetch_add(1, Ordering::SeqCst);
        });
        assert!(matches!(cache.get(&hash(1), 16), ImageState::Pending));
        let ImageState::Ready(img) = wait_ready(&mut cache, &hash(1), 16) else {
            panic!("not ready")
        };
        assert_eq!((img.width, img.height), (16, 16));
        assert!(woke.load(Ordering::SeqCst) >= 1, "the UI is woken");
        cache.get(&hash(1), 16);
        assert_eq!(
            source.calls.load(Ordering::SeqCst),
            1,
            "cached, not decoded again"
        );
    }

    #[test]
    fn failures_are_cached() {
        let source = Arc::new(FakeImages::default());
        let mut cache = ImageCache::new(source.clone(), 1, 1 << 20);
        let missing = ContentHash::parse(&format!("sha256-f{}", "0".repeat(63))).unwrap();
        assert!(matches!(
            wait_ready(&mut cache, &missing, 8),
            ImageState::Failed(AssetError::UnknownAsset(_))
        ));
        cache.get(&missing, 8);
        assert_eq!(source.calls.load(Ordering::SeqCst), 1);
        cache.retry_failed();
        wait_ready(&mut cache, &missing, 8);
        assert_eq!(source.calls.load(Ordering::SeqCst), 2, "tried again");
    }

    #[test]
    fn a_panicking_decoder_fails_that_image_and_the_worker_lives_on() {
        let source = Arc::new(FakeImages::default());
        let mut cache = ImageCache::new(source, 1, 1 << 20);
        let broken = ContentHash::parse(&format!("sha256-e{}", "0".repeat(63))).unwrap();
        assert!(matches!(
            wait_ready(&mut cache, &broken, 8),
            ImageState::Failed(AssetError::Invalid(_))
        ));
        // The only worker still decodes.
        assert!(matches!(
            wait_ready(&mut cache, &hash(1), 8),
            ImageState::Ready(_)
        ));
    }

    #[test]
    fn least_recently_used_images_are_evicted() {
        let source = Arc::new(FakeImages::default());
        // Room for two 16×16 images (1 KiB each).
        let mut cache = ImageCache::new(source, 1, 2 * 1024);
        for n in [1, 2] {
            wait_ready(&mut cache, &hash(n), 16);
        }
        cache.get(&hash(1), 16);
        wait_ready(&mut cache, &hash(3), 16);
        assert!(cache.cached_bytes() <= 2 * 1024);
        assert!(
            matches!(cache.get(&hash(1), 16), ImageState::Ready(_)),
            "recently used survives"
        );
        assert!(
            matches!(cache.get(&hash(2), 16), ImageState::Pending),
            "least recently used was evicted"
        );
    }
}
