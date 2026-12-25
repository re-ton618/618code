//! What adds a skill or a server. A server is a program of someone else's:
//! before anything of it runs or is written, the user is shown what will run
//! and says so.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{ask, is_busy, lined};
use crate::model::skills::{self, Ask, How, NewServer, Scope, typed, words};
use crate::model::voice::engines::Secret;
use crate::shell::settings::voice::{field, says as says_only};
use crate::shell::{Here, here};
use crate::ui::{
    accent_button, button, choice, edged, label_column_row, section_title, strip, warning_strip,
};

const HIDDEN: &str = "\u{2022}\u{2022}\u{2022}";

/// Changes as something was added: the form of it is empty again.
fn added() -> Memo<u32> {
    here().store.select(|model| model.skills.added)
}

/// The `cells` of a row or, while a change like it `is` made, what that is.
fn does(
    is: fn(&Ask) -> bool,
    says: &'static str,
    cells: impl Fn() -> AnyElement + 'static,
) -> impl IntoElement {
    let goes = here()
        .store
        .select(move |model| model.skills.doing.as_ref().is_some_and(is));
    dynamic(move || {
        if goes.get() {
            says_only(says).into_element()
        } else {
            untracked(&cells)
        }
    })
}

/// For all folders, or for the one that is looked at.
fn scopes(scope: Signal<Scope>) -> View {
    let Here { store, .. } = here();
    let folder = store.select(skills::folder);
    let of = move |label: SharedString, this: Scope| {
        choice(label, move || scope.get() == this, move || scope.set(this))
    };
    label_column_row("Add it for")
        .child(of("All folders".into(), Scope::All))
        .child(dynamic(move || {
            let folder = folder.get();
            // It is not said of a folder that is not there.
            if folder.is_none() {
                scope.set(Scope::All);
            }
            untracked(|| {
                folder.map(|name| {
                    let only = of(format!("Only {name}").into(), Scope::Folder);
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .h_full()
                        .flex_row()
                        .child(only)
                        .into_element()
                })
            })
        }))
}

pub(super) fn skill() -> View {
    let Here { store, .. } = here();
    let from = signal(String::new());
    let scope = signal(Scope::All);
    let busy = is_busy(store);
    let done = added();
    effect(move || {
        done.get();
        from.set(String::new());
    });
    let add = move || {
        let path = from.get_untracked().trim().to_owned();
        if path.is_empty() || busy.get_untracked() {
            return;
        }
        let scope = scope.get_untracked();
        ask(store, Ask::AddSkill { from: path, scope });
    };
    view()
        .w_full()
        .child(section_title("Add a skill"))
        .child(lined(strip(
            "A folder with a SKILL.md, or a Markdown file that begins with a description. It is \
             copied: later changes to yours do not reach the copy.",
        )))
        .child(
            label_column_row("From")
                .child(field(
                    "Path of the skill",
                    "~/skills/tides",
                    from,
                    false,
                    add,
                ))
                .child(edged(button("Folder\u{2026}", move || {
                    store.choose_skill(true, from);
                })))
                .child(edged(button("File\u{2026}", move || {
                    store.choose_skill(false, from);
                }))),
        )
        .child(scopes(scope))
        .child(label_column_row("Skill").child(does(
            |ask| matches!(ask, Ask::AddSkill { .. }),
            "Adding\u{2026}",
            move || edged(accent_button("Add", add)).into_element(),
        )))
}

/// A name and the value it is given.
#[derive(Clone, Copy, PartialEq)]
struct Given {
    number: u32,
    name: Signal<String>,
    value: Signal<String>,
}

impl Given {
    fn new(number: u32) -> Self {
        Self {
            number,
            name: signal(String::new()),
            value: signal(String::new()),
        }
    }
}

#[derive(Clone, Copy)]
struct Form {
    name: Signal<String>,
    command: Signal<String>,
    address: Signal<String>,
    /// It is reached at an address, and not by a command.
    remote: Signal<bool>,
    /// One at least.
    given: Signal<Vec<Given>>,
    scope: Signal<Scope>,
    /// What is typed outlives the fields, which go while the user is asked.
    owner: Owner,
}

impl Form {
    fn new() -> Self {
        Self {
            name: signal(String::new()),
            command: signal(String::new()),
            address: signal(String::new()),
            remote: signal(false),
            given: signal(vec![Given::new(0)]),
            scope: signal(Scope::All),
            owner: Owner::current(),
        }
    }

    fn clear(self) {
        for field in [self.name, self.command, self.address] {
            field.set(String::new());
        }
        self.given.update(|given| given.truncate(1));
        for of in self.given.get_untracked() {
            of.name.set(String::new());
            of.value.set(String::new());
        }
    }

    /// Makes room for another name and value.
    fn another(self) {
        self.given.update(|given| {
            let last = given.last().map_or(0, |of| of.number);
            given.push(self.owner.run(|| Given::new(last + 1)));
        });
    }

    /// The server that is typed, or what is missing.
    fn read(self) -> Result<NewServer, &'static str> {
        let text = |of: Signal<String>| of.get_untracked().trim().to_owned();
        let name = text(self.name);
        if name.is_empty() {
            return Err("Give it a name.");
        }
        let how = if self.remote.get_untracked() {
            let address = text(self.address);
            let web = ["http://", "https://"];
            if !web.iter().any(|begins| address.starts_with(begins)) {
                return Err("The address begins with https:// or http://.");
            }
            How::Address(address)
        } else {
            let words = words(&self.command.get_untracked()).ok_or("A quote is not closed.")?;
            match words.first() {
                None => return Err("Give the command that starts it."),
                Some(first) if first.contains('=') => {
                    return Err("Give variables below the command, not before it.");
                }
                Some(_) => How::Command(words),
            }
        };
        let mut given = Vec::new();
        for of in self.given.get_untracked() {
            let (name, value) = (text(of.name), text(of.value));
            match (name.is_empty(), value.is_empty()) {
                (true, true) => {}
                (false, false) if name.contains(['=', ' ', ':']) => {
                    return Err("A name has no space, = or : in it.");
                }
                (false, false) => given.push((name, Secret::any(&value))),
                _ => return Err("A name goes with a value, and a value with a name."),
            }
        }
        Ok(NewServer { name, how, given })
    }
}

pub(super) fn server() -> View {
    let Here { store, .. } = here();
    let form = Form::new();
    // What the user is asked about, before it is added.
    let asks = signal(None::<NewServer>);
    let done = added();
    effect(move || {
        done.get();
        untracked(|| form.clear());
        asks.set(None);
    });
    view()
        .w_full()
        .child(section_title("Add an MCP server"))
        .child(dynamic(move || match asks.get() {
            Some(server) => untracked(|| confirm(store, form, asks, server)).into_element(),
            None => untracked(|| fields(form, asks)).into_element(),
        }))
}

fn fields(form: Form, asks: Signal<Option<NewServer>>) -> View {
    let wrong = signal(None::<&'static str>);
    let go_on = move || match form.read() {
        Ok(server) => asks.set(Some(server)),
        Err(why) => wrong.set(Some(why)),
    };
    let kind = move |label: &'static str, remote: bool| {
        choice(
            label,
            move || form.remote.get() == remote,
            move || form.remote.set(remote),
        )
    };
    view()
        .w_full()
        .child(dynamic(move || {
            let why = wrong.get();
            why.map(|why| lined(warning_strip(why)).into_element())
        }))
        .child(label_column_row("Name").child(field(
            "Name of the server",
            "github",
            form.name,
            false,
            go_on,
        )))
        .child(
            label_column_row("Kind")
                .child(kind("A command", false))
                .child(kind("An address", true)),
        )
        .child(dynamic(move || {
            let remote = form.remote.get();
            untracked(|| {
                if remote {
                    label_column_row("Address").child(field(
                        "Address of the server",
                        "https://example.com/mcp",
                        form.address,
                        false,
                        go_on,
                    ))
                } else {
                    label_column_row("Command").child(field(
                        "Command of the server",
                        "npx -y @modelcontextprotocol/server-everything",
                        form.command,
                        false,
                        go_on,
                    ))
                }
                .into_element()
            })
        }))
        .child(each(
            move || form.given.get(),
            |of| of.number,
            move |of, _| given_row(form, of.get_untracked(), go_on),
        ))
        .child(
            label_column_row("More").child(edged(button("Another name and value", move || {
                form.another();
            }))),
        )
        .child(scopes(form.scope))
        .child(label_column_row("Server").child(edged(accent_button("Continue", go_on))))
}

fn given_row(form: Form, of: Given, submit: impl Fn() + Copy + 'static) -> View {
    view().w_full().child(dynamic(move || {
        let remote = form.remote.get();
        untracked(|| {
            let (title, name) = if remote {
                ("Header", "Authorization")
            } else {
                ("Variable", "GITHUB_TOKEN")
            };
            label_column_row(title)
                .child(field("Name", name, of.name, false, submit))
                .child(field(
                    "Value",
                    "Its value, kept unseen",
                    of.value,
                    true,
                    submit,
                ))
                .into_element()
        })
    }))
}

/// Says what will run and where it is kept, and adds it on a press.
fn confirm(
    store: crate::store::Store,
    form: Form,
    asks: Signal<Option<NewServer>>,
    server: NewServer,
) -> View {
    let busy = is_busy(store);
    let scope = form.scope.get_untracked();
    let folder = store.peek(|model| {
        let project = model.project(model.skills.project?)?;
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
            address.clone(),
            "It is sent",
        ),
    };
    let given = server.given.iter().map(|(name, value)| {
        // OMP runs what follows the mark, and gives what that prints.
        match value.tell().strip_prefix('!') {
            Some(command) => format!("{sent} {name}, which is what this prints: {command}"),
            None => format!("{sent} {name}: {HIDDEN}"),
        }
    });
    let given: Vec<_> = given.map(|says| lined(strip(says))).collect();
    let kept = match (scope, server.given.is_empty()) {
        (_, true) => format!("It is kept in {file}."),
        (Scope::All, false) => format!("It is kept in {file}, with the values as you typed them."),
        (Scope::Folder, false) => format!(
            "It is kept in {file}, with the values as you typed them: do not commit that file. \
             The name of a variable of yours in place of a value keeps the value out of it."
        ),
    };
    let add = move || {
        if !busy.get_untracked() {
            let server = server.clone();
            ask(store, Ask::AddServer { server, scope });
        }
    };
    view()
        .w_full()
        .child(lined(warning_strip(format!("{begins} {place}:"))))
        .child(
            view()
                .w_full()
                .px(px(super::super::CELL_PADDING))
                .py(px(super::super::CELL_PADDING))
                .border_b_1()
                .border_color(move || theme().border)
                .child(
                    text(runs)
                        .font_family(crate::shell::chat::MONO)
                        .text_size(px(super::super::TEXT_SIZE))
                        .text_color(move || theme().foreground),
                ),
        )
        .children(given)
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
