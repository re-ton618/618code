//! The terminals: which there are, the folder each is of, what runs in it
//! and which one a window shows. A terminal goes on whether it is shown or
//! not. What is on its screen changes too often to be here: the store has it
//! ([`crate::store::Store::screen`]).

pub(crate) mod run;

use std::collections::BTreeMap;

use nsh_core::keymap::{Key, Keystroke, Modifiers};
use nsh_core::prelude::SharedString;

use super::folders;
use super::keybinds::{Action, Keybinds};
use super::{Effect, Millis, Model, Outcome, ProjectId, Reach, WindowId};
use crate::terminals::Foreground;

/// How a program ends that the user interrupted: that is no failure.
const INTERRUPTED: i32 = 130;

/// Given once in a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct TerminalId(pub(crate) u32);

struct Terminal {
    id: TerminalId,
    project: ProjectId,
    /// What its shell is called; empty until that is there.
    shell: SharedString,
    /// What the program calls it; empty where it does not.
    title: SharedString,
    foreground: Foreground,
    /// What failed in it while nobody looked.
    failed: Option<SharedString>,
    /// The project's command, where it is there for that ([`run`]).
    command: Option<SharedString>,
    /// That is over: what runs in it now is the user's.
    over: bool,
}

#[derive(Default)]
pub(crate) struct State {
    /// As they were started.
    all: Vec<Terminal>,
    next: u32,
    /// The one that was shown last at the end.
    looked_at: Vec<TerminalId>,
    /// The one each window shows over its workspace. One is in one window at
    /// a time.
    shown: BTreeMap<WindowId, TerminalId>,
    /// It was to end, though something runs in it: asked for again, it does.
    asked: Option<TerminalId>,
    /// Why the last one did not start, until the user does something else
    /// here.
    trouble: Option<SharedString>,
    /// The last run of each project's command.
    runs: BTreeMap<ProjectId, run::Run>,
    /// The run button that was pressed last, and when.
    pressed: Option<(ProjectId, Millis)>,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The bar's cell was pressed: what the window shows is hidden or, where
    /// it shows none, one is shown. Without any, one is started.
    Toggled(WindowId),
    /// Another is to be started.
    Wanted(WindowId),
    Picked(WindowId, TerminalId),
    Hidden(WindowId),
    /// It is to end.
    Ends(TerminalId),
    /// The pointer left the cell that asked whether it is to.
    Kept,
    /// Its shell, which is called so, is there.
    Started(TerminalId, SharedString),
    /// It is not, and why.
    Failed(TerminalId, SharedString),
    Titled(TerminalId, SharedString),
    /// This runs in the one that is to end.
    LookedToEnd(TerminalId, Foreground),
    /// What each has in front now.
    Looked(Vec<(TerminalId, Foreground)>),
    /// A command ended in it, with this code.
    CommandEnded(TerminalId, i32),
    /// It wrote something, and is quiet since: files may have changed.
    Settled(TerminalId),
    /// Its shell is gone.
    Gone(TerminalId),
    /// The run button of the project was pressed.
    RunPressed(ProjectId),
    /// All that ran in it is gone, after it was to end.
    Over(TerminalId),
    /// The user has the project's command typed into it, though its shell did
    /// not show that it is ready.
    RunForced(TerminalId),
    /// It was typed, and whether the shell tells how it ends.
    RunTyped(TerminalId, bool),
    /// It ended.
    RunEnded {
        id: TerminalId,
        code: i32,
        /// Something of it runs on behind the shell.
        left: bool,
    },
    /// Its shell waits for another line, and never began it.
    RunRefused(TerminalId),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    if let Message::RunPressed(project) = message
        && model.terminals.is_second_press(project, now)
    {
        return Reach::Nothing.into();
    }
    let asked = model.terminals.asked.take();
    let trouble = model.terminals.trouble.take();
    match message {
        Message::Toggled(window) => model.toggle_terminal(window).into(),
        Message::Wanted(window) => model.start_terminal(window).into(),
        Message::Picked(window, id) => model.show_terminal(window, id).into(),
        Message::Hidden(window) => model.hide_terminal(window).into(),
        Message::Ends(id) => model.end_terminal(id, asked).into(),
        Message::Kept => Reach::Model.into(),
        Message::RunPressed(project) => model.press_run(project, asked).into(),
        Message::RunForced(id) => vec![Effect::TypeRun(id)].into(),
        // The rest is not the user's: what was asked or told is yet.
        message => {
            model.terminals.asked = asked;
            model.terminals.trouble = trouble;
            told(model, message)
        }
    }
}

/// Takes in what the terminals tell.
fn told(model: &mut Model, message: Message) -> Outcome {
    let state = &mut model.terminals;
    let news = match message {
        Message::Started(id, shell) => state.change(id, |of| replace(&mut of.shell, shell)),
        Message::Titled(id, title) => state.change(id, |of| {
            let before = of.name();
            of.title = title;
            of.name() != before
        }),
        Message::Looked(all) => {
            let mut news = false;
            for (id, foreground) in all {
                news |= state.change(id, |of| replace(&mut of.foreground, foreground));
                news |= state.run_looked_at(id);
            }
            news
        }
        Message::CommandEnded(id, code) => {
            let seen = state.shown.values().any(|&shown| shown == id);
            let failed = !seen && !matches!(code, 0 | INTERRUPTED);
            failed
                && state.change(id, |of| {
                    let what = match &of.foreground {
                        Foreground::Program(_) => of.name(),
                        _ if of.command.is_some() && !of.over => of.name(),
                        _ => "A command".into(),
                    };
                    replace(&mut of.failed, Some(what))
                })
        }
        Message::LookedToEnd(id, foreground) => {
            if state.get(id).is_none() {
                return Reach::Nothing.into();
            }
            let runs = foreground != Foreground::Shell;
            state.change(id, |of| replace(&mut of.foreground, foreground));
            let begins = state.run_begins(id);
            if runs {
                state.asked = Some(id);
                return Reach::Model.into();
            }
            if let Some(project) = begins {
                return model.start_run(project).into();
            }
            return model.end_now(id).into();
        }
        Message::Settled(id) => {
            let project = state.get(id).map(|of| of.project);
            let over = state.run_settled(id);
            let look = project.and_then(|project| model.look_at(project));
            return Outcome {
                reach: if over { Reach::Model } else { Reach::Nothing },
                effects: look.into_iter().chain([Effect::ReadBranches]).collect(),
            };
        }
        Message::Failed(id, why) => {
            state.run_gone(id, Some(&why));
            state.trouble = Some(why);
            return model.lose_terminal(id).into();
        }
        Message::Gone(id) => {
            state.run_gone(id, None);
            return model.lose_terminal(id).into();
        }
        Message::Over(id) => return model.run_is_over(id),
        Message::RunTyped(id, tells) => state.run_typed(id, tells),
        Message::RunEnded { id, code, left } => state.run_ended(id, code, left),
        Message::RunRefused(id) => state.run_refused(id),
        _ => false,
    };
    if news { Reach::Model } else { Reach::Nothing }.into()
}

/// Whether that is news.
fn replace<T: PartialEq>(old: &mut T, new: T) -> bool {
    let differs = *old != new;
    *old = new;
    differs
}

impl Terminal {
    fn new(id: TerminalId, project: ProjectId) -> Self {
        Self {
            id,
            project,
            shell: SharedString::default(),
            title: SharedString::default(),
            foreground: Foreground::Shell,
            failed: None,
            command: None,
            over: false,
        }
    }

    /// What runs in it; none while its shell waits.
    fn runs(&self) -> Option<&Foreground> {
        Some(&self.foreground).filter(|of| **of != Foreground::Shell)
    }

    /// What it is called: by the project's command that it is there for, or
    /// by what the user runs in it, or as that calls itself where it is not
    /// known.
    fn name(&self) -> SharedString {
        if let Some(command) = &self.command
            && (!self.over || self.runs().is_none())
        {
            return command.clone();
        }
        let shell = match self.shell.as_str() {
            "" => "Terminal".into(),
            _ => self.shell.clone(),
        };
        match &self.foreground {
            Foreground::Program(Some(line)) => line.clone().into(),
            Foreground::Program(None) if !self.title.is_empty() => self.title.clone(),
            Foreground::Program(None) => "A program".into(),
            Foreground::Behind(Some(line)) => format!("{line} &").into(),
            Foreground::Behind(None) => "A program &".into(),
            // Windows does not tell what runs, but consoles are titled by it.
            Foreground::Shell if cfg!(windows) && !self.title.is_empty() => self.title.clone(),
            Foreground::Shell => shell,
        }
    }
}

impl State {
    fn get(&self, id: TerminalId) -> Option<&Terminal> {
        self.all.iter().find(|of| of.id == id)
    }

    /// Changes one, if it is there; whether `by` had news.
    fn change(&mut self, id: TerminalId, by: impl FnOnce(&mut Terminal) -> bool) -> bool {
        self.all.iter_mut().find(|of| of.id == id).is_some_and(by)
    }

    /// The one to show: that no window shows, then of the folder `project`,
    /// then that was looked at last.
    fn best(&self, project: Option<ProjectId>) -> Option<TerminalId> {
        // Of those that are as good, the last.
        self.looked_at.iter().copied().max_by_key(|&id| {
            let of = self.get(id).map(|of| of.project);
            (self.is_free(id), project.is_some() && of == project)
        })
    }

    fn is_free(&self, id: TerminalId) -> bool {
        !self.shown.values().any(|&shown| shown == id)
    }

    /// The window is gone.
    pub(super) fn leave(&mut self, window: WindowId) {
        self.shown.remove(&window);
    }

    /// So are all of them. What fails from now on is seen by nobody.
    pub(super) fn leave_all(&mut self) {
        self.shown.clear();
    }
}

impl Model {
    /// Shows a terminal in the window or hides the one it shows. The one
    /// that was looked at last is shown, one of the current thread's folder
    /// before the others, and one that another window shows after them all.
    pub(super) fn toggle_terminal(&mut self, window: WindowId) -> Vec<Effect> {
        if self.terminals.shown.contains_key(&window) {
            return self.hide_terminal(window);
        }
        let here = folders::project(self, window);
        match self.terminals.best(here) {
            Some(id) => self.show_terminal(window, id),
            None => self.start_terminal(window),
        }
    }

    /// Starts one in the folder of the window's current thread or, without
    /// one, in that of the terminal it shows.
    fn start_terminal(&mut self, window: WindowId) -> Vec<Effect> {
        let beside = self.terminals.shown.get(&window);
        let beside = beside.and_then(|&id| Some(self.terminals.get(id)?.project));
        let project = folders::project(self, window).or(beside);
        let Some(project) = project.and_then(|project| self.project(project)) else {
            return Vec::new();
        };
        let (project, folder) = (project.id, project.folder.clone());
        let id = TerminalId(self.terminals.next);
        self.terminals.next += 1;
        self.terminals.all.push(Terminal::new(id, project));
        // It may fail at once, and be left again.
        let mut effects = self.show_terminal(window, id);
        effects.push(Effect::StartTerminal(id, folder));
        effects
    }

    fn show_terminal(&mut self, window: WindowId, id: TerminalId) -> Vec<Effect> {
        let state = &mut self.terminals;
        if !state.change(id, |of| {
            of.failed = None;
            true
        }) {
            return Vec::new();
        }
        state.run_seen(id);
        let began = !state.shown.contains_key(&window);
        let elsewhere = state.shown.iter().find(|(_, shown)| **shown == id);
        let elsewhere = elsewhere.map(|(&other, _)| other);
        let left = elsewhere.filter(|&other| other != window);
        if let Some(other) = left {
            state.shown.remove(&other);
        }
        state.shown.insert(window, id);
        state.looked_at.retain(|&other| other != id);
        state.looked_at.push(id);
        let left = left.map(Effect::LeaveTerminal);
        let entered = began.then_some(Effect::EnterTerminal(window));
        left.into_iter().chain(entered).collect()
    }

    fn hide_terminal(&mut self, window: WindowId) -> Vec<Effect> {
        match self.terminals.shown.remove(&window) {
            Some(_) => vec![Effect::LeaveTerminal(window)],
            None => Vec::new(),
        }
    }

    /// Ends one if that was `asked` already. Else it asks where something
    /// runs in it, and looks for that where nothing is known to.
    fn end_terminal(&mut self, id: TerminalId, asked: Option<TerminalId>) -> Vec<Effect> {
        let runs = self.terminals.get(id).is_some_and(|of| of.runs().is_some());
        if asked == Some(id) {
            return self.end_now(id);
        }
        if runs {
            self.terminals.asked = Some(id);
            return Vec::new();
        }
        vec![Effect::LookBeforeEnd(id)]
    }

    fn end_now(&mut self, id: TerminalId) -> Vec<Effect> {
        self.terminals.run_stopped(id);
        let mut effects = vec![Effect::EndTerminal(id)];
        effects.extend(self.lose_terminal(id));
        effects
    }

    /// The terminal is gone. A window that showed it shows the one beside
    /// it, the last of all takes the panel with it.
    fn lose_terminal(&mut self, id: TerminalId) -> Vec<Effect> {
        let state = &mut self.terminals;
        let Some(at) = state.all.iter().position(|of| of.id == id) else {
            return Vec::new();
        };
        let of_folder = state.all.remove(at).project;
        state.run_leaves(id);
        state.looked_at.retain(|&other| other != id);
        state.asked = state.asked.filter(|&asked| asked != id);
        let window = state.shown.iter().find(|(_, shown)| **shown == id);
        let Some(window) = window.map(|(&window, _)| window) else {
            return Vec::new();
        };
        let free = |of: &&Terminal| state.is_free(of.id);
        let before = state.all[..at].iter().rev();
        let mut beside = state.all[at..].iter().chain(before).filter(free);
        let same = beside.clone().find(|of| of.project == of_folder);
        match same.or_else(|| beside.next()).map(|of| of.id) {
            Some(next) => self.show_terminal(window, next),
            None => self.hide_terminal(window),
        }
    }

    /// The folder is removed, and its terminals with it.
    pub(super) fn end_terminals_of(&mut self, project: ProjectId) -> Vec<Effect> {
        let all = self.terminals.all.iter();
        let of_it: Vec<_> = all.filter(|of| of.project == project).collect();
        let ids: Vec<_> = of_it.into_iter().map(|of| of.id).collect();
        let ends = ids.into_iter();
        let effects = ends.flat_map(|id| self.end_terminal(id, Some(id)));
        let effects = effects.collect();
        // The next folder may get its number.
        self.terminals.runs.remove(&project);
        effects
    }

    /// What a key does in a window that shows a terminal: those of the tabs
    /// work the terminals.
    pub(super) fn terminal_key(&mut self, window: WindowId, action: Action) -> Option<Vec<Effect>> {
        let shown = *self.terminals.shown.get(&window)?;
        let asked = self.terminals.asked.take();
        self.terminals.trouble = None;
        // The next one and the one before are of those no other window shows.
        let all = self.terminals.all.iter().map(|of| of.id);
        let all: Vec<_> = all
            .filter(|&id| id == shown || self.terminals.is_free(id))
            .collect();
        let at = all.iter().position(|&id| id == shown)?;
        Some(match action {
            Action::ToggleTerminal => self.hide_terminal(window),
            Action::OpenTab => self.start_terminal(window),
            Action::CloseTab => self.end_terminal(shown, asked),
            Action::NextTab => self.show_terminal(window, all[(at + 1) % all.len()]),
            Action::PreviousTab => {
                self.show_terminal(window, all[(at + all.len() - 1) % all.len()])
            }
            _ => return None,
        })
    }
}

/// Whether the keystroke of `action` is the app's while a terminal is shown:
/// only of what works the terminals, as the rest works what is behind, and
/// none that a shell takes: those have Ctrl or Alt alone with a letter.
pub(crate) fn takes(action: Action, keystroke: Keystroke) -> bool {
    let Modifiers {
        ctrl, alt, shift, ..
    } = keystroke.modifiers;
    let of_shell = matches!(keystroke.key, Key::Char('a'..='z')) && (ctrl != alt) && !shift;
    match action {
        Action::ToggleTerminal => true,
        Action::OpenTab | Action::CloseTab | Action::NextTab | Action::PreviousTab => !of_shell,
        _ => false,
    }
}

/// Whether the keystroke is one of the app's own while a terminal is shown.
pub(crate) fn is_taken(keybinds: &Keybinds, keystroke: Keystroke) -> bool {
    Action::ALL
        .iter()
        .any(|&action| keybinds.keystroke(action) == Some(keystroke) && takes(action, keystroke))
}

// Selects.

/// The terminal the window shows.
pub(crate) fn shown(model: &Model, window: WindowId) -> Option<TerminalId> {
    model.terminals.shown.get(&window).copied()
}

/// How things are in a terminal, or in all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Mark {
    #[default]
    Rest,
    Runs,
    Failed,
}

/// What the bar's cell tells: the mark, and in words what it is of. None
/// where there is neither a terminal nor a folder for one. How the command of
/// the current thread's folder goes is not in it where that is `told_beside`,
/// by the run button.
pub(crate) fn overview(
    model: &Model,
    window: WindowId,
    told_beside: bool,
) -> Option<(Mark, SharedString)> {
    let State { all, trouble, .. } = &model.terminals;
    let here = folders::project(model, window).and_then(|project| model.project(project));
    if all.is_empty() {
        if let Some(why) = trouble {
            return Some((Mark::Failed, why.clone()));
        }
        let says = format!("Open a terminal in {}", here?.name);
        return Some((Mark::Rest, says.into()));
    }
    let named = |of: &Terminal, says: &str| {
        let folder = model.project(of.project).map(|project| &project.name);
        format!("{says} \u{b7} {}", folder.map_or("", |name| name))
    };
    let is_beside = |of: &Terminal| {
        told_beside && of.command.is_some() && here.is_some_and(|here| here.id == of.project)
    };
    let failed = all.iter().filter_map(|of| {
        let what = of.failed.as_ref()?;
        let told = is_beside(of) && of.failed == of.command;
        (!told).then(|| named(of, &format!("{what} failed")))
    });
    let trouble = trouble.iter().map(|why| why.to_string());
    let failed: Vec<_> = trouble.chain(failed).collect();
    let runs = all.iter().filter(|of| of.runs().is_some());
    let runs = runs.filter(|of| of.over || !is_beside(of));
    let runs: Vec<_> = runs.map(|of| named(of, &of.name())).collect();
    let mark = match (failed.is_empty(), runs.is_empty()) {
        (false, _) => Mark::Failed,
        (_, false) => Mark::Runs,
        _ => Mark::Rest,
    };
    let says = match mark {
        Mark::Rest => match all.iter().filter(|of| !is_beside(of)).count() {
            0 => format!("Show the terminal of {}", all[0].name()),
            1 => "1 terminal, at rest".to_owned(),
            count => format!("{count} terminals, at rest"),
        },
        _ => [failed, runs].concat().join("\n"),
    };
    Some((mark, says.into()))
}

/// A terminal as the panel lists it.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Line {
    pub(crate) name: SharedString,
    /// Its folder, where there are terminals of several; else empty.
    pub(crate) folder: SharedString,
    pub(crate) mark: Mark,
    /// It was to end, and waits for the second press.
    pub(crate) asked: bool,
}

/// Why the last one did not start, while that is told.
pub(crate) fn trouble(model: &Model) -> Option<SharedString> {
    model.terminals.trouble.clone()
}

pub(crate) fn all(model: &Model) -> Vec<TerminalId> {
    model.terminals.all.iter().map(|of| of.id).collect()
}

pub(crate) fn line(model: &Model, id: TerminalId) -> Line {
    let State { all, asked, .. } = &model.terminals;
    let Some(of) = model.terminals.get(id) else {
        return Line::default();
    };
    let several = all.iter().any(|other| other.project != of.project);
    let folder = model.project(of.project).filter(|_| several);
    Line {
        name: of.name(),
        folder: folder
            .map(|project| project.name.clone())
            .unwrap_or_default(),
        mark: match (&of.failed, of.runs()) {
            (Some(_), _) => Mark::Failed,
            (None, Some(_)) => Mark::Runs,
            (None, None) => Mark::Rest,
        },
        asked: *asked == Some(id),
    }
}

#[cfg(test)]
mod tests;
