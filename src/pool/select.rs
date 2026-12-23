use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::Ordering;

use super::lane::Lane;
use super::{NUM_WRITE_LANES, SEARCH_POOL, WRITE_POOL};
use crate::memcached::engine::Elem;
use crate::op::{Job, setmeta};

pub(super) fn lane_of(job: &Job) -> Option<&'static Lane> {
    match job {
        Job::Search(_) => search_lane(),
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

    let slot = WRITE_POOL.get((hasher.finish() % NUM_WRITE_LANES as u64) as usize)?;
    // SAFETY: a non-null slot holds a leaked lane, never freed.
    unsafe { slot.load(Ordering::Acquire).as_ref() }
}

fn search_lane() -> Option<&'static Lane> {
    // SAFETY: a non-null `SEARCH_POOL` is leaked, never freed.
    let lanes = unsafe { SEARCH_POOL.load(Ordering::Acquire).as_ref() }?;
    lanes.first().copied()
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
            for (n, slot) in WRITE_POOL.iter().enumerate() {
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
        assert_eq!(spread.len(), NUM_WRITE_LANES);
    }
}
