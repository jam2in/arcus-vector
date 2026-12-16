pub mod config;
mod graph;

use std::collections::HashMap;
use std::ops::Deref;
use std::sync::{Arc, LazyLock, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::error::Error;
use config::options_of;
pub use config::{config_of, is_config};
pub use graph::Graph;

struct Entry {
    map: usize,
    graph: Arc<Graph>,
}

pub struct GraphGuard {
    graph: Arc<Graph>,
    _creating: RwLockReadGuard<'static, ()>,
}

impl Deref for GraphGuard {
    type Target = Graph;

    fn deref(&self) -> &Graph {
        &self.graph
    }
}

static INDEXES: LazyLock<RwLock<HashMap<String, Entry>>> = LazyLock::new(RwLock::default);
static CREATING: RwLock<()> = RwLock::new(());

pub fn create(name: &str, map: usize, config: &[u8]) -> Result<Arc<Graph>, Error> {
    let options = options_of(config).ok_or(Error::TypeMismatch)?;
    let graph = Arc::new(Graph::new(options));
    let entry = Entry {
        map,
        graph: Arc::clone(&graph),
    };

    write().insert(name.to_owned(), entry);

    Ok(graph)
}

pub fn remove(name: &str, graph: &Arc<Graph>) -> bool {
    let mut indexes = write();

    if !indexes
        .get(name)
        .is_some_and(|entry| Arc::ptr_eq(&entry.graph, graph))
    {
        return false;
    }

    indexes.remove(name);

    true
}

pub fn get(name: &str) -> Option<Arc<Graph>> {
    let indexes = read();
    let entry = indexes.get(name)?;

    Some(Arc::clone(&entry.graph))
}

pub fn of_map(name: &str, map: usize) -> Option<Arc<Graph>> {
    let indexes = read();
    let entry = indexes.get(name)?;

    if entry.map != map {
        return None;
    }

    Some(Arc::clone(&entry.graph))
}

pub fn hold(name: &str) -> Option<GraphGuard> {
    let creating = CREATING.read().unwrap_or_else(PoisonError::into_inner);

    Some(GraphGuard {
        graph: get(name)?,
        _creating: creating,
    })
}

pub fn creating() -> RwLockWriteGuard<'static, ()> {
    CREATING.write().unwrap_or_else(PoisonError::into_inner)
}

fn read() -> RwLockReadGuard<'static, HashMap<String, Entry>> {
    INDEXES.read().unwrap_or_else(PoisonError::into_inner)
}

fn write() -> RwLockWriteGuard<'static, HashMap<String, Entry>> {
    INDEXES.write().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
pub(crate) mod tests {
    use usearch::ScalarKind;

    use super::*;

    /// A config for an index of `dim` dimensions, with the default graph parameters.
    pub fn test_config(dim: i32, metric: &str, quant: &str) -> Vec<u8> {
        bson::doc! {
            "type": "vector", "dim": dim, "metric": metric, "quant": quant, "M": 16, "efc": 128,
            "efs": 64,
        }
        .to_vec()
        .unwrap()
    }

    #[test]
    fn a_new_map_takes_the_name_over() {
        let config = test_config(4, "cos", "f32");
        let old = create("taken", 0, &config).unwrap();
        let new = create("taken", 0, &config).unwrap();
        assert!(!remove("taken", &old));
        assert!(Arc::ptr_eq(&of_map("taken", 0).unwrap(), &new));
    }

    #[test]
    fn every_metric_and_quant_builds() {
        for (n, (metric, quant)) in [
            ("cos", "f32"),
            ("l2", "f16"),
            ("ip", "i8"),
            ("hamming", "b1"),
            ("tanimoto", "b1"),
        ]
        .into_iter()
        .enumerate()
        {
            let config = test_config(8, metric, quant);
            let name = format!("kind{n}");
            assert_eq!(create(&name, 0, &config).unwrap().build(), Ok(()));
        }
    }

    #[test]
    fn a_map_value_builds_the_index_it_describes() {
        let config = bson::doc! {
            "type": "vector", "dim": 8, "metric": "l2", "quant": "f16", "M": 32, "efc": 200,
            "efs": 10,
        };
        let graph = create("fromcfg", 0, &config.to_vec().unwrap()).unwrap();
        assert_eq!(graph.layout(), (8, ScalarKind::F16));
    }

    #[test]
    fn a_marked_value_of_another_shape_is_not_an_index() {
        let config = bson::doc! { "type": "vector", "dim": 8 };
        assert!(create("other", 0, &config.to_vec().unwrap()).is_err());
    }

    #[test]
    fn an_event_reaches_only_the_index_its_map_holds() {
        assert!(create("remade", 7, &test_config(4, "cos", "f32")).is_ok());
        assert!(of_map("remade", 7).is_some());
        assert!(of_map("remade", 8).is_none());
        assert!(get("remade").is_some());
    }

    #[test]
    fn removing_takes_an_index_out_once() {
        let graph = create("gone", 0, &test_config(4, "cos", "f32")).unwrap();
        assert!(remove("gone", &graph));
        assert!(!remove("gone", &graph));
        assert!(get("gone").is_none());
    }
}
