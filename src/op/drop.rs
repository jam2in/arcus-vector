use std::borrow::Cow;
use std::sync::Arc;

use super::common::{find_graph, parse_name};
use super::{Answer, Reply};
use crate::error::Error;
use crate::event::{self, Expect};
use crate::index::{self, Graph};
use crate::memcached::KEY_MAX_LENGTH;
use crate::memcached::engine::Store;
use crate::memcached::server::Connection;
use crate::memcached::server::Tokens;

/// `vop drop <index>`
#[derive(Debug)]
pub struct Request {
    pub index: String,
}

impl Request {
    pub(super) fn parse(tokens: &mut Tokens<'_>) -> Result<Self, Error> {
        Ok(Self {
            index: parse_name(tokens.next()?, KEY_MAX_LENGTH)?,
        })
    }

    pub(super) fn execute(self, conn: Connection, store: Store) -> Result<Reply, Error> {
        find_graph(store, &self.index)?;
        let pending = event::Pending::new(conn, Expect::Drop);
        store.remove(&self.index)?;

        if !pending.taken() {
            return Err(Error::Internal);
        }

        Ok(Reply::Later)
    }
}

pub struct Job {
    pub index: String,
}

impl Job {
    pub fn new(index: String, graph: &Arc<Graph>) -> Self {
        index::remove(&index, graph);
        Self { index }
    }

    pub(super) fn run(&self) -> Result<Answer, Error> {
        Ok(Cow::Borrowed(&b"DROPPED\r\n"[..]))
    }
}
