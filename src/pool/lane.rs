use std::borrow::Cow;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use super::Waiter;
use crate::memcached::server::log;
use crate::op::Job;

enum Task {
    Job(Job, Option<Waiter>),
    Stop,
}

pub(super) struct Lane {
    id: usize,
    job_tx: Sender<Task>,
    remaining_count: AtomicUsize,
    closed: AtomicBool,
}

impl Lane {
    pub(super) fn start(id: usize) -> Option<&'static Self> {
        let (job_tx, job_rx) = channel();
        let (ready_tx, ready_rx) = channel();
        let lane: &'static Self = Box::leak(Box::new(Self {
            id,
            job_tx,
            remaining_count: AtomicUsize::new(0),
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

    pub(super) fn remaining_count(&self) -> usize {
        self.remaining_count.load(Ordering::Relaxed)
    }

    pub(super) fn send(&self, job: Job, waiter: Option<Waiter>) -> bool {
        self.remaining_count.fetch_add(1, Ordering::Relaxed);

        match self.job_tx.send(Task::Job(job, waiter)) {
            Ok(()) => true,
            Err(_) => {
                self.remaining_count.fetch_sub(1, Ordering::Relaxed);
                false
            }
        }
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

            self.remaining_count.fetch_sub(1, Ordering::Relaxed);
        }
    }
}
