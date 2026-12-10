//! Cooperative and process-tree cancellation token shared by `harness` and `orchestrator`.
//! Registering a `RunningTask` cancel closure ensures cancelling a token immediately
//! terminates every underlying Windows Job Object.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

type CancelHook = Box<dyn Fn() + Send>;

struct Inner {
    cancelled: AtomicBool,
    next_id: AtomicU64,
    hooks: Mutex<Vec<(u64, CancelHook)>>,
}

/// Removes a hook added with `CancelToken::register_scoped` when dropped, so per-request
/// and per-command hooks do not pile up on a long-lived worker token (uncapped tool loops).
#[must_use = "dropping the guard removes the cancel hook at once"]
pub struct CancelGuard {
    inner: Weak<Inner>,
    id: Option<u64>,
}

impl Drop for CancelGuard {
    fn drop(&mut self) {
        if let (Some(id), Some(inner)) = (self.id, self.inner.upgrade()) {
            let mut guard = inner.hooks.lock().unwrap_or_else(|e| e.into_inner());
            guard.retain(|(hook_id, _)| *hook_id != id);
        }
    }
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
                next_id: AtomicU64::new(0),
                hooks: Mutex::new(Vec::new()),
            }),
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::SeqCst)
    }

    /// Registers a cancel callback for the token's whole life. If this token is already
    /// cancelled, the callback runs immediately instead of being stored.
    pub fn register(&self, hook: CancelHook) {
        std::mem::forget(self.register_scoped(hook));
    }

    /// Registers a cancel callback that stays only while the returned guard lives. Used by
    /// `raw_models` (one hook per HTTP request) and `sandbox` (one per command). If the
    /// token is already cancelled, the callback runs immediately.
    pub fn register_scoped(&self, hook: CancelHook) -> CancelGuard {
        let mut guard = self.inner.hooks.lock().unwrap_or_else(|e| e.into_inner());
        if self.inner.cancelled.load(Ordering::SeqCst) {
            drop(guard);
            hook();
            return CancelGuard {
                inner: Weak::new(),
                id: None,
            };
        }
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        guard.push((id, hook));
        CancelGuard {
            inner: Arc::downgrade(&self.inner),
            id: Some(id),
        }
    }

    #[cfg(test)]
    fn hook_count(&self) -> usize {
        self.inner
            .hooks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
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
        for (_, hook) in hooks {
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

    #[test]
    fn scoped_hooks_are_removed_when_the_guard_drops() {
        let token = CancelToken::new();
        let count = Arc::new(AtomicUsize::new(0));
        for _ in 0..100 {
            let c = Arc::clone(&count);
            let _guard = token.register_scoped(Box::new(move || {
                c.fetch_add(1, Ordering::SeqCst);
            }));
        }
        assert_eq!(token.hook_count(), 0);

        let c = Arc::clone(&count);
        let live = token.register_scoped(Box::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
        }));
        assert_eq!(token.hook_count(), 1);
        token.cancel();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        drop(live); // dropping after cancel is a no-op
    }
}
