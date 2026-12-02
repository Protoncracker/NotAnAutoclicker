//! The SPSC ring now sits on the input-capture hot path: the `WH_MOUSE_LL` callback is its
//! producer and the recorder's drain thread is its consumer (see `recorder::windows`). It is
//! hand-written `unsafe` code with hand-placed atomic orderings, so it gets tested under real
//! concurrent threads rather than only single-threaded.

use notanautoclicker::ring_buffer::SpscRing;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;

const CAPACITY: usize = 1024;
/// Enough traffic to wrap the ring many times over and to interleave the two threads for real.
const MESSAGES: u64 = 200_000;

#[test]
fn usable_capacity_is_one_less_than_n() {
    // One slot is reserved to distinguish full from empty.
    let ring = SpscRing::<u8, 8>::new();
    for n in 0..7 {
        assert_eq!(ring.push(n), Ok(()), "slot {n} should be free");
    }
    assert_eq!(
        ring.push(99),
        Err(99),
        "the eighth push must be refused, not overwrite"
    );
}

#[test]
fn reports_empty_only_when_empty() {
    let ring = SpscRing::<u8, 4>::new();
    assert!(ring.is_empty());
    ring.push(1).expect("push");
    assert!(!ring.is_empty());
    assert_eq!(ring.pop(), Some(1));
    assert!(ring.is_empty());
    assert_eq!(ring.pop(), None);
}

#[test]
fn preserves_fifo_order_across_two_real_threads() {
    let ring = Arc::new(SpscRing::<u64, CAPACITY>::new());

    let producer_ring = Arc::clone(&ring);
    let producer = thread::spawn(move || {
        for value in 0..MESSAGES {
            // Retry on full, the way a caller that cannot afford to drop would.
            let mut pending = value;
            while let Err(returned) = producer_ring.push(pending) {
                pending = returned;
                std::hint::spin_loop();
            }
        }
    });

    let consumer_ring = Arc::clone(&ring);
    let consumer = thread::spawn(move || {
        let mut expected = 0u64;
        while expected < MESSAGES {
            match consumer_ring.pop() {
                Some(value) => {
                    assert_eq!(value, expected, "FIFO order broken");
                    expected += 1;
                }
                None => std::hint::spin_loop(),
            }
        }
        expected
    });

    producer.join().expect("producer panicked");
    let received = consumer.join().expect("consumer panicked");
    assert_eq!(received, MESSAGES);
    assert!(ring.is_empty(), "the ring must be drained at the end");
}

#[test]
fn a_full_ring_refuses_without_losing_queued_items() {
    // This is the hook callback's actual failure mode: it cannot block, so it drops. What it
    // must never do is corrupt or lose what is already queued.
    let ring = Arc::new(SpscRing::<u64, 16>::new());
    let mut dropped = 0u64;
    for value in 0..1_000u64 {
        if ring.push(value).is_err() {
            dropped += 1;
        }
    }
    assert!(dropped > 0, "the test should have overflowed the ring");

    // Whatever was accepted is intact and in order.
    let mut previous = None;
    let mut popped = 0;
    while let Some(value) = ring.pop() {
        if let Some(previous) = previous {
            assert!(value > previous, "queued items must stay ordered");
        }
        previous = Some(value);
        popped += 1;
    }
    assert_eq!(popped, 15, "15 usable slots in a 16-slot ring");
    assert_eq!(dropped, 1_000 - 15);
}

#[test]
fn dropping_a_non_empty_ring_drops_its_contents() {
    // The slots are `MaybeUninit`, so nothing runs destructors unless `Drop` drains them.
    // A leak here would be a real one: the recorder allocates this ring once and it holds
    // owned values.
    struct Tracked(Arc<AtomicUsize>);
    impl Drop for Tracked {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    let drops = Arc::new(AtomicUsize::new(0));
    {
        let ring = SpscRing::<Tracked, 8>::new();
        for _ in 0..5 {
            ring.push(Tracked(Arc::clone(&drops)))
                .map_err(|_| ())
                .expect("push");
        }
        assert_eq!(
            drops.load(Ordering::SeqCst),
            0,
            "nothing should have been dropped yet"
        );
        let _ = ring.pop(); // one leaves through the normal path
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }
    assert_eq!(
        drops.load(Ordering::SeqCst),
        5,
        "the remaining four must be dropped with the ring"
    );
}

#[test]
fn wrapping_repeatedly_never_desynchronises_the_indices() {
    // Exercises the index masking across many wraps in a single thread, where any off-by-one
    // shows up immediately as a wrong value rather than as a rare race.
    let ring = SpscRing::<u64, 4>::new();
    for round in 0..10_000u64 {
        assert_eq!(ring.push(round), Ok(()));
        assert_eq!(ring.pop(), Some(round));
        assert!(ring.is_empty());
    }
}
