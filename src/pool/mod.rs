mod lane;
mod select;
mod sweeper;
mod waiter;

use std::os::raw::c_int;
use std::ptr;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, Ordering};

pub use waiter::Waiter;

use lane::{Lane, Queue};
use select::lane_of;
use sweeper::Sweeper;

use crate::op::Job;

pub const NUM_LANES: usize = 32;

static POOL: [AtomicPtr<Lane>; NUM_LANES] = [const { AtomicPtr::new(ptr::null_mut()) }; NUM_LANES];
static SWEEPER: AtomicPtr<Sweeper> = AtomicPtr::new(ptr::null_mut());

pub fn start() -> bool {
    let started = start_all();

    if !started {
        close_all();
    }

    started
}

pub fn submit(job: Job, waiter: Option<Waiter>) -> bool {
    lane_of(&job).is_some_and(|lane| lane.send(job, waiter))
}

pub(crate) fn sweeper() -> Option<&'static Sweeper> {
    // SAFETY: a non-null `SWEEPER` is leaked, never freed.
    unsafe { SWEEPER.load(Ordering::Acquire).as_ref() }
}

fn start_all() -> bool {
    for (n, slot) in POOL.iter().enumerate() {
        let Some(lane) = Lane::start(n, Queue::new()) else {
            return false;
        };

        slot.store(ptr::from_ref(lane).cast_mut(), Ordering::Release);
    }

    let Some(sweeper) = Sweeper::start() else {
        return false;
    };

    SWEEPER.store(ptr::from_ref(sweeper).cast_mut(), Ordering::Release);

    restart_on_fork()
}

fn close_all() {
    for slot in &POOL {
        // SAFETY: a non-null slot holds a leaked lane, never freed.
        if let Some(lane) = unsafe { slot.load(Ordering::Acquire).as_ref() } {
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
