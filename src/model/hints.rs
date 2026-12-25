//! What is offered over the message box while an `@` or a `/` is typed: the
//! files of the thread's folder, and the commands ([`super::commands`]).
//!
//! The menu opens as something is typed, and never as the caret only comes
//! by: its keys would be taken from who goes through the text. It follows
//! the caret from then on, until that leaves the token it is of
//! ([`token`]) or Escape closes it, which holds for that token. With
//! nothing to offer there is no menu, and its keys are the field's.
//!
//! Enter takes what is most likely meant, and sends what is whole or hardly
//! fits ([`enter_takes`]): a message that is written never waits for a menu.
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
use super::field::{Written, byte_at, units};
use super::projects::ProjectId;
use super::threads::Message as ThreadMessage;
use super::{Effect, Millis, Model, Outcome, Reach, Status, ThreadId, update as update_model};
use crate::agent::Agent;
use crate::files::names::{self, Hit, Names};

#[derive(Default)]
pub(crate) struct State {
    /// The thread whose draft was changed, and what it was before, until it
    /// is known where that left the caret.
    typed: Option<(ThreadId, String)>,
    /// What the menu is of. There may be nothing to offer for it.
    open: Option<(ThreadId, Token)>,
    /// Where the token begins that Escape closed the menu of.
    closed: Option<(ThreadId, usize)>,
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
    /// What there is on the disk at the path looked for last.
    there: Option<(String, There)>,
    /// Enter was pressed before that was known.
    entered: bool,
}

/// What there is at a path that is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum There {
    Nothing,
    File,
    Folder,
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
    /// It is most likely what is meant.
    likely: bool,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The arrows went by so many rows.
    Moved(isize),
    /// Escape was pressed.
    Closed,
    /// Something else was pressed, or another window has the keyboard: the
    /// menu goes, and comes back as one types on.
    Left,
    /// The row of this key was pressed or, without one, the chosen one is
    /// taken by a key.
    Taken(Option<SharedString>),
    /// Enter was pressed in the thread's field: it takes, or sends.
    Entered(ThreadId),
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
    /// What there is at the path.
    Checked(String, There),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match message {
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
            model.hints.closed = open.map(|(thread, token)| (thread, token.range.start));
            Reach::Model.into()
        }
        Message::Left => {
            model.hints.typed = None;
            let open = model.hints.open.take();
            open.map_or(Reach::Nothing, |_| Reach::Model).into()
        }
        Message::Taken(key) => model.take_hint(now, key),
        Message::Entered(thread) => match enter_takes(model, thread) {
            Some(true) => model.take_hint(now, None),
            Some(false) => {
                let sent = super::Message::Threads(ThreadMessage::Sent(thread));
                update_model(model, now, sent)
            }
            None => {
                model.hints.entered = true;
                Reach::Nothing.into()
            }
        },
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
        Message::Checked(path, there) => {
            let open = model.hints.open.as_ref();
            let Some(&(thread, _)) = open.filter(|(_, token)| token.word == path) else {
                return Reach::Nothing.into();
            };
            model.hints.there = Some((path, there));
            if std::mem::take(&mut model.hints.entered) {
                return update(model, now, Message::Entered(thread));
            }
            Reach::Nothing.into()
        }
    }
}

impl State {
    /// The user changed the draft of the thread, which `was` this.
    pub(super) fn typed(&mut self, thread: ThreadId, was: String) {
        self.typed = Some((thread, was));
    }

    /// Whether the caret is where the change of the draft to `text` left it.
    /// Linux tells of that after the text, a Mac before it, and none where
    /// the caret did not move.
    fn caret_is_told(&self, thread: ThreadId, caret: u32, text: &str) -> bool {
        let Some((of, was)) = &self.typed else {
            return false;
        };
        let (before, after) = text.split_at(byte_at(text, caret));
        let was = was.strip_suffix(after);
        *of == thread && was.is_some_and(|was| was.starts_with(before) || before.starts_with(was))
    }

    /// Something may have changed in the project's folder.
    pub(super) fn folder_changed(&mut self, project: ProjectId) {
        self.stale |= self.names.as_ref().is_some_and(|names| names.0 == project);
    }
}

impl Model {
    /// What the agent knows in the project was told: Enter that waited for it in
    /// a thread there does what it is to.
    pub(super) fn enter_again(
        &mut self,
        now: Millis,
        project: ProjectId,
        agent: Agent,
    ) -> Vec<Effect> {
        let open = self.hints.open.as_ref();
        let Some(thread) = open.map(|(thread, _)| *thread) else {
            return Vec::new();
        };
        let is_there = self
            .desk(thread)
            .is_some_and(|of| (of.project, of.setup.agent) == (project, agent));
        if !is_there || !std::mem::take(&mut self.hints.entered) {
            return Vec::new();
        }
        update(self, now, Message::Entered(thread)).effects
    }

    /// The caret moved, or what the field has of it.
    pub(super) fn follow_caret(&mut self, now: Millis) -> Outcome {
        let followed = self.follow_typing(now);
        self.hints.typed = None;
        followed.map_or(Reach::Nothing.into(), Outcome::from)
    }

    /// Has the menu be of what is typed at the caret, and what it shows be
    /// there; none if nothing came of it.
    pub(super) fn follow_typing(&mut self, now: Millis) -> Option<Vec<Effect>> {
        let caret = self.field.caret();
        let token = caret.and_then(|(thread, caret)| {
            let of = self.threads.get(&thread)?;
            let token = token::at(&of.desk.draft.text, caret)?;
            // How one that works for another works is not the user's to say.
            let offered = of.parent.is_none() || token.of == Of::File;
            offered.then_some((thread, token))
        });
        let here = caret.map(|(thread, _)| thread);
        let is_told = caret.is_some_and(|(thread, caret)| {
            let desk = self.desk(thread);
            desk.is_some_and(|desk| self.hints.caret_is_told(thread, caret, &desk.draft.text))
        });
        let hints = &mut self.hints;
        let begins = token.as_ref().map(|(_, token)| token.range.start);
        // While an input method composes, there is no telling.
        if here.is_some() && hints.closed != here.zip(begins) {
            hints.closed = None;
        }
        let same = |(thread, token): &(ThreadId, Token)| {
            let open = hints.open.as_ref();
            open.is_some_and(|open| {
                open.0 == *thread && open.1.of == token.of && Some(open.1.range.start) == begins
            })
        };
        let typed = hints.typed.as_ref().map(|(thread, _)| *thread) == here;
        let open = token.filter(|token| hints.closed.is_none() && (typed || same(token)));
        if is_told {
            hints.typed = None;
        }
        if open == hints.open {
            return self.list_changed().map(|effect| vec![effect]);
        }
        hints.chosen = None;
        hints.entered = false;
        let before = std::mem::replace(&mut hints.open, open);
        let was_of = |file: bool| {
            let mut before = before.iter();
            before.any(|(_, token)| (token.of == Of::File) == file)
        };
        let was = before.as_ref().map(|(_, token)| token);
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
        let (query, word) = (token.query.clone(), token.word.clone());
        let mut effects = Vec::new();
        if !was_of(true) {
            self.hints.found = None;
            effects.extend(self.list_names(thread));
        }
        if !was_of(true) || was.is_some_and(|was| was.query != query) {
            effects.extend(wanted(self).map(|_| Effect::FindNames));
        }
        if !word.is_empty() && was.is_none_or(|was| was.word != word) {
            effects.push(Effect::CheckPath(thread, word));
        }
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
        let start = units(&text[..over.start]);
        let written = Written {
            over: Some(start..units(&text[..over.end])),
            caret: Some(start + units(&written[..written.len() - back])),
            text: written,
            takes_keyboard: true,
        };
        Outcome {
            reach: Reach::Nothing,
            effects: vec![Effect::Write(thread, written)],
        }
    }

    /// Runs a command of the app's; what is there after it stays.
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
            desk.draft.change(left);
        }
        self.hints.open = None;
        let run = super::Message::Commands(CommandMessage::Run(thread, name, rest));
        let mut effects = update_model(self, now, run).effects;
        effects.push(Effect::SaveWork);
        effects.into()
    }
}

// Selects.

/// The thread in whose field the menu is open, or would be.
pub(super) fn typed_in(model: &Model) -> Option<ThreadId> {
    model.hints.open.as_ref().map(|(thread, _)| *thread)
}

/// The project whose files are named there.
pub(crate) fn typed_in_project(model: &Model) -> Option<ProjectId> {
    Some(model.desk(typed_in(model)?)?.project)
}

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

/// Whether the menu takes room of its own over the thread's field: what
/// waits to be allowed ends the conversation, and stays in sight.
pub(crate) fn takes_room(model: &Model, thread: ThreadId) -> bool {
    let of = model.threads.get(&thread);
    of.is_some_and(|of| of.status == Status::AwaitsApproval && of.parent.is_none())
        && !rows(model, thread).is_empty()
}

/// Which of the rows is chosen.
pub(crate) fn chosen(model: &Model, thread: ThreadId) -> usize {
    let Some(key) = &model.hints.chosen else {
        return 0;
    };
    let rows = rows(model, thread);
    rows.iter().position(|row| row.key == *key).unwrap_or(0)
}

/// Whether Enter takes the chosen row: where an arrow chose it or it is most
/// likely meant, but not where what is typed is whole. That is a command for
/// the agent, and a path at which there is something; a folder that is
/// offered is whole with its slash.
/// None while it is not known yet what there is.
fn enter_takes(model: &Model, thread: ThreadId) -> Option<bool> {
    let rows = rows(model, thread);
    let Some((_, token)) = &model.hints.open else {
        return Some(false);
    };
    let Some(row) = rows.get(chosen(model, thread)) else {
        // It may be one that the agent knows, and is no message then.
        let waits = token.of == Of::Command && commands::is_asked(model, thread);
        return (!waits).then_some(false);
    };
    if model.hints.chosen.is_some() {
        return Some(true);
    }
    if !row.likely {
        return Some(false);
    }
    let is_whole = match row.what {
        What::Command(Kind::App) => false,
        What::Command(Kind::Agent | Kind::Skill) => row.key == *token.word,
        What::File | What::Folder if token.word.is_empty() => false,
        What::File | What::Folder => {
            let there = model.hints.there.as_ref();
            let (path, there) = there.filter(|(path, _)| *path == token.word)?;
            match there {
                There::Nothing => false,
                There::File => true,
                There::Folder => path.ends_with('/') || !rows.iter().any(|row| *row.key == **path),
            }
        }
    };
    Some(!is_whole)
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
        likely: true,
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
        likely: hit.likely,
    }
}

#[cfg(test)]
mod tests;
