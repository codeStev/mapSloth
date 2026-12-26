//! What runs in the background and how it went (ADR-0137): imports,
//! exports, sends, prints and the like each have an entry with their
//! progress, can be stopped and tried again. The status line is left to
//! the tools' hints and what an edit did.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use mapsloth_application::progress::Cancelled;

use crate::{Context, Session, jobs::Reporter};

/// Finished entries kept: the latest ones.
const KEPT: usize = 6;

/// How an activity stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ActivityState {
    /// It runs.
    Running,
    /// It was asked to stop and does so at the next occasion.
    Stopping,
    /// It went well.
    Done,
    /// It went wrong, or not all of it worked.
    Failed,
    /// The user stopped it.
    Stopped,
}

impl ActivityState {
    /// Whether it still runs.
    pub fn runs(self) -> bool {
        matches!(self, Self::Running | Self::Stopping)
    }
}

/// Something running in the background, or how it went.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Activity {
    /// Its id, for the intents about it.
    pub id: u64,
    /// What it is ("Export: Village").
    pub title: String,
    /// The step it is at, or how it went.
    pub text: String,
    /// How much is done (0 to 1); `None`: can't be told, or it is over.
    pub share: Option<f32>,
    /// How it stands.
    pub state: ActivityState,
    /// Whether it can be stopped now.
    pub can_stop: bool,
    /// Whether it can be tried again.
    pub can_retry: bool,
    /// The files it wrote, to show or share.
    pub files: Vec<PathBuf>,
}

/// The activities in one line: what runs, else how the last one went.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ActivitySummary {
    /// "Export: Village – 60 %", "2 running" or "Export: Village – done".
    pub text: String,
    /// How much of what runs is done (0 to 1), if that can be told.
    pub share: Option<f32>,
    /// How it stands.
    pub state: ActivityState,
    /// Whether the result wasn't looked at yet.
    pub fresh: bool,
}

/// What an activity is about: some don't run beside their like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Exports, packages and sends: one at a time.
    Export,
    /// Anything else.
    Other,
}

/// Does an activity again.
pub(crate) type Retry = Box<dyn FnOnce(&mut Session) + Send>;

/// How an activity ended.
pub(crate) enum Outcome {
    /// It went well: in words, with the files written.
    Done(String, Vec<PathBuf>),
    /// It went wrong: what.
    Failed(String),
    /// The user stopped it: what is left of it, in words.
    Stopped(String),
}

struct Entry {
    activity: Activity,
    kind: Kind,
    stop: Arc<AtomicBool>,
    retry: Option<Retry>,
    fresh: bool,
}

/// The activities, the newest first.
#[derive(Default)]
pub(crate) struct Activities {
    entries: Vec<Entry>,
    last_id: u64,
    revision: u64,
}

/// A running activity's end of the line: it goes along with the work and
/// tells the session how that goes. Lost before its [`end`](Self::end)
/// (the work broke down), the activity counts as failed.
pub(crate) struct Task {
    id: u64,
    stop: Arc<AtomicBool>,
    report: Reporter,
    ended: bool,
}

impl Outcome {
    /// It in words.
    pub(crate) fn text(&self) -> &str {
        match self {
            Self::Done(text, _) | Self::Failed(text) | Self::Stopped(text) => text,
        }
    }
}

impl Task {
    /// The activity's id.
    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    /// Shows the step the work is at and how much is done (`None`: as
    /// before); an error if the user wants it stopped.
    pub(crate) fn tell(&self, text: &str, share: Option<f32>) -> Result<(), Cancelled> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(Cancelled);
        }
        let (id, text) = (self.id, text.to_owned());
        self.report
            .send(move |session| session.activities.tell(id, text, share));
        Ok(())
    }

    /// Ends the activity from its job; `then` runs with the session.
    pub(crate) fn end(
        mut self,
        outcome: Outcome,
        then: impl FnOnce(&mut Session, &mut Context) + Send + 'static,
    ) {
        self.ended = true;
        let id = self.id;
        self.report.send_with_context(move |session, cx| {
            session.activities.end(id, outcome);
            then(session, cx);
        });
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        if !self.ended {
            let id = self.id;
            self.report.send(move |session| {
                let outcome = Outcome::Failed("It broke down unexpectedly".into());
                session.activities.end(id, outcome);
            });
        }
    }
}

impl Activities {
    fn changed(&mut self) {
        self.revision += 1;
    }

    fn entry(&mut self, id: u64) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.activity.id == id)
    }

    fn tell(&mut self, id: u64, text: String, share: Option<f32>) {
        let Some(e) = self.entry(id) else { return };
        // *Stopping…* stays until it did.
        if e.activity.state == ActivityState::Running {
            e.activity.text = text;
            e.activity.share = share.or(e.activity.share);
            self.changed();
        }
    }

    fn end(&mut self, id: u64, outcome: Outcome) {
        let Some(e) = self.entry(id) else { return };
        let (state, text, files) = match outcome {
            Outcome::Done(text, files) => (ActivityState::Done, text, files),
            Outcome::Failed(text) => (ActivityState::Failed, text, Vec::new()),
            Outcome::Stopped(text) => (ActivityState::Stopped, text, Vec::new()),
        };
        let a = &mut e.activity;
        (a.state, a.text, a.files) = (state, text, files);
        (a.share, a.can_stop) = (None, false);
        if state == ActivityState::Done {
            e.retry = None;
        }
        e.activity.can_retry = e.retry.is_some();
        e.fresh = true;
        let mut over = 0;
        self.entries.retain(|e| {
            over += usize::from(!e.activity.state.runs());
            e.activity.state.runs() || over <= KEPT
        });
        self.changed();
    }

    fn summary(&self) -> Option<ActivitySummary> {
        let mut running = self.entries.iter().filter(|e| e.activity.state.runs());
        if let Some(first) = running.next() {
            let a = &first.activity;
            let more = running.count();
            if more > 0 {
                return Some(ActivitySummary {
                    text: format!("{} running", more + 1),
                    share: None,
                    state: ActivityState::Running,
                    fresh: false,
                });
            }
            let text = match a.share {
                Some(share) => format!("{} – {} %", a.title, (share * 100.0) as u32),
                None => a.title.clone(),
            };
            return Some(ActivitySummary {
                text,
                share: a.share,
                state: a.state,
                fresh: false,
            });
        }
        // A result nobody saw goes before newer ones that were seen.
        let e = self
            .entries
            .iter()
            .find(|e| e.fresh)
            .or(self.entries.first())?;
        let how = match e.activity.state {
            ActivityState::Failed => "failed",
            ActivityState::Stopped => "stopped",
            _ => "done",
        };
        Some(ActivitySummary {
            text: format!("{} – {how}", e.activity.title),
            share: None,
            state: e.activity.state,
            fresh: e.fresh,
        })
    }
}

impl Session {
    /// What runs in the background and how the last ones went, the newest
    /// first.
    pub fn activities(&self) -> Vec<Activity> {
        self.activities
            .entries
            .iter()
            .map(|e| e.activity.clone())
            .collect()
    }

    /// The activities in one line; `None`: there are none.
    pub fn activity_summary(&self) -> Option<ActivitySummary> {
        self.activities.summary()
    }

    /// Grows with every change of the activities.
    pub fn activities_revision(&self) -> u64 {
        self.activities.revision
    }

    /// Whether something of this kind runs.
    pub(crate) fn runs(&self, kind: Kind) -> bool {
        self.activities
            .entries
            .iter()
            .any(|e| e.kind == kind && e.activity.state.runs())
    }

    /// The titles of what runs.
    pub(crate) fn running(&self) -> Vec<String> {
        self.activities
            .entries
            .iter()
            .filter(|e| e.activity.state.runs())
            .map(|e| e.activity.title.clone())
            .collect()
    }

    /// Stops everything that can be stopped.
    pub(crate) fn stop_all(&mut self) {
        let ids: Vec<u64> = self
            .activities
            .entries
            .iter()
            .map(|e| e.activity.id)
            .collect();
        for id in ids {
            self.stop_activity(id);
        }
    }

    /// Starts an activity; the work gets the task.
    pub(crate) fn begin(&mut self, kind: Kind, title: String, text: String) -> Task {
        self.activities.last_id += 1;
        let id = self.activities.last_id;
        let stop = Arc::new(AtomicBool::new(false));
        let entry = Entry {
            activity: Activity {
                id,
                title,
                text,
                share: None,
                state: ActivityState::Running,
                can_stop: true,
                can_retry: false,
                files: Vec::new(),
            },
            kind,
            stop: Arc::clone(&stop),
            retry: None,
            fresh: false,
        };
        self.activities.entries.insert(0, entry);
        self.activities.changed();
        Task {
            id,
            stop,
            report: self.reporter(),
            ended: false,
        }
    }

    /// How activity `task` is tried again if it fails or is stopped.
    pub(crate) fn retry_with(&mut self, task: u64, retry: impl FnOnce(&mut Self) + Send + 'static) {
        if let Some(e) = self.activities.entry(task) {
            e.retry = Some(Box::new(retry));
        }
    }

    /// `task` can't be stopped.
    pub(crate) fn unstoppable(&mut self, task: &Task) {
        if let Some(e) = self.activities.entry(task.id) {
            e.activity.can_stop = false;
        }
    }

    /// Ends `task`, whose work isn't on a job now.
    pub(crate) fn end(&mut self, mut task: Task, outcome: Outcome) {
        task.ended = true;
        self.activities.end(task.id, outcome);
    }

    /// `task` was never started after all: no trace of it is left.
    pub(crate) fn forget(&mut self, mut task: Task) {
        task.ended = true;
        self.activities.entries.retain(|e| e.activity.id != task.id);
        self.activities.changed();
    }

    pub(crate) fn stop_activity(&mut self, id: u64) {
        let Some(e) = self.activities.entry(id) else {
            return;
        };
        if e.activity.can_stop {
            e.stop.store(true, Ordering::Relaxed);
            e.activity.can_stop = false;
            e.activity.state = ActivityState::Stopping;
            e.activity.text = "Stopping…".into();
            self.activities.changed();
        }
    }

    /// Tries activity `id` again; its old entry goes.
    pub(crate) fn retry_activity(&mut self, id: u64) {
        let entries = &mut self.activities.entries;
        let Some(i) = entries
            .iter()
            .position(|e| e.activity.id == id && e.activity.can_retry)
        else {
            return;
        };
        let retry = entries.remove(i).retry;
        self.activities.changed();
        if let Some(retry) = retry {
            retry(self);
        }
    }

    /// The results were looked at.
    pub(crate) fn activities_seen(&mut self) {
        for e in &mut self.activities.entries {
            e.fresh = false;
        }
        self.activities.changed();
    }

    /// Takes what is over out of the list.
    pub(crate) fn clear_activities(&mut self) {
        self.activities.entries.retain(|e| e.activity.state.runs());
        self.activities.changed();
    }
}
