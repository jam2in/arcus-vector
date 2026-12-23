mod lane;
mod select;
mod sweeper;
mod waiter;

use std::num::NonZero;
use std::os::raw::c_int;
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{LazyLock, OnceLock};

pub use waiter::Waiter;

use lane::{Lane, Queue};
use select::lane_of;
use sweeper::Sweeper;

use crate::op::Job;

pub const NUM_WRITE_LANES: usize = 24;
pub static NUM_SEARCH_LANES: LazyLock<usize> =
    LazyLock::new(|| std::thread::available_parallelism().map_or(1, NonZero::get));

static WRITE_POOL: [AtomicPtr<Lane>; NUM_WRITE_LANES] =
    [const { AtomicPtr::new(ptr::null_mut()) }; NUM_WRITE_LANES];
static SEARCH_POOL: AtomicPtr<Vec<&'static Lane>> = AtomicPtr::new(ptr::null_mut());
static SWEEPER: AtomicPtr<Sweeper> = AtomicPtr::new(ptr::null_mut());

pub fn start() -> bool {
    let started = start_writers() && start_sweeper() && start_searchers();

    if !started || !restart_on_fork() {
        close_all();
        return false;
    }

    true
}

pub fn submit(job: Job, waiter: Option<Waiter>) -> bool {
    lane_of(&job).is_some_and(|lane| lane.send(job, waiter))
}

pub(crate) fn sweeper() -> Option<&'static Sweeper> {
    // SAFETY: a non-null `SWEEPER` is leaked, never freed.
    unsafe { SWEEPER.load(Ordering::Acquire).as_ref() }
}

fn start_writers() -> bool {
    for (n, slot) in WRITE_POOL.iter().enumerate() {
        let Some(lane) = Lane::start(n, Queue::new()) else {
            return false;
        };

        slot.store(ptr::from_ref(lane).cast_mut(), Ordering::Release);
    }

    true
}

fn start_searchers() -> bool {
    let num_search_lanes = *NUM_SEARCH_LANES;
    let queue = Queue::new();
    let mut search_lanes = Vec::with_capacity(num_search_lanes);

    for n in 0..num_search_lanes {
        let Some(lane) = Lane::start(NUM_WRITE_LANES + n, queue.clone()) else {
            break;
        };

        search_lanes.push(lane);
    }

    let started = search_lanes.len() == num_search_lanes;
    SEARCH_POOL.store(Box::into_raw(Box::new(search_lanes)), Ordering::Release);

    started
}

fn start_sweeper() -> bool {
    let Some(sweeper) = Sweeper::start() else {
        return false;
    };

    SWEEPER.store(ptr::from_ref(sweeper).cast_mut(), Ordering::Release);

    true
}

fn close_all() {
    for slot in &WRITE_POOL {
        // SAFETY: a non-null slot holds a leaked lane, never freed.
        if let Some(lane) = unsafe { slot.load(Ordering::Acquire).as_ref() } {
            lane.close();
        }
    }

    // SAFETY: a non-null `SEARCH_POOL` is leaked, never freed.
    if let Some(lanes) = unsafe { SEARCH_POOL.load(Ordering::Acquire).as_ref() } {
        for lane in lanes {
            lane.close();
        }
    }

    if let Some(sweeper) = sweeper() {
        sweeper.close();
    }
}

fn restart_on_fork() -> bool {
    static REGISTERED: OnceLock<bool> = OnceLock::new();
    // SAFETY: `restart` is a plain fn that catches its own panics.
    *REGISTERED.get_or_init(|| unsafe { pthread_atfork(None, None, Some(restart)) == 0 })
}

extern "C" fn restart() {
    if !crate::guard(|| false, start) {
        std::process::exit(1);
    }
}

unsafe extern "C" {
    fn pthread_atfork(
        prepare: Option<unsafe extern "C" fn()>,
        parent: Option<unsafe extern "C" fn()>,
        child: Option<unsafe extern "C" fn()>,
    ) -> c_int;
}
