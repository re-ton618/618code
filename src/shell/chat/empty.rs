//! A thread nothing was said in: whom it is with and where, to be chosen
//! while it can be, and a few ways to begin.

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::row::{self, Loudness, Mark, mark_cell};
use crate::agent::Limits;
use crate::format;
use crate::model::catalog::Asked;
use crate::model::projects::{Message as ProjectMessage, Purpose};
use crate::model::thread::Draft;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, ThreadId, catalog, select};
use crate::shell::limits::limits_row;
use crate::shell::{Here, here};
use crate::theme::CHROME_BORDER_WIDTH;
use crate::ui::{
    Icon, ROW_HEIGHT, accent_button, cells, choice, edged, label_column_row, pressable,
    section_title, warning_strip,
};

const TEXT_SIZE: f32 = 11.0;
const CELL_PADDING: f32 = 10.0;
/// What a thread can begin with.
const STARTS: [(Icon, &str); 4] = [
    (Icon::File, "Explain how this project is organized"),
    (Icon::Terminal, "Fix the failing tests"),
    (Icon::Search, "Review my latest changes"),
    (Icon::Edit, "Make a list of what is left to do"),
];

pub(super) fn empty(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let send = move |message| store.dispatch(Message::Threads(message));

    let profiles = store.select(select::profiles);
    let profile = store.select(move |model| select::profile(model, thread));
    let agent = store.select(move |model| select::agent(model, thread));
    let project = store.select(move |model| Some(model.threads.get(&thread)?.desk.project));
    let projects = store.select(select::projects);
    // How the profile runs, and where the project is.
    let runs = store.select(move |model| {
        let Some(setup) = model.threads.get(&thread).map(|of| &of.desk.setup) else {
            return SharedString::default();
        };
        format!(
            "{} \u{b7} {} effort \u{b7} {}",
            catalog::name(model, setup.agent, &setup.model),
            setup.effort.label(),
            setup.permission.label()
        )
        .into()
    });
    let place = store.select(move |model| {
        let Some(desk) = model.threads.get(&thread).map(|of| &of.desk) else {
            return SharedString::default();
        };
        let Some(project) = model.project(desk.project) else {
            return SharedString::default();
        };
        let folder = format::path(&project.folder);
        match &project.branch {
            Some(branch) if !branch.is_empty() => format!("{folder} \u{b7} {branch}").into(),
            _ => folder,
        }
    });

    let start = |(icon, says): (Icon, &'static str)| {
        let row = button()
            .w_full()
            .h(px(ROW_HEIGHT + CHROME_BORDER_WIDTH))
            .flex_shrink_0()
            .flex_row()
            .items_center()
            .pr(px(CELL_PADDING))
            .border_b_1()
            .border_color(move || theme().border);
        pressable!(row, card)
            .accessibility_label(says)
            .on_press(move || {
                let draft = Draft {
                    text: says.to_owned(),
                    ..Draft::default()
                };
                send(ThreadMessage::Prompted(thread, draft));
            })
            .child(mark_cell(row::height(), move || {
                Mark::Of(icon, Loudness::Faint)
            }))
            .child(said(move || says.into()).flex_1().min_w(px(0.0)))
    };

    let missing = store.select(move |model| {
        let agent = select::agent(model, thread);
        match &model.offers.of(agent).asked {
            Asked::Failed(why) => Some((agent, why.clone())),
            _ => None,
        }
    });

    scroll()
        .flex_1()
        .min_h(px(0.0))
        .child(section_title("New thread"))
        // Who starts the app for the first time may not have it yet.
        .child(dynamic(move || {
            let (agent, why) = missing.get()?;
            let again = move || store.ask_offers(agent);
            Some(untracked(|| {
                view()
                    .w_full()
                    .flex_row()
                    .border_b_1()
                    .border_color(move || theme().border)
                    .child(
                        warning_strip(why)
                            .flex_1()
                            .min_w(px(0.0))
                            .justify_center(),
                    )
                    .child(edged(accent_button("Look again", again)).h(px(ROW_HEIGHT)))
                    .into_element()
            }))
        }))
        .child(label_column_row("Profile").child(dynamic(move || {
            let profiles = profiles.get().into_iter();
            untracked(|| {
                cells(profiles.map(|(id, name)| {
                    choice(
                        name,
                        move || profile.get() == Some(id),
                        move || send(ThreadMessage::ProfileChosen(thread, id)),
                    )
                }))
            })
        })))
        .child(label_column_row("Model").child(quiet(runs)))
        // Another profile, or agent, has limits of its own.
        .child(dynamic(move || {
            profile.get();
            agent.get();
            untracked(|| {
                let setup = store.peek(|model| Some(model.desk(thread)?.setup.clone()))?;
                let set = move |change: &dyn Fn(&mut Limits)| {
                    let now = store.peek(|model| Some(model.desk(thread)?.setup.limits));
                    if let Some(mut limits) = now {
                        change(&mut limits);
                        send(ThreadMessage::LimitsChosen(thread, limits));
                    }
                };
                Some(limits_row(setup.agent, setup.limits, set).into_element())
            })
        }))
        .child(label_column_row("Folder").child(dynamic(move || {
            let projects = projects.get().into_iter();
            untracked(|| {
                let another = choice(
                    "Another\u{2026}",
                    || false,
                    move || {
                        let wanted = ProjectMessage::Wanted(Purpose::Thread(thread));
                        store.dispatch(Message::Projects(wanted));
                    },
                );
                let known = projects.map(|(id, name)| {
                    choice(
                        name,
                        move || project.get() == Some(id),
                        move || send(ThreadMessage::ProjectChosen(thread, id)),
                    )
                });
                cells(known.chain([another]))
            })
        })))
        .child(label_column_row("Path").child(quiet(place)))
        .child(section_title("Start with"))
        .children(STARTS.map(start))
}

/// What the choice over it comes to.
fn quiet(says: Memo<SharedString>) -> View {
    view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .justify_center()
        .px(px(CELL_PADDING))
        .border_l_1()
        .border_color(move || theme().border)
        .child(said(move || says.get()).text_color(move || theme().muted_foreground))
}

fn said(says: impl Fn() -> SharedString + 'static) -> Text {
    text(says)
        .text_size(px(TEXT_SIZE))
        .number_of_lines(1)
        .text_color(move || theme().foreground)
}
