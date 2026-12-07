mod cond;
mod parser;

use bson::RawDocument;
use cond::Cond;
use parser::Parser;

use crate::error::Error;

#[derive(Debug, PartialEq)]
pub struct Filter {
    first: Cond,
    rest: Vec<(Join, Cond)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Join {
    And,
    Or,
}

impl Filter {
    pub fn parse(src: &[u8]) -> Result<Self, Error> {
        let mut p = Parser { rest: src };
        let first = p.cond()?;
        let mut rest = Vec::new();

        while let Some(join) = p.join() {
            rest.push((join, p.cond()?));
        }

        p.skip_ws();
        if !p.rest.is_empty() {
            return Err(Error::BadValue);
        }

        Ok(Self { first, rest })
    }

    pub fn matches(&self, doc: &RawDocument) -> bool {
        let mut held = self.first.holds(doc);

        for (join, cond) in &self.rest {
            held = match join {
                Join::And => held && cond.holds(doc),
                Join::Or => held || cond.holds(doc),
            };
        }

        held
    }
}

#[cfg(test)]
mod tests {
    use super::cond::{Op, Value};
    use super::*;

    const DOC: &str = r#"{
        "cat": "tech", "ts": 1723248000, "score": -1.5, "ok": true, "nil": null, "sub": {"a": 1},
        "big": 9007199254740993
    }"#;

    fn parse(src: &str) -> Result<Filter, Error> {
        Filter::parse(src.as_bytes())
    }

    fn one(op: Op, value: Value) -> Result<Filter, Error> {
        let cond = Cond {
            field: "a".into(),
            op,
            value,
        };
        Ok(Filter {
            first: cond,
            rest: Vec::new(),
        })
    }

    fn on(src: &str, json: &str) -> bool {
        let doc = crate::data::meta::from_json(json.as_bytes()).unwrap();
        parse(src)
            .unwrap()
            .matches(RawDocument::from_bytes(&doc).unwrap())
    }

    #[test]
    fn each_operator_reads_with_or_without_spaces() {
        for (src, op) in [
            ("a=1", Op::Eq),
            ("a != 1", Op::Ne),
            ("a< 1", Op::Lt),
            ("a <=1", Op::Le),
            ("a > 1", Op::Gt),
            ("a>=1", Op::Ge),
        ] {
            assert_eq!(parse(src), one(op, Value::Int(1)), "{src}");
        }
    }

    #[test]
    fn a_value_takes_the_type_it_reads_as() {
        for (src, value) in [
            ("a = 5000000000", Value::Int(5_000_000_000)),
            ("a = -1.5", Value::Double(-1.5)),
            ("a = tech", Value::Str("tech".into())),
            ("a = 'a <= b'", Value::Str("a <= b".into())),
            (r#"a = "5""#, Value::Str("5".into())),
            ("a = true", Value::Bool(true)),
            ("a = 'true'", Value::Str("true".into())),
            ("a = null", Value::Null),
            ("a = nan", Value::Str("nan".into())),
        ] {
            assert_eq!(parse(src), one(Op::Eq, value), "{src}");
        }
    }

    #[test]
    fn a_malformed_filter_is_a_bad_value() {
        for src in [
            "",
            "   ",
            "a",
            "= 1",
            "a =",
            "a = 'x",
            "a = 1 b",
            "a = 1 and",
            "a = 1 or",
            "a ! 1",
        ] {
            assert_eq!(parse(src), Err(Error::BadValue), "{src:?}");
        }
        assert_eq!(Filter::parse(b"a = \xff"), Err(Error::BadValue));
    }

    #[test]
    fn and_and_or_take_no_precedence() {
        // (a=1 or b=2) and c=3
        let src = "a=1 or b=2 AND c=3";
        assert!(!on(src, r#"{"a": 1}"#));
        assert!(on(src, r#"{"a": 1, "c": 3}"#));
        assert!(on(src, r#"{"b": 2, "c": 3}"#));
        // (a=1 and b=2) or c=3
        let src = "a=1 and b=2 or c=3";
        assert!(on(src, r#"{"c": 3}"#));
        assert!(!on(src, r#"{"a": 1}"#));
    }

    #[test]
    fn a_field_is_any_whole_word_key() {
        assert!(on("android = 1", r#"{"android": 1}"#));
        assert!(on("a.b-c_d = 1", r#"{"a.b-c_d": 1}"#));
        assert!(on("가격 >= 100", r#"{"가격": 100}"#));
        assert!(on("a!b != 1", r#"{"a!b": 2}"#));
    }

    #[test]
    fn strings_and_numbers_compare_in_order() {
        assert!(on("cat = tech and cat < tg", DOC));
        assert!(!on("cat != tech", DOC));
        assert!(on("ts >= 1723248000 and ts < 1723248001", DOC));
        assert!(on("score <= -1.5 and score > -2", DOC));
        assert!(on("ts > 1.5", DOC));
    }

    #[test]
    fn integers_past_doubles_compare_exactly() {
        assert!(on("big = 9007199254740993", DOC));
        assert!(!on("big = 9007199254740992", DOC));
    }

    #[test]
    fn booleans_and_null_only_compare_for_equality() {
        assert!(on("ok = true and ok != false", DOC));
        assert!(!on("ok > false", DOC));
        assert!(on("nil = null", DOC));
        assert!(!on("nil >= null", DOC));
    }

    #[test]
    fn a_missing_field_fails_even_for_not_equal() {
        assert!(!on("nope = 1", DOC));
        assert!(!on("nope != 1", DOC));
        assert!(on("nope = 1 or cat = tech", DOC));
    }

    #[test]
    fn another_type_is_only_unequal() {
        assert!(!on("cat = 5", DOC));
        assert!(on("cat != 5", DOC));
        assert!(!on("ts = '1723248000'", DOC));
        assert!(on("sub != 1", DOC));
        assert!(!on("sub < 1", DOC));
    }
}
