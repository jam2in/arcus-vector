use std::os::raw::{c_char, c_int, c_void};

use crate::memcached::ffi::{
    AIO_CALLBACK, ENGINE_ERROR_CODE, ENGINE_EVENT_TYPE, ENGINE_HANDLE, EVENT_CALLBACK, EXTENSION_LOGGER_DESCRIPTOR,
    SERVER_HANDLE_V1, extension_type_t, rel_time_t, time_t,
};

pub type GetServerApi = unsafe extern "C" fn() -> *mut SERVER_HANDLE_V1;
pub type ServerVersion = unsafe extern "C" fn() -> *const c_char;
pub type GetLogger = unsafe extern "C" fn() -> *mut EXTENSION_LOGGER_DESCRIPTOR;
pub type WaitforIoComplete = unsafe extern "C" fn(Cookie);
pub type NotifyIoComplete = unsafe extern "C" fn(Cookie, ENGINE_ERROR_CODE);
pub type OnIoComplete = unsafe extern "C" fn(Cookie, AIO_CALLBACK, *mut c_void);
pub type Realtime = unsafe extern "C" fn(time_t) -> rel_time_t;
pub type StoreEngineSpecific = unsafe extern "C" fn(Cookie, *mut c_void);
pub type GetEngineSpecific = unsafe extern "C" fn(Cookie) -> *mut c_void;
pub type RegisterExtension = unsafe extern "C" fn(extension_type_t, *mut c_void) -> bool;
pub type RegisterCallback = unsafe extern "C" fn(*mut ENGINE_HANDLE, ENGINE_EVENT_TYPE, EVENT_CALLBACK, *const c_void);

pub type EventCallback = unsafe extern "C" fn(Cookie, ENGINE_EVENT_TYPE, *const c_void, *const c_void);
pub type ResponseHandler = Option<unsafe extern "C" fn(Cookie, c_int, *const c_char) -> bool>;
pub type IoCallback = unsafe extern "C" fn(Cookie, *mut c_void, ResponseHandler) -> bool;

type Cookie = *const c_void;
