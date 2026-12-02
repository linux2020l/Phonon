//! A cancel flag for work on a thread (stability plan C3b). The post-processing decodes a
//! window on its own thread; when its result is no longer wanted (a new transmission, the
//! app's Cancel, the receiver closed) the flag is raised and the segment decoder stops
//! before its next block, so the thread ends in a fraction of a second instead of finishing
//! a window nobody will read. The flag is per thread: work elsewhere never sees it.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

thread_local! {
    static FLAG: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// This thread's work stops once `flag` is raised.
pub fn install(flag: Arc<AtomicBool>) {
    FLAG.with(|f| *f.borrow_mut() = Some(flag));
}

/// Has this thread's flag been raised? (false on a thread without one)
pub fn requested() -> bool {
    FLAG.with(|f| f.borrow().as_ref().is_some_and(|a| a.load(Ordering::Relaxed)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_thread() {
        let flag = Arc::new(AtomicBool::new(false));
        let f2 = flag.clone();
        let t = std::thread::spawn(move || {
            install(f2);
            while !requested() {
                std::thread::yield_now();
            }
        });
        assert!(!requested(), "another thread's flag seen here");
        flag.store(true, Ordering::Relaxed);
        t.join().unwrap();
        assert!(!requested());
    }
}
