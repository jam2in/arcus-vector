use std::os::raw::{c_int, c_void};
use std::ptr;

use super::alias::{IoCallback, ResponseHandler};
use super::api;
use crate::error::Error;
use crate::op::Pending;

#[derive(Clone, Copy)]
pub struct Connection {
    cookie: *const c_void,
    handler: ResponseHandler,
}

impl Connection {
    /// # Safety
    ///
    /// `cookie` and `handler` are what the server passed to the call running now, which the
    /// connection does not outlive.
    pub unsafe fn new(cookie: *const c_void, handler: ResponseHandler) -> Result<Self, Error> {
        if cookie.is_null() {
            return Err(Error::Internal);
        }
        Ok(Self { cookie, handler })
    }

    pub const fn cookie(self) -> *const c_void {
        self.cookie
    }

    pub fn respond(self, reply: &[u8]) -> bool {
        let Some(handler) = self.handler else {
            return false;
        };

        let Ok(len) = c_int::try_from(reply.len()) else {
            return false;
        };

        // SAFETY: the connection takes a reply through `handler` now; `reply` is borrowed.
        unsafe { handler(self.cookie, len, reply.as_ptr().cast()) }
    }

    pub fn keep(self, pending: Box<Pending<'static>>) -> Result<(), Box<Pending<'static>>> {
        // SAFETY: the connection is live while `self` is.
        if !unsafe { api().get_engine_specific(self.cookie) }.is_null() {
            return Err(pending);
        }

        let data = Box::into_raw(pending).cast();
        // SAFETY: the connection is live while `self` is.
        unsafe { api().store_engine_specific(self.cookie, data) };
        Ok(())
    }

    pub fn take_kept(self) -> Option<Pending<'static>> {
        // SAFETY: the connection is live while `self` is.
        let kept = unsafe { api().get_engine_specific(self.cookie) }.cast::<Pending<'static>>();

        if kept.is_null() {
            return None;
        }

        // SAFETY: the connection is live while `self` is.
        unsafe { api().store_engine_specific(self.cookie, ptr::null_mut()) };
        // SAFETY: only `keep` stores here, a leaked box, taken back once.
        Some(*unsafe { Box::from_raw(kept) })
    }

    /// # Safety
    ///
    /// The server is running `execute` for the connection; it waits only after `execute` returns.
    pub unsafe fn wait_for_io(self) -> IoWaiter {
        // SAFETY: as documented.
        unsafe { api().waitfor_io_complete(self.cookie) };
        IoWaiter(self.cookie)
    }

    /// # Safety
    ///
    /// The server is running `execute` for the connection; `data` lives until `cb` runs.
    pub unsafe fn on_io_complete(self, cb: IoCallback, data: *mut c_void) {
        // SAFETY: as documented.
        unsafe { api().on_io_complete(self.cookie, cb, data) };
    }
}

pub struct IoWaiter(*const c_void);

// SAFETY: its only use, the notify in `drop`, takes the connection's thread lock.
unsafe impl Send for IoWaiter {}

impl Drop for IoWaiter {
    fn drop(&mut self) {
        // SAFETY: the connection waits for this notify, so it is still alive.
        unsafe { api().notify_io_complete(self.0) };
    }
}
