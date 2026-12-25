//! What a message is written with, in a cell of the composer that opens
//! upward: the profile with its model, effort and permission. Where the
//! thread works is chosen before it begins ([`super::empty`]), and is told
//! in the bottom bar.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::agent::{Effort, Permission};
use crate::model::settings::ProfileId;
use crate::model::thread::Setup;
use crate::model::threads::{self, Message as ThreadMessage};
use crate::model::{Message, ThreadId, catalog, select};
use crate::shell::model_list::model_list;
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE, INFO_WIDTH, info};
use crate::shell::{Here, here};
use crate::store::Composer;
use crate::ui::{
    self, Icon, Popup, ROW_HEIGHT, Tone, accent_button, bar_popup, choice, chrome_cell, edged,
    glyph, hint, label_column_row, strip,
};

/// The panel of the model's cell: as wide as the most efforts need.
const PANEL_WIDTH: f32 = 460.0;

/// The model over the effort and the permission, in words while `spoken`,
/// else an icon; its panel has them all.
pub(super) fn model(thread: ThreadId, spoken: Memo<bool>, popup: Popup) -> impl IntoElement {
    let Here { store, .. } = here();
    let says = store.select(move |model| select::runs_on(model, thread));
    dynamic(move || {
        let spoken = spoken.get();
        untracked(|| {
            let trigger = cell(spoken, says).style_when(
                move || popup.is_open(),
                |s| s.bg(move || theme().background),
            );
            bar_popup(popup, PANEL_WIDTH, trigger, move || {
                panel(thread).into_element()
            })
            .into_element()
        })
    })
}

fn cell(spoken: bool, says: Memo<(SharedString, SharedString)>) -> View {
    let cell = chrome_cell("Model")
        .border_r_1()
        .border_color(move || theme().border)
        .tooltip(hint(move || {
            says.with(|(over, under)| SharedString::from(format!("{over} \u{b7} {under}")))
        }));
    if !spoken {
        return cell
            .w(px(BAR_CELL_WIDTH))
            .child(glyph(Icon::Model, BAR_ICON_SIZE, Tone::Quiet));
    }
    info(cell.flex_col().items_stretch().w(px(INFO_WIDTH)), says)
}

/// The models, and under them the profile, the effort and the permission, a
/// row each. It stays up as they are chosen, for they are often chosen
/// together, unless a command opened it. A profile of an agent that cannot go
/// on with the thread is not chosen, but explained.
fn panel(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let Composer {
        setup, commanded, ..
    } = store.composer(thread);
    let chosen = store.select(move |model| model.desk(thread).map(|desk| desk.setup.clone()));
    let is =
        move |read: &dyn Fn(&Setup) -> bool| chosen.with(|setup| setup.as_ref().is_some_and(read));
    let choose = move |message| {
        store.dispatch(Message::Threads(message));
        if commanded.get() {
            setup.close();
        }
    };
    let profiles = store.select(select::profiles);
    let profile = store.select(move |model| select::profile(model, thread));
    let selector = move || {
        chosen.with(|setup| {
            let model = setup.as_ref().map(|setup| setup.model.clone());
            model.unwrap_or_default()
        })
    };
    let efforts = store.select(move |model| {
        let desk = model.desk(thread);
        desk.map_or_else(Vec::new, |desk| {
            catalog::efforts(model, desk.setup.agent, &desk.setup.model)
        })
    });
    let agent = store.select(move |model| select::agent(model, thread));
    // The profile that was pressed and is another agent's.
    let other = signal(None::<ProfileId>);

    let of_profile = move |(id, name)| {
        choice(
            name,
            move || profile.get() == Some(id),
            move || {
                let stays = store.peek(|model| threads::stays_with(model, thread, id));
                other.set(stays.map(|_| id));
                if stays.is_none() {
                    choose(ThreadMessage::ProfileChosen(thread, id));
                }
            },
        )
    };
    let effort = move |of: Effort| {
        choice(
            of.label(),
            move || is(&|setup| setup.effort == of),
            move || choose(ThreadMessage::EffortChosen(thread, of)),
        )
    };
    let permission = move |of: Permission| {
        choice(
            of.label(),
            move || is(&|setup| setup.permission == of),
            move || choose(ThreadMessage::PermissionChosen(thread, of)),
        )
    };
    view()
        .w_full()
        .child(model_list(
            move || agent.get(),
            selector,
            move |selector| {
                choose(ThreadMessage::ModelChosen(thread, selector));
            },
        ))
        .child(label_column_row("Profile").child(dynamic(move || {
            let profiles = profiles.get();
            untracked(|| ui::cells(profiles.into_iter().map(of_profile)))
        })))
        .child(dynamic(move || {
            let other = other.get()?;
            untracked(|| another_agents(thread, other).map(IntoElement::into_element))
        }))
        .child(label_column_row("Effort").child(dynamic(move || {
            let efforts = efforts.get();
            untracked(|| ui::cells(efforts.into_iter().map(effort)))
        })))
        // The panel's own line is under the last row.
        .child(dynamic(move || {
            let agent = agent.get();
            untracked(|| {
                let row = label_column_row("Permission")
                    .children(agent.permissions().iter().copied().map(permission));
                match agent.why_no_others() {
                    Some(why) => view().w_full().child(row).child(strip(why)),
                    None => row.h(px(ROW_HEIGHT)).border_b(px(0.0)),
                }
                .into_element()
            })
        }))
}

/// That `profile` is of an agent that cannot go on with the thread, and the
/// way to a new one with it.
fn another_agents(thread: ThreadId, profile: ProfileId) -> Option<View> {
    let Here { store, window } = here();
    let border = move || theme().border;
    let (says, project) = store.peek(|model| {
        let of = model.settings.profile(profile)?;
        let stays = threads::stays_with(model, thread, profile)?.name();
        let says = format!(
            "{stays} keeps the conversation of this thread, so the thread stays with {stays}. {} \
             runs on {}: it can only begin a new one.",
            of.name,
            of.agent.name()
        );
        Some((says, model.desk(thread)?.project))
    })?;
    let start = move || {
        store.composer(thread).setup.close();
        store.dispatch(Message::Threads(ThreadMessage::Started {
            window,
            profile: Some(profile),
            project: Some(project),
        }));
    };
    let row = label_column_row("Instead").child(edged(accent_button("Start a new thread", start)));
    Some(
        view()
            .w_full()
            .child(strip(says).border_b_1().border_color(border))
            .child(row),
    )
}
