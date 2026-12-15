use std::borrow::Cow;

use super::Reply;
use super::common::{MAX_VKEY_LENGTH, find_graph, parse_name};
use crate::data::meta;
use crate::data::vector::VectorElem;
use crate::error::Error;
use crate::memcached::KEY_MAX_LENGTH;
use crate::memcached::engine::Store;
use crate::memcached::server::Tokens;

/// `vop getmeta <index> <vkey>`
#[derive(Debug)]
pub struct Request {
    pub index: String,
    pub vkey: String,
}

impl Request {
    pub(super) fn parse(tokens: &mut Tokens<'_>) -> Result<Self, Error> {
        Ok(Self {
            index: parse_name(tokens.next()?, KEY_MAX_LENGTH)?,
            vkey: parse_name(tokens.next()?, MAX_VKEY_LENGTH)?,
        })
    }

    pub(super) fn execute(self, store: Store) -> Result<Reply, Error> {
        let graph = find_graph(store, &self.index)?;
        let field = format!(" {}", self.vkey);
        let elem = store.get(&self.index, &field)?;
        let json = VectorElem::new(&elem, graph.scalar_kind())
            .and_then(|elem| elem.meta())
            .ok_or(Error::Internal)
            .and_then(|doc| meta::to_json(doc.as_bytes()));

        elem.release();

        let json = json?;
        let reply = format!("META {} {}\r\n{json}\r\n", self.vkey, json.len());

        Ok(Reply::Now(Cow::Owned(reply.into_bytes())))
    }
}
