use std::os::raw::c_void;
use std::ptr;

use super::Api;
use super::alias::{EventCallback, IoCallback};
use crate::memcached::ffi::{
    ENGINE_ERROR_CODE_ENGINE_SUCCESS, ENGINE_EVENT_TYPE, EXTENSION_ASCII_PROTOCOL_DESCRIPTOR,
    EXTENSION_LOGGER_DESCRIPTOR, engine_interface_v1, extension_type_t_EXTENSION_ASCII_PROTOCOL,
    time_t,
};

type Cookie = *const c_void;

impl Api {
    pub fn engine(&self) -> Option<&'static engine_interface_v1> {
        // SAFETY: returns the server's static handle.
        let server = unsafe { (self.get_server_api)().as_ref() }?;

        // SAFETY: a non-null engine is the loaded engine's interface, alive for the process.
        unsafe { server.engine.cast::<engine_interface_v1>().as_ref() }
    }

    pub(super) fn logger(&self) -> Option<&'static EXTENSION_LOGGER_DESCRIPTOR> {
        // SAFETY: returns the server's static logger.
        unsafe { (self.get_logger)().as_ref() }
    }

    /// `exptime` as the engine keeps it: a small value is seconds from now.
    pub fn realtime(&self, exptime: u32) -> u32 {
        // SAFETY: only reads the server's clock.
        unsafe { (self.realtime)(time_t::from(exptime)) }
    }

    /// # Safety
    ///
    /// `cookie` is running `execute`.
    pub(super) unsafe fn waitfor_io_complete(&self, cookie: Cookie) {
        // SAFETY: as documented.
        unsafe { (self.waitfor_io_complete)(cookie) };
    }

    /// # Safety
    ///
    /// `cookie` is waiting for this notify.
    pub(super) unsafe fn notify_io_complete(&self, cookie: Cookie) {
        // SAFETY: as documented.
        unsafe { (self.notify_io_complete)(cookie, ENGINE_ERROR_CODE_ENGINE_SUCCESS) };
    }

    /// # Safety
    ///
    /// `cookie` is running `execute`; `data` lives until `cb` runs.
    pub(super) unsafe fn on_io_complete(&self, cookie: Cookie, cb: IoCallback, data: *mut c_void) {
        // SAFETY: as documented.
        unsafe { (self.on_io_complete)(cookie, Some(cb), data) };
    }

    /// # Safety
    ///
    /// `cookie` is a live connection.
    pub(super) unsafe fn store_engine_specific(&self, cookie: Cookie, data: *mut c_void) {
        // SAFETY: as documented.
        unsafe { (self.store_engine_specific)(cookie, data) };
    }

    /// # Safety
    ///
    /// `cookie` is a live connection.
    pub(super) unsafe fn get_engine_specific(&self, cookie: Cookie) -> *mut c_void {
        // SAFETY: as documented.
        unsafe { (self.get_engine_specific)(cookie) }
    }

    /// # Safety
    ///
    /// `descriptor` stays valid while registered; the server links it through `next`.
    pub unsafe fn register_ascii(
        &self,
        descriptor: *mut EXTENSION_ASCII_PROTOCOL_DESCRIPTOR,
    ) -> bool {
        let kind = extension_type_t_EXTENSION_ASCII_PROTOCOL;
        // SAFETY: as documented.
        unsafe { (self.register_extension)(kind, descriptor.cast()) }
    }

    /// # Safety
    ///
    /// `cb` takes what the server passes with a `type_` event.
    pub unsafe fn register_callback(&self, type_: ENGINE_EVENT_TYPE, cb: EventCallback) {
        let (engine, cb_data) = (ptr::null_mut(), ptr::null());
        // SAFETY: as documented; the server ignores the engine and keeps no data of ours.
        unsafe { (self.register_callback)(engine, type_, Some(cb), cb_data) };
    }
}
