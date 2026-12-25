//! The settings of the phone, all on one page: the computer and how the two are
//! in touch, what the phone tells of, how it looks, and what it is. What the
//! agents run with is the computer's to set.

use nsh_base::theme;
use nsh_core::notifications::NotificationPermission;
use nsh_core::prelude::*;

use super::bar::{State, back_cell, bar, computers_name, state, title};
use super::limit;
use super::menu::{self, choice};
use super::rows::{does, note, opens, pick, section, tells, warning};
use crate::model::chrome::{Category, Message as ChromeMessage};
use crate::model::computer::{self, Line, Message as ComputerMessage};
use crate::model::settings::{Alerts, InTouch, Message as SettingsMessage, ToolDensity};
use crate::model::{Message, Model};
use crate::remote::link::Way;
use crate::shell::{Here, here};
use crate::theme::Id;
use crate::{TITLE, format};

pub(super) fn page() -> View {
    let Here { store, .. } = here();
    // The user may have changed it in the system's settings since.
    let asks = ChromeMessage::CategoryPressed(Category::Notifications);
    store.dispatch(Message::Chrome(asks));
    let phone = store.select(|model| model.computer.is_some());
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(bar().child(back_cell()).child(title("Settings")))
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .child(when(phone, computer))
                .child(notifications())
                .child(when(phone, in_touch))
                .child(look())
                .child(about()),
        )
}

fn choose(message: SettingsMessage) -> impl Fn() + 'static {
    let Here { store, .. } = here();
    move || store.dispatch(Message::Settings(message.clone()))
}

/// How the two are in touch, while they are.
fn way(model: &Model) -> Option<Way> {
    match model.computer.as_ref()?.line {
        Line::There(way) => Some(way),
        _ => None,
    }
}

fn reached(way: Way) -> SharedString {
    let how = if way.direct {
        "Direct"
    } else {
        "Through a relay"
    };
    // Not measured yet.
    if way.takes == 0 {
        return how.into();
    }
    format!("{how}, {} ms", way.takes).into()
}

fn computer() -> View {
    let Here { store, .. } = here();
    let name = store.select(computers_name);
    let state = store.select(state);
    let way = store.select(way);
    let since = store.moment(move || match state.get() {
        State::Away(since) => since,
        _ => 0,
    });
    let reached = computed(move || match (way.get(), state.get()) {
        (Some(way), _) => reached(way),
        (None, State::Away(_)) => format!("Offline since {}", since.get()).into(),
        (None, State::Refused) => "Not paired any more".into(),
        (None, _) => "Connecting\u{2026}".into(),
    });
    let data = computed(move || {
        let Way { sent, came, .. } = way.get().unwrap_or_default();
        let (sent, came) = (format::bytes(sent), format::bytes(came));
        SharedString::from(format!("{sent} sent, {came} received"))
    });
    // Pressed once, it asks.
    let sure = signal(false);
    let forget = move || store.dispatch(Message::Computer(ComputerMessage::Forgotten));
    view()
        .w_full()
        .child(section("Computer"))
        .child(tells("Name", name))
        .child(tells("Connection", reached))
        .child(when(
            move || way.get().is_some(),
            move || tells("Data since the start", data),
        ))
        .child(limit::of_all())
        .child(
            when(sure, move || {
                view()
                    .w_full()
                    .child(warning(
                        "This phone would show nothing then, until you scan a new code.",
                    ))
                    .child(does(
                        move || SharedString::from(format!("Forget {}", name.get())),
                        || theme().destructive,
                        forget,
                    ))
                    .child(does(
                        || "Keep it".into(),
                        || theme().foreground,
                        move || sure.set(false),
                    ))
            })
            .otherwise(move || {
                does(
                    || "Forget this computer\u{2026}".into(),
                    || theme().destructive,
                    move || sure.set(true),
                )
            }),
        )
}

/// One of the switches.
type Switch = fn(&mut Alerts) -> &mut bool;

fn notifications() -> View {
    let Here { store, .. } = here();
    let denied = store.select(|model| model.news.system == Some(NotificationPermission::Denied));
    let switch = move |name: &'static str, of: Switch| {
        let on = store.select(move |model| *of(&mut model.settings.alerts.clone()));
        pick(
            name,
            move || on.get(),
            move || {
                let mut alerts = store.peek(|model| model.settings.alerts);
                *of(&mut alerts) = !on.get_untracked();
                store.dispatch(Message::Settings(SettingsMessage::AlertsChosen(alerts)));
            },
        )
    };
    view()
        .w_full()
        .child(section("Notify me when a thread"))
        .child(when(denied, || {
            view()
                .w_full()
                .child(warning("Android does not let this app notify you."))
                .child(when_settings(|| {
                    does(
                        || "Allow it in Android's settings".into(),
                        || theme().primary,
                        || drop(open_app_settings()),
                    )
                }))
        }))
        .child(switch("Needs me", |of| &mut of.needs_you))
        .child(switch("Failed", |of| &mut of.failed))
        .child(switch("Finished", |of| &mut of.finished))
}

/// What is there only where the system has a page of settings for the app.
fn when_settings<E: IntoElement>(what: impl Fn() -> E + 'static) -> impl IntoElement {
    let there = signal(false);
    spawn(async move { there.set(app_settings_available().await) });
    when(there, what)
}

fn in_touch() -> View {
    let Here { store, .. } = here();
    let chosen = store.select(|model| model.settings.in_touch);
    view()
        .w_full()
        .child(section("Stay in touch"))
        .children(InTouch::ALL.map(|of| {
            pick(
                of.label(),
                move || chosen.get() == of,
                choose(SettingsMessage::InTouchChosen(of)),
            )
        }))
        .child(note(
            "This phone tells you what is new only while the two are in touch. To be so always \
             costs more of its battery. Swiping the app away ends it until you open it again.",
        ))
        .child(when_settings(|| {
            let battery = computed(|| SharedString::from("Let Android keep it running"));
            view()
                .w_full()
                .child(opens("Battery", battery, || drop(open_app_settings())))
                .child(note(
                    "Set battery use to Unrestricted, or Android may cut the line while the \
                     screen is off.",
                ))
        }))
}

fn look() -> View {
    let here = here();
    let Here { store, .. } = here;
    let sheet = menu::sheet();
    let theme_name = store.select(|model| SharedString::from(model.settings.theme.label()));
    let themes = move || {
        let chosen = store.peek(|model| model.settings.theme);
        // The chosen one first: there are many.
        let mut all = Id::ALL.to_vec();
        all.sort_by_key(|&id| id != chosen);
        view().children(all.into_iter().map(|id| {
            choice(id.label(), id == chosen, move || {
                here.dispatch(Message::Settings(SettingsMessage::ThemeChosen(id)));
            })
        }))
    };
    let tools = store.select(|model| model.settings.tools);
    let unfolded = move || tools.get() == ToolDensity::Unfolded;
    view()
        .w_full()
        .child(section("Look"))
        .child(opens("Theme", theme_name, move || {
            sheet.open("Theme", themes);
        }))
        .child(pick("Tool calls begin unfolded", unfolded, move || {
            let of = match tools.get_untracked() {
                ToolDensity::Folded => ToolDensity::Unfolded,
                ToolDensity::Unfolded => ToolDensity::Folded,
            };
            store.dispatch(Message::Settings(SettingsMessage::ToolsChosen(of)));
        }))
}

fn about() -> View {
    let Here { store, .. } = here();
    let version = computed(|| SharedString::from(env!("CARGO_PKG_VERSION")));
    let theirs = store.select(|model| {
        let told = |of: &computer::State| of.version.clone();
        model.computer.as_ref().map(told).unwrap_or_default()
    });
    view()
        .w_full()
        .child(section("About"))
        .child(tells(TITLE, version))
        .child(when(
            move || !theirs.with(|of| of.is_empty()),
            move || tells("On the computer", theirs),
        ))
}
