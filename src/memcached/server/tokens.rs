use std::os::raw::c_int;
use std::str::FromStr;

use crate::error::Error;
use crate::memcached::ffi::token_t;

pub struct Tokens<'a> {
    words: Vec<&'a str>,
    at: usize,
}

impl<'a> Tokens<'a> {
    /// # Safety
    ///
    /// `argv` must point to `argc` tokens with `length` readable bytes, for `'a`.
    pub unsafe fn new(argv: *const token_t, argc: c_int) -> Result<Self, Error> {
        if argc <= 0 || argv.is_null() {
            return Err(Error::Internal);
        }

        let len = argc as usize;
        // SAFETY: `len > 0` and `argv` is non-null, so it points to `len` tokens valid for `'a`.
        let tokens = unsafe { std::slice::from_raw_parts(argv, len) };
        let mut words = Vec::with_capacity(len);

        for token in tokens {
            if token.value.is_null() || token.length == 0 {
                words.push("");
                continue;
            }
            // SAFETY: the caller guarantees a non-null `value` has `length` bytes for `'a`.
            let bytes =
                unsafe { std::slice::from_raw_parts(token.value.cast::<u8>(), token.length) };
            words.push(str::from_utf8(bytes).map_err(|_| Error::BadCommandLine)?);
        }

        Ok(Self { words, at: 0 })
    }

    pub fn words(&self) -> &[&'a str] {
        &self.words
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.at >= self.words.len()
    }

    pub(crate) fn peek(&self) -> Option<&'a str> {
        self.words.get(self.at).copied()
    }

    pub(crate) fn next(&mut self) -> Result<&'a str, Error> {
        let word = self.peek().ok_or(Error::BadCommandLine)?;
        self.at += 1;
        Ok(word)
    }

    pub(crate) fn optional_number<T: FromStr>(&mut self) -> Option<T> {
        let n = self.peek()?.parse().ok()?;
        self.at += 1;
        Some(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_that_is_not_utf8_makes_a_bad_line() {
        let token = |bytes: &[u8]| token_t {
            value: bytes.as_ptr().cast_mut().cast(),
            length: bytes.len(),
        };
        let raw = [token(b"vop"), token(b"drop"), token(&[0xff])];
        // SAFETY: `raw` points into byte literals, which live for the whole program.
        let tokens = unsafe { Tokens::new(raw.as_ptr(), raw.len() as c_int) };
        assert!(matches!(tokens, Err(Error::BadCommandLine)));
    }
}
