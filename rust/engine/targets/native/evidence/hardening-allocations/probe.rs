//! Compiled only in the disposable measurement build.
use std::{
    alloc::System,
    cell::{Cell, RefCell},
    collections::BTreeSet,
    sync::Once,
};
use tracking_allocator::{
    AllocationGroupId, AllocationGroupToken, AllocationRegistry, AllocationTracker, Allocator,
};

#[global_allocator]
static ALLOCATOR: Allocator<System> = Allocator::system();
static INIT: Once = Once::new();

#[derive(Clone, Copy, Default)]
pub struct Sample {
    group: usize,
    count: usize,
    total: usize,
    peak: usize,
    live: usize,
    temporary_peak: usize,
    first: usize,
    end: usize,
    reads: usize,
    keys: usize,
    spellings: usize,
}

enum Event {
    Allocated { address: usize, bytes: usize },
    Freed { address: usize, bytes: usize },
}

thread_local! {
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static ACTIVE: Cell<Option<Sample>> = const { Cell::new(None) };
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

fn update(f: impl FnOnce(&mut Sample)) {
    if let Some(mut s) = ACTIVE.get() {
        f(&mut s);
        ACTIVE.set(Some(s));
    }
}

struct Tracker;
impl AllocationTracker for Tracker {
    fn allocated(&self, address: usize, size: usize, _: usize, group: AllocationGroupId) {
        update(|s| {
            if group.as_usize().get() == s.group {
                EVENTS.with_borrow_mut(|log| {
                    log.push(Event::Allocated {
                        address,
                        bytes: size,
                    })
                });
                s.count += 1;
                s.live += size;
                s.total += size;
                s.peak = s.peak.max(s.live);
            }
        });
    }

    fn deallocated(
        &self,
        address: usize,
        size: usize,
        _: usize,
        source: AllocationGroupId,
        _: AllocationGroupId,
    ) {
        update(|s| {
            if source.as_usize().get() == s.group {
                EVENTS.with_borrow_mut(|log| {
                    log.push(Event::Freed {
                        address,
                        bytes: size,
                    })
                });
                s.live = s.live.checked_sub(size).expect("unmatched allocation");
            }
        });
    }
}

pub fn arm(on: bool) {
    if on {
        INIT.call_once(|| {
            AllocationRegistry::set_global_tracker(Tracker).expect("install test tracker");
            AllocationRegistry::enable_tracking();
            // A preexisting allocation freed in the window must not offset the peak.
            let old = vec![1u8; 512];
            let (retained, s) = sample(0, 0, || {
                let a = vec![2u8; 31];
                drop(std::hint::black_box(old));
                let b = vec![3u8; 47];
                std::hint::black_box((&a, &b));
                a
            });
            assert_eq!(
                (s.count, s.total, s.peak, s.temporary_peak, s.live),
                (2, 78, 78, 47, 31)
            );
            drop(retained);
        });
    }
    ARMED.set(on);
}

pub fn armed() -> bool {
    ARMED.get() && ACTIVE.get().is_none()
}

pub fn sample<T>(first: usize, end: usize, f: impl FnOnce() -> T) -> (T, Sample) {
    let mut token = AllocationGroupToken::register().expect("register allocation group");
    let mut s = Sample {
        group: token.id().as_usize().get(),
        first,
        end,
        ..Sample::default()
    };
    let guard = token.enter();
    ACTIVE.set(Some(s));
    let result = f();
    s = ACTIVE.take().unwrap();
    drop(guard);
    // Scan backwards. At a free the block was live immediately before this event.
    // Encountering its allocation ends that lifetime, even if the address was reused.
    let mut freed_later = BTreeSet::new();
    let mut temporary = 0;
    for event in EVENTS.take().into_iter().rev() {
        match event {
            Event::Freed { address, bytes } => {
                assert!(freed_later.insert(address));
                temporary += bytes;
                s.temporary_peak = s.temporary_peak.max(temporary);
            }
            Event::Allocated { address, bytes } if freed_later.remove(&address) => {
                temporary -= bytes;
            }
            Event::Allocated { .. } => {}
        }
    }
    assert!(freed_later.is_empty() && temporary == 0);
    (result, s)
}

pub fn backing_read(first: usize, end: usize) {
    update(|s| s.reads += usize::from(end > first && first < s.end && end > s.first));
}

pub fn indexed_key() {
    update(|s| s.keys += 1);
}

pub fn spelling() {
    update(|s| s.spellings += 1);
}

impl Sample {
    pub fn report(&self, names: usize) {
        eprintln!("hardening-alloc count={} total={} peak={} temporary_peak={} live={} keys={} spellings={} reads={} names={}",
            self.count, self.total, self.peak, self.temporary_peak, self.live, self.keys, self.spellings, self.reads, names);
    }
}
