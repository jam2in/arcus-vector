#[rustfmt::skip]
mod alias;

mod call;
mod connection;
#[expect(dead_code, reason = "levels without a caller yet")]
pub mod log;
mod tokens;

use std::ffi::CStr;
use std::sync::OnceLock;

use super::ffi::{SERVER_HANDLE_V1, VERSION};
pub use alias::{GetServerApi, ResponseHandler};
pub use connection::{Connection, IoWaiter};
pub use tokens::Tokens;

pub struct Api {
    get_server_api: GetServerApi,
    get_logger: alias::GetLogger,
    waitfor_io_complete: alias::WaitforIoComplete,
    notify_io_complete: alias::NotifyIoComplete,
    on_io_complete: alias::OnIoComplete,
    realtime: alias::Realtime,
    store_engine_specific: alias::StoreEngineSpecific,
    get_engine_specific: alias::GetEngineSpecific,
    register_extension: alias::RegisterExtension,
    register_callback: alias::RegisterCallback,
}

static API: OnceLock<Api> = OnceLock::new();

pub fn set(get_server_api: GetServerApi) -> Result<(), &'static str> {
    // SAFETY: returns the server's static handle.
    let server = unsafe { get_server_api().as_ref() }.ok_or("the server has no server API")?;
    // A second `-X` of this library fails here, before its descriptor is registered twice.
    API.set(Api::new(server, get_server_api)?)
        .map_err(|_| "already loaded")
}

impl Api {
    fn new(server: &SERVER_HANDLE_V1, get_server_api: GetServerApi) -> Result<Self, &'static str> {
        // SAFETY: a non-null table of the server handle is its static API.
        let (core, log, extension, callback) = unsafe {
            (
                server.core.as_ref().ok_or("the server has no core API")?,
                server.log.as_ref().ok_or("the server has no log API")?,
                server
                    .extension
                    .as_ref()
                    .ok_or("the server has no extension API")?,
                server
                    .callback
                    .as_ref()
                    .ok_or("the server has no callback API")?,
            )
        };

        let server_version = core
            .server_version
            .ok_or("the server lacks server_version")?;

        if !check_version(server_version) {
            return Err("the server is not the arcus-memcached version arcus-vector was built for");
        }

        Ok(Self {
            get_server_api,
            get_logger: log.get_logger.ok_or("the server lacks get_logger")?,
            waitfor_io_complete: core
                .waitfor_io_complete
                .ok_or("the server lacks waitfor_io_complete")?,
            notify_io_complete: core
                .notify_io_complete
                .ok_or("the server lacks notify_io_complete")?,
            on_io_complete: core
                .on_io_complete
                .ok_or("the server lacks on_io_complete")?,
            realtime: core.realtime.ok_or("the server lacks realtime")?,
            store_engine_specific: core
                .store_engine_specific
                .ok_or("the server lacks store_engine_specific")?,
            get_engine_specific: core
                .get_engine_specific
                .ok_or("the server lacks get_engine_specific")?,
            register_extension: extension
                .register_extension
                .ok_or("the server lacks register_extension")?,
            register_callback: callback
                .register_callback
                .ok_or("the server lacks register_callback")?,
        })
    }
}

fn check_version(server_version: alias::ServerVersion) -> bool {
    // SAFETY: returns the server's static version string.
    let running = unsafe { server_version() };

    // SAFETY: a non-null version is NUL-terminated and static.
    !running.is_null() && unsafe { CStr::from_ptr(running) }.to_bytes_with_nul() == VERSION
}

#[expect(
    clippy::expect_used,
    reason = "`set` checks the API at load, before any command"
)]
pub fn api() -> &'static Api {
    API.get().expect("the API is checked at load")
}
