//! Fixed-capacity lock-free SPSC queue.
//!
//! This carries captured input from the `WH_MOUSE_LL` hook callback to the recorder's drain
//! thread. The callback cannot lock and cannot allocate — Windows silently removes a hook
//! whose callback overruns its timeout — so the queue must be wait-free on the producer side
//! and must never allocate after construction.
//!
//! # Safety contract
//!
//! **Exactly one producer thread may call [`SpscRing::push`] and exactly one consumer thread
//! may call [`SpscRing::pop`].** Two concurrent producers, or two concurrent consumers, will
//! corrupt the queue: the index updates are plain stores, not compare-and-swap, because the
//! single-writer-per-index discipline is what makes them sound. A single thread may play both
//! roles. `recorder::windows` sequences hook installation and thread lifetime so that only one
//! of each is ever live.
//!
//! `N` must be a power of two so index wrapping is a mask rather than a division. Usable
//! capacity is `N - 1`: one slot stays empty to distinguish a full queue from an empty one.

use std::{
    cell::UnsafeCell,
    mem::MaybeUninit,
    sync::atomic::{AtomicUsize, Ordering},
};

/// Fixed-capacity, allocation-free single-producer/single-consumer ring buffer.
///
/// `N` must be greater than one. One slot remains empty to distinguish full from empty, so the
/// usable capacity is `N - 1`. Exactly one producer may call [`SpscRing::push`] and exactly one
/// consumer may call [`SpscRing::pop`] concurrently; violating that ownership contract is a
/// logic error even though the methods take shared references.
pub struct SpscRing<T, const N: usize> {
    slots: UnsafeCell<[MaybeUninit<T>; N]>,
    /// Next slot the producer will write. Written only by the producer.
    head: AtomicUsize,
    /// Next slot the consumer will read. Written only by the consumer.
    tail: AtomicUsize,
}

// SAFETY: interior mutability is confined to the slot array, and access to it is disciplined
// by the single-producer/single-consumer contract documented above. `T: Send` is required
// because values move between the two threads.
unsafe impl<T: Send, const N: usize> Send for SpscRing<T, N> {}
// SAFETY: shared access is safe only under the documented one-producer/one-consumer ownership;
// atomic Acquire/Release publication prevents either thread from observing an uninitialized slot.
unsafe impl<T: Send, const N: usize> Sync for SpscRing<T, N> {}

impl<T, const N: usize> SpscRing<T, N> {
    /// # Panics
    /// If `N` is not a power of two greater than one. This is a compile-time-constant property
    /// of the type, so any panic here fires on first construction, not at runtime under load.
    pub fn new() -> Self {
        assert!(
            N.is_power_of_two() && N > 1,
            "SpscRing capacity must be a power of two greater than 1"
        );
        Self {
            // SAFETY: an array of `MaybeUninit` needs no initialisation; each slot is written
            // before it is ever read, and `head`/`tail` track which those are.
            slots: UnsafeCell::new(unsafe { MaybeUninit::uninit().assume_init() }),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }

    /// Enqueues `value`, or hands it back if the queue is full.
    ///
    /// Wait-free: no locks, no allocation, no syscalls. Callers that cannot afford to lose
    /// data must retry; the hook callback deliberately drops instead, and counts the drop.
    pub fn push(&self, value: T) -> Result<(), T> {
        let head = self.head.load(Ordering::Relaxed);
        let next = (head + 1) & (N - 1);

        // Acquire pairs with the consumer's release store of `tail`, so a slot freed by the
        // consumer is visible before it is reused.
        if next == self.tail.load(Ordering::Acquire) {
            return Err(value);
        }

        // SAFETY: `head` names a slot the consumer cannot reach until the release store below
        // publishes it, and the fullness check above proves the slot is not still occupied.
        unsafe { (*self.slots.get())[head].as_mut_ptr().write(value) };

        // Release: the value's bytes must be visible before the consumer can observe the index.
        self.head.store(next, Ordering::Release);
        Ok(())
    }

    /// Dequeues the oldest value, or `None` when empty.
    pub fn pop(&self) -> Option<T> {
        let tail = self.tail.load(Ordering::Relaxed);

        // Acquire pairs with the producer's release store of `head`.
        if tail == self.head.load(Ordering::Acquire) {
            return None;
        }

        // SAFETY: the emptiness check proves this slot was published by the producer and has
        // not yet been read. The read moves the value out; the index bump below stops it from
        // being read twice.
        let value = unsafe { (*self.slots.get())[tail].as_ptr().read() };

        self.tail.store((tail + 1) & (N - 1), Ordering::Release);
        Some(value)
    }

    /// Returns whether the consumer currently observes no queued item.
    pub fn is_empty(&self) -> bool {
        self.tail.load(Ordering::Acquire) == self.head.load(Ordering::Acquire)
    }
}

impl<T, const N: usize> Default for SpscRing<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

/// Drains on drop. The slots are `MaybeUninit`, so nothing would run destructors otherwise and
/// any queued values would leak.
impl<T, const N: usize> Drop for SpscRing<T, N> {
    fn drop(&mut self) {
        while self.pop().is_some() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifo_wrap_and_full() {
        let queue = SpscRing::<u8, 4>::new();
        assert_eq!(queue.pop(), None);
        for n in 0..3 {
            assert_eq!(queue.push(n), Ok(()));
        }
        assert_eq!(
            queue.push(9),
            Err(9),
            "the reserved slot must refuse the fourth push"
        );
        assert_eq!(queue.pop(), Some(0));
        assert_eq!(queue.push(3), Ok(()));
        assert_eq!(queue.pop(), Some(1));
        assert_eq!(queue.pop(), Some(2));
        assert_eq!(queue.pop(), Some(3));
        assert!(queue.is_empty());
    }
}
