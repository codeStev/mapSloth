//! Background jobs (exporting, printing, sending to a VTT, importing
//! packs): they run on threads of their own and hand what they found back
//! to the session, which applies it on the UI's thread.
//!
//! When a job has news (progress, its result), the session's change
//! signal ([`SessionPorts::changed`](crate::SessionPorts::changed), ADR-0098)
//! tells the UI, from the job's thread; the UI then sends
//! [`Intent::Poll`](crate::Intent::Poll) on its own thread.

use std::sync::{
    Arc,
    mpsc::{self, Receiver, Sender},
};

use crate::{Context, Session};

/// What a job hands back: applied to the session on the UI's thread, with
/// what the UI lends.
type Apply = Box<dyn FnOnce(&mut Session, &mut Context) + Send>;

/// Tells the UI the session has news; callable from any thread.
pub type Changed = Arc<dyn Fn() + Send + Sync>;

/// The running jobs' way back.
pub(crate) struct Jobs {
    sender: Sender<Apply>,
    inbox: Receiver<Apply>,
    changed: Changed,
}

impl Jobs {
    pub(crate) fn new(changed: Changed) -> Self {
        let (sender, inbox) = mpsc::channel();
        Self {
            sender,
            inbox,
            changed,
        }
    }

    fn reporter(&self) -> Reporter {
        Reporter {
            sender: self.sender.clone(),
            changed: Arc::clone(&self.changed),
        }
    }
}

/// A job's way to report back to the session.
#[derive(Clone)]
pub(crate) struct Reporter {
    sender: Sender<Apply>,
    changed: Changed,
}

impl Reporter {
    /// Hands `apply` to the session (applied on the next poll).
    pub(crate) fn send(&self, apply: impl FnOnce(&mut Session) + Send + 'static) {
        self.send_with_context(move |session, _| apply(session));
    }

    /// Hands `apply` to the session, applied with what the UI lends;
    /// `false` if the session is gone.
    pub(crate) fn send_with_context(
        &self,
        apply: impl FnOnce(&mut Session, &mut Context) + Send + 'static,
    ) -> bool {
        let sent = self.sender.send(Box::new(apply)).is_ok();
        if sent {
            (self.changed)();
        }
        sent
    }

    /// Shows `status` while the job runs.
    pub(crate) fn status(&self, status: String) {
        self.send(move |session| session.set_status(status));
    }
}

impl Session {
    /// Runs `job` on a thread of its own.
    pub(crate) fn spawn(&self, job: impl FnOnce(Reporter) + Send + 'static) {
        let reporter = self.jobs.reporter();
        std::thread::spawn(move || job(reporter));
    }

    /// A way back to the session for code on other threads (service
    /// plugins).
    pub(crate) fn reporter(&self) -> Reporter {
        self.jobs.reporter()
    }

    /// Applies what the jobs handed back since the last poll.
    pub(crate) fn poll(&mut self, cx: &mut Context) {
        while let Ok(apply) = self.jobs.inbox.try_recv() {
            apply(self, cx);
        }
    }
}
