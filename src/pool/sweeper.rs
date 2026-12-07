use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use crate::memcached::engine::Elem;
use crate::memcached::server::log;

enum Sweep {
    Release(usize),
    Block(Receiver<()>),
    Shutdown,
}

pub(crate) struct Sweeper {
    events: Sender<Sweep>,
    closed: AtomicBool,
}

pub struct Reading {
    _done: Sender<()>,
}

impl Sweeper {
    pub(crate) fn block(&self) -> Option<Reading> {
        let (done, wait) = channel();
        self.events.send(Sweep::Block(wait)).ok()?;
        Some(Reading { _done: done })
    }

    pub(crate) fn release(&self, elem_ptr: usize) {
        let _ = self.events.send(Sweep::Release(elem_ptr));
    }

    pub(super) fn start() -> Option<&'static Self> {
        let (events_tx, events_rx) = channel();
        let (ready_tx, ready_rx) = channel();
        let sweeper: &'static Self = Box::leak(Box::new(Self {
            events: events_tx,
            closed: AtomicBool::new(false),
        }));

        let spawned = std::thread::Builder::new()
            .name("arcus-vector-sweeper".into())
            .spawn(move || {
                let _ = ready_tx.send(());
                sweeper.run(&events_rx);
            });

        if let Err(e) = spawned {
            log::warn(&format!("arcus-vector: the sweeper could not spawn: {e}"));
            return None;
        }

        if ready_rx.recv().is_err() {
            log::warn("arcus-vector: the sweeper ended before it ran");
            return None;
        }

        Some(sweeper)
    }

    pub(super) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let _ = self.events.send(Sweep::Shutdown);
    }

    fn run(&self, events: &Receiver<Sweep>) {
        for sweep in events {
            if self.closed.load(Ordering::Acquire) {
                break;
            }
            match sweep {
                Sweep::Release(elem_ptr) => {
                    // SAFETY: the reference the graph held, handed here to be released.
                    if let Ok(elem) = unsafe { Elem::new(elem_ptr) } {
                        elem.release();
                    }
                }
                Sweep::Block(wait) => while wait.recv().is_ok() {},
                Sweep::Shutdown => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::sync_channel;
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_block_holds_back_what_follows_until_its_search_is_done() {
        let sweeper = Sweeper::start().unwrap();
        let (done, wait) = channel();
        let _ = sweeper.events.send(Sweep::Block(wait));
        // A rendezvous: a send gets through only while the sweeper waits on it.
        let (probe, next) = sync_channel(0);
        let _ = sweeper.events.send(Sweep::Block(next));
        std::thread::sleep(Duration::from_millis(50));
        assert!(probe.try_send(()).is_err());
        drop(done);
        assert!(probe.send(()).is_ok());
        drop(probe);
        sweeper.close();
    }

    #[test]
    fn a_closed_sweeper_ends() {
        let sweeper = Sweeper::start().unwrap();
        sweeper.close();
        // Its thread drops the receiver as it ends.
        let ended = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            sweeper.events.send(Sweep::Shutdown).is_err()
        });
        assert!(ended);
    }
}
