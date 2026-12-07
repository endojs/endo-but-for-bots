// Test-only process allocator. The test drives a single measurement thread.
use std::{alloc::System, cell::Cell, sync::Once};
use tracking_allocator::{
    AllocationGroupId, AllocationGroupToken, AllocationRegistry, AllocationTracker, Allocator,
};

#[global_allocator]
static ALLOCATOR: Allocator<System> = Allocator::system();
static INIT: Once = Once::new();

#[derive(Clone, Copy, Default)]
struct Window {
    id: usize,
    allocations: u64,
    requested: u64,
    live: u64,
    peak: u64,
}

thread_local! {
    static ACTIVE: Cell<Option<Window>> = const { Cell::new(None) };
}

struct Tracker;

impl AllocationTracker for Tracker {
    fn allocated(&self, _: usize, bytes: usize, _: usize, group: AllocationGroupId) {
        if let Some(mut w) = ACTIVE.get() {
            if w.id == group.as_usize().get() {
                w.allocations += 1;
                w.requested += bytes as u64;
                w.live += bytes as u64;
                w.peak = w.peak.max(w.live);
                ACTIVE.set(Some(w));
            }
        }
    }

    fn deallocated(
        &self,
        _: usize,
        bytes: usize,
        _: usize,
        source: AllocationGroupId,
        _: AllocationGroupId,
    ) {
        if let Some(mut w) = ACTIVE.get() {
            if w.id == source.as_usize().get() {
                w.live = w
                    .live
                    .checked_sub(bytes as u64)
                    .expect("unmatched allocation");
                ACTIVE.set(Some(w));
            }
        }
    }
}

fn track<T>(f: impl FnOnce() -> T) -> (T, Window) {
    let mut token = AllocationGroupToken::register().expect("new origin");
    let id = token.id().as_usize().get();
    let guard = token.enter();
    assert!(ACTIVE
        .replace(Some(Window {
            id,
            ..Window::default()
        }))
        .is_none());
    let result = f();
    let w = ACTIVE.take().expect("active measurement");
    drop(guard);
    (result, w)
}

pub(super) fn measured<T>(backend: &str, phase: &str, f: impl FnOnce() -> T) -> T {
    INIT.call_once(|| {
        AllocationRegistry::set_global_tracker(Tracker).expect("set tracker");
        AllocationRegistry::enable_tracking();
        let before = vec![0u8; 512];
        let (retained, w) = track(|| {
            let a = vec![1u8; 31];
            drop(std::hint::black_box(before));
            let b = vec![2u8; 47];
            std::hint::black_box((&a, &b));
            a
        });
        assert_eq!(
            (w.allocations, w.requested, w.peak, w.live),
            (2, 78, 78, 31)
        );
        drop(retained);
    });
    let (result, w) = track(f);
    println!(
        "ALLOC {backend} {phase} {} {} {} {}",
        w.allocations, w.requested, w.peak, w.live
    );
    result
}
