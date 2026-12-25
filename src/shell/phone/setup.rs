//! What a thread runs with, a row each: whom it is with, the model, how hard
//! that thinks and what it may do. A press opens what there is to choose from
//! ([`super::menu`]).

use nsh_base::theme;
use nsh_core::prelude::*;

use super::CELL_HEIGHT;
use super::menu::{self, choice, choice_with};
use super::rows::{field, note, opens, warning};
use crate::agent::Agent;
use crate::model::catalog::{self, Asked};
use crate::model::settings::ProfileId;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, Model, ThreadId, select};
use crate::shell::{Here, here};

/// The most models that are listed: typing finds the others.
const MOST: usize = 40;
/// From so many on they can be searched.
const SEARCHED_FROM: usize = 9;

/// The rows for `thread`, whose choices are its next turn's.
pub(in crate::shell) fn rows(thread: ThreadId) -> View {
    let here = here();
    let Here { store, .. } = here;
    let sheet = menu::sheet();
    let send = move |message| here.dispatch(Message::Threads(message));
    let of = move |read: fn(&Model, ThreadId) -> SharedString| {
        store.select(move |model| read(model, thread))
    };

    let agents = move || {
        let chosen = store.peek(|model| select::profile(model, thread));
        let profiles = store.peek(|model| profiles(model, thread));
        view().children(profiles.into_iter().map(|(id, name, runs)| {
            choice_with(name, runs, chosen == Some(id), move || {
                send(ThreadMessage::ProfileChosen(thread, id));
            })
        }))
    };
    view()
        .w_full()
        .child(opens("Agent", of(select::called), move || {
            sheet.open("Agent", agents);
        }))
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

/// The models of the thread's agent, once those are told.
pub(super) fn models(thread: ThreadId) -> View {
    let here = here();
    let Here { store, .. } = here;
    let agent = store.peek(|model| select::agent(model, thread));
    let asked = store.select(move |model| model.offers.of(agent).asked.clone());
    view().child(dynamic(move || {
        let asked = asked.get();
        untracked(|| match asked {
            Asked::Waiting => note(format!("Asking {} for its models\u{2026}", agent.name())),
            Asked::Failed(why) => warning(format!("There are no models to choose from. {why}")),
            Asked::Told => told(here, thread, agent),
        })
    }))
}

/// Those there are, which typing narrows. The chosen one comes first.
fn told(here: Here, thread: ThreadId, agent: Agent) -> View {
    let Here { store, .. } = here;
    let typed = signal(String::new());
    let count = store.peek(|model| model.offers.of(agent).catalog.models.len());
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
        .when(count >= SEARCHED_FROM, |list| list.child(field()))
        .child(dynamic(move || {
            let typed = typed.get();
            untracked(|| {
                let chosen = store.peek(|model| Some(model.desk(thread)?.setup.model.clone()));
                let chosen = chosen.unwrap_or_default();
                let (found, more) = store.peek(|model| found(model, agent, &chosen, &typed));
                view()
                    .w_full()
                    .when(found.is_empty(), |list| {
                        list.child(note("No models found."))
                    })
                    .children(found.into_iter().map(|(selector, name, provider)| {
                        let is = selector == chosen;
                        choice_with(name, provider, is, move || {
                            let chosen = ThreadMessage::ModelChosen(thread, selector.clone());
                            here.dispatch(Message::Threads(chosen));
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
    model: &Model,
    agent: Agent,
    chosen: &str,
    typed: &str,
) -> (Vec<(SharedString, SharedString, SharedString)>, usize) {
    let typed = typed.to_lowercase();
    let models = &model.offers.of(agent).catalog.models;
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
