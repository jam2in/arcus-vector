mod expect;
mod pending;

use std::os::raw::c_void;

pub use expect::Expect;
pub use pending::Pending;

use crate::guard;
use crate::index;
use crate::memcached::engine::Item;
use crate::memcached::ffi::{
    ENGINE_EVENT_TYPE, ENGINE_EVENT_TYPE_ON_EVENT_ITEM, event_data_t,
    event_type_t_EVENT_ELEM_DELETE as EVENT_ELEM_DELETE,
    event_type_t_EVENT_ELEM_INSERT as EVENT_ELEM_INSERT,
    event_type_t_EVENT_ELEM_REPLACE as EVENT_ELEM_REPLACE,
    event_type_t_EVENT_ITEM_LINK as EVENT_ITEM_LINK,
    event_type_t_EVENT_ITEM_UNLINK as EVENT_ITEM_UNLINK,
};
use crate::memcached::server::{self, log};
use crate::op::{Job, create, delete, drop, setmeta, upsert};
use crate::pool::{self, Waiter};

pub fn install() {
    // SAFETY: `on_item_event` takes `ON_EVENT_ITEM`'s data.
    unsafe { server::api().register_callback(ENGINE_EVENT_TYPE_ON_EVENT_ITEM, on_item_event) };
}

/// # Safety
///
/// A non-null `data` must be an `event_data_t` whose item and elements live for the call.
unsafe extern "C" fn on_item_event(
    _cookie: *const c_void,
    _type: ENGINE_EVENT_TYPE,
    data: *const c_void,
    _cb_data: *const c_void,
) {
    // SAFETY: `data` is null or a live `event_data_t`.
    let Some(ev) = (unsafe { data.cast_mut().cast::<event_data_t>().as_mut() }) else {
        return;
    };

    guard(
        || (),
        || {
            let Some(mut job) = job_of(ev) else {
                log::warn("arcus-vector: an event named no index");
                return;
            };

            // The new element of an insert or a replace stays held until a delete or a replace.
            let holds = matches!(job, Job::Upsert(_));

            let mut waiter = None;
            if let Some((expect, conn)) = Pending::take(&job) {
                waiter = Some(Waiter::new(conn));

                if expect == Expect::SetMeta
                    && let Job::Upsert(upsert) = job
                {
                    // SAFETY: the event keeps its elements alive and its Map locked.
                    job = match unsafe { setmeta::Job::new(upsert) } {
                        Ok(setmeta) => Job::SetMeta(setmeta),
                        Err(upsert) => match upsert.old {
                            // The engine has swapped already: let the old element go, and keep the
                            // new one, which has no vector, out of the graph.
                            Some(old) => {
                                waiter = None;
                                Job::Delete(delete::Job::new(upsert.index, upsert.graph, old))
                            }
                            None => Job::Upsert(upsert),
                        },
                    };
                }
            }

            if pool::submit(job, waiter) && holds {
                ev.target_ref = 1;
            }
        },
    );
}

fn job_of(ev: &event_data_t) -> Option<Job> {
    let target = ev.target.expose_provenance();
    let source = ev.source.expose_provenance();
    let map = match ev.type_ {
        EVENT_ITEM_LINK | EVENT_ITEM_UNLINK => target,
        _ => ev.coll_item.expose_provenance(),
    };

    // SAFETY: the event keeps its item alive.
    let item = unsafe { Item::new(map) }.ok()?;
    let index = str::from_utf8(item.key()?).ok()?.to_owned();

    if ev.type_ == EVENT_ITEM_LINK {
        return create::Job::new(index, map, item.value()?).map(Job::Create);
    }

    let graph = index::of_map(&index, map)?;
    let job = match ev.type_ {
        EVENT_ITEM_UNLINK => Job::Drop(drop::Job::new(index, &graph)),
        EVENT_ELEM_INSERT => Job::Upsert(upsert::Job::new(index, graph, None, target)),
        EVENT_ELEM_REPLACE => Job::Upsert(upsert::Job::new(index, graph, Some(source), target)),
        EVENT_ELEM_DELETE => Job::Delete(delete::Job::new(index, graph, target)),
        _ => return None,
    };

    Some(job)
}

#[cfg(test)]
mod tests {
    use std::ptr;

    use super::*;
    use crate::memcached::ffi::event_type_t;

    fn event(type_: event_type_t, coll_item: usize, target: usize, source: usize) -> event_data_t {
        event_data_t {
            type_,
            coll_item: ptr::without_provenance_mut(coll_item),
            target: ptr::without_provenance_mut(target),
            source: ptr::without_provenance_mut(source),
            target_ref: 0,
            source_ref: 0,
        }
    }

    #[test]
    fn the_callback_takes_an_event_and_a_null() {
        let mut ev = event(EVENT_ELEM_INSERT, 8, 16, 0);
        for data in [(&raw mut ev).cast_const().cast(), ptr::null()] {
            // SAFETY: `ev` outlives the call; its item is never read.
            unsafe {
                on_item_event(
                    ptr::null(),
                    ENGINE_EVENT_TYPE_ON_EVENT_ITEM,
                    data,
                    ptr::null(),
                );
            };
        }
    }
}
