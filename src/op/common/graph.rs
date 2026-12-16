use super::Format;
use crate::data::quant::Quantized;
use crate::error::Error;
use crate::index::{self, Graph, GraphGuard};
use crate::memcached::MAX_ELEMENT_BYTES;
use crate::memcached::engine::Store;

pub(crate) fn find_graph(store: Store, index: &str) -> Result<GraphGuard, Error> {
    index::hold(index).ok_or_else(|| match store.exist(index) {
        Ok(()) => Error::TypeMismatch,
        Err(_) => Error::NotFound,
    })
}

pub(crate) fn parse_vector(
    graph: &Graph,
    bytes: &[u8],
    format: Format,
) -> Result<Quantized, Error> {
    let (dim, kind) = graph.layout();
    let vector = format.decode(bytes).ok_or(Error::BadValue)?;

    if vector.len() != dim || !vector.iter().all(|x| x.is_finite()) {
        return Err(Error::BadValue);
    }

    Quantized::new(vector, kind)
}

pub(crate) fn check_size(graph: &Graph, meta: &[u8]) -> Result<(), Error> {
    let (dim, kind) = graph.layout();

    if meta.len() + Quantized::byte_len(dim, kind) + 2 > MAX_ELEMENT_BYTES {
        return Err(Error::TooLargeValue);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn graph(name: &str, dim: i32, metric: &str, quant: &str) -> Arc<Graph> {
        let config = index::tests::test_config(dim, metric, quant);
        index::create(name, 0, &config).unwrap()
    }

    #[test]
    fn an_element_past_the_core_limit_is_too_large() {
        for (name, dim, metric, quant, vector) in [
            ("toolarge", 4, "cos", "f32", 4 * 4),
            ("toolarge_b1", 16, "hamming", "b1", 2),
        ] {
            let graph = graph(name, dim, metric, quant);
            let fits = vec![0; MAX_ELEMENT_BYTES - 2 - vector];
            assert_eq!(check_size(&graph, &fits), Ok(()));
            let over = [fits, vec![0]].concat();
            assert_eq!(check_size(&graph, &over), Err(Error::TooLargeValue));
        }
    }

    #[test]
    fn a_vector_is_read_as_its_index_dimensions() {
        let graph = graph("four", 4, "cos", "f32");
        let read = |bytes: &[u8], format| parse_vector(&graph, bytes, format);
        let bin: Vec<u8> = [1.0f32, -2.5, 0.0, 3.25]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let four = Ok(Quantized::F32(vec![1.0, -2.5, 0.0, 3.25]));
        assert_eq!(read(&bin, Format::Bin), four);
        let bad = Err(Error::BadValue);
        assert_eq!(read(&bin[..12], Format::Bin), bad);
        assert_eq!(read(&bin[..15], Format::Bin), bad);
        assert_eq!(read(&[0; 20], Format::Bin), bad);
        assert_eq!(read(b"1 -2.5  0 3.25", Format::Str), four);
        assert_eq!(read(b"1 2 3", Format::Str), bad);
        assert_eq!(read(b"1 2 x 4", Format::Str), bad);
        assert_eq!(read(b"1 2 nan 4", Format::Str), bad);
        assert_eq!(read(b"1 2 inf 4", Format::Str), bad);
        assert_eq!(read(b"1 2 1e39 4", Format::Str), bad);
        for x in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let bin: Vec<u8> = [1.0, x, 0.0, 3.25]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect();
            assert_eq!(read(&bin, Format::Bin), bad);
        }
    }
}
