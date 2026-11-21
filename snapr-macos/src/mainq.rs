//! "Run this on the next main-queue turn" for non-`Send` main-thread callbacks.
//!
//! AppKit event handlers (and `App` methods) must not call back into code that may close
//! the window handling the event or re-borrow the `App`. Callbacks queued here run later,
//! from a fresh main-queue turn, outside any event handler or `App` borrow.

use std::cell::RefCell;

use dispatch2::DispatchQueue;

thread_local! {
    static PENDING: RefCell<Vec<Box<dyn FnOnce()>>> = const { RefCell::new(Vec::new()) };
}

/// Queues `f` to run on the next main-queue turn. Main thread only.
pub fn defer(f: impl FnOnce() + 'static) {
    PENDING.with(|p| p.borrow_mut().push(Box::new(f)));
    DispatchQueue::main().exec_async(run_pending);
}

fn run_pending() {
    let pending = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    for f in pending {
        f();
    }
}
