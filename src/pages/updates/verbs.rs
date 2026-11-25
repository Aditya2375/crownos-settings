//! The buttons that send a verb to the daemon, and why one is disabled.

use crownui::kit::{ButtonKind, ButtonOptions, ButtonVariant, StatusOptions, Tone, button, status};
use crownui::prelude::{Element, IntoProp, Listeners, Runtime, Semantic, Signal, View, bind};

use crate::layout::{optional, paragraph};
use crate::net::updates::{FailedStep, UpdatesCommand, UpdatesState, Verb};

/// A button that sends `command`, disabled while the daemon would refuse it.
pub fn verb_button(
    label: impl IntoProp<String> + 'static,
    variant: ButtonVariant,
    updates: Signal<UpdatesState>,
    command: UpdatesCommand,
) -> Element<ButtonKind> {
    let verb = command.verb();
    button(label)
        .variant(variant)
        .disabled(bind(move |runtime| {
            updates.with(runtime, |state| {
                verb.is_some_and(|verb| state.refuses(verb))
            })
        }))
        .on_click(move |cx, _| updates.update(cx, |state| state.request(command)))
}

/// Why the daemon refuses `verb` while no step runs; the progress card
/// already tells about a running step. Nothing shows when it accepts.
pub fn refusal_reason(updates: Signal<UpdatesState>, verb: Verb) -> impl View {
    optional(
        move |runtime: &mut Runtime| {
            updates.with(runtime, |state| {
                state
                    .snapshot
                    .as_ref()
                    .filter(|snapshot| snapshot.is_idle())
                    .and_then(|snapshot| snapshot.refusal(verb))
                    .map(str::to_owned)
            })
        },
        |_, reason| paragraph(reason),
    )
}

/// The message of an apply that the daemon refused for a low battery, in
/// the card where the user clicked.
pub fn power_refusal(updates: Signal<UpdatesState>) -> impl View {
    optional(
        move |runtime: &mut Runtime| updates.with(runtime, |state| state.apply_blocked.clone()),
        |_, message| status(message).tone(Tone::Danger),
    )
}

/// "Update now", "Continue update" while an interrupted update waits, or
/// "Try 0.4.1 again" for a release that a rollback holds.
pub fn apply_label(state: &UpdatesState) -> String {
    if state.continues_update() {
        return "Continue update".to_owned();
    }
    match state
        .snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.rolled_back.as_ref())
    {
        Some(rolled_back) => format!("Try {} again", rolled_back.failed),
        None => "Update now".to_owned(),
    }
}

/// The command that tries the failed step again: the restart that is still
/// owed, the interrupted update, the failed install or download, or a new
/// check.
pub fn retry_command(state: &UpdatesState) -> (UpdatesCommand, &'static str) {
    const TRY_AGAIN: &str = "Try again";
    let Some(snapshot) = state.snapshot.as_ref() else {
        return (UpdatesCommand::Check, TRY_AGAIN);
    };
    if let Some(pending) = &snapshot.pending_restart {
        return (UpdatesCommand::Restart(pending.kind), TRY_AGAIN);
    }
    if snapshot.in_progress.is_some() {
        return (UpdatesCommand::Apply, "Continue update");
    }
    match snapshot.failure.as_ref().map(|failure| failure.step) {
        Some(FailedStep::Apply(_)) if snapshot.next.is_some() => (UpdatesCommand::Apply, TRY_AGAIN),
        Some(FailedStep::Download) => (UpdatesCommand::Download, TRY_AGAIN),
        _ => (UpdatesCommand::Check, TRY_AGAIN),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::updates::{RolledBack, SnapperNumber, Snapshot};

    fn state_with(snapshot: Snapshot) -> UpdatesState {
        let mut state = UpdatesState::default();
        state.snapshot = Some(snapshot);
        state
    }

    #[test]
    fn the_apply_label_follows_the_state() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(apply_label(&state_with(Snapshot::default())), "Update now");
        let held = state_with(Snapshot {
            rolled_back: Some(RolledBack {
                failed: "0.4.1".parse()?,
                restored: "0.4.0".parse()?,
                snapshot: SnapperNumber(7),
            }),
            ..Snapshot::default()
        });
        assert_eq!(apply_label(&held), "Try 0.4.1 again");
        Ok(())
    }
}
