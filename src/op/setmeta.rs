use std::borrow::Cow;

use super::common::{MAX_VKEY_LENGTH, check_size, find_graph, parse_name, parse_number};
use super::upsert;
use super::{Answer, Reply, Segments};
use crate::data::meta;
use crate::data::quant::Quantized;
use crate::data::vector::VectorElem;
use crate::error::Error;
use crate::event::{self, Expect};
use crate::memcached::KEY_MAX_LENGTH;
use crate::memcached::engine::{Elem, Store};
use crate::memcached::server::Connection;
use crate::memcached::server::Tokens;
use crate::memcached::server::log;

/// `vop setmeta <index> <vkey> <metabytes>`
#[derive(Debug)]
pub struct Request {
    pub index: String,
    pub vkey: String,
    pub meta: Vec<u8>,
}

impl Request {
    pub(super) fn parse(tokens: &mut Tokens<'_>, segments: &Segments) -> Result<Self, Error> {
        let index = parse_name(tokens.next()?, KEY_MAX_LENGTH)?;
        let vkey = parse_name(tokens.next()?, MAX_VKEY_LENGTH)?;

        parse_number::<usize>(tokens.next()?)?;

        Ok(Self {
            index,
            vkey,
            meta: segments.second()?.unwrap_or_default().to_vec(),
        })
    }

    pub(super) fn execute(self, conn: Connection, store: Store) -> Result<Reply, Error> {
        let graph = find_graph(store, &self.index)?;
        let meta = meta::from_json(&self.meta)?;

        check_size(&graph, &meta)?;

        let (dim, kind) = graph.layout();
        let vector_len = Quantized::byte_len(dim, kind);

        // A mop command can leave a value with no vector to copy into the update.
        let old = store.get(&self.index, &self.vkey)?;
        let has_vector = VectorElem::new(&old, kind)
            .and_then(|elem| elem.vector_bytes())
            .is_some_and(|vector| vector.len() == vector_len);
        old.release();

        if !has_vector {
            return Err(Error::Internal);
        }

        let len = meta.len() + vector_len;
        let pending = event::Pending::new(conn, Expect::SetMeta);

        store.update(&self.index, &self.vkey, len, &meta)?;

        if !pending.taken() {
            return Err(Error::Internal);
        }

        Ok(Reply::Later)
    }
}

pub struct Job(pub upsert::Job);

impl Job {
    /// # Safety
    ///
    /// The elements of `upsert` live, their Map is locked, and no lane has the new one yet.
    pub unsafe fn new(upsert: upsert::Job) -> Self {
        // The lane's replace still releases the old element.
        // SAFETY: the caller's.
        if unsafe { Self::fill(&upsert) }.is_none() {
            log::warn("arcus-vector: setmeta could not copy the vector");
        }
        Self(upsert)
    }

    pub(super) fn run(&self) -> Result<Answer, Error> {
        self.0.run()?;
        Ok(Cow::Borrowed(&b"STORED\r\n"[..]))
    }

    /// # Safety
    ///
    /// As for `new`.
    unsafe fn fill(upsert: &upsert::Job) -> Option<()> {
        // SAFETY: the caller's.
        let old_elem = unsafe { Elem::new(upsert.old?) }.ok()?;
        // SAFETY: the caller's.
        let mut new_elem = unsafe { Elem::new(upsert.new) }.ok()?;

        let old_elem = VectorElem::new(&old_elem, upsert.graph.scalar_kind())?;
        let vector = old_elem.vector_bytes()?;

        // SAFETY: the caller's.
        unsafe { VectorElem::fill_vector(&mut new_elem, vector) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::op::tests::parse_line;

    #[test]
    fn setmeta_reads_its_length() {
        assert_eq!(
            parse_line("vop setmeta idx k1 5").unwrap(),
            "setmeta idx k1"
        );
        assert_eq!(parse_line("vop setmeta idx k1"), Err(Error::BadCommandLine));
    }
}
