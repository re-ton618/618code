//! What a thread runs with, a row each: its profile, the model, how hard
//! that thinks and what it may do. A press opens what there is to choose from
//! ([`super::menu`]).

use nsh_base::{ButtonElement, button, theme};
use nsh_core::prelude::*;

use super::menu::{self, choice, choice_with, row};
use super::rows::{field, note, opens, warning};
use super::{CELL_HEIGHT, TEXT_SIZE};
use crate::agent::{Agent, Offered};
use crate::model::catalog::{self, Asked};
use crate::model::settings::ProfileId;
use crate::model::threads::{self, Message as ThreadMessage};
use crate::model::{Message, Model, ThreadId, select};
use crate::shell::agent_models::logo;
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{Tone, glyph, pressable};

/// The most models that are listed: typing finds the others.
const MOST: usize = 40;
/// From so many on they can be searched.
const SEARCHED_FROM: usize = 9;
const LOGO_SIZE: f32 = 18.0;
const LOGO_GAP: f32 = 8.0;

/// The profile it goes by, whichever others there are.
pub(super) fn profile(thread: ThreadId) -> ButtonElement {
    let here = here();
    let Here { store, .. } = here;
    let sheet = menu::sheet();
    let called = store.select(move |model| select::called(model, thread));
    let list = move || {
        let chosen = store.peek(|model| select::profile(model, thread));
        let profiles = store.peek(|model| profiles(model, thread));
        view().children(profiles.into_iter().map(|(id, name, runs)| {
            choice_with(name, runs, chosen == Some(id), move || {
                let chosen = ThreadMessage::ProfileChosen(thread, id);
                here.dispatch(Message::Threads(chosen));
            })
        }))
    };
    opens("Profile", called, move || sheet.open("Profile", list))
}

/// The rows of a thread that is there, in a menu: its profile too where it could
/// have another.
pub(super) fn of_begun(thread: ThreadId) -> View {
    let several = here().store.peek(|model| model.settings.profiles.len() > 1);
    view()
        .w_full()
        .when(several, |rows| rows.child(profile(thread)))
        .child(rows(thread))
}

/// The rows for `thread` but for its profile. Their choices are its next turn's.
pub(super) fn rows(thread: ThreadId) -> View {
    let Here { store, .. } = here();
    let sheet = menu::sheet();
    let of = move |read: fn(&Model, ThreadId) -> SharedString| {
        store.select(move |model| read(model, thread))
    };
    view()
        .w_full()
        .child(opens(
            "Model",
            of(|model, id| select::runs_on(model, id).0),
            move || sheet.open("Model", move || models(thread)),
        ))
        .child(opens(
            "Effort",
            of(|model, id| select::runs_on(model, id).1),
            move || {
                sheet.open("Effort", move || efforts(thread));
            },
        ))
        .child(opens(
            "Permission",
            of(|model, id| select::permission(model, id).label().into()),
            move || sheet.open("Permission", move || permissions(thread)),
        ))
}

/// How hard its model can think, a row for each.
pub(super) fn efforts(thread: ThreadId) -> View {
    let here = here();
    let (chosen, efforts) = here
        .store
        .peek(|model| {
            let setup = &model.desk(thread)?.setup;
            let offered = catalog::efforts(model, setup.agent, &setup.model);
            Some((setup.effort, offered))
        })
        .unwrap_or_default();
    view().children(efforts.into_iter().map(|of| {
        choice(of.label(), of == chosen, move || {
            let chosen = ThreadMessage::EffortChosen(thread, of);
            here.dispatch(Message::Threads(chosen));
        })
    }))
}

/// What the thread may do without asking, a row for each choice.
pub(super) fn permissions(thread: ThreadId) -> View {
    let here = here();
    let (agent, holds) = here.store.peek(|model| {
        (
            select::agent(model, thread),
            select::permission(model, thread),
        )
    });
    let offered = agent.permissions().iter().copied();
    view()
        .children(offered.map(|of| {
            choice(of.label(), of == holds, move || {
                let chosen = ThreadMessage::PermissionChosen(thread, of);
                here.dispatch(Message::Threads(chosen));
            })
        }))
        .children(agent.why_no_others().map(note))
}

/// The profiles the thread can go on with, by their names, and what each runs:
/// what was said in it already only its own agent has.
fn profiles(model: &Model, thread: ThreadId) -> Vec<(ProfileId, SharedString, SharedString)> {
    let own = model.threads.get(&thread).filter(|of| of.is_kept());
    let own = own.map(|of| of.desk.setup.agent);
    let all = model.settings.profiles.iter();
    all.filter(|of| own.is_none_or(|own| of.agent == own))
        .map(|of| {
            let runs = catalog::name(model, of.agent, &of.model);
            let runs = format!("{} \u{b7} {runs}", of.agent.name());
            (of.id, of.name.clone(), runs.into())
        })
        .collect()
}

/// The models that can be chosen, by the agent that runs them where there is
/// more than one: a cell for each, and under them the models of the one that is
/// looked at. Taking a model takes its agent with it.
pub(super) fn models(thread: ThreadId) -> View {
    let Here { store, .. } = here();
    let (own, agents) = store.peek(|model| {
        let own = select::agent(model, thread);
        (own, catalog::agents(model, own))
    });
    let shown = signal(own);
    view()
        .w_full()
        .when(agents.len() > 1, |sheet| {
            let cells = agents.into_iter().enumerate();
            sheet.child(
                view()
                    .w_full()
                    .min_h(px(CELL_HEIGHT))
                    .flex_row()
                    .border_b_1()
                    .border_color(move || theme().border)
                    .children(cells.map(|(at, of)| agent_cell(of, at > 0, shown))),
            )
        })
        .child(dynamic(move || {
            let of = shown.get();
            untracked(|| of_agent(thread, of))
        }))
}

fn agent_cell(of: Agent, follows: bool, shown: Signal<Agent>) -> ButtonElement {
    let is = move || shown.get() == of;
    let cell = button()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(LOGO_GAP))
        .when(follows, |cell| {
            cell.border_l_1().border_color(move || theme().border)
        });
    pressable!(cell, card)
        .style_when(is, |s| s.bg(tokens::chosen_tint))
        .selected(is)
        .accessibility_label(of.name())
        .on_press(move || shown.set(of))
        .child(dynamic(move || {
            let tone = if is() { Tone::Accent } else { Tone::Quiet };
            glyph(logo(of), LOGO_SIZE, tone)
        }))
        .child(
            text(of.name())
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || {
                    if is() {
                        theme().primary
                    } else {
                        theme().foreground
                    }
                }),
        )
}

/// The models of `agent`, once those are told; or that another agent has the
/// conversation, and the way to a new thread with this one.
fn of_agent(thread: ThreadId, agent: Agent) -> View {
    let here = here();
    let Here { store, window } = here;
    let stays = store.select(move |model| threads::stays_with(model, thread, agent));
    let asked = store.select(move |model| model.offers.of(agent).asked.clone());
    view().w_full().child(dynamic(move || {
        let (stays, asked) = (stays.get(), asked.get());
        untracked(|| match (stays, asked) {
            (Some(stays), _) => {
                let (stays, runs) = (stays.name(), agent.name());
                let start = move || {
                    let project = store.peek(|model| model.desk(thread).map(|desk| desk.project));
                    let Some(project) = project else {
                        return;
                    };
                    here.dispatch(Message::Threads(ThreadMessage::StartedWith {
                        window,
                        agent,
                        project,
                    }));
                };
                view()
                    .w_full()
                    .child(note(format!(
                        "{stays} keeps the conversation of this thread, so the thread stays \
                         with {stays}. {runs} can only begin a new one."
                    )))
                    .child(row("Start a new thread", start))
            }
            (None, Asked::Waiting) => {
                note(format!("Asking {} for its models\u{2026}", agent.name()))
            }
            (None, Asked::Failed(why)) => {
                warning(format!("There are no models to choose from. {why}"))
            }
            (None, Asked::Told) => told(here, thread, agent),
        })
    }))
}

/// Those there are, which typing narrows. The chosen one comes first. The
/// computer may tell of others while they show.
fn told(here: Here, thread: ThreadId, agent: Agent) -> View {
    let Here { store, .. } = here;
    let typed = signal(String::new());
    let models = store.select(move |model| model.offers.of(agent).catalog.models.clone());
    let many = computed(move || models.with(|models| models.len() >= SEARCHED_FROM));
    let field = move || {
        field("Search models")
            .placeholder("Search models")
            .on_change(move |text: &str| typed.set(text.to_owned()))
            .w_full()
            .min_h(px(CELL_HEIGHT))
            .border_b_1()
            .border_color(move || theme().border)
    };
    view()
        .w_full()
        .child(when(many, field))
        .child(dynamic(move || {
            let (models, typed) = (models.get(), typed.get());
            untracked(|| {
                // A selector of another agent's means nothing to this one.
                let chosen = store.peek(|model| {
                    let setup = &model.desk(thread)?.setup;
                    (setup.agent == agent).then(|| setup.model.clone())
                });
                let (is_own, chosen) = (chosen.is_some(), chosen.unwrap_or_default());
                let (found, more) = found(&models, &chosen, &typed);
                view()
                    .w_full()
                    .when(found.is_empty(), |list| {
                        list.child(note("No models found."))
                    })
                    .children(found.into_iter().map(|(selector, name, provider)| {
                        let is = selector == chosen;
                        choice_with(name, provider, is, move || {
                            let selector = selector.clone();
                            here.dispatch(Message::Threads(if is_own {
                                ThreadMessage::ModelChosen(thread, selector)
                            } else {
                                ThreadMessage::AgentChosen(thread, agent, selector)
                            }));
                        })
                    }))
                    .when(more > 0, |list| {
                        list.child(note(format!("{more} more. The search finds them.")))
                    })
                    .into_element()
            })
        }))
}

/// The first of the models that have every word of what is `typed`, each with
/// its selector, its name and whose it is, and how many more do.
fn found(
    models: &[Offered],
    chosen: &str,
    typed: &str,
) -> (Vec<(SharedString, SharedString, SharedString)>, usize) {
    let typed = typed.to_lowercase();
    let mut found: Vec<_> = models
        .iter()
        .filter(|of| {
            let said = format!("{} {} {}", of.name, of.provider, of.selector).to_lowercase();
            typed.split_whitespace().all(|word| said.contains(word))
        })
        .map(|of| (of.selector.clone(), of.name.clone(), of.provider.clone()))
        .collect();
    found.sort_by_key(|(selector, ..)| *selector != *chosen);
    let more = found.len().saturating_sub(MOST);
    found.truncate(MOST);
    (found, more)
}
