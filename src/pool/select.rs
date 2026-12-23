use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::lane::Lane;
use super::{NUM_LANES, POOL};
use crate::memcached::engine::Elem;
use crate::op::{Job, setmeta};

pub(super) fn lane_of(job: &Job) -> Option<&'static Lane> {
    match job {
        Job::Search(_) => idlest_lane(),
        Job::Delete(job) => key_lane(&job.index, Some(job.key)),
        Job::Upsert(job) => key_lane(&job.index, Some(job.new)),
        Job::SetMeta(setmeta::Job(job)) => key_lane(&job.index, Some(job.new)),
        Job::Create(job) => key_lane(&job.index, None),
        Job::Drop(job) => key_lane(&job.index, None),
    }
}

fn key_lane(index: &str, elem: Option<usize>) -> Option<&'static Lane> {
    // SAFETY: a change is submitted from its element's event, which keeps the element alive.
    let elem = elem.and_then(|elem| unsafe { Elem::new(elem) }.ok());
    let mut hasher = DefaultHasher::new();

    index.hash(&mut hasher);
    elem.as_ref().and_then(Elem::field).hash(&mut hasher);

    let slot = POOL.get((hasher.finish() % NUM_LANES as u64) as usize)?;
    // SAFETY: a non-null slot holds a leaked lane, never freed.
    unsafe { slot.load(Ordering::Acquire).as_ref() }
}

fn idlest_lane() -> Option<&'static Lane> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);

    let start = NEXT.fetch_add(1, Ordering::Relaxed) % NUM_LANES;
    let (head, tail) = POOL.split_at(start);
    let mut idlest = None;
    let mut min = usize::MAX;

    for slot in tail.iter().chain(head) {
        // SAFETY: a non-null slot holds a leaked lane, never freed.
        let Some(lane) = (unsafe { slot.load(Ordering::Acquire).as_ref() }) else {
            continue;
        };

        let remaining_count = lane.remaining_count();

        if remaining_count < min {
            idlest = Some(lane);
            min = remaining_count;
        }

        if min == 0 {
            break;
        }
    }

    idlest
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::ptr;
    use std::sync::Once;

    use super::*;
    use crate::pool::lane::Queue;
    use std::sync::atomic::Ordering;

    fn start_lanes() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            for (n, slot) in POOL.iter().enumerate() {
                let lane = Lane::start(n, Queue::new()).unwrap();
                slot.store(ptr::from_ref(lane).cast_mut(), Ordering::Release);
            }
        });
    }

    #[test]
    fn one_index_always_gets_one_lane_and_the_indexes_spread() {
        start_lanes();
        let lane = |index: &str| ptr::from_ref(key_lane(index, None).unwrap());
        assert_eq!(lane("idx"), lane("idx"));
        let spread = (0..1000)
            .map(|n| lane(&format!("idx{n}")))
            .collect::<HashSet<_>>();
        assert_eq!(spread.len(), NUM_LANES);
    }
}
