//! The run button: the command of a project, such as `cargo run`, which one
//! cell starts and stops. It runs in a terminal of its own, like any other
//! but for not showing itself as it starts, and there is one for a project,
//! whichever of its threads it is pressed in.
//!
//! Only a press begins it. Neither a change of the command nor the start of
//! the app does, and what ran is not kept.
//!
//! The command is typed once the shell is ready. Until then nothing of it can
//! be over, and a press calls it off.
//!
//! Most shells tell with what code it ended. It is over then, for good, or
//! once nothing of it is left behind the shell: `server &` runs for as long as
//! the server. What the user starts in the terminal after that is the user's.
//! A shell that does not tell is believed to be done as the terminal is quiet
//! with nothing in it, and nobody knows whether the command failed.

use super::*;

/// A second press within this many milliseconds is of a double one, and not
/// meant to undo the first.
const DOUBLE: Millis = 500;

/// The last run of a project's command.
pub(super) struct Run {
    /// As it was when it was started.
    command: SharedString,
    /// None once that is gone, and until what was in the one before is.
    terminal: Option<TerminalId>,
    /// One that was ended, while something of it may still be there: the
    /// next run may want what that holds, such as a port.
    leaving: Option<TerminalId>,
    how: How,
    /// It was typed.
    typed: bool,
    /// Its shell tells how it ends.
    tells: bool,
    /// Something was seen to run, where that does not.
    ran: bool,
    /// Its failure was looked at.
    seen: bool,
    /// It is to start again if nothing of the user's runs in its terminal.
    begins: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum How {
    /// Or is about to.
    Runs,
    /// The user had it end.
    Stopped,
    Ended,
    /// And in words how.
    Failed(SharedString),
}

impl State {
    /// Whether the button of the project was pressed a moment ago, too.
    pub(super) fn is_second_press(&mut self, project: ProjectId, now: Millis) -> bool {
        let is_one = |&(of, at): &(ProjectId, Millis)| of == project && now - at < DOUBLE;
        let second = self.pressed.as_ref().is_some_and(is_one);
        if !second {
            self.pressed = Some((project, now));
        }
        second
    }

    fn run_in(&mut self, id: TerminalId) -> Option<&mut Run> {
        self.runs.values_mut().find(|run| run.terminal == Some(id))
    }

    /// The command that went into the terminal is over, for good.
    fn finish_run(&mut self, id: TerminalId, code: Option<i32>) {
        let seen = !self.is_free(id);
        let Some(run) = self.run_in(id) else {
            return;
        };
        run.how = match code {
            None | Some(0 | INTERRUPTED) => How::Ended,
            Some(code) => {
                let command = &run.command;
                How::Failed(format!("{command} failed with code {code}").into())
            }
        };
        run.seen = seen;
        self.change(id, |of| replace(&mut of.over, true));
    }

    pub(super) fn run_typed(&mut self, id: TerminalId, tells: bool) -> bool {
        let Some(run) = self.run_in(id) else {
            return false;
        };
        (run.typed, run.tells) = (true, tells);
        true
    }

    /// Whether that is news, as of the next ones.
    pub(super) fn run_ended(&mut self, id: TerminalId, code: i32, left: bool) -> bool {
        let runs = self.run_in(id).is_some_and(|run| run.how == How::Runs);
        let over = runs && !left;
        if over {
            self.finish_run(id, Some(code));
        }
        over
    }

    pub(super) fn run_refused(&mut self, id: TerminalId) -> bool {
        let runs = self.run_in(id).is_some_and(|run| run.how == How::Runs);
        if runs {
            self.finish_run(id, None);
            if let Some(run) = self.run_in(id) {
                let why = "The shell did not take it. Its terminal shows why.";
                run.how = How::Failed(why.into());
            }
        }
        runs
    }

    /// Something else is known of what the terminal has: with nothing in it
    /// after something ran, the command is over.
    pub(super) fn run_looked_at(&mut self, id: TerminalId) -> bool {
        self.run_rests(id, false)
    }

    /// The terminal is quiet: a command that was too fast to be seen is over.
    pub(super) fn run_settled(&mut self, id: TerminalId) -> bool {
        self.run_rests(id, true)
    }

    fn run_rests(&mut self, id: TerminalId, quiet: bool) -> bool {
        let rests = self.get(id).is_some_and(|of| of.runs().is_none());
        let run = self.run_in(id).filter(|run| run.how == How::Runs);
        // One that tells is asked for nothing.
        let Some(run) = run.filter(|run| run.typed && !run.tells) else {
            return false;
        };
        run.ran |= !rests;
        let over = rests && (run.ran || quiet);
        if over {
            self.finish_run(id, None);
        }
        over
    }

    /// The user sees the terminal.
    pub(super) fn run_seen(&mut self, id: TerminalId) {
        if let Some(run) = self.run_in(id) {
            run.seen = true;
        }
    }

    /// The user ended the terminal.
    pub(super) fn run_stopped(&mut self, id: TerminalId) {
        if let Some(run) = self.run_in(id) {
            // At rest it had ended already, and only its terminal goes.
            if run.how == How::Runs {
                run.how = How::Stopped;
            }
        }
    }

    /// Its shell went by itself, as after `exec`, or never came, and `why`.
    pub(super) fn run_gone(&mut self, id: TerminalId, why: Option<&SharedString>) {
        if self.run_in(id).is_none_or(|run| run.how != How::Runs) {
            return;
        }
        self.finish_run(id, None);
        if let Some((run, why)) = self.run_in(id).zip(why) {
            run.how = How::Failed(why.clone());
            run.seen = false;
        }
    }

    /// The terminal leaves the list; what is in it may take a moment.
    pub(super) fn run_leaves(&mut self, id: TerminalId) {
        if let Some(run) = self.run_in(id) {
            run.terminal = None;
            run.leaving = Some(id);
        }
    }

    /// The project whose command is to start again in place of the terminal,
    /// which was looked into for that.
    pub(super) fn run_begins(&mut self, id: TerminalId) -> Option<ProjectId> {
        let mut runs = self.runs.iter_mut();
        let (&project, run) = runs.find(|(_, run)| run.terminal == Some(id))?;
        std::mem::take(&mut run.begins).then_some(project)
    }
}

impl Model {
    /// The button was pressed: what runs ends or, where nothing does, the
    /// command starts. Where the user runs something in its terminal, it asks
    /// first, as that ends: asked already, it does.
    pub(super) fn press_run(
        &mut self,
        project: ProjectId,
        asked: Option<TerminalId>,
    ) -> Vec<Effect> {
        if let Some(run) = self.terminals.runs.get_mut(&project)
            && run.how == How::Runs
        {
            run.how = How::Stopped;
            return match run.terminal {
                Some(id) => self.end_now(id),
                // It waited for the one before, and does not begin.
                None => Vec::new(),
            };
        }
        let run = self.terminals.runs.get_mut(&project);
        let terminal = run.as_ref().and_then(|run| run.terminal);
        if let Some((run, id)) = run.zip(terminal).filter(|&(_, id)| asked != Some(id)) {
            run.begins = true;
            return vec![Effect::LookBeforeEnd(id)];
        }
        self.start_run(project)
    }

    pub(super) fn start_run(&mut self, project: ProjectId) -> Vec<Effect> {
        let command = self.project(project).map(|of| of.command.clone());
        let Some(command) = command.filter(|command| !command.is_empty()) else {
            return Vec::new();
        };
        let before = self.terminals.runs.remove(&project);
        let (terminal, leaving) = before.map_or((None, None), |run| (run.terminal, run.leaving));
        let run = Run {
            command,
            terminal,
            leaving,
            how: How::Runs,
            typed: false,
            tells: false,
            ran: false,
            seen: false,
            begins: false,
        };
        self.terminals.runs.insert(project, run);
        if leaving.is_some() {
            return Vec::new();
        }
        self.begin_run(project)
    }

    /// All that was in a terminal is gone. A run that waited for that begins.
    pub(super) fn run_is_over(&mut self, id: TerminalId) -> Outcome {
        let mut runs = self.terminals.runs.iter_mut();
        let Some((&project, run)) = runs.find(|(_, run)| run.leaving == Some(id)) else {
            return Reach::Nothing.into();
        };
        run.leaving = None;
        if run.how == How::Runs {
            self.begin_run(project).into()
        } else {
            Reach::Nothing.into()
        }
    }

    /// Starts the command in a new shell. That takes the place of the one
    /// the command ended in: what the user did there since, such as going to
    /// another folder, is not to be what the next run begins with.
    fn begin_run(&mut self, project: ProjectId) -> Vec<Effect> {
        let folder = self.project(project).map(|of| of.folder.clone());
        let state = &mut self.terminals;
        let (Some(folder), Some(run)) = (folder, state.runs.get_mut(&project)) else {
            return Vec::new();
        };
        let id = TerminalId(state.next);
        state.next += 1;
        let command = run.command.clone();
        let before = run.terminal.replace(id);
        let terminal = Terminal {
            command: Some(command.clone()),
            ..Terminal::new(id, project)
        };
        let mut effects = Vec::new();
        if let Some(before) = before {
            let shown = state.shown.values_mut();
            for of in shown.chain(&mut state.looked_at) {
                if *of == before {
                    *of = id;
                }
            }
            state.asked = state.asked.filter(|&asked| asked != before);
            if let Some(of) = state.all.iter_mut().find(|of| of.id == before) {
                *of = terminal;
            }
            effects.push(Effect::EndTerminal(before));
        } else {
            state.all.push(terminal);
            // Nobody looked at it yet: the others come before it.
            state.looked_at.insert(0, id);
        }
        effects.push(Effect::StartRun(id, folder, command));
        effects
    }

    /// The project has another command, or none: how the last one went is of
    /// no use any more. While it runs, it does so on.
    pub(crate) fn run_changed(&mut self, project: ProjectId) {
        if let Some(run) = self.terminals.runs.get_mut(&project)
            && run.how != How::Runs
        {
            run.how = How::Stopped;
        }
    }
}

// Selects.

/// What the run button of a project shows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Button {
    pub(crate) project: ProjectId,
    /// A press ends it; else it starts.
    pub(crate) runs: bool,
    /// How it went last, or goes; none where nothing did, or the user ended
    /// it.
    pub(crate) mark: Option<Mark>,
    /// Its command was not typed yet: the shell is not ready.
    pub(crate) waits: bool,
    /// The user runs something in its terminal: a second press ends that.
    pub(crate) asks: bool,
    /// It failed, and nobody looked.
    pub(crate) loud: bool,
    /// None where there is no command: a press asks for one.
    pub(crate) says: Option<SharedString>,
    /// Where it runs, or did.
    pub(crate) terminal: Option<TerminalId>,
}

/// The run button of the folder of the window's current thread; none without
/// one.
pub(crate) fn button(model: &Model, window: WindowId) -> Option<Button> {
    let project = model.project(folders::project(model, window)?)?;
    let run = model.terminals.runs.get(&project.id);
    let how = run.map_or(&How::Stopped, |run| &run.how);
    let runs = *how == How::Runs;
    let command = &project.command;
    let waits = runs && run.is_some_and(|run| !run.typed && run.terminal.is_some());
    let terminal = run.and_then(|run| run.terminal);
    let asks = !runs && terminal.is_some() && model.terminals.asked == terminal;
    let in_it = terminal.and_then(|id| model.terminals.get(id));
    let says = match run {
        Some(run) if waits => Some(format!(
            "The shell is not ready for {} yet. Its terminal shows why.\nStop it \u{b7} {}",
            run.command, project.name
        )),
        Some(run) if runs => Some(format!("Stop {} \u{b7} {}", run.command, project.name)),
        _ if command.is_empty() => None,
        _ if asks => Some(format!(
            "{} runs in its terminal, and ends with it.\nPress again to run {command} \u{b7} {}",
            in_it.map_or_else(SharedString::default, Terminal::name),
            project.name
        )),
        Some(run) => Some(match how {
            How::Failed(why) => format!("{why}\nRun it again \u{b7} {}", project.name),
            How::Ended => {
                let command = &run.command;
                format!("{command} ended\nRun it again \u{b7} {}", project.name)
            }
            _ => format!("Run {command} \u{b7} {}", project.name),
        }),
        None => Some(format!("Run {command} \u{b7} {}", project.name)),
    };
    let mark = match how {
        How::Runs if waits => Some(Mark::Rest),
        How::Runs => Some(Mark::Runs),
        How::Stopped => None,
        How::Ended => Some(Mark::Rest),
        How::Failed(_) => Some(Mark::Failed),
    };
    Some(Button {
        project: project.id,
        runs,
        mark: mark.filter(|_| says.is_some()),
        loud: matches!(how, How::Failed(_)) && run.is_some_and(|run| !run.seen),
        says: says.map(Into::into),
        waits,
        asks,
        terminal,
    })
}

#[cfg(test)]
mod tests;
