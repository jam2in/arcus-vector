use std::borrow::Cow;
use std::sync::Arc;

use super::common::{
    Format, MAX_VKEY_LENGTH, check_size, find_graph, in_range, parse_name, parse_number,
    parse_vector,
};
use super::{Answer, Reply, Segments};
use crate::data::meta;
use crate::data::vector::VectorElem;
use crate::error::Error;
use crate::event::{self, Expect};
use crate::index::Graph;
use crate::memcached::KEY_MAX_LENGTH;
use crate::memcached::engine::{Elem, Store};
use crate::memcached::server::Connection;
use crate::memcached::server::Tokens;
use crate::pool::sweeper;

/// `vop upsert <index> <vkey> <vector_bytes> [meta <metabytes>] [bin|str]`
#[derive(Debug)]
pub struct Request {
    pub index: String,
    pub vkey: String,
    pub vector: Vec<u8>,
    pub meta: Option<Vec<u8>>,
    pub format: Format,
}

impl Request {
    pub(super) fn parse(tokens: &mut Tokens<'_>, segments: &Segments) -> Result<Self, Error> {
        let index = parse_name(tokens.next()?, KEY_MAX_LENGTH)?;
        let vkey = parse_name(tokens.next()?, MAX_VKEY_LENGTH)?;

        in_range(parse_number::<usize>(tokens.next()?)?, &(1..=usize::MAX))?;

        if tokens.peek() == Some("meta") {
            tokens.next()?;
            parse_number::<usize>(tokens.next()?)?;
        }

        let format = if tokens.is_empty() {
            Format::default()
        } else {
            Format::parse(tokens.next()?).ok_or(Error::BadCommandLine)?
        };

        Ok(Self {
            index,
            vkey,
            vector: segments.first()?.to_vec(),
            meta: segments.second()?.map(<[u8]>::to_vec),
            format,
        })
    }

    pub(super) fn execute(self, conn: Connection, store: Store) -> Result<Reply, Error> {
        let graph = find_graph(store, &self.index)?;
        let vector = parse_vector(&graph, &self.vector, self.format)?;
        let meta = match &self.meta {
            Some(json) => meta::from_json(json)?,
            None => meta::EMPTY.to_vec(),
        };

        check_size(&graph, &meta)?;

        let vector = vector.to_bytes();
        let _pending = event::Pending::new(conn, Expect::Upsert);

        store.upsert(&self.index, &self.vkey, meta.len() + vector.len(), |elem| {
            // SAFETY: the element is new and only ours.
            unsafe {
                VectorElem::fill_meta(elem, &meta)?;
                VectorElem::fill_vector(elem, &vector)
            }
        })?;

        Ok(Reply::Later)
    }
}

pub struct Job {
    pub index: String,
    pub graph: Arc<Graph>,
    pub old: Option<usize>,
    pub new: usize,
}

impl Job {
    pub const fn new(index: String, graph: Arc<Graph>, old: Option<usize>, new: usize) -> Self {
        Self {
            index,
            graph,
            old,
            new,
        }
    }

    pub(super) fn run(&self) -> Result<Answer, Error> {
        let Some(old) = self.old else {
            self.add()?;
            return Ok(Cow::Borrowed(&b"STORED\r\n"[..]));
        };

        let moved = self.relink(old);

        if let Some(sweeper) = sweeper() {
            sweeper.release(old);
        }

        moved?;
        Ok(Cow::Borrowed(&b"REPLACED\r\n"[..]))
    }

    fn add(&self) -> Result<(), Error> {
        // SAFETY: the event that brought `new` set its reference to stay, until a delete or a replace.
        let elem = unsafe { Elem::new(self.new) }?;
        let elem = VectorElem::new(&elem, self.graph.scalar_kind()).ok_or(Error::Internal)?;
        let vector = elem.vector().ok_or(Error::Internal)?;

        self.graph.add(self.new, &vector)
    }

    /// Takes `old` out of the graph before `run` releases it, whatever the new element holds.
    fn relink(&self, old: usize) -> Result<(), Error> {
        if self.same_vector(old) && self.graph.rename(old, self.new)? {
            return Ok(());
        }

        self.graph.remove(old)?;
        self.add()
    }

    /// `false` if either element holds no vector, as a mop command can leave.
    fn same_vector(&self, old: usize) -> bool {
        let kind = self.graph.scalar_kind();
        // SAFETY: `old` is held until `run` releases it; `new` until a delete or a replace.
        let (Ok(old), Ok(new)) = (unsafe { (Elem::new(old), Elem::new(self.new)) }) else {
            return false;
        };
        let (Some(old), Some(new)) = (VectorElem::new(&old, kind), VectorElem::new(&new, kind))
        else {
            return false;
        };

        old.same_vector(&new) == Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::op::tests::parse_line;

    #[test]
    fn upsert_reads_its_lengths() {
        assert_eq!(
            parse_line("vop upsert idx k1 8 meta 5 str").unwrap(),
            "upsert idx k1 Str"
        );
        assert_eq!(
            parse_line("vop upsert idx k1 8").unwrap(),
            "upsert idx k1 Bin"
        );
        for line in [
            "vop upsert idx k1 8 withmeta",
            "vop upsert idx k1 0",
            "vop upsert idx k1 8 meta",
            "vop upsert idx k1 8 meta 1 meta 2",
            "vop upsert idx k1 8 str meta 5",
            "vop upsert idx k1 8 bin str",
            "vop upsert idx k1 8 str str",
        ] {
            assert_eq!(parse_line(line), Err(Error::BadCommandLine), "{line}");
        }
    }
}
