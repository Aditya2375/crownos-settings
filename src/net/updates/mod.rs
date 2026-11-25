//! The system update backend: `crownos-updated`, the root daemon that checks,
//! downloads and installs the next CrownOS release.
//!
//! The house shape (see [`crate::net`]): [`UpdatesCommand`] for the four
//! verbs and the reboot that needs no daemon, [`UpdatesEvent`] for what the
//! daemon and the compositor say, and [`UpdatesState`] in the [`Store`](crate::state::Store). The daemon's
//! snapshot types are re-exported, not mirrored.

mod daemon;
mod reboot;
mod state;
mod worker;

pub use state::{Link, UpdatesState};
pub use update_client::proto::{
    ApplyStep, DownloadStatus, FailedStep, Failure, NextRelease, PendingRestart, Phase,
    RestartKind, RolledBack, Snapshot, Verb,
};
#[cfg(test)]
pub use update_client::proto::{
    InProgress, PackageName, ReleaseVersion, RestartNeed, Rollback, SnapperNumber,
};

use crownui::prelude::{Cx, Signal};

use crate::util::worker::spawn_worker;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdatesCommand {
    Check,
    Download,
    Apply,
    /// Carries the kind the restart card shows: a session restart is the
    /// compositor's job after the daemon accepts it.
    Restart(RestartKind),
    /// Reboots through logind, for a daemon that is too old to answer.
    RebootComputer,
}

impl UpdatesCommand {
    pub fn verb(self) -> Option<Verb> {
        match self {
            Self::Check => Some(Verb::Check),
            Self::Download => Some(Verb::Download),
            Self::Apply => Some(Verb::Apply),
            Self::Restart(_) => Some(Verb::Restart),
            Self::RebootComputer => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum UpdatesEvent {
    /// Connected and subscribed; the snapshot follows.
    Online,
    /// The daemon cannot be reached. Retries are already scheduled.
    Offline,
    /// The running daemon is older than this app. Only a restart of the
    /// computer replaces it.
    RestartRequired,
    Snapshot(Box<Snapshot>),
    Progress {
        phase: Phase,
        fraction: Option<f32>,
        line: String,
    },
    /// A verb failed. Already human-readable.
    Error(String),
    /// The daemon refused to start the update. The text says what to do.
    PowerRequired(String),
    /// The reboot did not start. The text is the whole message.
    RebootFailed(String),
    /// The daemon finished the update, but the compositor did not restart
    /// the session.
    SessionRestartFailed(String),
}

/// Starts the update backend for as long as the calling component lives.
pub fn updates_worker(cx: &mut Cx, updates: Signal<UpdatesState>) {
    let sender = spawn_worker(cx, worker::run, move |cx, event| {
        updates.update(cx, |state| state.apply(event));
    });
    updates.update(cx, |state| state.attach(sender));
}
