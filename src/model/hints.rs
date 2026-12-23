//! What is offered over the message box while an `@` or a `/` is typed: the
//! files of the thread's folder, and the commands ([`super::commands`]).
//!
//! The menu opens as something is typed, and never as the caret only comes
//! by: its keys would be taken from who goes through the text. It follows
//! the caret from then on, until that leaves the token it is of
//! ([`token`]) or Escape closes it, which holds for that token. With
//! nothing to offer there is no menu, and its keys are the field's.
//!
//! The folder is listed as the menu opens and again as it changes. What
//! fits is looked for away from the UI's thread: until the answer is there,
//! what was found before is narrowed by what was typed since.

pub(crate) mod ranking;
mod token;

use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use nsh_core::prelude::SharedString;

pub(crate) use token::can_be_named;
use token::{Of, Token};

use super::commands::{self, Command, Kind, Message as CommandMessage};
use super::projects::ProjectId;
use super::{Effect, Millis, Model, Outcome, Reach, ThreadId, update as update_model};
use crate::files::names::{self, Hit, Names};

#[derive(Default)]
pub(crate) struct State {
    /// The thread whose field has the keyboard, and where the caret is in
    /// it, in UTF-16 units; none while something is selected or composed.
    caret: Option<(ThreadId, u32)>,
    /// The draft was changed since the caret last moved.
    typed: bool,
    /// What the menu is of. There may be nothing to offer for it.
    open: Option<(ThreadId, Token)>,
    /// Where the token begins that Escape closed the menu of.
    closed: Option<usize>,
    /// The key of the row the arrows went to; none for the first.
    chosen: Option<SharedString>,
    /// The names in the folder looked in last.
    names: Option<(ProjectId, Arc<Names>)>,
    /// The project whose folder is being listed.
    listing: Option<ProjectId>,
    /// It changed since that began, or since it was listed.
    stale: bool,
    /// What was found last, and what for.
    found: Option<(String, Vec<Hit>)>,
}

/// Whether the names of a folder were listed already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Again {
    /// They are wanted at once, all that is known of them.
    No,
    /// Others show until these are there.
    Now,
    /// So they do, and the folder may go on changing.
    InAWhile,
}

/// Text that goes in a field in place of what is there, and where the caret
/// goes; in UTF-16 units.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Written {
    pub(crate) over: Range<u32>,
    pub(crate) text: String,
    pub(crate) caret: u32,
}

/// What a row of the menu is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum What {
    Command(Kind),
    File,
    Folder,
}

/// A row of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    /// What it is taken by: the command, or the path.
    pub(crate) key: SharedString,
    pub(crate) what: What,
    /// Its name, and which bytes of that were typed.
    pub(crate) name: (SharedString, Vec<Range<usize>>),
    /// What may follow it.
    pub(crate) takes: SharedString,
    /// What it is or the folder it is in, and what of that was typed.
    pub(crate) about: (SharedString, Vec<Range<usize>>),
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The caret of the thread's field is here; none without the keyboard,
    /// and while something is selected or composed.
    Caret(ThreadId, Option<u32>),
    /// The arrows went by so many rows.
    Moved(isize),
    /// Escape was pressed.
    Closed,
    /// The row of this key was pressed or, without one, the chosen one is
    /// taken by a key.
    Taken(Option<SharedString>),
    /// The names in the project, whose folder this is.
    Listed(ProjectId, SharedString, Arc<Names>),
    /// There is no more to come of the names in the project.
    ListEnded(ProjectId),
    /// What was looked for in these names.
    Found {
        names: Arc<Names>,
        query: String,
        hits: Vec<Hit>,
    },
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match message {
        Message::Caret(thread, caret) => {
            let hints = &mut model.hints;
            match caret {
                Some(caret) => hints.caret = Some((thread, caret)),
                // Another field may have the keyboard by now.
                None if hints.caret.is_some_and(|(of, _)| of == thread) => hints.caret = None,
                None => return Reach::Nothing.into(),
            }
            let followed = model.follow_typing(now);
            model.hints.typed = false;
            followed.map_or(Reach::Nothing.into(), Outcome::from)
        }
        Message::Moved(by) => {
            let Some((thread, _)) = model.hints.open else {
                return Reach::Nothing.into();
            };
            let rows = rows(model, thread);
            if rows.is_empty() {
                return Reach::Nothing.into();
            }
            // Past an end it goes on at the other.
            let at = (chosen(model, thread) as isize + by).rem_euclid(rows.len() as isize);
            model.hints.chosen = Some(rows[at as usize].key.clone());
            Reach::Model.into()
        }
        Message::Closed => {
            let open = model.hints.open.take();
            model.hints.closed = open.map(|(_, token)| token.range.start);
            Reach::Model.into()
        }
        Message::Taken(key) => model.take_hint(now, key),
        Message::Listed(project, folder, names) => {
            let is = model.project(project).is_some_and(|of| of.folder == folder);
            if !is || model.hints.listing != Some(project) {
                return Reach::Nothing.into();
            }
            model.hints.names = Some((project, names));
            let wanted = wanted(model).map(|_| Effect::FindNames);
            Outcome {
                reach: Reach::Nothing,
                effects: wanted.into_iter().collect(),
            }
        }
        Message::ListEnded(project) => {
            if model.hints.listing == Some(project) {
                model.hints.listing = None;
            }
            Reach::Nothing.into()
        }
        Message::Found { names, query, hits } => {
            // Late: more was typed, or the folder was listed again.
            let is =
                wanted(model).is_some_and(|(of, typed)| Arc::ptr_eq(&of, &names) && typed == query);
            if !is {
                return Reach::Nothing.into();
            }
            model.hints.found = Some((query, hits));
            Reach::Model.into()
        }
    }
}

impl State {
    /// The user changed a draft. Whether the caret is told of before or
    /// after the text, differs by system.
    pub(super) fn typed(&mut self) {
        self.typed = true;
    }

    /// Something may have changed in the project's folder.
    pub(super) fn folder_changed(&mut self, project: ProjectId) {
        self.stale |= self.names.as_ref().is_some_and(|names| names.0 == project);
    }
}

impl Model {
    /// Has the menu be of what is typed at the caret, and what it shows be
    /// there; none if nothing came of it.
    pub(super) fn follow_typing(&mut self, now: Millis) -> Option<Vec<Effect>> {
        let token = self.hints.caret.and_then(|(thread, caret)| {
            let of = self.threads.get(&thread)?;
            let token = token::at(&of.desk.draft.text, caret)?;
            // How one that works for another works is not the user's to say.
            let offered = of.parent.is_none() || token.of == Of::File;
            offered.then_some((thread, token))
        });
        let hints = &mut self.hints;
        let begins = token.as_ref().map(|(_, token)| token.range.start);
        if hints.closed != begins {
            hints.closed = None;
        }
        let same = |(thread, token): &(ThreadId, Token)| {
            let open = hints.open.as_ref();
            open.is_some_and(|open| {
                open.0 == *thread && open.1.of == token.of && Some(open.1.range.start) == begins
            })
        };
        let open = token.filter(|token| hints.closed.is_none() && (hints.typed || same(token)));
        if open == hints.open {
            return self.list_changed().map(|effect| vec![effect]);
        }
        hints.chosen = None;
        let before = std::mem::replace(&mut hints.open, open);
        let was_of = |file: bool| {
            let mut before = before.iter();
            before.any(|(_, token)| (token.of == Of::File) == file)
        };
        let Some((thread, token)) = &self.hints.open else {
            return Some(Vec::new());
        };
        let thread = *thread;
        if token.of != Of::File {
            if was_of(false) {
                return Some(Vec::new());
            }
            let wanted = super::Message::Commands(CommandMessage::Wanted(thread));
            return Some(update_model(self, now, wanted).effects);
        }
        let mut effects = Vec::new();
        if !was_of(true) {
            self.hints.found = None;
            effects.extend(self.list_names(thread));
        }
        effects.extend(wanted(self).map(|_| Effect::FindNames));
        Some(effects)
    }

    /// Lists what is in the thread's folder, for a menu that opens.
    fn list_names(&mut self, thread: ThreadId) -> Option<Effect> {
        let project = self.desk(thread)?.project;
        let hints = &mut self.hints;
        // One under way may have missed what is new.
        hints.stale = hints.listing == Some(project);
        if hints.stale {
            return None;
        }
        hints.listing = Some(project);
        let known = hints.names.as_ref().is_some_and(|names| names.0 == project);
        let again = if known { Again::Now } else { Again::No };
        Some(Effect::ListNames(project, again))
    }

    /// Lists it again, where it changed while the menu is open.
    fn list_changed(&mut self) -> Option<Effect> {
        let (thread, token) = self.hints.open.as_ref()?;
        let project = self.desk(*thread)?.project;
        if token.of != Of::File || !self.hints.stale || self.hints.listing.is_some() {
            return None;
        }
        self.hints.stale = false;
        self.hints.listing = Some(project);
        Some(Effect::ListNames(project, Again::InAWhile))
    }

    fn take_hint(&mut self, now: Millis, key: Option<SharedString>) -> Outcome {
        let Some((thread, token)) = self.hints.open.clone() else {
            return Reach::Nothing.into();
        };
        let rows = rows(self, thread);
        let row = match key {
            Some(key) => rows.iter().find(|row| row.key == key),
            None => rows.get(chosen(self, thread)),
        };
        let (Some(row), Some(desk)) = (row, self.desk(thread)) else {
            return Reach::Nothing.into();
        };
        let text = &desk.draft.text;
        let (written, back) = match (&token.of, row.what) {
            (_, What::File | What::Folder) => token::mention(&row.key, row.what == What::Folder),
            (Of::Choice(name), What::Command(Kind::App)) => {
                return self.run_picked(now, thread, &token, name.clone(), row.key.clone());
            }
            (Of::Command, What::Command(Kind::App))
                if row.takes.is_empty() && commands::choices(self, thread, &row.key).is_empty() =>
            {
                let nothing = SharedString::default();
                return self.run_picked(now, thread, &token, row.key.clone(), nothing);
            }
            (Of::Command, _) => (format!("/{}", row.key), 0),
            _ => (row.key.to_string(), 0),
        };
        let mut over = token.range;
        let mut written = written;
        // Past a space, but in a folder one goes on.
        if row.what != What::Folder {
            written.push(' ');
            over.end += usize::from(text[over.end..].starts_with(' '));
        }
        let units = |text: &str| token::unit_at(text, text.len());
        let start = token::unit_at(text, over.start);
        let written = Written {
            over: start..token::unit_at(text, over.end),
            caret: start + units(&written[..written.len() - back]),
            text: written,
        };
        Outcome {
            reach: Reach::Nothing,
            effects: vec![Effect::Write(thread, written)],
        }
    }

    /// Runs a command of the app's; what is typed after it stays.
    fn run_picked(
        &mut self,
        now: Millis,
        thread: ThreadId,
        token: &Token,
        name: SharedString,
        rest: SharedString,
    ) -> Outcome {
        if let Some(desk) = self.desk_mut(thread) {
            let left = desk.draft.text[token.range.end..].trim_start().to_owned();
            desk.draft.text = left;
        }
        self.hints.open = None;
        let run = super::Message::Commands(CommandMessage::Run(thread, name, rest));
        let mut effects = update_model(self, now, run).effects;
        effects.push(Effect::SaveWork);
        effects.into()
    }
}

// Selects.

/// What is to be looked for, and in which names; none while no file is.
pub(crate) fn wanted(model: &Model) -> Option<(Arc<Names>, String)> {
    let (thread, token) = model.hints.open.as_ref()?;
    let (project, names) = model.hints.names.as_ref()?;
    let here = model.desk(*thread)?.project == *project;
    (here && token.of == Of::File).then(|| (names.clone(), token.query.clone()))
}

/// The rows of the menu over the thread's field; none while it is closed.
pub(crate) fn rows(model: &Model, thread: ThreadId) -> Rc<[Row]> {
    let open = model.hints.open.as_ref().filter(|open| open.0 == thread);
    let Some((_, token)) = open else {
        return Rc::default();
    };
    match &token.of {
        Of::Command => of_commands(commands::of(model, thread), &token.query),
        Of::Choice(name) => of_commands(commands::choices(model, thread, name), &token.query),
        Of::File => match &model.hints.found {
            Some((query, hits)) if *query == token.query => hits.iter().map(of_name).collect(),
            Some((_, hits)) => {
                let names = hits.iter().map(|hit| &hit.name);
                names::find(names, &token.query)
                    .iter()
                    .map(of_name)
                    .collect()
            }
            None => Rc::default(),
        },
    }
}

/// Which of the rows is chosen.
pub(crate) fn chosen(model: &Model, thread: ThreadId) -> usize {
    let Some(key) = &model.hints.chosen else {
        return 0;
    };
    let rows = rows(model, thread);
    rows.iter().position(|row| row.key == *key).unwrap_or(0)
}

/// Whether Enter takes the chosen row. Not a command for the agent that is
/// typed whole: there is nothing to add to it, so it is sent.
pub(crate) fn enter_takes(model: &Model, thread: ThreadId) -> bool {
    let rows = rows(model, thread);
    let (Some(row), Some((_, token))) = (rows.get(chosen(model, thread)), &model.hints.open) else {
        return false;
    };
    let of_agent = matches!(row.what, What::Command(Kind::Agent | Kind::Skill));
    !(of_agent && row.key == *token.query)
}

/// Those that fit what is typed, the best first and else as they come.
fn of_commands(commands: Vec<Command>, query: &str) -> Rc<[Row]> {
    let query = ranking::fold(query);
    let mut fitting = BTreeMap::new();
    for (at, command) in commands.into_iter().enumerate() {
        let folded = ranking::fold(&command.name);
        if let Some(fit) = ranking::fit(&query, &command.name, &folded) {
            let marks = ranking::marks(&query, &folded, fit);
            fitting.insert((fit.0, at), (command, marks));
        }
    }
    let row = |(command, marks): (Command, _)| Row {
        key: command.name.clone(),
        what: What::Command(command.kind),
        name: (command.name, marks),
        takes: command.takes,
        about: (command.about, Vec::new()),
    };
    fitting.into_values().map(row).collect()
}

fn of_name(hit: &Hit) -> Row {
    let [about, name] = hit.parts();
    Row {
        key: hit.name.path.clone(),
        what: if hit.name.is_folder {
            What::Folder
        } else {
            What::File
        },
        name,
        takes: SharedString::default(),
        about,
    }
}

#[cfg(test)]
mod tests;
