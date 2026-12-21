//! Background image decoding worker with stale-request cancellation and a
//! bounded neighbor prefetch cache.
//!
//! Frontends supply a lightweight wake callback (such as writing to an
//! `eventfd`) so the UI event loop wakes as soon as a decode finishes, without
//! `imgvwr-core` knowing anything about Wayland or OS pollers.

#[cfg(test)]
mod tests;

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use crate::loader::{self, LoadError, Media};

/// Default decoded-pixel memory budget for the neighbor prefetch cache (256 MiB).
pub const DEFAULT_CACHE_BUDGET_BYTES: usize = 256 * 1024 * 1024;

/// Whether a decode request is for the image the user wants now or a
/// speculative neighbor prefetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    /// Actively navigated target; preempts prefetch and cancels older targets.
    Current,
    /// Speculative decode of an adjacent image (`prev` / `next`).
    Prefetch,
}

/// Immediate outcome of [`AsyncLoader::request_current`].
pub enum RequestOutcome {
    /// Already decoded in the neighbor cache; ready to show with zero latency.
    Ready(Media),
    /// Submitted to the background worker under this request ID.
    Pending(u64),
}

/// Completed background decode returned by [`AsyncLoader::poll_ready`].
pub struct ReadyLoad {
    /// Request ID returned by [`AsyncLoader::request_current`].
    pub request_id: u64,
    /// File path that was decoded.
    pub path: PathBuf,
    /// Decoded media or error.
    pub outcome: Result<Media, LoadError>,
}

struct Completed {
    request_id: u64,
    path: PathBuf,
    priority: Priority,
    outcome: Result<Media, LoadError>,
}

#[derive(Default)]
struct SharedQueue {
    /// Latest active target request (replaces any older pending target).
    current: Option<(u64, PathBuf)>,
    /// Speculative neighbor paths queued after `current`.
    prefetch: VecDeque<PathBuf>,
    /// Highest `current` request ID issued so far; lets the worker discard
    /// stale work before sending.
    latest_id: u64,
    shutdown: bool,
}

struct WorkerShared {
    queue: Mutex<SharedQueue>,
    cv: Condvar,
}

/// Total decoded RGBA pixel bytes held by `media`.
pub fn media_bytes(media: &Media) -> usize {
    match media {
        Media::Static(bmp) => bmp.pixels.len(),
        Media::Animated(frames) => frames.iter().map(|(b, _)| b.pixels.len()).sum(),
    }
}

/// Background image decode worker and bounded neighbor prefetch cache.
pub struct AsyncLoader {
    shared: Arc<WorkerShared>,
    rx: Receiver<Completed>,
    worker: Option<JoinHandle<()>>,
    prefetch_enabled: bool,
    cache_budget_bytes: usize,
    latest_id: u64,
    cache: HashMap<PathBuf, Media>,
    cache_bytes: usize,
    wanted_neighbors: Vec<PathBuf>,
}

impl AsyncLoader {
    /// Spawn a background decode worker using [`DEFAULT_CACHE_BUDGET_BYTES`].
    ///
    /// `wake` is invoked from the worker thread whenever a decode finishes so
    /// the frontend can wake its event loop.
    pub fn new(prefetch_enabled: bool, wake: impl Fn() + Send + 'static) -> Self {
        Self::with_budget(prefetch_enabled, DEFAULT_CACHE_BUDGET_BYTES, wake)
    }

    /// Spawn a background decode worker with a custom neighbor cache byte budget.
    pub fn with_budget(
        prefetch_enabled: bool,
        cache_budget_bytes: usize,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let shared = Arc::new(WorkerShared {
            queue: Mutex::new(SharedQueue::default()),
            cv: Condvar::new(),
        });
        let (tx, rx) = mpsc::channel();
        let worker_shared = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("imgvwr-decode".into())
            .spawn(move || worker_loop(worker_shared, tx, wake))
            .expect("spawn decode worker thread");

        Self {
            shared,
            rx,
            worker: Some(worker),
            prefetch_enabled,
            cache_budget_bytes,
            latest_id: 0,
            cache: HashMap::new(),
            cache_bytes: 0,
            wanted_neighbors: Vec::new(),
        }
    }

    /// Whether speculative neighbor prefetching is enabled.
    pub fn prefetch_enabled(&self) -> bool {
        self.prefetch_enabled
    }

    /// ID of the most recently requested active image.
    pub fn latest_request_id(&self) -> u64 {
        self.latest_id
    }

    /// Number of decoded neighbor images currently held in the cache.
    pub fn cached_count(&self) -> usize {
        self.cache.len()
    }

    /// Total decoded pixel bytes currently held in the neighbor cache.
    pub fn cached_bytes(&self) -> usize {
        self.cache_bytes
    }

    /// Request `path` as the active image.
    ///
    /// Returns [`RequestOutcome::Ready`] immediately on a cache hit, or queues
    /// a high-priority background decode (cancelling any older pending target)
    /// and returns [`RequestOutcome::Pending`].
    pub fn request_current(&mut self, path: PathBuf) -> RequestOutcome {
        self.latest_id = self.latest_id.wrapping_add(1).max(1);
        let id = self.latest_id;

        if let Some(media) = self.remove_cached(&path) {
            let mut q = self.shared.queue.lock().expect("decode queue lock");
            q.latest_id = id;
            q.current = None;
            return RequestOutcome::Ready(media);
        }

        let mut q = self.shared.queue.lock().expect("decode queue lock");
        q.latest_id = id;
        q.current = Some((id, path));
        self.shared.cv.notify_one();
        RequestOutcome::Pending(id)
    }

    /// Cancel any in-flight active request without issuing a replacement.
    pub fn cancel_current(&mut self) {
        self.latest_id = self.latest_id.wrapping_add(1).max(1);
        let mut q = self.shared.queue.lock().expect("decode queue lock");
        q.latest_id = self.latest_id;
        q.current = None;
    }

    /// Update the set of adjacent neighbor paths (`prev`, `next`) to retain in
    /// the cache and — when prefetching is enabled — speculatively decode in
    /// the background.
    pub fn schedule_prefetch(&mut self, neighbors: &[PathBuf]) {
        self.wanted_neighbors.clear();
        for p in neighbors {
            if !self.wanted_neighbors.contains(p) {
                self.wanted_neighbors.push(p.clone());
            }
        }

        // Evict any cached images outside the current neighbor window.
        let to_evict: Vec<PathBuf> = self
            .cache
            .keys()
            .filter(|k| !self.wanted_neighbors.contains(*k))
            .cloned()
            .collect();
        for path in to_evict {
            self.remove_cached(&path);
        }

        let mut q = self.shared.queue.lock().expect("decode queue lock");
        q.prefetch.clear();
        if self.prefetch_enabled {
            for path in &self.wanted_neighbors {
                if !self.cache.contains_key(path) {
                    q.prefetch.push_back(path.clone());
                }
            }
            if !q.prefetch.is_empty() {
                self.shared.cv.notify_one();
            }
        }
    }

    /// Remove `path` from the neighbor cache and any pending prefetch queue
    /// (called when the file is deleted from disk).
    pub fn invalidate(&mut self, path: &Path) {
        self.remove_cached(path);
        self.wanted_neighbors.retain(|p| p != path);
        let mut q = self.shared.queue.lock().expect("decode queue lock");
        q.prefetch.retain(|p| p != path);
    }

    /// Drain completed decodes from the worker without blocking.
    ///
    /// Completed prefetch images are stored in the bounded neighbor cache; the
    /// latest active request (matching [`Self::latest_request_id`]) is returned
    /// when ready, while stale active results are discarded.
    pub fn poll_ready(&mut self) -> Option<ReadyLoad> {
        let mut ready = None;
        while let Ok(done) = self.rx.try_recv() {
            match done.priority {
                Priority::Current => {
                    if done.request_id == self.latest_id {
                        ready = Some(ReadyLoad {
                            request_id: done.request_id,
                            path: done.path,
                            outcome: done.outcome,
                        });
                    }
                }
                Priority::Prefetch => {
                    if let Ok(media) = done.outcome
                        && self.prefetch_enabled
                        && self.wanted_neighbors.contains(&done.path)
                    {
                        self.insert_cached(done.path, media);
                    }
                }
            }
        }
        ready
    }

    fn insert_cached(&mut self, path: PathBuf, media: Media) {
        let bytes = media_bytes(&media);
        if bytes > self.cache_budget_bytes {
            return;
        }
        self.remove_cached(&path);
        // Evict oldest/unrelated entries if needed to stay within the budget.
        while self.cache_bytes + bytes > self.cache_budget_bytes {
            let Some(victim) = self.cache.keys().next().cloned() else {
                break;
            };
            self.remove_cached(&victim);
        }
        if self.cache_bytes + bytes <= self.cache_budget_bytes {
            self.cache_bytes += bytes;
            self.cache.insert(path, media);
        }
    }

    fn remove_cached(&mut self, path: &Path) -> Option<Media> {
        let removed = self.cache.remove(path)?;
        self.cache_bytes = self.cache_bytes.saturating_sub(media_bytes(&removed));
        Some(removed)
    }
}

impl Drop for AsyncLoader {
    fn drop(&mut self) {
        {
            let mut q = self.shared.queue.lock().expect("decode queue lock");
            q.shutdown = true;
            q.current = None;
            q.prefetch.clear();
            self.shared.cv.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn worker_loop(shared: Arc<WorkerShared>, tx: Sender<Completed>, wake: impl Fn() + Send + 'static) {
    loop {
        let job = {
            let mut q = shared.queue.lock().expect("decode queue lock");
            loop {
                if q.shutdown {
                    return;
                }
                if let Some((id, path)) = q.current.take() {
                    break (id, path, Priority::Current);
                }
                if let Some(path) = q.prefetch.pop_front() {
                    break (0, path, Priority::Prefetch);
                }
                q = shared.cv.wait(q).expect("decode queue condvar");
            }
        };

        let (id, path, priority) = job;
        let outcome = loader::load_media(&path);

        // Skip sending stale active requests if a newer one arrived during decode.
        if priority == Priority::Current {
            let q = shared.queue.lock().expect("decode queue lock");
            if q.shutdown || q.latest_id != id {
                continue;
            }
        }

        if tx
            .send(Completed {
                request_id: id,
                path,
                priority,
                outcome,
            })
            .is_err()
        {
            return;
        }
        wake();
    }
}
