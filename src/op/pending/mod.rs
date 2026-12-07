mod segments;

pub use self::segments::Segments;
use crate::error::Error;
use crate::memcached::server::Tokens;

pub struct Pending<'a> {
    pub tokens: Tokens<'a>,
    pub segments: Segments,
}

impl<'a> Pending<'a> {
    pub fn new(tokens: Tokens<'a>) -> Result<Option<Self>, Error> {
        let [first_len, second_len] = segment_lens(tokens.words());

        if first_len.is_none() && second_len.is_none() {
            return Ok(None);
        }

        let segments = Segments::new(first_len, second_len)?;

        Ok(Some(Self { tokens, segments }))
    }
}

fn segment_lens(words: &[&str]) -> [Option<usize>; 2] {
    let number = |word: &str| word.parse().ok();
    let after = |key, options: &[&str]| {
        let at = options.iter().position(|&word| word == key)?;
        number(options.get(at + 1)?)
    };

    match words {
        ["vop", "upsert", _, _, vector, options @ ..] => [number(vector), after("meta", options)],
        ["vop", "setmeta", _, _, meta] => [None, number(meta)],
        ["vop", "search", _, "vkey", _, _, options @ ..] => [None, after("filter", options)],
        ["vop", "search", _, "vector", vector, _, options @ ..] => {
            [number(vector), after("filter", options)]
        }
        _ => [None, None],
    }
}

#[cfg(test)]
mod tests {
    use super::segments::MAX_BODY_BYTES;
    use super::*;

    fn body_len(line: &str) -> Result<Option<usize>, Error> {
        crate::tests::with_tokens(line, |tokens| {
            Pending::new(tokens?).map(|p| p.map(|p| p.segments.body.len()))
        })
    }

    #[test]
    fn each_segment_counts_with_its_crlf() {
        assert_eq!(body_len("vop setmeta idx k1 5"), Ok(Some(7)));
        assert_eq!(body_len("vop upsert idx k1 8 meta 3"), Ok(Some(15)));
        assert_eq!(body_len("vop upsert idx k1 8 str"), Ok(Some(10)));
        assert_eq!(body_len("vop search idx vector 8 5 filter 4"), Ok(Some(16)));
        assert_eq!(body_len("vop search idx vkey k1 5 filter 4"), Ok(Some(6)));
        assert_eq!(body_len("vop search idx vkey k1 5"), Ok(None));
        assert_eq!(body_len("vop drop idx"), Ok(None));
    }

    #[test]
    fn a_body_over_the_limit_is_refused() {
        let line = format!("vop setmeta idx k1 {}", MAX_BODY_BYTES - 1);
        assert_eq!(body_len(&line), Err(Error::TooLargeValue));
        let line = format!("vop setmeta idx k1 {}", MAX_BODY_BYTES - 2);
        assert_eq!(body_len(&line), Ok(Some(MAX_BODY_BYTES)));
    }
}
