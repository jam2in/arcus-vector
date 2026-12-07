mod data;
mod error;
mod event;
mod index;
mod memcached;
mod op;
mod pool;

use std::cell::Cell;
use std::os::raw::{c_char, c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use crate::error::Error;
use crate::memcached::ffi::{
    AUTHZ_NONE, EXTENSION_ASCII_PROTOCOL_DESCRIPTOR, EXTENSION_ERROR_CODE,
    EXTENSION_ERROR_CODE_EXTENSION_FATAL, EXTENSION_ERROR_CODE_EXTENSION_SUCCESS, GET_SERVER_API,
    token_t,
};
use crate::memcached::server::{Connection, ResponseHandler, Tokens};
use crate::op::{Pending, Reply, Request, Segments};

pub(crate) fn guard<T>(on_panic: impl FnOnce() -> T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| on_panic())
}

#[unsafe(no_mangle)]
#[expect(
    clippy::print_stderr,
    reason = "the server's logger is reachable only once its API passes the check"
)]
pub extern "C" fn memcached_extensions_initialize(
    _config: *const c_char,
    get_server_api: GET_SERVER_API,
) -> EXTENSION_ERROR_CODE {
    guard(
        || EXTENSION_ERROR_CODE_EXTENSION_FATAL,
        || match initialize(get_server_api) {
            Ok(()) => EXTENSION_ERROR_CODE_EXTENSION_SUCCESS,
            Err(why) => {
                eprintln!("arcus-vector: {why}");
                EXTENSION_ERROR_CODE_EXTENSION_FATAL
            }
        },
    )
}

fn initialize(get_server_api: GET_SERVER_API) -> Result<(), &'static str> {
    let get_server_api = get_server_api.ok_or("the server passed no get_server_api")?;

    memcached::server::set(get_server_api)?;
    event::install();

    // SAFETY: `DESCRIPTOR` is static and only the core touches it from here on (it writes `next`).
    if !unsafe { memcached::server::api().register_ascii(&raw mut DESCRIPTOR) } {
        return Err("the server refused the ASCII protocol extension");
    }

    if !pool::start() {
        return Err("the lane threads could not start");
    }

    Ok(())
}

const COMMAND: &str = "vop";

thread_local! {
    static CLOSE: Cell<bool> = const { Cell::new(false) };
}

fn close() -> bool {
    CLOSE.set(true);
    true
}

static mut DESCRIPTOR: EXTENSION_ASCII_PROTOCOL_DESCRIPTOR = EXTENSION_ASCII_PROTOCOL_DESCRIPTOR {
    get_name: Some(get_name),
    get_auth_flag: Some(get_auth_flag),
    accept: Some(accept),
    execute: Some(execute),
    abort: Some(abort),
    cookie: ptr::null(),
    next: ptr::null_mut(),
};

extern "C" fn get_name(_cmd_cookie: *const c_void) -> *const c_char {
    c"arcus_vector".as_ptr()
}

extern "C" fn get_auth_flag() -> u16 {
    AUTHZ_NONE as u16
}

/// # Safety
///
/// `argv`/`argc` must meet [`Tokens::new`]'s contract until `execute` runs after the body, `cookie`
/// must be the live connection, and `ndata`/`ptr` must be writable.
unsafe extern "C" fn accept(
    _cmd_cookie: *const c_void,
    cookie: *mut c_void,
    argc: c_int,
    argv: *mut token_t,
    ndata: *mut usize,
    ptr: *mut *mut c_char,
) -> bool {
    CLOSE.set(false);
    guard(close, || {
        // SAFETY: the caller guarantees `Tokens::new`'s contract until the body is read; the core
        // reads it into our buffer, leaving the line in its own.
        let Ok(tokens) = (unsafe { Tokens::<'static>::new(argv, argc) }) else {
            return false;
        };

        if tokens.words().first() != Some(&COMMAND) {
            return false;
        }

        let mut pending = match Pending::new(tokens) {
            Ok(Some(pending)) => pending,
            Ok(None) => return true,
            Err(_) => return close(),
        };

        // SAFETY: the server is running `accept` for `cookie`.
        let Ok(conn) = (unsafe { Connection::new(cookie, None) }) else {
            return close();
        };

        // The buffer stays put as `pending` moves onto `conn`, until it is taken back.
        let (len, buffer) = (
            pending.segments.body.len(),
            pending.segments.body.as_mut_ptr().cast(),
        );
        if conn.keep(Box::new(pending)).is_err() {
            return close();
        }

        // SAFETY: the caller guarantees both are writable.
        unsafe {
            *ndata = len;
            *ptr = buffer;
        }
        true
    })
}

/// # Safety
///
/// `argv`/`argc` must meet [`Tokens::new`]'s contract; `response_handler` must accept `cookie`.
unsafe extern "C" fn execute(
    _cmd_cookie: *const c_void,
    cookie: *const c_void,
    argc: c_int,
    argv: *mut token_t,
    response_handler: ResponseHandler,
) -> bool {
    guard(
        || false,
        || {
            if CLOSE.replace(false) {
                return false;
            }

            // SAFETY: the server is running `execute` for `cookie`, with `response_handler`.
            let Ok(conn) = (unsafe { Connection::new(cookie, response_handler) }) else {
                return false;
            };

            let request = if argc == 0 {
                // The core has read the body `accept` asked for.
                match conn.take_kept() {
                    Some(mut pending) => Request::parse(&mut pending.tokens, &pending.segments),
                    None => Err(Error::Internal),
                }
            } else {
                // SAFETY: the caller guarantees `Tokens::new`'s contract.
                let tokens = unsafe { Tokens::new(argv, argc) };
                tokens.and_then(|mut tokens| Request::parse(&mut tokens, &Segments::default()))
            };

            match request.and_then(|request| request.execute(conn)) {
                Ok(Reply::Now(reply)) => conn.respond(&reply),
                Ok(Reply::Later) => true,
                Err(e) => conn.respond(e.reply()),
            }
        },
    )
}

/// # Safety
///
/// `cookie` must be a live connection whose body the core stopped reading.
unsafe extern "C" fn abort(_cmd_cookie: *const c_void, cookie: *const c_void) {
    guard(
        || (),
        || {
            // SAFETY: the server is running `abort` for `cookie`.
            if let Ok(conn) = unsafe { Connection::new(cookie, None) } {
                drop(conn.take_kept());
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_turns_a_panic_into_the_fallback() {
        assert_eq!(guard(|| 0, || 1), 1);
        assert_eq!(guard(|| 0, || panic!("in a callback")), 0);
    }

    /// The returned buffer owns the bytes the tokens point into, so it must outlive them.
    pub fn tokenize(line: &str) -> (Vec<u8>, Vec<token_t>) {
        let mut buf = line.as_bytes().to_vec();
        let mut spans = Vec::new();
        let mut start = 0;
        for (i, byte) in buf.iter_mut().enumerate() {
            if *byte == b' ' {
                if start != i {
                    spans.push((start, i - start));
                }
                *byte = 0;
                start = i + 1;
            }
        }
        if start != buf.len() {
            spans.push((start, buf.len() - start));
        }
        let base = buf.as_mut_ptr();
        let tokens = spans
            .into_iter()
            .map(|(off, len)| token_t {
                // SAFETY: every span starts inside `buf`, so `base.add(off)` stays in bounds.
                value: unsafe { base.add(off) }.cast(),
                length: len,
            })
            .collect();
        (buf, tokens)
    }

    /// Runs `f` on `line`'s tokens, made as the core makes them.
    pub fn with_tokens<R>(line: &str, f: impl FnOnce(Result<Tokens<'_>, Error>) -> R) -> R {
        let (_buf, raw) = tokenize(line);
        // SAFETY: `raw` points into `_buf`, which outlives the call.
        f(unsafe { Tokens::new(raw.as_ptr(), raw.len() as c_int) })
    }

    fn token(text: &str) -> token_t {
        token_t {
            value: text.as_ptr().cast_mut().cast(),
            length: text.len(),
        }
    }

    fn accepts(line: &[&str]) -> bool {
        let mut tokens: Vec<token_t> = line.iter().map(|t| token(t)).collect();
        // SAFETY: `tokens` point into `line`, which outlives the call.
        unsafe {
            accept(
                ptr::null(),
                ptr::null_mut(),
                line.len() as c_int,
                tokens.as_mut_ptr(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        }
    }

    #[test]
    fn a_panicked_accept_closes_the_connection() {
        CLOSE.set(true);
        let mut reply: Vec<u8> = Vec::new();
        let mut tokens = vec![token("vop")];
        // SAFETY: `record` gets the unshared `reply` back as its cookie.
        let ok = unsafe {
            execute(
                ptr::null(),
                (&raw mut reply).cast(),
                1,
                tokens.as_mut_ptr(),
                Some(record),
            )
        };
        assert!(!ok);
        assert!(reply.is_empty());
        assert!(!CLOSE.get());
    }

    #[test]
    fn accept_clears_a_flag_left_behind() {
        CLOSE.set(true);
        assert!(!accepts(&["get", "key"]));
        assert!(!CLOSE.get());
    }

    #[test]
    fn accepts_only_vop_lines() {
        assert!(accepts(&["vop", "create", "idx", "2", "0"]));
        assert!(!accepts(&["get", "key"]));
        assert!(!accepts(&["vopx"]));
        assert!(!accepts(&[]));
    }

    /// # Safety
    ///
    /// `cookie` must be an unshared `Vec<u8>`, and `dta` must hold `nbytes` bytes.
    unsafe extern "C" fn record(cookie: *const c_void, nbytes: c_int, dta: *const c_char) -> bool {
        // SAFETY: the caller guarantees both, per `# Safety`.
        let (reply, bytes) = unsafe {
            (
                &mut *cookie.cast_mut().cast::<Vec<u8>>(),
                std::slice::from_raw_parts(dta.cast::<u8>(), nbytes as usize),
            )
        };
        reply.extend_from_slice(bytes);
        true
    }

    fn reply_to(line: &str) -> String {
        let mut reply: Vec<u8> = Vec::new();
        let (_buf, mut tokens) = tokenize(line);
        // SAFETY: `tokens` point into `_buf`, and `record` gets the unshared `reply` back.
        let ok = unsafe {
            execute(
                ptr::null(),
                (&raw mut reply).cast(),
                tokens.len() as c_int,
                tokens.as_mut_ptr(),
                Some(record),
            )
        };
        assert!(ok);
        String::from_utf8(reply).unwrap()
    }

    #[test]
    fn malformed_lines_get_the_reason() {
        assert_eq!(
            reply_to("vop create idx"),
            "CLIENT_ERROR bad command line format\r\n"
        );
        assert_eq!(
            reply_to("vop list"),
            "CLIENT_ERROR bad command line format\r\n"
        );
    }
}
