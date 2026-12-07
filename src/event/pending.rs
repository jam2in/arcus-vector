use std::cell::Cell;

use super::Expect;
use crate::memcached::server::Connection;
use crate::op::Job;

thread_local! {
    static WAITING: Cell<Option<(Expect, Connection)>> = const { Cell::new(None) };
}

pub struct Pending;

impl Pending {
    pub fn new(conn: Connection, expect: Expect) -> Self {
        WAITING.set(Some((expect, conn)));
        Self
    }

    pub fn taken(&self) -> bool {
        WAITING.get().is_none()
    }

    pub(super) fn take(job: &Job) -> Option<(Expect, Connection)> {
        let (expect, conn) = WAITING.get()?;
        if !expect.awaits(job) {
            return None;
        }
        WAITING.set(None);
        Some((expect, conn))
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        WAITING.set(None);
    }
}
