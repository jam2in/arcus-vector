use crate::op::Job;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    Create,
    Drop,
    Upsert,
    SetMeta,
    Delete,
}

impl Expect {
    pub(super) fn awaits(self, job: &Job) -> bool {
        match self {
            Self::Create => matches!(job, Job::Create(_)),
            Self::Drop => matches!(job, Job::Drop(_)),
            Self::Upsert => matches!(job, Job::Upsert(_)),
            Self::SetMeta => matches!(job, Job::Upsert(job) if job.old.is_some()),
            Self::Delete => matches!(job, Job::Delete(_)),
        }
    }
}
