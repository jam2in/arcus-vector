use std::cmp::Ordering;

use bson::{RawBsonRef, RawDocument};

#[derive(Debug, PartialEq)]
pub(super) struct Cond {
    pub(super) field: String,
    pub(super) op: Op,
    pub(super) value: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Debug, PartialEq)]
pub(super) enum Value {
    Int(i64),
    Double(f64),
    Str(String),
    Bool(bool),
    Null,
}

impl Cond {
    pub(super) fn holds(&self, doc: &RawDocument) -> bool {
        let Ok(Some(found)) = doc.get(&self.field) else {
            return false;
        };

        let equality = matches!(self.op, Op::Eq | Op::Ne);
        let order = match (found, &self.value) {
            (RawBsonRef::String(a), Value::Str(b)) => Some(a.cmp(b.as_str())),
            (RawBsonRef::Boolean(a), Value::Bool(b)) if equality => Some(a.cmp(b)),
            (RawBsonRef::Null, Value::Null) if equality => Some(Ordering::Equal),
            (RawBsonRef::Int32(a), Value::Int(b)) => Some(i64::from(a).cmp(b)),
            (RawBsonRef::Int64(a), Value::Int(b)) => Some(a.cmp(b)),
            (RawBsonRef::Int32(a), Value::Double(b)) => f64::from(a).partial_cmp(b),
            (RawBsonRef::Int64(a), Value::Double(b)) => (a as f64).partial_cmp(b),
            (RawBsonRef::Double(a), Value::Int(b)) => a.partial_cmp(&(*b as f64)),
            (RawBsonRef::Double(a), Value::Double(b)) => a.partial_cmp(b),
            _ => None,
        };

        match order {
            Some(order) => self.op.holds(order),
            None => self.op == Op::Ne,
        }
    }
}

impl Op {
    fn holds(self, order: Ordering) -> bool {
        match self {
            Self::Eq => order.is_eq(),
            Self::Ne => order.is_ne(),
            Self::Lt => order.is_lt(),
            Self::Le => order.is_le(),
            Self::Gt => order.is_gt(),
            Self::Ge => order.is_ge(),
        }
    }
}
