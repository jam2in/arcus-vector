use std::os::raw::{c_int, c_void};
use std::ptr;

use super::{Connection, api};
use crate::memcached::ffi::{
    EXTENSION_LOG_LEVEL, EXTENSION_LOG_LEVEL_EXTENSION_LOG_DEBUG as DEBUG,
    EXTENSION_LOG_LEVEL_EXTENSION_LOG_DETAIL as DETAIL,
    EXTENSION_LOG_LEVEL_EXTENSION_LOG_INFO as INFO,
    EXTENSION_LOG_LEVEL_EXTENSION_LOG_WARNING as WARNING,
};

pub const fn on(conn: Connection) -> Logger {
    Logger {
        cookie: conn.cookie(),
    }
}

#[derive(Clone, Copy)]
pub struct Logger {
    cookie: *const c_void,
}

macro_rules! levels {
    ($($name:ident = $level:ident),*) => {
        $(pub fn $name(message: &str) {
            write($level, ptr::null(), message);
        })*

        impl Logger {
            $(pub fn $name(self, message: &str) {
                write($level, self.cookie, message);
            })*
        }
    };
}

levels!(detail = DETAIL, debug = DEBUG, info = INFO, warn = WARNING);

fn write(level: EXTENSION_LOG_LEVEL, cookie: *const c_void, message: &str) {
    let Some(log) = api().logger().and_then(|logger| logger.log) else {
        return;
    };
    let len = c_int::try_from(message.len()).unwrap_or(c_int::MAX);
    // SAFETY: `%.*s` takes a length and at most that many bytes; the cookie is a live connection or
    // null, which names none.
    unsafe { log(level, cookie, c"%.*s\n".as_ptr(), len, message.as_ptr()) };
}
