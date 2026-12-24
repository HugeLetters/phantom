//! A job the actor starts off its turn for one torrent, which waits for what it comes to while everything
//! else goes on: the torrent keeps the [`Job`] where it waits, the job has its [`Ticket`] and hands it back
//! with its answer, a message. The actor takes an answer only while the torrent still waits for that very
//! job: one that comes once the torrent is gone, back again, or past waiting is dropped, and the job, told
//! so as it goes on, stops.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

/// The torrent's side, holding how much the job has done. Dropped, nothing waits for the job any more.
#[derive(Debug, Clone)]
pub struct Job(Arc<AtomicU64>);

/// The job's side.
#[derive(Debug)]
pub struct Ticket(Weak<AtomicU64>);

impl Job {
    pub fn new() -> (Self, Ticket) {
        let done = Arc::new(AtomicU64::new(0));
        let ticket = Ticket(Arc::downgrade(&done));
        (Self(done), ticket)
    }

    /// Whether `ticket` is this job's.
    pub fn is(&self, ticket: &Ticket) -> bool {
        std::ptr::eq(Arc::as_ptr(&self.0), ticket.0.as_ptr())
    }

    /// How much it has done, as it counts it ([`Ticket::went`]).
    pub fn done(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

impl Ticket {
    /// The job did `more`: whether its torrent still waits for it. It stops if not.
    pub fn went(&self, more: u64) -> bool {
        self.0.upgrade().map(|done| done.fetch_add(more, Ordering::Relaxed)).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_is_told_by_its_ticket_and_stops_once_nothing_waits_for_it() {
        let ((job, ticket), (_other, others)) = (Job::new(), Job::new());
        assert!(job.is(&ticket) && !job.is(&others));
        assert!(ticket.went(3) && ticket.went(4));
        assert_eq!(job.done(), 7);
        drop(job);
        assert!(!ticket.went(1), "nothing waits for it");
    }
}
