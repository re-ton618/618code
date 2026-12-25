//! Layout: which sidebars this window has, how a composer is while its
//! thread works and which way what it sends goes then, and how tool calls
//! show, who writes the threads' titles, which figures an answer has under it,
//! and what the bar under the workspace has.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::bar;
use crate::agent::Agent;
use crate::model::keybinds::Action;
use crate::model::settings::{
    Figure, Message as SettingsMessage, Sending, ToolDensity, WhileWorking,
};
use crate::model::windows::Region;
use crate::model::{Message, catalog, select};
use crate::shell::parts::keys;
use crate::shell::{Here, here};
use crate::ui::{choice, label_column_row, section_title, strip};

pub(super) fn page() -> View {
    let Here { store, window } = here();
    let composer = store.select(|model| model.settings.composer);
    let tools = store.select(|model| model.settings.tools);
    let sending = store.select(|model| model.settings.sending);
    let titles = store.select(|model| model.settings.titles);
    let small = store.select(|model| {
        let small = &model.offers.of(Agent::OF_THE_APP).catalog.small;
        let (small, role) = small.as_ref()?;
        Some((catalog::name(model, Agent::OF_THE_APP, small), *role))
    });
    let other = store.select(|model| keys(model, Action::SendOther));
    let shown = move |name, region, action| {
        let shows = store.select(move |model| select::shows_sidebar(model, window, region));
        label_column_row(name).children([("Shown", true), ("Hidden", false)].map(
            |(label, shown)| {
                choice(
                    label,
                    move || shows.get() == shown,
                    move || {
                        if shows.get_untracked() != shown {
                            store.press(window, action);
                        }
                    },
                )
            },
        ))
    };
    let send = move |message| store.dispatch(Message::Settings(message));
    view()
        .w_full()
        .child(section_title("Window"))
        .child(shown("Threads", Region::Threads, Action::ToggleSidebar))
        .child(shown("Files", Region::Folder, Action::ToggleFolder))
        .child(section_title("Chat"))
        .child(
            label_column_row("Message box").children(WhileWorking::ALL.map(|of| {
                choice(
                    of.label(),
                    move || composer.get() == of,
                    move || send(SettingsMessage::ComposerChosen(of)),
                )
            })),
        )
        .child(
            label_column_row("Tool calls").children(ToolDensity::ALL.map(|of| {
                choice(
                    of.label(),
                    move || tools.get() == of,
                    move || send(SettingsMessage::ToolsChosen(of)),
                )
            })),
        )
        .child(
            label_column_row("While it works").children(Sending::ALL.map(|of| {
                choice(
                    of.label(),
                    move || sending.get() == of,
                    move || send(SettingsMessage::SendingChosen(of)),
                )
            })),
        )
        .child(strip(move || {
            let other = other.get();
            SharedString::from(format!(
                "A message to a thread that works goes into the turn that runs (steer), or waits \
                 for the end of it (queue). {other} sends one the other way. Commands of \
                 the agent, and messages after you changed the model, effort or permission, \
                 always wait."
            ))
        }).border_b_1().border_color(move || theme().border))
        .child(section_title("Thread titles"))
        .child(
            label_column_row("Title").children(
                [("Short, by a model", true), ("Your first line", false)].map(|(label, on)| {
                    choice(
                        label,
                        move || titles.get() == on,
                        move || send(SettingsMessage::TitlesTurned(on)),
                    )
                }),
            ),
        )
        .child(strip(move || {
            SharedString::from(match small.get() {
                Some((name, role)) => format!(
                    "{name} writes it once a new thread answers, for a fraction of a cent. OMP \
                     asks the first of its roles tiny, commit and smol that you gave a model: \
                     here that is {role}."
                ),
                None => "The thread's own model writes it once a new thread answers, or OMP's \
                         default model for a thread of Pi's. Give OMP's role tiny a model for \
                         less."
                    .to_owned(),
            })
        }).border_b_1().border_color(move || theme().border))
        .child(section_title("Under an answer"))
        .children(Figure::ALL.map(figure))
        .child(strip(
            "Speed counts all tokens a request wrote, its thoughts too, over the time from when it \
             was sent to the end of its answer. First token is how long it waited for that. Both \
             are averages over the turn's requests, as in the Usage tab, and leave out the time \
             that tools take. What an agent does not tell is not shown. In a narrow tab the last \
             figures go first.",
        ).border_b_1().border_color(move || theme().border))
        .child(bar::section())
}

/// Whether a figure shows.
fn figure(of: Figure) -> View {
    let Here { store, .. } = here();
    let shows = store.select(move |model| model.settings.figures.show(of));
    label_column_row(of.label()).children([("Shown", true), ("Hidden", false)].map(
        |(label, shown)| {
            choice(
                label,
                move || shows.get() == shown,
                move || {
                    let turned = SettingsMessage::FigureTurned(of, shown);
                    store.dispatch(Message::Settings(turned));
                },
            )
        },
    ))
}
