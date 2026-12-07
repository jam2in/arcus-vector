use super::Join;
use super::cond::{Cond, Op, Value};
use crate::error::Error;

pub(super) struct Parser<'a> {
    pub(super) rest: &'a [u8],
}

impl Parser<'_> {
    pub(super) fn cond(&mut self) -> Result<Cond, Error> {
        self.skip_ws();

        let (at, op, len) = self.find_op().ok_or(Error::BadValue)?;
        let field = Self::text(self.rest[..at].trim_ascii_end())?;

        if field.is_empty() {
            return Err(Error::BadValue);
        }

        self.rest = &self.rest[at + len..];

        self.skip_ws();

        let value = self.value()?;

        Ok(Cond { field, op, value })
    }

    pub(super) fn join(&mut self) -> Option<Join> {
        if self.keyword(b"and") {
            return Some(Join::And);
        }

        if self.keyword(b"or") {
            return Some(Join::Or);
        }

        None
    }

    pub(super) fn skip_ws(&mut self) {
        self.take_while(|b| b.is_ascii_whitespace());
    }

    fn find_op(&self) -> Option<(usize, Op, usize)> {
        for at in 0..self.rest.len() {
            let (op, len) = match &self.rest[at..] {
                [b'!', b'=', ..] => (Op::Ne, 2),
                [b'<', b'=', ..] => (Op::Le, 2),
                [b'>', b'=', ..] => (Op::Ge, 2),
                [b'=', ..] => (Op::Eq, 1),
                [b'<', ..] => (Op::Lt, 1),
                [b'>', ..] => (Op::Gt, 1),
                _ => continue,
            };
            return Some((at, op, len));
        }
        None
    }

    fn value(&mut self) -> Result<Value, Error> {
        if let [quote @ (b'\'' | b'"'), rest @ ..] = self.rest {
            let end = rest
                .iter()
                .position(|b| b == quote)
                .ok_or(Error::BadValue)?;

            self.rest = &rest[end + 1..];
            return Self::text(&rest[..end]).map(Value::Str);
        }

        let word = Self::text(self.take_while(|b| !b.is_ascii_whitespace()))?;
        match word.as_str() {
            "" => return Err(Error::BadValue),
            "true" => return Ok(Value::Bool(true)),
            "false" => return Ok(Value::Bool(false)),
            "null" => return Ok(Value::Null),
            _ => {}
        }

        if let Ok(n) = word.parse() {
            return Ok(Value::Int(n));
        }

        match word.parse::<f64>() {
            Ok(x) if x.is_finite() => Ok(Value::Double(x)),
            _ => Ok(Value::Str(word)),
        }
    }

    fn keyword(&mut self, word: &[u8]) -> bool {
        self.skip_ws();

        let Some((head, tail)) = self.rest.split_at_checked(word.len()) else {
            return false;
        };

        if !head.eq_ignore_ascii_case(word) {
            return false;
        }

        if tail.first().is_some_and(|b| !b.is_ascii_whitespace()) {
            return false;
        }

        self.rest = tail;

        true
    }

    fn take_while(&mut self, keep: impl Fn(u8) -> bool) -> &[u8] {
        let n = self.rest.iter().take_while(|&&b| keep(b)).count();
        let (taken, rest) = self.rest.split_at(n);

        self.rest = rest;

        taken
    }

    fn text(bytes: &[u8]) -> Result<String, Error> {
        str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| Error::BadValue)
    }
}
