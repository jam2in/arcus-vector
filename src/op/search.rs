use std::borrow::Cow;
use std::sync::Arc;

use usearch::ScalarKind;

use super::common::{
    Format, MAX_VKEY_LENGTH, find_graph, in_range, parse_name, parse_number, parse_vector,
};
use super::{Answer, Job as AnyJob, Reply, Segments};
use crate::data::filter::Filter;
use crate::data::meta;
use crate::data::quant::Quantized;
use crate::data::vector::VectorElem;
use crate::error::Error;
use crate::index::{self, Graph};
use crate::memcached::KEY_MAX_LENGTH;
use crate::memcached::engine::{Elem, Store};
use crate::memcached::server::Connection;
use crate::memcached::server::Tokens;
use crate::pool::{self, Waiter, sweeper};

const MAX_RESULTS: usize = i32::MAX as usize;
const MAX_FILTER_BYTES: usize = 4096;

/// `vop search <index> vkey <vkey> <num> [filter <f>] [withmeta]`, or
/// `vop search <index> vector <vector_bytes> <num> [filter <f>] [withmeta] [bin|str]`
#[derive(Debug)]
pub struct Request {
    pub index: String,
    pub source: Source,
    pub vector: Vec<u8>,
    pub k: usize,
    pub filter: Option<Filter>,
    pub with_meta: bool,
}

#[derive(Debug)]
pub enum Source {
    Vkey(String),
    Vector(Format),
}

impl Request {
    pub(super) fn parse(tokens: &mut Tokens<'_>, segments: &Segments) -> Result<Self, Error> {
        let index = parse_name(tokens.next()?, KEY_MAX_LENGTH)?;
        let mut source = match tokens.next()? {
            "vkey" => Source::Vkey(parse_name(tokens.next()?, MAX_VKEY_LENGTH)?),
            "vector" => {
                in_range(parse_number::<usize>(tokens.next()?)?, &(1..=usize::MAX))?;
                Source::Vector(Format::default())
            }
            _ => return Err(Error::BadCommandLine),
        };
        let k = parse_number(tokens.next()?)?;

        if tokens.peek() == Some("filter") {
            tokens.next()?;
            if parse_number::<usize>(tokens.next()?)? > MAX_FILTER_BYTES {
                return Err(Error::TooLargeValue);
            }
        }

        let with_meta = tokens.peek() == Some("withmeta");

        if with_meta {
            tokens.next()?;
        }

        if let Source::Vector(format) = &mut source
            && !tokens.is_empty()
        {
            *format = Format::parse(tokens.next()?).ok_or(Error::BadCommandLine)?;
        }

        Ok(Self {
            index,
            source,
            vector: segments.first()?.to_vec(),
            k: in_range(k, &(1..=MAX_RESULTS))?,
            filter: segments.second()?.map(Filter::parse).transpose()?,
            with_meta,
        })
    }

    pub(super) fn execute(self, conn: Connection, store: Store) -> Result<Reply, Error> {
        let graph = find_graph(store, &self.index)?;
        let vector = match &self.source {
            Source::Vkey(vkey) => {
                let field = format!(" {}", vkey);
                let elem = store.get(&self.index, &field)?;
                let vector =
                    VectorElem::new(&elem, graph.scalar_kind()).and_then(|elem| elem.vector());
                elem.release();
                vector.ok_or(Error::Internal)?
            }
            Source::Vector(format) => parse_vector(&graph, &self.vector, *format)?,
        };
        let job = AnyJob::Search(Job {
            index: self.index,
            vector,
            k: self.k,
            filter: self.filter,
            with_meta: self.with_meta,
        });
        pool::submit(job, Some(Waiter::new(conn)));
        Ok(Reply::Later)
    }
}

pub struct Job {
    pub index: String,
    pub vector: Quantized,
    pub k: usize,
    pub filter: Option<Filter>,
    pub with_meta: bool,
}

impl Job {
    pub(super) fn run(&self) -> Result<Answer, Error> {
        let sweeper = sweeper().ok_or(Error::Internal)?;
        let _reading = sweeper.block().ok_or(Error::Internal)?;
        let graph = graph(&self.index)?;
        let kind = graph.scalar_kind();
        let accept = self
            .filter
            .as_ref()
            .map(|filter| move |key| matches(filter, kind, key));
        let found = graph.search(&self.vector, self.k, accept)?;

        let mut out = format!("VECTORS {}\r\n", found.len()).into_bytes();
        for (key, score) in found {
            // SAFETY: `_reading` keeps a graph key from being released.
            let elem = unsafe { Elem::new(key) }?;
            let elem = VectorElem::new(&elem, kind).ok_or(Error::Internal)?;

            out.extend_from_slice(elem.vkey().ok_or(Error::Internal)?);
            out.extend_from_slice(format!(" {}", score_text(score)).as_bytes());

            if self.with_meta {
                let json = meta::to_json(elem.meta().ok_or(Error::Internal)?.as_bytes())?;
                out.extend_from_slice(format!(" {}\r\n{json}", json.len()).as_bytes());
            }

            out.extend_from_slice(b"\r\n");
        }
        out.extend_from_slice(b"END\r\n");

        Ok(Cow::Owned(out))
    }
}

fn graph(index: &str) -> Result<Arc<Graph>, Error> {
    index::get(index).ok_or(Error::NotFound)
}

fn matches(filter: &Filter, kind: ScalarKind, key: usize) -> bool {
    // SAFETY: as in `Job::run`, which this runs in.
    let Ok(elem) = (unsafe { Elem::new(key) }) else {
        return false;
    };
    VectorElem::new(&elem, kind)
        .and_then(|elem| elem.meta())
        .is_some_and(|doc| filter.matches(doc))
}

fn score_text(score: f32) -> String {
    let magnitude = score.abs();
    if magnitude != 0.0 && !(1e-4..1e16).contains(&magnitude) {
        format!("{score:e}")
    } else {
        format!("{score}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::op::tests::parse_line;

    #[test]
    fn search_reads_either_source() {
        assert_eq!(
            parse_line("vop search idx vkey k1 10 filter 12 withmeta").unwrap(),
            "search idx vkey k1 10 true"
        );
        assert_eq!(
            parse_line("vop search idx vector 8 5 str").unwrap(),
            "search idx vector Str 5 false"
        );
        assert_eq!(
            parse_line("vop search idx vector 8 5 filter 3 withmeta str").unwrap(),
            "search idx vector Str 5 true"
        );
        assert_eq!(
            parse_line("vop search idx vkey k1 0"),
            Err(Error::BadCommandLine)
        );
        assert_eq!(
            parse_line("vop search idx vector 8 5 filter 4097"),
            Err(Error::TooLargeValue)
        );
        for line in [
            "vop search idx key k1 5",
            "vop search idx vector 0 5",
            "vop search idx vkey k1 10 filter",
            "vop search idx vkey k1 10 str",
            "vop search idx vkey k1 10 withmeta withmeta",
            "vop search idx vkey k1 10 filter 1 filter 2",
            "vop search idx vector 8 5 bin str",
            "vop search idx vkey k1 10 withmeta filter 12",
            "vop search idx vector 8 5 str withmeta",
            "vop search idx vector 8 5 filter 3 str withmeta",
        ] {
            assert_eq!(parse_line(line), Err(Error::BadCommandLine), "{line}");
        }
    }

    #[test]
    fn a_score_far_from_one_takes_an_exponent() {
        assert_eq!(score_text(0.0), "0");
        assert_eq!(score_text(0.006_116_266), "0.006116266");
        assert_eq!(score_text(1.0), "1");
        assert_eq!(score_text(2.220_446e-16), "2.220446e-16");
        assert_eq!(score_text(-1.5e-5), "-1.5e-5");
        assert_eq!(score_text(3.4e20), "3.4e20");
    }
}
