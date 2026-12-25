//! What the user is asked before a server is added: what will run or be
//! reached, what it is given, and where that is kept. Of a value only dots
//! show, unless something else would run or be put in its place: that is said
//! in full.

use std::env;

use nsh_base::theme;
use nsh_core::prelude::*;

use super::add::does;
use super::{ask, is_busy, lined};
use crate::model::ProjectId;
use crate::model::skills::typed::{is_filled_in, seen, typed};
use crate::model::skills::{Ask, How, NewServer, Scope};
use crate::shell::chat::MONO;
use crate::shell::settings::{CELL_PADDING, TEXT_SIZE};
use crate::shell::{Here, here};
use crate::ui::{accent_button, button, edged, label_column_row, strip, warning_strip};

const HIDDEN: &str = "\u{2022}\u{2022}\u{2022}";

#[derive(Clone, PartialEq)]
pub(super) struct Question {
    pub(super) server: NewServer,
    pub(super) scope: Scope,
    /// The folder that was looked at as it was asked.
    pub(super) project: Option<ProjectId>,
}

/// Says it, and adds the server on a press.
pub(super) fn question(of: Question, asks: Signal<Option<Question>>) -> View {
    let Here { store, .. } = here();
    let busy = is_busy(store);
    let Question {
        server,
        scope,
        project,
    } = of;
    let folder = store.peek(|model| {
        let project = model.project(project?)?;
        Some((project.name.clone(), project.folder.clone()))
    });
    let (name, path) = folder.unwrap_or_default();
    let (place, file) = match scope {
        Scope::All => (
            "any folder".to_owned(),
            "OMP's mcp.json for all folders".to_owned(),
        ),
        Scope::Folder => (name.to_string(), format!("{path}/.omp/mcp.json")),
    };
    let (begins, runs, sent) = match &server.how {
        How::Command(words) => (
            "This runs on your computer as you, now to see whether it answers and again for \
             threads in",
            typed(words),
            "It is given",
        ),
        How::Address(address) => (
            "OMP connects to this address, now to see whether it answers and again for threads in",
            seen(address),
            "It is sent",
        ),
    };
    let given = server.given.iter();
    let given = given.map(|(name, value)| format!("{sent} {}{}", seen(name), says(value.tell())));
    let given: Vec<_> = given.map(|says| lined(strip(says))).collect();
    let no_values = server.given.is_empty();
    let kept = match (scope, no_values) {
        (_, true) => format!("It is kept in {file}."),
        (Scope::All, false) => format!("It is kept in {file}, with the values as you typed them."),
        (Scope::Folder, false) => format!(
            "It is kept in {file}, with the values as you typed them: do not commit that file. \
             The name of a variable of yours in place of a value keeps the value out of it."
        ),
    };
    let filled_in = fills_in(&server).then(|| {
        lined(warning_strip(
            "OMP puts something else in the place of each ${\u{2026}}: what your variable of that \
             name holds, or what is after :- in it. A value that begins with ! after that is run.",
        ))
    });
    let add = move || {
        if !busy.get_untracked() {
            let add = Ask::AddServer {
                server: server.clone(),
                scope,
                project,
            };
            ask(store, add);
        }
    };
    view()
        .w_full()
        .child(lined(warning_strip(format!("{begins} {place}:"))))
        .child(
            view()
                .w_full()
                .px(px(CELL_PADDING))
                .py(px(CELL_PADDING))
                .border_b_1()
                .border_color(move || theme().border)
                .child(
                    text(runs)
                        .font_family(MONO)
                        .text_size(px(TEXT_SIZE))
                        .text_color(move || theme().foreground),
                ),
        )
        .children(given)
        .children((!no_values).then(|| {
            lined(strip(
                "A value that is the name of a variable is replaced by what that holds, be it one \
                 of yours or one in a .env file that OMP reads.",
            ))
        }))
        .children(filled_in)
        .child(lined(strip(kept)))
        .child(label_column_row("Server").child(does(
            |ask| matches!(ask, Ask::AddServer { .. }),
            "Adding\u{2026}",
            move || {
                view()
                    .h_full()
                    .flex_row()
                    .child(edged(button("Back", move || asks.set(None))))
                    .child(edged(accent_button("Add and check", add.clone())))
                    .into_element()
            },
        )))
}

/// What is said of a value, after its name.
fn says(value: &str) -> String {
    if let Some(command) = value.strip_prefix('!') {
        format!(", which is what this prints: {}", seen(command))
    } else if is_filled_in(value) {
        format!(": {}", seen(value))
    } else if names_a_variable(value) {
        format!(": what your variable {value} holds")
    } else {
        format!(": {HIDDEN}")
    }
}

/// Whether there is a variable of this name, whose value OMP takes in its
/// place. What only looks like a name may be a key, and is not shown.
fn names_a_variable(value: &str) -> bool {
    // One that is no name cannot be asked for.
    let name = !value.is_empty() && !value.contains(['=', '\0']);
    name && env::var_os(value).is_some()
}

fn fills_in(server: &NewServer) -> bool {
    let command = match &server.how {
        How::Command(words) => words.iter().any(|word| is_filled_in(word)),
        How::Address(address) => is_filled_in(address),
    };
    command
        || server
            .given
            .iter()
            .any(|(_, value)| is_filled_in(value.tell()))
}
