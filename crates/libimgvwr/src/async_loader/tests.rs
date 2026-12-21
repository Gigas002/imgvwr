use std::sync::{Arc, Condvar, Mutex};

use super::*;

struct WakeSignal {
    count: Mutex<usize>,
    cv: Condvar,
}

impl WakeSignal {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            count: Mutex::new(0),
            cv: Condvar::new(),
        })
    }

    fn callback(self: &Arc<Self>) -> impl Fn() + Send + 'static {
        let sig = Arc::clone(self);
        move || {
            let mut n = sig.count.lock().unwrap();
            *n += 1;
            sig.cv.notify_all();
        }
    }

    fn wait_for(&self, target: usize) {
        let mut n = self.count.lock().unwrap();
        while *n < target {
            n = self.cv.wait(n).unwrap();
        }
    }
}

#[test]
fn missing_file_returns_error_and_wakes_caller() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("nope.png");

    let sig = WakeSignal::new();
    let mut loader = AsyncLoader::new(false, sig.callback());
    let RequestOutcome::Pending(id) = loader.request_current(missing.clone()) else {
        panic!("missing file must not hit cache");
    };
    sig.wait_for(1);

    let ready = loader.poll_ready().expect("error result ready");
    assert_eq!(ready.request_id, id);
    assert_eq!(ready.path, missing);
    assert!(ready.outcome.is_err());
}

#[cfg(feature = "png")]
fn write_png(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, include_bytes!("../../tests/fixtures/4x4.png")).unwrap();
    path
}

#[cfg(feature = "png")]
#[test]
fn decodes_on_worker_and_wakes_caller() {
    let dir = tempfile::tempdir().unwrap();
    let a = write_png(dir.path(), "a.png");

    let sig = WakeSignal::new();
    let mut loader = AsyncLoader::new(false, sig.callback());

    let RequestOutcome::Pending(id) = loader.request_current(a.clone()) else {
        panic!("first request must decode asynchronously");
    };
    sig.wait_for(1);

    let ready = loader.poll_ready().expect("decoded result ready");
    assert_eq!(ready.request_id, id);
    assert_eq!(ready.path, a);
    assert!(ready.outcome.is_ok());
}

#[cfg(feature = "png")]
#[test]
fn prefetch_populates_cache_for_instant_hit() {
    let dir = tempfile::tempdir().unwrap();
    let a = write_png(dir.path(), "a.png");
    let b = write_png(dir.path(), "b.png");

    let sig = WakeSignal::new();
    let mut loader = AsyncLoader::new(true, sig.callback());

    loader.schedule_prefetch(&[a.clone(), b.clone()]);
    sig.wait_for(2);
    assert!(loader.poll_ready().is_none());
    assert_eq!(loader.cached_count(), 2);

    assert!(matches!(
        loader.request_current(a),
        RequestOutcome::Ready(_)
    ));
    assert_eq!(loader.cached_count(), 1);
}

#[cfg(feature = "png")]
#[test]
fn prefetch_disabled_never_speculatively_decodes() {
    let dir = tempfile::tempdir().unwrap();
    let a = write_png(dir.path(), "a.png");

    let sig = WakeSignal::new();
    let mut loader = AsyncLoader::new(false, sig.callback());
    assert!(!loader.prefetch_enabled());

    loader.schedule_prefetch(&[a]);
    assert_eq!(*sig.count.lock().unwrap(), 0);
    assert_eq!(loader.cached_count(), 0);
}

#[cfg(feature = "png")]
#[test]
fn cache_respects_budget_and_invalidation() {
    let dir = tempfile::tempdir().unwrap();
    let a = write_png(dir.path(), "a.png");
    let b = write_png(dir.path(), "b.png");
    // Each 4×4 RGBA image is 64 bytes; budget 64 bytes fits at most one.
    let sig = WakeSignal::new();
    let mut loader = AsyncLoader::with_budget(true, 64, sig.callback());

    loader.schedule_prefetch(&[a.clone(), b.clone()]);
    sig.wait_for(2);
    loader.poll_ready();
    assert_eq!(loader.cached_count(), 1);
    assert_eq!(loader.cached_bytes(), 64);

    // Invalidating both leaves the cache empty.
    loader.invalidate(&a);
    loader.invalidate(&b);
    assert_eq!(loader.cached_count(), 0);
    assert_eq!(loader.cached_bytes(), 0);
}

#[cfg(feature = "png")]
#[test]
fn stale_request_ids_are_discarded() {
    let dir = tempfile::tempdir().unwrap();
    let a = write_png(dir.path(), "a.png");
    let b = write_png(dir.path(), "b.png");

    let sig = WakeSignal::new();
    let mut loader = AsyncLoader::new(false, sig.callback());

    let RequestOutcome::Pending(id1) = loader.request_current(a) else {
        panic!("expected pending");
    };
    let RequestOutcome::Pending(id2) = loader.request_current(b.clone()) else {
        panic!("expected pending");
    };
    assert!(id2 > id1);

    // Wait until the latest request finishes.
    loop {
        if let Some(ready) = loader.poll_ready() {
            assert_eq!(ready.request_id, id2);
            assert_eq!(ready.path, b);
            assert!(ready.outcome.is_ok());
            break;
        }
        let seen = *sig.count.lock().unwrap();
        sig.wait_for(seen + 1);
    }
}
