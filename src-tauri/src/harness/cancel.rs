//! Cooperative and process-tree cancellation token shared by `harness` and `orchestrator`.
//! Registering a `RunningTask` cancel closure ensures cancelling a token immediately
//! terminates every underlying Windows Job Object.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

type CancelHook = Box<dyn Fn() + Send>;

struct Inner {
    cancelled: AtomicBool,
    hooks: Mutex<Vec<CancelHook>>,
}

/// Thread-safe cancellation handle that fans out immediately to registered child hooks.
#[derive(Clone)]
pub struct CancelToken {
    inner: Arc<Inner>,
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

impl CancelToken {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                cancelled: AtomicBool::new(false),
                hooks: Mutex::new(Vec::new()),
            }),
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::SeqCst)
    }

    /// Registers a cancel callback. If this token is already cancelled, the callback runs
    /// immediately instead of being stored.
    pub fn register(&self, hook: CancelHook) {
        let mut guard = self.inner.hooks.lock().unwrap_or_else(|e| e.into_inner());
        if self.inner.cancelled.load(Ordering::SeqCst) {
            drop(guard);
            hook();
            return;
        }
        guard.push(hook);
    }

    /// Creates a child token cancelled automatically when `self` is cancelled, while
    /// allowing the child to be cancelled independently (e.g. `cancel_agent`).
    pub fn child(&self) -> Self {
        let child = Self::new();
        let child_clone = child.clone();
        self.register(Box::new(move || child_clone.cancel()));
        child
    }

    /// Marks the token cancelled and invokes every registered hook once.
    pub fn cancel(&self) {
        let hooks = {
            let mut guard = self.inner.hooks.lock().unwrap_or_else(|e| e.into_inner());
            self.inner.cancelled.store(true, Ordering::SeqCst);
            std::mem::take(&mut *guard)
        };
        for hook in hooks {
            hook();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn cancels_parent_and_children_and_runs_late_hooks_immediately() {
        let parent = CancelToken::new();
        let child = parent.child();
        let count = Arc::new(AtomicUsize::new(0));

        let c1 = Arc::clone(&count);
        child.register(Box::new(move || {
            c1.fetch_add(1, Ordering::SeqCst);
        }));

        assert!(!parent.is_cancelled());
        assert!(!child.is_cancelled());

        parent.cancel();
        assert!(parent.is_cancelled());
        assert!(child.is_cancelled());
        assert_eq!(count.load(Ordering::SeqCst), 1);

        // Late hook executes immediately.
        let c2 = Arc::clone(&count);
        child.register(Box::new(move || {
            c2.fetch_add(1, Ordering::SeqCst);
        }));
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }
}
