use std::ops::RangeInclusive;
use std::str::FromStr;

use crate::error::Error;
use crate::memcached::ffi::MAX_FIELD_LENG;

pub(crate) const MAX_VKEY_LENGTH: usize = MAX_FIELD_LENG as usize - 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Bin,
    Str,
}

impl Format {
    pub(crate) fn parse(s: &str) -> Option<Self> {
        match s {
            "bin" => Some(Self::Bin),
            "str" => Some(Self::Str),
            _ => None,
        }
    }

    pub(crate) fn decode(self, bytes: &[u8]) -> Option<Vec<f32>> {
        match self {
            Self::Bin => {
                let (words, rest) = bytes.as_chunks();
                rest.is_empty()
                    .then(|| words.iter().map(|&w| f32::from_le_bytes(w)).collect())
            }
            Self::Str => bytes
                .split(|&b| b == b' ')
                .filter(|w| !w.is_empty())
                .map(|w| str::from_utf8(w).ok()?.parse().ok())
                .collect(),
        }
    }
}

pub(crate) fn parse_number<T: FromStr>(word: &str) -> Result<T, Error> {
    word.parse().map_err(|_| Error::BadCommandLine)
}

pub(crate) fn parse_name(word: &str, max: usize) -> Result<String, Error> {
    if word.len() > max {
        return Err(Error::BadCommandLine);
    }
    Ok(word.to_owned())
}

pub(crate) fn in_range<T: PartialOrd>(n: T, range: &RangeInclusive<T>) -> Result<T, Error> {
    if range.contains(&n) {
        Ok(n)
    } else {
        Err(Error::BadCommandLine)
    }
}
