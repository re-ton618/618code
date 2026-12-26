//! The terminals of the run button: a shell of the user's as in any other,
//! into which the project's command is typed once the shell is ready for it.
//!
//! The files of a shell may ask something as it starts, and what is typed then
//! would be the answer. So nothing is guessed of a shell that tells of its
//! prompt, however long that takes. The user can answer in the terminal, and
//! can have the command typed if the shell never tells.

use super::*;
use crate::terminals::tells_of_prompts;

/// What is there of a project's command in its terminal.
pub(super) struct Run {
    /// None once it is typed, or about to be.
    command: Option<String>,
    /// The jobs the shell's own files had left as it was typed.
    before: Vec<u32>,
    typed: bool,
    /// The shell wrote something since.
    answered: bool,
    /// What it ended with.
    code: Option<i32>,
    /// The jobs it left behind the shell, which run on.
    left: Vec<u32>,
}

impl Run {
    /// The shell wrote something.
    pub(super) fn note_output(&mut self) {
        self.answered |= self.typed;
    }
}

impl Held {
    /// Whether the shell takes a command now. One that says when it prompts
    /// has to have done so; the editor of lines it has there may be off, and
    /// it then has to be `quiet`. Of another nothing more is to be known.
    fn is_ready(&self, quiet: bool) -> bool {
        let screen = self.screen.borrow();
        let prompted = match self.shell.name() {
            // It tells of a prompt before a question in its files, too.
            "fish" => screen.has_ended(),
            name => !tells_of_prompts(name) || screen.has_prompted(),
        };
        prompted && !screen.is_in_command() && (quiet || screen.takes_lines())
    }
}

impl Store {
    /// Starts a shell in the folder and has it run the project's command.
    pub(in crate::store) fn start_run(&self, id: TerminalId, folder: &str, command: &str) {
        let run = Run {
            command: Some(command.to_owned()),
            before: Vec::new(),
            typed: false,
            answered: false,
            code: None,
            left: Vec::new(),
        };
        if !self.open_terminal(id, folder, Some(run)) {
            // Nothing of it will end.
            tell(*self, TerminalMessage::Over(id));
        }
    }

    /// Types the command of the terminal if that waits and the shell is
    /// ready; whether it does.
    pub(super) fn type_run_if_ready(&self, id: TerminalId, quiet: bool) -> bool {
        let ready = self.terminals.with(|terminals| {
            let held = terminals.held.get(&id);
            held.is_some_and(|held| {
                let waits = held.run.as_ref().is_some_and(|run| run.command.is_some());
                waits && held.is_ready(quiet)
            })
        });
        if ready {
            self.owner.run(|| self.type_run(id));
        }
        ready
    }

    /// Types the command of the terminal, if that waits.
    pub(in crate::store) fn type_run(&self, id: TerminalId) {
        let taken = self.terminals.with(|terminals| {
            let held = terminals.held.get_mut(&id)?;
            let command = held.run.as_mut()?.command.take()?;
            Some((held.shell.clone(), command))
        });
        let Some((shell, command)) = taken else {
            return;
        };
        let store = *self;
        spawn(async move {
            let looks = shell.clone();
            let before = blocking(move || looks.jobs(true)).await.unwrap_or_default();
            let tells = store.terminals.with(|terminals| {
                let held = terminals.held.get_mut(&id)?;
                let run = held.run.as_mut()?;
                (run.before, run.typed) = (before, true);
                Some(held.screen.borrow().has_prompted())
            });
            if let Some(tells) = tells {
                shell.write(format!("{command}\r").into_bytes());
                tell(store, TerminalMessage::RunTyped(id, tells));
            }
        });
    }

    pub(super) fn is_run(&self, id: TerminalId) -> bool {
        self.terminals.with(|terminals| {
            let held = terminals.held.get(&id);
            held.is_some_and(|held| held.run.is_some())
        })
    }

    /// A command ended in the terminal. The first after the project's was
    /// typed is that one: it is looked at once what it left behind. What the
    /// user has in front by then is not of it.
    pub(super) fn command_ended(&self, id: TerminalId, code: i32) {
        let shell = self.terminals.with(|terminals| {
            let held = terminals.held.get_mut(&id)?;
            let run = held.run.as_mut();
            let run = run.filter(|run| run.typed && run.code.is_none())?;
            run.code = Some(code);
            Some(held.shell.clone())
        });
        if let Some(shell) = shell {
            self.look_what_is_left(id, shell, None);
        }
    }

    /// Whether the shell of the terminal, which is quiet, waits for a line of
    /// the user's though the command was typed and did not end: it was none to
    /// the shell, or is not whole.
    pub(super) fn is_run_refused(&self, id: TerminalId) -> bool {
        self.terminals.with(|terminals| {
            let held = terminals.held.get(&id);
            held.is_some_and(|held| {
                let run = held.run.as_ref();
                let is_open = run.is_some_and(|run| run.answered && run.code.is_none());
                let screen = held.screen.borrow();
                let at_prompt = screen.has_prompted() && screen.takes_lines();
                is_open && !held.runs && at_prompt && !screen.is_in_command()
            })
        })
    }

    /// Looks what is left of the commands that ended.
    pub(super) fn look_at_runs(&self) {
        let left: Vec<_> = self.terminals.with(|terminals| {
            let held = terminals.held.iter();
            let left = held.filter_map(|(&id, held)| {
                let run = held.run.as_ref();
                let left = &run?.left;
                (!left.is_empty()).then(|| (id, held.shell.clone(), left.clone()))
            });
            left.collect()
        });
        for (id, shell, left) in left {
            self.look_what_is_left(id, shell, Some(left));
        }
    }

    /// Of the jobs there are, those the command left: at first all that came
    /// since it was typed and, looked at again, those of them that are there.
    fn look_what_is_left(&self, id: TerminalId, shell: Arc<dyn Shell>, left: Option<Vec<u32>>) {
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                let again = left.is_some();
                let look = move || match left {
                    Some(left) => shell.left_of(&left),
                    None => shell.jobs(false),
                };
                let jobs = blocking(look).await;
                let mut jobs = jobs.unwrap_or_default();
                let ended = store.terminals.with(|terminals| {
                    let run = terminals.held.get_mut(&id)?.run.as_mut()?;
                    jobs.retain(|job| {
                        if again {
                            run.left.contains(job)
                        } else {
                            !run.before.contains(job)
                        }
                    });
                    run.left = jobs;
                    Some((run.code?, !run.left.is_empty()))
                });
                if let Some((code, left)) = ended {
                    tell(store, TerminalMessage::RunEnded { id, code, left });
                }
            });
        });
    }

    /// The system tells of no process while the shell of a run is at a
    /// command of its own, such as a loop: the shell does. Windows tells of none
    /// at all.
    pub(super) fn see_command(&self, id: TerminalId, foreground: &mut Foreground) {
        let at_one = self.terminals.with(|terminals| {
            let held = terminals.held.get(&id);
            held.is_some_and(|held| {
                (held.run.is_some() || cfg!(windows)) && held.screen.borrow().is_in_command()
            })
        });
        if at_one && *foreground == Foreground::Shell {
            *foreground = Foreground::Program(None);
        }
    }
}
