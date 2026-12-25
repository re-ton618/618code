//! The terminals of the run button: a shell of the user's as in any other,
//! into which the project's command is typed as soon as it takes one.

use super::*;

/// How long a shell that wrote something has to be quiet to be thought ready,
/// where it does not show that it is, in looks this far apart.
const LOOKS_APART: Duration = Duration::from_millis(100);
const QUIET_LOOKS: usize = 5;
/// After as many the command is typed, whatever the shell does.
const MOST_LOOKS: usize = 50;

/// The command that goes into a terminal.
pub(super) struct Typing {
    /// None once it was typed.
    command: Option<String>,
    /// How often the shell wrote before that.
    wrote: usize,
}

impl Held {
    /// Types the command, if that waits and the shell shows that it is ready
    /// or is `thought` to be. Typed earlier, it would be on the screen twice,
    /// and what the shell's files start could read it.
    pub(super) fn type_command(&mut self, thought: bool) {
        let ready = thought || self.screen.borrow().takes_lines();
        let Some(run) = &mut self.run else {
            return;
        };
        run.wrote += 1;
        if ready && let Some(command) = run.command.take() {
            self.shell.write(format!("{command}\r").into_bytes());
        }
    }
}

impl Store {
    /// Starts a shell in the folder and has it run the project's command.
    pub(in crate::store) fn start_run(&self, id: TerminalId, folder: &str, command: &str) {
        let run = Typing {
            command: Some(command.to_owned()),
            wrote: 0,
        };
        if !self.open_terminal(id, folder, Some(run)) {
            // Nothing of it will end.
            tell(*self, TerminalMessage::Over(id));
            return;
        }
        let store = *self;
        spawn(async move {
            let (mut wrote, mut quiet) = (0, 0);
            for _ in 0..MOST_LOOKS {
                timer(LOOKS_APART).await;
                let now = store.terminals.with(|terminals| {
                    let run = terminals.held.get(&id)?.run.as_ref()?;
                    run.command.as_ref().map(|_| run.wrote)
                });
                let Some(now) = now else {
                    return;
                };
                quiet = if now == wrote { quiet + 1 } else { 0 };
                wrote = now;
                if wrote > 0 && quiet >= QUIET_LOOKS {
                    break;
                }
            }
            store.terminals.with(|terminals| {
                if let Some(held) = terminals.held.get_mut(&id) {
                    held.type_command(true);
                }
            });
        });
    }

    pub(super) fn is_run(&self, id: TerminalId) -> bool {
        self.terminals.with(|terminals| {
            let held = terminals.held.get(&id);
            held.is_some_and(|held| held.run.is_some())
        })
    }

    /// The system tells of no process while the shell of a run is at a
    /// command of its own, such as a loop: the shell does.
    pub(super) fn see_command(&self, id: TerminalId, foreground: &mut Foreground) {
        let at_one = self.terminals.with(|terminals| {
            let held = terminals.held.get(&id);
            held.is_some_and(|held| held.run.is_some() && held.screen.borrow().is_in_command())
        });
        if at_one && *foreground == Foreground::Shell {
            *foreground = Foreground::Program(None);
        }
    }
}
