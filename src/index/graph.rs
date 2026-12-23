use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{OnceLock, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use numkong::f16;
use usearch::{Index, IndexOptions, ScalarKind, VectorType, b1x8};

use crate::data::quant::Quantized;
use crate::error::Error;
use crate::pool::{NUM_SEARCH_LANES, NUM_WRITE_LANES};

const MIN_CAPACITY: usize = 1024;
const FREE_KEY: u64 = u64::MAX;

pub struct Graph {
    options: IndexOptions,
    index: OnceLock<Result<RwLock<Index>, Error>>,
    reserved: AtomicUsize,
    populated: AtomicBool,
}

impl Graph {
    pub fn new(options: IndexOptions) -> Self {
        Self {
            options,
            index: OnceLock::new(),
            reserved: AtomicUsize::new(MIN_CAPACITY),
            populated: AtomicBool::new(false),
        }
    }

    pub fn build(&self) -> Result<(), Error> {
        self.index().map(|_| ())
    }

    pub fn scalar_kind(&self) -> ScalarKind {
        self.options.quantization
    }

    pub fn layout(&self) -> (usize, ScalarKind) {
        (self.options.dimensions, self.options.quantization)
    }

    pub fn len(&self) -> Result<usize, Error> {
        Ok(self.read()?.size())
    }

    pub fn add(&self, key: usize, vector: &Quantized) -> Result<(), Error> {
        self.reserve(self.len()? + NUM_WRITE_LANES)?;
        let index = self.read()?;
        let key = key as u64;
        let added = match vector {
            Quantized::F32(v) => index.add(key, v),
            Quantized::F16(v) => index.add(key, Self::as_usearch_f16(v)),
            Quantized::I8(v) => index.add(key, v),
            Quantized::B1(v) => index.add(key, b1x8::from_u8s(v)),
        };
        added.map_err(|_| Error::Internal)?;
        self.populated.store(true, Ordering::Release);
        Ok(())
    }

    pub fn remove(&self, key: usize) -> Result<bool, Error> {
        let removed = self.read()?.remove(key as u64);
        Ok(removed.map_err(|_| Error::Internal)? > 0)
    }

    pub fn rename(&self, from: usize, to: usize) -> Result<bool, Error> {
        let renamed = self.read()?.rename(from as u64, to as u64);
        Ok(renamed.map_err(|_| Error::Internal)? > 0)
    }

    pub fn search(
        &self,
        query: &Quantized,
        count: usize,
        accept: Option<impl Fn(usize) -> bool>,
    ) -> Result<Vec<(usize, f32)>, Error> {
        if !self.populated.load(Ordering::Acquire) {
            return Ok(Vec::new());
        }
        let index = self.read()?;
        let count = count.min(index.size().max(1));
        let accept = accept.as_ref();
        match query {
            Quantized::F32(q) => Self::find(&index, q, count, accept),
            Quantized::F16(q) => Self::find(&index, Self::as_usearch_f16(q), count, accept),
            Quantized::I8(q) => Self::find(&index, q, count, accept),
            Quantized::B1(q) => Self::find(&index, b1x8::from_u8s(q), count, accept),
        }
    }

    fn reserve(&self, needed: usize) -> Result<(), Error> {
        if needed <= self.reserved.load(Ordering::Acquire) {
            return Ok(());
        }

        let index = self.write()?;
        let reserved = self.reserved.load(Ordering::Acquire);

        if needed <= reserved {
            return Ok(());
        }

        let target = needed.max(reserved * 2);
        let reserved =
            index.reserve_capacity_and_threads(target, NUM_WRITE_LANES + *NUM_SEARCH_LANES);
        reserved.map_err(|_| Error::OutOfMemory)?;

        self.reserved.store(target, Ordering::Release);

        Ok(())
    }

    fn read(&self) -> Result<RwLockReadGuard<'_, Index>, Error> {
        Ok(self.index()?.read().unwrap_or_else(PoisonError::into_inner))
    }

    fn write(&self) -> Result<RwLockWriteGuard<'_, Index>, Error> {
        Ok(self
            .index()?
            .write()
            .unwrap_or_else(PoisonError::into_inner))
    }

    fn index(&self) -> Result<&RwLock<Index>, Error> {
        let built = self.index.get_or_init(|| {
            let index = Index::new(&self.options).map_err(|_| Error::Internal)?;
            let reserved = index
                .reserve_capacity_and_threads(MIN_CAPACITY, NUM_WRITE_LANES + *NUM_SEARCH_LANES);

            reserved.map_err(|_| Error::OutOfMemory)?;

            Ok(RwLock::new(index))
        });

        match built {
            Ok(index) => Ok(index),
            Err(e) => Err(*e),
        }
    }

    fn find<T: VectorType>(
        index: &Index,
        query: &[T],
        count: usize,
        accept: Option<&impl Fn(usize) -> bool>,
    ) -> Result<Vec<(usize, f32)>, Error> {
        let matches = match accept {
            None => index.search(query, count),
            Some(accept) => {
                let accept = |key: u64| crate::guard(|| false, || accept(key as usize));
                index.filtered_search(query, count, accept)
            }
        };

        let Ok(matches) = matches else {
            return Err(Error::Internal);
        };

        let mut found = Vec::with_capacity(matches.keys.len());

        for (key, score) in matches.keys.into_iter().zip(matches.distances) {
            if key == FREE_KEY {
                continue;
            }

            found.push((key as usize, score));
        }

        Ok(found)
    }

    fn as_usearch_f16(v: &[f16]) -> &[usearch::f16] {
        // SAFETY: both are `repr(transparent)` over 16 bits, so the slices share their layout.
        unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), v.len()) }
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use usearch::MetricKind;

    use super::*;

    fn search(g: &Graph, query: &Quantized, count: usize) -> Result<Vec<(usize, f32)>, Error> {
        g.search(query, count, None::<fn(usize) -> bool>)
    }

    fn graph(dim: usize, kind: ScalarKind) -> Graph {
        let metric = if kind == ScalarKind::B1 {
            MetricKind::Hamming
        } else {
            MetricKind::Cos
        };

        Graph::new(IndexOptions {
            dimensions: dim,
            metric,
            quantization: kind,
            ..IndexOptions::default()
        })
    }

    fn vector(values: &[f32], kind: ScalarKind) -> Quantized {
        Quantized::new(values.to_vec(), kind).unwrap()
    }

    #[test]
    fn a_search_before_any_add_finds_nothing() {
        let g = graph(4, ScalarKind::F32);
        let found = search(&g, &vector(&[1.0, 0.0, 0.0, 0.0], ScalarKind::F32), 3);
        assert_eq!(found, Ok(Vec::new()));
    }

    #[test]
    fn each_kind_finds_what_it_added() {
        for kind in [
            ScalarKind::F32,
            ScalarKind::F16,
            ScalarKind::I8,
            ScalarKind::B1,
        ] {
            let g = graph(8, kind);
            let near = [1.0, 1.0, 1.0, 1.0, -1.0, -1.0, -1.0, -1.0];
            let far = [-1.0, -1.0, -1.0, -1.0, 1.0, 1.0, 1.0, 1.0];
            assert_eq!(g.add(10, &vector(&near, kind)), Ok(()));
            assert_eq!(g.add(20, &vector(&far, kind)), Ok(()));
            let found = search(&g, &vector(&near, kind), 1).unwrap();
            assert_eq!(found.first().map(|&(key, _)| key), Some(10), "{kind:?}");
        }
    }

    #[test]
    fn the_count_is_capped_by_what_it_holds() {
        let g = graph(4, ScalarKind::F32);
        g.add(1, &vector(&[1.0, 0.0, 0.0, 0.0], ScalarKind::F32))
            .unwrap();
        let found = search(
            &g,
            &vector(&[1.0, 0.0, 0.0, 0.0], ScalarKind::F32),
            usize::MAX,
        );
        assert_eq!(found.map(|f| f.len()), Ok(1));
    }

    #[test]
    fn a_filtered_search_finds_only_what_it_accepts() {
        let g = graph(4, ScalarKind::F32);
        for key in 0..10usize {
            let v = vector(&[key as f32, 1.0, 0.0, 0.0], ScalarKind::F32);
            g.add(key, &v).unwrap();
        }
        let query = vector(&[1.0, 1.0, 0.0, 0.0], ScalarKind::F32);
        let even = |key: usize| key.is_multiple_of(2);
        let found = g.search(&query, 3, Some(even)).unwrap();
        let keys = found.iter().map(|&(key, _)| key).collect::<Vec<_>>();
        assert_eq!(keys.len(), 3);
        assert!(keys.iter().all(|&key| even(key)), "{keys:?}");
    }

    #[test]
    fn a_panicking_filter_rejects_rather_than_unwinding() {
        let g = graph(4, ScalarKind::F32);
        let v = vector(&[1.0, 0.0, 0.0, 0.0], ScalarKind::F32);
        g.add(1, &v).unwrap();
        let panics = |_: usize| -> bool { panic!("in a filter") };
        let found = g.search(&v, 1, Some(panics)).map(|found| found.len());
        assert_eq!(found, Ok(0));
    }

    #[test]
    fn adds_past_the_first_reservation_grow_it() {
        let g = graph(4, ScalarKind::F32);
        for key in 0..(MIN_CAPACITY + 10) {
            let v = [key as f32, 1.0, 0.0, 0.0];
            assert_eq!(g.add(key, &vector(&v, ScalarKind::F32)), Ok(()));
        }
        assert_eq!(g.len(), Ok(MIN_CAPACITY + 10));
        assert!(g.reserved.load(Ordering::Acquire) >= MIN_CAPACITY * 2);
    }

    #[test]
    fn a_key_is_renamed_then_removed() {
        let g = graph(4, ScalarKind::F32);
        let v = vector(&[0.0, 1.0, 0.0, 0.0], ScalarKind::F32);
        g.add(1, &v).unwrap();
        assert_eq!(g.rename(1, 2), Ok(true));
        assert_eq!(g.rename(1, 3), Ok(false));
        assert_eq!(search(&g, &v, 1).unwrap()[0].0, 2);
        assert_eq!(g.remove(2), Ok(true));
        assert_eq!(g.remove(2), Ok(false));
        assert_eq!(g.len(), Ok(0));
    }

    #[test]
    fn lanes_add_while_others_search_as_it_grows() {
        // Each thread takes one of the graph's per-lane slots, as a lane does.
        const SEARCHERS: usize = 3;
        const ADDERS: usize = NUM_WRITE_LANES - SEARCHERS;
        let g = graph(4, ScalarKind::F32);
        thread::scope(|s| {
            let g = &g;
            for t in 0..SEARCHERS {
                s.spawn(move || {
                    for n in 0..600 {
                        let q = vector(&[t as f32, n as f32, 1.0, 0.0], ScalarKind::F32);
                        assert!(search(g, &q, 3).is_ok());
                    }
                });
            }
            for lane in 0..ADDERS {
                s.spawn(move || {
                    for n in (lane..2400).step_by(ADDERS) {
                        let v =
                            vector(&[(n % 4) as f32, (n / 4) as f32, 1.0, 0.0], ScalarKind::F32);
                        assert_eq!(g.add(n, &v), Ok(()));
                    }
                });
            }
        });
        assert_eq!(g.len(), Ok(2400));
    }
}
