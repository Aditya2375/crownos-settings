//! The Gaming page: the settings a game cares about, in one place.

use std::time::Duration;

use crownos_config::schema::Compositor;
use crownui::kit::{icons, toggle};
use crownui::prelude::{AnyView, Cx, Signal, Store as Cell, View, bind, vstack};

use crate::layout::{optional, setting_row_desc, settings_card_titled, settings_divider, when};
use crate::net::gaming::{self, Gaming, PackageAction};
use crate::pages::display::adaptive_sync;
use crate::pages::display::output_names::OutputNames;
use crate::pages::{PageDescriptor, page};
use crate::state::Store;
use crate::util::bridge::bridge;
use crate::util::worker::mailbox;

/// How often an install in progress is looked at again while the page is open.
const RECHECK_INTERVAL: Duration = Duration::from_secs(5);

pub const PAGE: PageDescriptor = PageDescriptor {
    title: "Gaming",
    slug: "gaming",
    icon: icons::GAMEPAD_2,
    keywords: &["game", "games", "steam", "vrr", "tearing", "performance"],
    build,
};

fn build(cx: &mut Cx, store: Store) -> AnyView {
    let helper_installed = gaming::helper_installed();
    page(
        &PAGE,
        (settings_card_titled(
            "Gaming",
            (
                adaptive_sync_row(store),
                tearing_row(cx, store),
                settings_divider(),
                hold_performance_row(cx, store),
                when(
                    move |_| helper_installed,
                    |cx| vstack((settings_divider(), packages_row(cx))),
                ),
            ),
        ),),
    )
}

/// Adaptive sync for the primary monitor, the one a game is showing on, and
/// the divider under it. Hidden while no connected monitor can do variable
/// refresh.
fn adaptive_sync_row(store: Store) -> impl View {
    let outputs = store.outputs;
    optional(
        move |runtime| {
            let configured = store.section(runtime, |compositor: &Compositor| {
                compositor.primary_output.clone()
            });
            outputs.with(runtime, |outputs| {
                outputs
                    .primary(configured.as_deref())
                    .filter(|monitor| monitor.vrr_capable)
                    .and_then(OutputNames::of)
            })
        },
        move |cx, names| {
            vstack((
                adaptive_sync::row(cx, store, names, false),
                settings_divider(),
            ))
        },
    )
}

/// Lets a fullscreen game tear instead of waiting for vblank.
fn tearing_row(cx: &mut Cx, store: Store) -> impl View {
    let tearing = bridge(
        cx,
        move |runtime| {
            store.section(runtime, |compositor: &Compositor| {
                compositor.gaming.allow_tearing
            })
        },
        move |runtime, on| {
            store.update(runtime, |compositor: &mut Compositor| {
                compositor.gaming.allow_tearing = on;
            });
        },
    );
    setting_row_desc(
        "Allow tearing",
        "Let fullscreen games skip vblank to cut latency",
        toggle(tearing),
    )
}

/// Keeps the performance profile while a game is in front.
fn hold_performance_row(cx: &mut Cx, store: Store) -> impl View {
    let hold = bridge(
        cx,
        move |runtime| {
            store.section(runtime, |compositor: &Compositor| {
                compositor.gaming.hold_performance_profile
            })
        },
        move |runtime, on| {
            store.update(runtime, |compositor: &mut Compositor| {
                compositor.gaming.hold_performance_profile = on;
            });
        },
    );
    setting_row_desc(
        "Hold the performance profile",
        "Keep the system at full speed while a game is in front",
        toggle(hold),
    )
}

/// The gaming packages, installed in the background the way Windows apps
/// support is. The switch is optimistic: it shows the wanted state at once
/// and snaps back to the real one when the helper answers. Requests
/// serialize, and a click made while one runs is kept and sent after it, so
/// the bridge never drops it.
fn packages_row(cx: &mut Cx) -> impl View + use<> {
    let status = cx.signal(Gaming::current());
    let initially_on = status.with_untracked(cx, |status| status.is_on());
    let wanted = cx.signal(initially_on);
    let failure: Signal<Option<String>> = cx.signal(None);
    let busy = cx.store(false);
    let queued = cx.store(None::<PackageAction>);
    let requests = mailbox(cx, move |cx, action: PackageAction| {
        if busy.with(cx, |busy| *busy) {
            queued.update(cx, |slot| *slot = Some(action));
        } else {
            run_request(cx, action, status, wanted, failure, busy, queued);
        }
    });
    let on = bridge(
        cx,
        move |runtime| wanted.get(runtime),
        move |cx, on| {
            wanted.set(cx, on);
            let _ = requests.send(if on {
                PackageAction::Enable
            } else {
                PackageAction::Disable
            });
        },
    );
    recheck_while_installing(cx, status);
    setting_row_desc(
        "Gaming packages",
        bind(move |runtime| match failure.get(runtime) {
            Some(error) => error,
            None => packages_description(status.get(runtime)).to_owned(),
        }),
        toggle(on),
    )
}

/// Runs one helper request, then any click that arrived while it ran. A
/// finished request refreshes the real state; a failed one says so in the
/// row.
fn run_request(
    cx: &mut Cx,
    action: PackageAction,
    status: Signal<Gaming>,
    wanted: Signal<bool>,
    failure: Signal<Option<String>>,
    busy: Cell<bool>,
    queued: Cell<Option<PackageAction>>,
) {
    busy.update(cx, |busy| *busy = true);
    cx.spawn(gaming::request(action), move |cx, reply| {
        busy.update(cx, |busy| *busy = false);
        let now = match reply {
            Ok((now, _)) => {
                failure.set(cx, None);
                now
            }
            Err(error) => {
                failure.set(cx, Some(error));
                Gaming::current()
            }
        };
        status.set(cx, now);
        wanted.set(cx, now.is_on());
        if let Some(next) = queued.update(cx, |slot| slot.take()) {
            run_request(cx, next, status, wanted, failure, busy, queued);
        }
    });
}

fn recheck_while_installing(cx: &mut Cx, status: Signal<Gaming>) {
    let pause = async { tokio::time::sleep(RECHECK_INTERVAL).await };
    cx.spawn(pause, move |cx, ()| {
        if status.with_untracked(cx, |status| *status == Gaming::Installing) {
            let now = Gaming::current();
            if now != Gaming::Installing {
                status.set(cx, now);
            }
        }
        recheck_while_installing(cx, status);
    });
}

fn packages_description(status: Gaming) -> &'static str {
    match status {
        Gaming::Off => "Steam, Proton and the gaming tools",
        Gaming::Installing => {
            "Setting up in the background; the packages install once you're online"
        }
        Gaming::Ready => "Ready. Open Steam to start playing",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_package_state_says_what_happens_next() {
        let lines = [Gaming::Off, Gaming::Installing, Gaming::Ready].map(packages_description);
        assert!(lines.iter().all(|line| !line.is_empty()));
        assert!(lines[1].contains("online"));
    }
}
