use std::mem::MaybeUninit;
use std::ptr;

use super::{CRLF, Engine, Result, engine};
use crate::error::Error;
use crate::memcached::ffi::{eitem, eitem_info};

pub struct Elem {
    engine: &'static Engine,
    elem: *mut eitem,
    info: eitem_info,
}

impl Elem {
    /// # Safety
    ///
    /// A non-null `elem_ptr` is an element with a reference held for as long as the `Elem` lives.
    pub unsafe fn new(elem_ptr: usize) -> Result<Self> {
        let engine = engine()?;

        let elem: *mut eitem = ptr::with_exposed_provenance_mut(elem_ptr);
        let mut info = eitem_info::default();

        if !elem.is_null() {
            // SAFETY: no connection; the caller holds a reference to the element.
            unsafe { engine.get_elem_info(ptr::null(), elem, &mut info) };
        } else {
            Err(Error::Internal)?;
        }

        Ok(Self { engine, elem, info })
    }

    pub fn field(&self) -> Option<&[u8]> {
        let info = &self.info;

        if info.score.is_null() {
            return None;
        }

        // SAFETY: `nscore` bytes, kept alive by the element's reference.
        let field = unsafe { std::slice::from_raw_parts(info.score, usize::from(info.nscore)) };

        Some(field)
    }

    pub fn value(&self) -> Option<&[u8]> {
        let info = &self.info;

        if info.value.is_null() || info.naddnl != 0 {
            return None;
        }

        // SAFETY: `nbytes` bytes, kept alive by the element's reference.
        let value =
            unsafe { std::slice::from_raw_parts(info.value.cast::<u8>(), info.nbytes as usize) };

        Some(value.strip_suffix(CRLF).unwrap_or(value))
    }

    /// # Safety
    ///
    /// No other thread may access the element while the slice lives.
    pub unsafe fn value_mut(&mut self) -> Option<&mut [MaybeUninit<u8>]> {
        let info = &self.info;

        if info.value.is_null() || info.naddnl != 0 {
            return None;
        }

        let len = (info.nbytes as usize).checked_sub(CRLF.len())?;

        // SAFETY: `len` bytes, kept alive by the element's reference; the caller ensures exclusive
        // access.
        Some(unsafe {
            std::slice::from_raw_parts_mut(info.value.cast::<MaybeUninit<u8>>().cast_mut(), len)
        })
    }

    pub fn release(self) {
        // SAFETY: no connection; our reference, given back once by consuming `self`.
        unsafe { self.engine.map_elem_release(ptr::null(), self.elem) };
    }
}
