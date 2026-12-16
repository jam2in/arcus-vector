use std::borrow::Cow;
use std::sync::Arc;

use super::common::{MAX_VKEY_LENGTH, find_graph, parse_name};
use super::{Answer, Reply};
use crate::error::Error;
use crate::event::{self, Expect};
use crate::index::Graph;
use crate::memcached::KEY_MAX_LENGTH;
use crate::memcached::engine::Store;
use crate::memcached::server::Connection;
use crate::memcached::server::Tokens;
use crate::pool::sweeper;

/// `vop delete <index> <vkey>`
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

    pub(super) fn execute(self, conn: Connection, store: Store) -> Result<Reply, Error> {
        find_graph(store, &self.index)?;

        let pending = event::Pending::new(conn, Expect::Delete);
        let field = format!(" {}", self.vkey);

        store.delete(&self.index, &field)?;

        if !pending.taken() {
            return Err(Error::Internal);
        }

        Ok(Reply::Later)
    }
}

pub struct Job {
    pub index: String,
    pub graph: Option<Arc<Graph>>,
    pub key: usize,
}

impl Job {
    pub const fn new(index: String, graph: Option<Arc<Graph>>, key: usize) -> Self {
        Self { index, graph, key }
    }

    pub(super) fn run(&self) -> Result<Answer, Error> {
        let removed = match &self.graph {
            Some(graph) => graph.remove(self.key),
            None => Ok(false),
        };

        if let Some(sweeper) = sweeper() {
            sweeper.release(self.key);
        }

        removed?;
        Ok(Cow::Borrowed(&b"DELETED\r\n"[..]))
    }
}
