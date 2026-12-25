//! What a thread runs with, a row each: whom it is with, the model, how hard
//! that thinks and what it may do. A press opens what there is to choose from
//! ([`super::menu`]).

use nsh_base::{input, theme};
use nsh_core::prelude::*;

use super::menu::{self, choice, choice_with};
use super::rows::{note, opens, warning};
use super::{CELL_HEIGHT, PADDING, TEXT_SIZE};
use crate::agent::Agent;
use crate::model::catalog::{self, Asked};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, Model, ThreadId, select};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::selection;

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
    let runs = move |read: fn(&crate::model::thread::Setup) -> &'static str| {
        store.select(move |model| {
            let desk = model.desk(thread);
            SharedString::from(desk.map_or("", |desk| read(&desk.setup)))
        })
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
    let efforts = move || {
        let (chosen, efforts) = store.peek(|model| {
            let setup = model.desk(thread).map(|desk| &desk.setup);
            let of = |setup: &crate::model::thread::Setup| {
                catalog::efforts(model, setup.agent, &setup.model)
            };
            (setup.map(|of| of.effort), setup.map(of).unwrap_or_default())
        });
        view().children(efforts.into_iter().map(|of| {
            choice(of.label(), chosen == Some(of), move || {
                send(ThreadMessage::EffortChosen(thread, of));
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
            move || sheet.open("Model", move || models(here, thread)),
        ))
        .child(opens("Effort", runs(|of| of.effort.label()), move || {
            sheet.open("Effort", efforts);
        }))
        .child(opens(
            "Permission",
            runs(|of| of.permission.label()),
            move || sheet.open("Permission", move || permissions(thread)),
        ))
}

/// What the thread may do without asking, a row for each choice.
pub(super) fn permissions(thread: ThreadId) -> View {
    let here = here();
    let setup = here
        .store
        .peek(|model| Some(model.desk(thread)?.setup.clone()));
    let Some(setup) = setup else {
        return view();
    };
    let offered = setup.agent.permissions().iter().copied();
    view()
        .children(offered.map(|of| {
            choice(of.label(), of == setup.permission, move || {
                let chosen = ThreadMessage::PermissionChosen(thread, of);
                here.dispatch(Message::Threads(chosen));
            })
        }))
        .children(setup.agent.why_no_others().map(note))
}

/// The profiles the thread can go on with, by their names, and what each runs:
/// what was said in it already only its own agent has.
fn profiles(
    model: &Model,
    thread: ThreadId,
) -> Vec<(
    crate::model::settings::ProfileId,
    SharedString,
    SharedString,
)> {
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

/// The models of the thread's agent, which typing narrows. The chosen one comes
/// first.
fn models(here: Here, thread: ThreadId) -> View {
    let Here { store, .. } = here;
    let (agent, asked) = store.peek(|model| {
        let agent = select::agent(model, thread);
        (agent, model.offers.of(agent).asked.clone())
    });
    match asked {
        Asked::Waiting => {
            return view().child(note(format!(
                "Asking {} for its models\u{2026}",
                agent.name()
            )));
        }
        Asked::Failed(why) => {
            return view().child(warning(format!(
                "There are no models to choose from. {why}"
            )));
        }
        Asked::Told => {}
    }
    let typed = signal(String::new());
    let count = store.peek(|model| model.offers.of(agent).catalog.models.len());
    let field = move || {
        input()
            .label("Search models")
            .placeholder("Search models")
            .on_change(move |text: &str| typed.set(text.to_owned()))
            .placeholder_color(|| color(tokens::text_faint()))
            .caret_color(|| color(theme().primary))
            .selection_color(|| selection(theme().popover))
            .w_full()
            .min_h(px(CELL_HEIGHT))
            .px(px(PADDING))
            .border_b_1()
            .border_color(move || theme().border)
            .text_size(px(TEXT_SIZE))
            .text_color(move || theme().foreground)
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
