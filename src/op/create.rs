use std::borrow::Cow;
use std::sync::Arc;

use usearch::{MetricKind, ScalarKind};

use super::common::{in_range, parse_name, parse_number};
use super::{Answer, Reply};
use crate::error::Error;
use crate::event::{self, Expect};
use crate::index::config::{
    DEFAULT_EFC, DEFAULT_EFS, DEFAULT_M, DEFAULT_MAXCOUNT, EF_RANGE, M_RANGE, MAX_MAXCOUNT,
    parse_metric, parse_quant,
};
use crate::index::{self, Graph};
use crate::memcached::KEY_MAX_LENGTH;
use crate::memcached::engine::Store;
use crate::memcached::server::Connection;
use crate::memcached::server::Tokens;

/// `vop create <index> <dim> <expiretime> [<maxcount>] [metric m] [quant q] [M n] [efc c] [efs s]`
#[derive(Debug)]
pub struct Request {
    pub index: String,
    pub dim: u16,
    pub exptime: u32,
    pub maxcount: u32,
    pub metric: MetricKind,
    pub quant: ScalarKind,
    pub m: usize,
    pub efc: usize,
    pub efs: usize,
}

impl Request {
    pub(super) fn parse(tokens: &mut Tokens<'_>) -> Result<Self, Error> {
        let index = parse_name(tokens.next()?, KEY_MAX_LENGTH)?;
        let dim = in_range(parse_number(tokens.next()?)?, &(1..=u16::MAX))?;
        let exptime = parse_number(tokens.next()?)?;
        let maxcount = match tokens.optional_number() {
            None | Some(0) => DEFAULT_MAXCOUNT,
            Some(n) => in_range(n, &(1..=MAX_MAXCOUNT))?,
        };

        let (mut metric, mut quant) = (MetricKind::Cos, ScalarKind::F32);
        let (mut m, mut efc, mut efs) = (DEFAULT_M, DEFAULT_EFC, DEFAULT_EFS);

        while !tokens.is_empty() {
            let key = tokens.next()?;
            let value = tokens.next()?;
            match key {
                "metric" => metric = parse_metric(value).ok_or(Error::BadCommandLine)?,
                "quant" => quant = parse_quant(value).ok_or(Error::BadCommandLine)?,
                "M" => m = parse_number(value)?,
                "efc" => efc = parse_number(value)?,
                "efs" => efs = parse_number(value)?,
                _ => return Err(Error::BadCommandLine),
            }
        }

        let bitwise = [MetricKind::Hamming, MetricKind::Tanimoto].contains(&metric);
        if bitwise != (quant == ScalarKind::B1) {
            return Err(Error::BadCommandLine);
        }

        Ok(Self {
            index,
            dim,
            exptime,
            maxcount,
            metric,
            quant,
            m: in_range(m, &M_RANGE)?,
            efc: in_range(efc, &EF_RANGE)?,
            efs: in_range(efs, &EF_RANGE)?,
        })
    }

    pub(super) fn execute(self, conn: Connection, store: Store) -> Result<Reply, Error> {
        let mut config = index::config_of(&self)?;
        config.extend_from_slice(b"\r\n");

        let _creating = index::creating();
        let pending = event::Pending::new(conn, Expect::Create);
        store.create(&self.index, &config, self.maxcount, self.exptime)?;

        if !pending.taken() {
            return Err(Error::Internal);
        }

        Ok(Reply::Later)
    }
}

pub struct Job {
    pub index: String,
    pub graph: Arc<Graph>,
}

impl Job {
    pub fn new(index: String, map: usize, config: &[u8]) -> Option<Self> {
        if !index::is_config(config) {
            return None;
        }
        let graph = index::create(&index, map, config).ok()?;
        Some(Self { index, graph })
    }

    pub(super) fn run(&self) -> Result<Answer, Error> {
        if let Err(e) = self.graph.build() {
            index::remove(&self.index, &self.graph);
            return Err(e);
        }
        Ok(Cow::Borrowed(&b"CREATED\r\n"[..]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::op::tests::parse_line;

    #[test]
    fn create_takes_defaults_and_options() {
        assert_eq!(
            parse_line("vop create idx 128 0").unwrap(),
            "create idx 128 0 50000 Cos F32 16 128 64"
        );
        assert_eq!(
            parse_line("vop create idx 2 60 100 metric l2 quant f16 M 32 efc 200 efs 10").unwrap(),
            "create idx 2 60 100 L2sq F16 32 200 10"
        );
        assert_eq!(
            parse_line("vop create idx 2 60 efs 10 M 32 quant f16 efc 200 metric l2").unwrap(),
            "create idx 2 60 50000 L2sq F16 32 200 10"
        );
        assert_eq!(
            parse_line("vop create idx 8 0 metric hamming quant b1").unwrap(),
            "create idx 8 0 50000 Hamming B1 16 128 64"
        );
        assert_eq!(
            parse_line("vop create idx 2 0 0").unwrap(),
            "create idx 2 0 50000 Cos F32 16 128 64"
        );
    }

    #[test]
    fn a_repeated_create_option_takes_the_last() {
        assert_eq!(
            parse_line("vop create idx 2 0 metric l2 metric cos efs 1 efs 2").unwrap(),
            "create idx 2 0 50000 Cos F32 16 128 2"
        );
    }

    #[test]
    fn create_rejects_bad_values() {
        for (line, error) in [
            ("vop create idx", Error::BadCommandLine),
            ("vop create idx 0 0", Error::BadCommandLine),
            ("vop create idx 65536 0", Error::BadCommandLine),
            ("vop create idx 2 -1", Error::BadCommandLine),
            ("vop create idx 2 0 1000001", Error::BadCommandLine),
            ("vop create idx 2 0 metric", Error::BadCommandLine),
            ("vop create idx 2 0 metric foo", Error::BadCommandLine),
            ("vop create idx 2 0 metric cosine", Error::BadCommandLine),
            ("vop create idx 2 0 metric l2sq", Error::BadCommandLine),
            ("vop create idx 2 0 metric euclidean", Error::BadCommandLine),
            ("vop create idx 2 0 metric dot", Error::BadCommandLine),
            ("vop create idx 2 0 metric jaccard", Error::BadCommandLine),
            ("vop create idx 2 0 size 3", Error::BadCommandLine),
            ("vop CREATE idx 2 0", Error::BadCommandLine),
            ("vop create idx 2 0 METRIC l2", Error::BadCommandLine),
            ("vop create idx 2 0 metric L2", Error::BadCommandLine),
            ("vop create idx 2 0 m 32", Error::BadCommandLine),
            ("vop create idx 2 0 M 1", Error::BadCommandLine),
            ("vop create idx 2 0 quant b1", Error::BadCommandLine),
        ] {
            assert_eq!(parse_line(line), Err(error), "{line}");
        }
    }
}
