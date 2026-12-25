//! What a message is written with, in two cells of the composer that open
//! upward: the model, with the agent that runs it, the profile and the effort;
//! and beside it what the agent may do without asking. Where the thread works
//! is chosen before it begins ([`super::empty`]), and is told in the bottom bar.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::agent::{Agent, Effort, Permission};
use crate::model::settings::ProfileId;
use crate::model::thread::Setup;
use crate::model::threads::{self, Message as ThreadMessage};
use crate::model::{Message, ThreadId, catalog, select};
use crate::shell::agent_models::agent_models;
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE, INFO_WIDTH, info};
use crate::shell::{Here, here};
use crate::store::Composer;
use crate::ui::{
    self, Icon, Popup, ROW_HEIGHT, Tone, accent_button, bar_menu_of, bar_popup, choice,
    chrome_cell, edged, glyph, hint, label_column_row, menu_choice, menu_title, strip,
};

/// The panel of the model's cell: as wide as the most efforts need.
const PANEL_WIDTH: f32 = 460.0;
/// The room of the line that says why there is no other permission.
const WHY_WIDTH: f32 = 240.0;

/// The model over the effort, in words while `spoken`, else an icon; its panel
/// has them all.
pub(super) fn model(thread: ThreadId, spoken: Memo<bool>, popup: Popup) -> impl IntoElement {
    let Here { store, .. } = here();
    let says = store.select(move |model| select::runs_on(model, thread));
    dynamic(move || {
        let spoken = spoken.get();
        untracked(|| {
            let trigger = cell(spoken, says, popup).style_when(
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

fn cell(spoken: bool, says: Memo<(SharedString, SharedString)>, popup: Popup) -> View {
    let cell = chrome_cell("Model")
        .border_r_1()
        .border_color(move || theme().border)
        // It would be over the panel.
        .tooltip(dynamic(move || {
            (!popup.is_open()).then(|| {
                hint(move || {
                    says.with(|(over, under)| {
                        SharedString::from(format!("{over} \u{b7} {under} effort"))
                    })
                })
            })
        }));
    if !spoken {
        return cell
            .w(px(BAR_CELL_WIDTH))
            .child(glyph(Icon::Model, BAR_ICON_SIZE, Tone::Quiet));
    }
    info(cell.flex_col().items_stretch().w(px(INFO_WIDTH)), says)
}

/// The agents with their models, and under them the profile, where there is
/// more than one, and the effort. It stays up as they are chosen, for they are
/// often chosen together, unless a command opened it. An agent that cannot go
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
        if commanded.get().is_some() {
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
    // The agent that is looked at, where it is not the thread's.
    let other = signal(None::<Agent>);
    let stays = store.select(move |model| threads::stays_with(model, thread, other.get()?));
    // The profile that was pressed and is that agent's.
    let pressed = signal(None::<ProfileId>);

    let pick = move |of: Agent, selector: SharedString| {
        choose(if of == agent.get_untracked() {
            ThreadMessage::ModelChosen(thread, selector)
        } else {
            ThreadMessage::AgentChosen(thread, of, selector)
        });
        other.set(None);
    };
    let instead = move |of: Agent| {
        let stays = stays.get()?;
        let pressed = pressed.get();
        Some(untracked(|| another_agents(thread, stays, of, pressed)))
    };
    let of_profile = move |(id, name)| {
        choice(
            name,
            move || profile.get() == Some(id),
            move || {
                let (its, stays) = store.peek(|model| {
                    let its = model.settings.profile(id).map(|of| of.agent);
                    let stays = its.and_then(|its| threads::stays_with(model, thread, its));
                    (its, stays)
                });
                pressed.set(Some(id));
                other.set(its.filter(|_| stays.is_some()));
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
    view()
        .w_full()
        .child(agent_models(agent, other, selector, instead, pick))
        .child(dynamic(move || {
            let profiles = profiles.get();
            (profiles.len() > 1).then(|| {
                let cells = untracked(|| ui::cells(profiles.into_iter().map(of_profile)));
                label_column_row("Profile").child(cells)
            })
        }))
        // The panel's own line is under the last row.
        .child(
            label_column_row("Effort")
                .h(px(ROW_HEIGHT))
                .border_b(px(0.0))
                .child(dynamic(move || {
                    let efforts = efforts.get();
                    untracked(|| ui::cells(efforts.into_iter().map(effort)))
                })),
        )
}

/// That the thread stays with the agent that has its conversation, and the way
/// to a new one with `other`: by the profile that was `pressed`, if that is
/// its.
fn another_agents(
    thread: ThreadId,
    stays: Agent,
    other: Agent,
    pressed: Option<ProfileId>,
) -> View {
    let Here { store, window } = here();
    let (profile, project) = store.peek(|model| {
        let profile = pressed.and_then(|id| model.settings.profile(id));
        let profile = profile.filter(|of| of.agent == other);
        let project = model.desk(thread).map(|desk| desk.project);
        (profile.map(|of| (of.id, of.name.clone())), project)
    });
    let (stays, runs) = (stays.name(), other.name());
    let begins = match &profile {
        Some((_, name)) if name != runs => {
            format!("{name} runs on {runs}: it can only begin a new one.")
        }
        _ => format!("{runs} can only begin a new one."),
    };
    let says = format!(
        "{stays} keeps the conversation of this thread, so the thread stays with {stays}. {begins}"
    );
    let start = move || {
        let Some(project) = project else {
            return;
        };
        store.composer(thread).setup.close();
        store.dispatch(Message::Threads(match profile {
            Some((id, _)) => ThreadMessage::Started {
                window,
                profile: Some(id),
                project: Some(project),
            },
            None => ThreadMessage::StartedWith {
                window,
                agent: other,
                project,
            },
        }));
    };
    let row = label_column_row("Instead").child(edged(accent_button("Start a new thread", start)));
    view()
        .w_full()
        .child(
            strip(says)
                .border_b_1()
                .border_color(move || theme().border),
        )
        .child(row)
}

/// What the agent may do without asking, as an icon; its menu has the others
/// it could be given, or why there are none.
pub(super) fn permission(thread: ThreadId, open: Signal<bool>) -> impl IntoElement {
    let Here { store, .. } = here();
    let holds = store.select(move |model| select::permission(model, thread));
    let label = move || SharedString::from(format!("Permission: {}", holds.get().label()));
    let cell = chrome_cell(label)
        .w(px(BAR_CELL_WIDTH))
        .border_r_1()
        .border_color(move || theme().border)
        // It would be over the menu.
        .tooltip(dynamic(move || {
            (!open.get()).then(|| hint(move || SharedString::from(does(holds.get()))))
        }))
        .style_when(move || open.get(), |s| s.bg(move || theme().background))
        .child(dynamic(move || {
            glyph(icon(holds.get()), BAR_ICON_SIZE, Tone::Quiet)
        }));
    bar_menu_of(open, cell, move || permissions(thread))
}

pub(in crate::shell) const fn icon(permission: Permission) -> Icon {
    match permission {
        Permission::Ask => Icon::AskFirst,
        Permission::Edit => Icon::Edit,
        Permission::Full => Icon::Unlocked,
    }
}

const fn does(permission: Permission) -> &'static str {
    match permission {
        Permission::Ask => "Ask first \u{b7} it asks before edits and commands",
        Permission::Edit => "Accept edits \u{b7} it edits files, and asks before commands",
        Permission::Full => "Full access \u{b7} it edits and runs commands without asking",
    }
}

/// The keyboard begins at the one that holds.
fn permissions(thread: ThreadId) -> Vec<AnyElement> {
    let Here { store, .. } = here();
    let (agent, holds) = store.peek(|model| {
        (
            select::agent(model, thread),
            select::permission(model, thread),
        )
    });
    let first = element_ref();
    let begun = stored(false);
    let mut rows = vec![menu_title("Permission").into_element()];
    rows.extend(agent.permissions().iter().map(|&of| {
        let row = menu_choice(of.label(), of == holds, move || {
            store.dispatch(Message::Threads(ThreadMessage::PermissionChosen(
                thread, of,
            )));
        });
        if of == holds {
            row.element_ref(&first)
                .on_layout(move |_: &Bounds<Points>| {
                    if !begun.replace(true) {
                        first.focus();
                    }
                })
                .into_element()
        } else {
            row.into_element()
        }
    }));
    let why = agent.why_no_others();
    rows.extend(why.map(|why| view().w(px(WHY_WIDTH)).child(strip(why)).into_element()));
    rows
}
