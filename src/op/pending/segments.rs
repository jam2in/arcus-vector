use crate::error::Error;

pub const MAX_BODY_BYTES: usize = 1 << 20;

#[derive(Default)]
pub struct Segments {
    pub body: Vec<u8>,
    first_len: Option<usize>,
    second_len: Option<usize>,
}

impl Segments {
    pub(super) fn new(first_len: Option<usize>, second_len: Option<usize>) -> Result<Self, Error> {
        let mut len: usize = 0;

        for n in [first_len, second_len].into_iter().flatten() {
            len = len.saturating_add(n).saturating_add(2);
        }

        if len > MAX_BODY_BYTES {
            return Err(Error::TooLargeValue);
        }

        let mut body = Vec::new();
        body.try_reserve_exact(len)
            .map_err(|_| Error::OutOfMemory)?;
        body.resize(len, 0);

        Ok(Self {
            body,
            first_len,
            second_len,
        })
    }

    pub fn first(&self) -> Result<&[u8], Error> {
        self.first_len.map_or(Ok(&[]), |len| self.segment(0, len))
    }

    pub fn second(&self) -> Result<Option<&[u8]>, Error> {
        let at = self.first_len.map_or(0, |n| n + 2);
        self.second_len.map(|len| self.segment(at, len)).transpose()
    }

    fn segment(&self, at: usize, len: usize) -> Result<&[u8], Error> {
        let segment = self.body.get(at..at + len + 2).ok_or(Error::BadDataChunk)?;
        segment.strip_suffix(b"\r\n").ok_or(Error::BadDataChunk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_segment_is_cut_without_its_crlf() {
        let mut segments = Segments::new(Some(3), Some(2)).unwrap();
        segments.body.copy_from_slice(b"abc\r\nde\r\n");
        assert_eq!(segments.first(), Ok(&b"abc"[..]));
        assert_eq!(segments.second(), Ok(Some(&b"de"[..])));
        segments.body.copy_from_slice(b"abcd\nde\r\n");
        assert_eq!(segments.first(), Err(Error::BadDataChunk));
        assert_eq!(Segments::default().first(), Ok(&b""[..]));
        assert_eq!(Segments::default().second(), Ok(None));
    }
}
