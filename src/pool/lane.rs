use std::borrow::Cow;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};

use crossbeam_channel::{Receiver, Sender, bounded, unbounded};

use super::Waiter;
use crate::memcached::server::log;
use crate::op::Job;

enum Task {
    Job(Job, Option<Waiter>),
    Stop,
}

#[derive(Clone)]
pub(super) struct Queue {
    job_tx: Sender<Task>,
    job_rx: Receiver<Task>,
}

impl Queue {
    pub(super) fn new() -> Self {
        let (job_tx, job_rx) = unbounded();
        Self { job_tx, job_rx }
    }
}

pub(super) struct Lane {
    id: usize,
    job_tx: Sender<Task>,
    closed: AtomicBool,
}

impl Lane {
    pub(super) fn start(id: usize, Queue { job_tx, job_rx }: Queue) -> Option<&'static Self> {
        let (ready_tx, ready_rx) = bounded(1);
        let lane: &'static Self = Box::leak(Box::new(Self {
            id,
            job_tx,
            closed: AtomicBool::new(false),
        }));

        let spawned = std::thread::Builder::new()
            .name(format!("arcus-vector-{}", lane.id))
            .spawn(move || {
                let _ = ready_tx.send(());
                lane.run(&job_rx);
            });

        if let Err(e) = spawned {
            log::warn(&format!("arcus-vector: lane {id} could not spawn: {e}"));
            return None;
        }

        if ready_rx.recv().is_err() {
            log::warn(&format!("arcus-vector: lane {id} ended before it ran"));
            return None;
        }

        Some(lane)
    }

    pub(super) fn send(&self, job: Job, waiter: Option<Waiter>) -> bool {
        self.job_tx.send(Task::Job(job, waiter)).is_ok()
    }

    pub(super) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let _ = self.job_tx.send(Task::Stop);
    }

    fn run(&self, tasks: &Receiver<Task>) {
        for task in tasks {
            if self.closed.load(Ordering::Acquire) {
                break;
            }

            match task {
                Task::Job(job, waiter) => drop(catch_unwind(AssertUnwindSafe(|| {
                    let reply = job.run().unwrap_or_else(|e| Cow::Borrowed(e.reply()));
                    if let Some(waiter) = waiter {
                        waiter.answer(reply);
                    }
                }))),
                Task::Stop => break,
            }
        }
    }
}
