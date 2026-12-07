//! Each `vop` operation: the request a connection's thread parses and executes, and the job a
//! lane runs for it.

mod common;
pub mod create;
pub mod delete;
pub mod drop;
pub mod getmeta;
mod pending;
pub mod search;
pub mod setmeta;
pub mod upsert;

pub use pending::{Pending, Segments};

use std::borrow::Cow;

use crate::error::Error;
use crate::memcached::engine::Store;
use crate::memcached::server::{Connection, Tokens};

pub type Answer = Cow<'static, [u8]>;

pub enum Reply {
    Now(Answer),
    Later,
}

#[derive(Debug)]
pub enum Request {
    Create(create::Request),
    Upsert(upsert::Request),
    SetMeta(setmeta::Request),
    Search(search::Request),
    GetMeta(getmeta::Request),
    Delete(delete::Request),
    Drop(drop::Request),
}

impl Request {
    pub fn parse(tokens: &mut Tokens<'_>, segments: &Segments) -> Result<Self, Error> {
        tokens.next()?;

        let request = match tokens.next()? {
            "create" => Self::Create(create::Request::parse(tokens)?),
            "upsert" => Self::Upsert(upsert::Request::parse(tokens, segments)?),
            "setmeta" => Self::SetMeta(setmeta::Request::parse(tokens, segments)?),
            "search" => Self::Search(search::Request::parse(tokens, segments)?),
            "getmeta" => Self::GetMeta(getmeta::Request::parse(tokens)?),
            "delete" => Self::Delete(delete::Request::parse(tokens)?),
            "drop" => Self::Drop(drop::Request::parse(tokens)?),
            _ => return Err(Error::BadCommandLine),
        };

        if !tokens.is_empty() {
            return Err(Error::BadCommandLine);
        }

        Ok(request)
    }

    pub fn execute(self, conn: Connection) -> Result<Reply, Error> {
        let store = Store::of(conn)?;
        match self {
            Self::Create(r) => r.execute(conn, store),
            Self::Upsert(r) => r.execute(conn, store),
            Self::SetMeta(r) => r.execute(conn, store),
            Self::GetMeta(r) => r.execute(store),
            Self::Delete(r) => r.execute(conn, store),
            Self::Drop(r) => r.execute(conn, store),
            Self::Search(r) => r.execute(conn, store),
        }
    }
}

pub enum Job {
    Search(search::Job),
    Upsert(upsert::Job),
    SetMeta(setmeta::Job),
    Delete(delete::Job),
    Create(create::Job),
    Drop(drop::Job),
}

impl Job {
    pub fn run(&self) -> Result<Answer, Error> {
        match self {
            Self::Search(job) => job.run(),
            Self::Upsert(job) => job.run(),
            Self::SetMeta(job) => job.run(),
            Self::Delete(job) => job.run(),
            Self::Create(job) => job.run(),
            Self::Drop(job) => job.run(),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::memcached::KEY_MAX_LENGTH;
    use crate::memcached::ffi::MAX_FIELD_LENG;

    pub(crate) fn parse_line(line: &str) -> Result<String, Error> {
        crate::tests::with_tokens(line, |tokens| {
            Request::parse(&mut tokens?, &Segments::default()).map(|request| describe(&request))
        })
    }

    fn describe(request: &Request) -> String {
        match request {
            Request::Create(c) => format!(
                "create {} {} {} {} {:?} {:?} {} {} {}",
                c.index, c.dim, c.exptime, c.maxcount, c.metric, c.quant, c.m, c.efc, c.efs
            ),
            Request::Upsert(u) => format!("upsert {} {} {:?}", u.index, u.vkey, u.format),
            Request::SetMeta(s) => format!("setmeta {} {}", s.index, s.vkey),
            Request::Search(s) => {
                let source = match &s.source {
                    search::Source::Vkey(vkey) => format!("vkey {vkey}"),
                    search::Source::Vector(format) => format!("vector {format:?}"),
                };
                format!("search {} {} {} {}", s.index, source, s.k, s.with_meta)
            }
            Request::GetMeta(g) => format!("getmeta {} {}", g.index, g.vkey),
            Request::Delete(d) => format!("delete {} {}", d.index, d.vkey),
            Request::Drop(d) => format!("drop {}", d.index),
        }
    }

    #[test]
    fn a_too_long_index_or_vkey_is_refused() {
        let named = |index: &str, vkey: &str| {
            [
                format!("vop upsert {index} {vkey} 8"),
                format!("vop setmeta {index} {vkey} 5"),
                format!("vop getmeta {index} {vkey}"),
                format!("vop delete {index} {vkey}"),
                format!("vop search {index} vkey {vkey} 5"),
            ]
        };
        let indexed = |index: &str| {
            [
                format!("vop create {index} 2 0"),
                format!("vop drop {index}"),
                format!("vop search {index} vector 8 5"),
            ]
        };
        let (index, vkey) = (
            "i".repeat(KEY_MAX_LENGTH),
            "v".repeat(MAX_FIELD_LENG as usize),
        );
        let (long_index, long_vkey) = (format!("{index}i"), format!("{vkey}v"));
        for line in named(&index, &vkey).into_iter().chain(indexed(&index)) {
            assert!(parse_line(&line).is_ok(), "{line:.40}");
        }
        for line in named(&long_index, &vkey)
            .into_iter()
            .chain(named(&index, &long_vkey))
            .chain(indexed(&long_index))
        {
            assert_eq!(parse_line(&line), Err(Error::BadCommandLine), "{line:.40}");
        }
    }

    #[test]
    fn keyed_commands_take_exact_arguments() {
        assert_eq!(parse_line("vop getmeta idx k1").unwrap(), "getmeta idx k1");
        assert_eq!(parse_line("vop delete idx k1").unwrap(), "delete idx k1");
        assert_eq!(parse_line("vop drop idx").unwrap(), "drop idx");
        assert_eq!(parse_line("vop drop idx extra"), Err(Error::BadCommandLine));
        assert_eq!(parse_line("vop"), Err(Error::BadCommandLine));
        assert_eq!(parse_line("vop list"), Err(Error::BadCommandLine));
    }
}
