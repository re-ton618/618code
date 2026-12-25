//! The run button: the command of a project, such as `cargo run`, which one
//! cell starts and stops. It runs in a terminal of its own, like any other
//! but for not showing itself as it starts, and there is one for a project,
//! whichever of its threads it is pressed in.
//!
//! Only a press begins it. Neither a change of the command nor the start of
//! the app does, and what ran is not kept.
//!
//! How it goes is told by its shell where that can: a code as the command
//! ended ([`Message::CommandEnded`]). It is over only once nothing is left
//! behind the shell either, so `server &` runs for as long as the server.
//! Where the shell does not tell, it is over as the terminal is quiet with
//! nothing in it, and nobody knows whether it failed.

use super::*;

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
    /// What the command ended with, though something may run behind it yet.
    code: Option<i32>,
    /// Something was seen to run.
    ran: bool,
    /// Its failure was looked at.
    seen: bool,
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

impl Run {
    /// The command is over, and nothing of it is left.
    fn finish(&mut self, seen: bool) {
        self.how = match self.code {
            None | Some(0 | INTERRUPTED) => How::Ended,
            Some(code) => {
                let command = &self.command;
                How::Failed(format!("{command} failed with code {code}").into())
            }
        };
        self.seen = seen;
    }
}

impl State {
    fn run_in(&mut self, id: TerminalId) -> Option<&mut Run> {
        self.runs.values_mut().find(|run| run.terminal == Some(id))
    }

    /// The command that was typed into the terminal ended with this code, or
    /// one after it did; whether that is news.
    pub(super) fn run_told(&mut self, id: TerminalId, code: i32) -> bool {
        let seen = !self.is_free(id);
        let Some(run) = self.run_in(id) else {
            return false;
        };
        match run.how {
            How::Runs => run.code = Some(code),
            // It was seen to be over before its shell said so.
            How::Ended if run.code.is_none() => {
                run.code = Some(code);
                run.finish(seen);
                return true;
            }
            _ => {}
        }
        false
    }

    /// This is what the terminal has now; whether that is news of its run.
    pub(super) fn run_looked_at(&mut self, id: TerminalId) -> bool {
        let rests = self.get(id).is_some_and(|of| of.runs().is_none());
        let seen = !self.is_free(id);
        let Some(run) = self.run_in(id) else {
            return false;
        };
        if !rests {
            run.ran = true;
            return replace(&mut run.how, How::Runs);
        }
        let over = run.how == How::Runs && (run.ran || run.code.is_some());
        if over {
            run.finish(seen);
        }
        over
    }

    /// The terminal is quiet: with nothing in it, its command is over,
    /// whatever its shell told.
    pub(super) fn run_settled(&mut self, id: TerminalId) -> bool {
        let rests = self.get(id).is_some_and(|of| of.runs().is_none());
        let seen = !self.is_free(id);
        let run = self.run_in(id).filter(|_| rests);
        let Some(run) = run.filter(|run| run.how == How::Runs) else {
            return false;
        };
        run.finish(seen);
        true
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
        let seen = !self.is_free(id);
        let run = self.run_in(id).filter(|run| run.how == How::Runs);
        let Some(run) = run else {
            return;
        };
        run.finish(seen);
        if let Some(why) = why {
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
}

impl Model {
    /// The button was pressed: what runs ends or, where nothing does, the
    /// command starts.
    pub(super) fn press_run(&mut self, project: ProjectId) -> Vec<Effect> {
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
            code: None,
            ran: false,
            seen: false,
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
    let says = match run {
        Some(run) if runs => Some(format!("Stop {} \u{b7} {}", run.command, project.name)),
        _ if command.is_empty() => None,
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
        terminal: run.and_then(|run| run.terminal),
    })
}

#[cfg(test)]
mod tests;
