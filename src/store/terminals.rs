//! The terminals, as the store has them: the shell of each and its screen,
//! which goes on while nothing shows it.
//!
//! What the shells write is taken in at most once a frame, for all of them
//! together and for no longer than a part of it: what is left waits, and the
//! program that wrote it does too ([`crate::terminals::Output`]).

mod run;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nsh_base::TerminalSize;
use nsh_core::element::desktop::{cancel_quit_request, on_app_quit, on_quit_request};
use nsh_core::prelude::*;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::{FRAME, Store};
use crate::format;
use crate::model::background::Message as BackgroundMessage;
use crate::model::keybinds::APPLE;
use crate::model::tabs::Kind;
use crate::model::terminals::{self, Message as TerminalMessage, TerminalId};
use crate::model::{Message, ThreadId, WindowId, select};
use crate::terminals::screen::Screen;
use crate::terminals::{Foreground, Output, Shell, Shells};

/// What a frame has for what the shells wrote, and how much of it is taken
/// at once, in bytes.
const BUDGET: Duration = Duration::from_millis(4);
const SLICE: usize = 16 * 1024;
/// The most of a title, or of a shell's last line, that is told.
const LONGEST_LINE: usize = 120;
/// What Ctrl+Q is to a program.
const CTRL_Q: &str = "\x11";

pub(super) struct Terminals {
    shells: Arc<dyn Shells>,
    held: HashMap<TerminalId, Held>,
    /// What was told to end and may not have yet.
    ending: Vec<Arc<dyn Shell>>,
    /// Told of a terminal that wrote something.
    heard: UnboundedSender<TerminalId>,
    /// How large the last one was laid out: the next will be too.
    size: TerminalSize,
    /// The thread whose composer had the keyboard as the window showed a
    /// terminal.
    wrote: HashMap<WindowId, ThreadId>,
}

/// A terminal whose shell is there.
struct Held {
    shell: Arc<dyn Shell>,
    output: Arc<Output>,
    screen: Rc<RefCell<Screen>>,
    /// It wrote since the last second, and since files were last looked at.
    writes: bool,
    unsettled: bool,
    /// Something ran in it as it was last looked at.
    runs: bool,
    /// The user typed into it.
    typed: bool,
    /// It is there for a project's command.
    run: Option<run::Run>,
}

impl Held {
    /// What is told as the shell is gone with this code. One that nobody
    /// asked to end did not work: its last line says why.
    fn farewell(&self, id: TerminalId, code: i32) -> (TerminalId, TerminalMessage) {
        if self.typed || code == 0 {
            return (id, TerminalMessage::Gone(id));
        }
        let name = self.shell.name();
        let last = self.screen.borrow().last_line();
        let why = match format::one_line(&last, LONGEST_LINE).as_str() {
            "" => format!("{name} ended with code {code}."),
            last => format!("{name} ended: {last}"),
        };
        (id, TerminalMessage::Failed(id, why.into()))
    }
}

/// How often each terminal was written to: what draws one follows it.
pub(super) type Written = Signal<BTreeMap<TerminalId, u64>>;

impl Terminals {
    pub(super) fn new(shells: Arc<dyn Shells>) -> (Self, UnboundedReceiver<TerminalId>) {
        let (heard, hears) = unbounded_channel();
        let terminals = Self {
            shells,
            held: HashMap::new(),
            ending: Vec::new(),
            heard,
            size: TerminalSize::default(),
            wrote: HashMap::new(),
        };
        (terminals, hears)
    }
}

fn tell(store: Store, message: TerminalMessage) {
    store.dispatch(Message::Terminals(message));
}

impl Store {
    /// Takes in what the shells write for as long as the app is there, and
    /// ends them with it.
    pub(super) fn run_terminals(&self, hears: UnboundedReceiver<TerminalId>) {
        let store = *self;
        spawn(store.hear_terminals(hears));
        on_app_quit(move || {
            store.end_all_terminals();
            std::future::ready(())
        });
        // The system's key to quit is one that programs know too: in front
        // of a terminal it is for them. A Mac has another.
        on_quit_request(move || {
            let shown = store.peek(|model| terminals::shown(model, model.windows.focused()?));
            match shown.filter(|_| !APPLE) {
                Some(id) => {
                    store.type_into(id, CTRL_Q);
                    cancel_quit_request();
                }
                None => store.dispatch(Message::Background(BackgroundMessage::Quitting(None))),
            }
        });
    }

    async fn hear_terminals(self, mut hears: UnboundedReceiver<TerminalId>) {
        let mut waiting = BTreeSet::new();
        loop {
            if waiting.is_empty() {
                let Some(first) = hears.recv().await else {
                    return;
                };
                waiting.insert(first);
            }
            while let Ok(more) = hears.try_recv() {
                waiting.insert(more);
            }
            waiting = self.take_in(&waiting);
            timer(FRAME).await;
        }
    }

    /// Takes in what these wrote, and returns those that have more. All
    /// have their turn, however much one of them writes.
    fn take_in(&self, from: &BTreeSet<TerminalId>) -> BTreeSet<TerminalId> {
        let began = Instant::now();
        let mut waiting = from.clone();
        // The last of each terminal's.
        let (mut ended, mut titles) = (BTreeMap::new(), BTreeMap::new());
        let mut gone = Vec::new();
        while !waiting.is_empty() && began.elapsed() < BUDGET {
            waiting.retain(|&id| {
                self.terminals.with(|terminals| {
                    let Some(held) = terminals.held.get_mut(&id) else {
                        return false;
                    };
                    let taken = held.output.take(SLICE);
                    held.writes = true;
                    if let Some(run) = &mut held.run {
                        run.note_output();
                    }
                    let told = held.screen.borrow_mut().feed(&taken.bytes);
                    if !told.reply.is_empty() {
                        held.shell.write(told.reply);
                    }
                    titles.extend(told.title.map(|title| (id, title)));
                    ended.extend(told.ended.map(|code| (id, code)));
                    if let Some(code) = taken.gone.filter(|_| !taken.more) {
                        gone.push(held.farewell(id, code));
                    }
                    taken.more
                })
            });
        }
        self.written.update(|written| {
            for &id in from {
                if self
                    .terminals
                    .with(|terminals| terminals.held.contains_key(&id))
                {
                    *written.entry(id).or_default() += 1;
                }
            }
        });
        for (id, code) in ended {
            tell(*self, TerminalMessage::CommandEnded(id, code));
            self.command_ended(id, code);
        }
        for &id in from {
            self.type_run_if_ready(id, false);
        }
        for (id, title) in titles {
            let title = format::one_line(&title, LONGEST_LINE);
            tell(*self, TerminalMessage::Titled(id, title.into()));
        }
        for (id, message) in gone {
            if self.is_run(id) {
                // The button says that it is over, so that has to be so.
                self.owner.run(|| self.end_terminal(id));
            } else {
                self.forget_terminal(id);
            }
            tell(*self, message);
        }
        waiting
    }

    pub(super) fn start_terminal(&self, id: TerminalId, folder: &str) {
        self.open_terminal(id, folder, None);
    }

    /// Starts a shell, and tells so; whether it is there.
    fn open_terminal(&self, id: TerminalId, folder: &str, run: Option<run::Run>) -> bool {
        let started = self.terminals.with(|terminals| {
            let heard = terminals.heard.clone();
            let output = Output::new(move || {
                // The app that hears it may be gone.
                let _ = heard.send(id);
            });
            let size = terminals.size;
            let shell = terminals
                .shells
                .start(folder, size, output.clone(), run.is_some())?;
            let name = shell.name().to_owned();
            let held = Held {
                shell,
                output,
                screen: Screen::new(size),
                writes: false,
                unsettled: false,
                runs: false,
                typed: false,
                run,
            };
            terminals.held.insert(id, held);
            Ok::<_, String>(name)
        });
        let is_there = started.is_ok();
        tell(
            *self,
            match started {
                Ok(name) => TerminalMessage::Started(id, name.into()),
                Err(why) => TerminalMessage::Failed(id, why.into()),
            },
        );
        is_there
    }

    /// Ends all that runs in the terminal, which is not there any more.
    pub(super) fn end_terminal(&self, id: TerminalId) {
        let Some(shell) = self.forget_terminal(id) else {
            return;
        };
        self.terminals
            .with(|terminals| terminals.ending.push(shell.clone()));
        let store = *self;
        spawn(async move {
            let ends = shell.clone();
            let _ = blocking(move || ends.end()).await;
            store.terminals.with(|terminals| {
                terminals.ending.retain(|of| !Arc::ptr_eq(of, &shell));
            });
            tell(store, TerminalMessage::Over(id));
        });
    }

    fn forget_terminal(&self, id: TerminalId) -> Option<Arc<dyn Shell>> {
        let held = self
            .terminals
            .with(|terminals| terminals.held.remove(&id))?;
        self.written.update(|written| {
            written.remove(&id);
        });
        held.output.close();
        Some(held.shell)
    }

    /// The app ends, and waits for them: nobody could end them later.
    fn end_all_terminals(&self) {
        let (held, ending) = self.terminals.with(|terminals| {
            let held = std::mem::take(&mut terminals.held);
            (held, std::mem::take(&mut terminals.ending))
        });
        let shells = held.into_values().map(|held| {
            held.output.close();
            held.shell
        });
        let ends = shells
            .chain(ending)
            .map(|shell| std::thread::spawn(move || shell.end()));
        for end in ends.collect::<Vec<_>>() {
            drop(end.join());
        }
    }

    /// Once a second: what runs in each, and which came to rest. Behind a
    /// shell that says nothing, nothing begins.
    pub(super) fn look_at_terminals(&self) {
        self.look_at_runs();
        let (mut shells, mut settled) = (Vec::new(), Vec::new());
        self.terminals.with(|terminals| {
            for (&id, held) in &mut terminals.held {
                let behind = held.writes || held.runs;
                shells.push((id, held.shell.clone(), behind));
                if std::mem::take(&mut held.writes) {
                    held.unsettled = true;
                } else if std::mem::take(&mut held.unsettled) {
                    settled.push(id);
                }
            }
        });
        if shells.is_empty() {
            return;
        }
        // One that gets its command now does not rest.
        settled.retain(|&id| !self.type_run_if_ready(id, true));
        let store = *self;
        spawn(async move {
            let look = move || -> Vec<_> {
                let all = shells.iter();
                all.filter_map(|(id, shell, behind)| Some((*id, shell.foreground(*behind)?)))
                    .collect()
            };
            if let Ok(looked) = blocking(look).await {
                let mut looked = looked;
                for (id, foreground) in &mut looked {
                    store.see_command(*id, foreground);
                    store.runs_now(*id, foreground);
                }
                tell(store, TerminalMessage::Looked(looked));
            }
            for id in settled {
                if store.is_run_refused(id) {
                    tell(store, TerminalMessage::RunRefused(id));
                }
                tell(store, TerminalMessage::Settled(id));
            }
        });
    }

    fn runs_now(&self, id: TerminalId, foreground: &Foreground) {
        self.terminals.with(|terminals| {
            if let Some(held) = terminals.held.get_mut(&id) {
                held.runs = *foreground != Foreground::Shell;
            }
        });
    }

    /// Looks what runs in the terminal, which is to end.
    pub(super) fn look_before_end(&self, id: TerminalId) {
        let shell = self
            .terminals
            .with(|terminals| terminals.held.get(&id).map(|held| held.shell.clone()));
        let Some(shell) = shell else {
            return;
        };
        let store = *self;
        spawn(async move {
            let looked = blocking(move || shell.foreground(true)).await;
            let mut foreground = looked.ok().flatten().unwrap_or_default();
            store.see_command(id, &mut foreground);
            store.runs_now(id, &foreground);
            tell(store, TerminalMessage::LookedToEnd(id, foreground));
        });
    }

    // For what shows one.

    /// The terminal's screen, while it is there.
    pub(crate) fn screen(&self, id: TerminalId) -> Option<Rc<RefCell<Screen>>> {
        self.terminals
            .with(|terminals| Some(terminals.held.get(&id)?.screen.clone()))
    }

    /// Changes as something was written to the terminal's screen.
    pub(crate) fn written(&self, id: TerminalId) -> Memo<Option<u64>> {
        let written = self.written;
        computed(move || written.with(|written| written.get(&id).copied()))
    }

    /// Gives the terminal what the user typed.
    pub(crate) fn type_into(&self, id: TerminalId, typed: &str) {
        self.terminals.with(|terminals| {
            if let Some(held) = terminals.held.get_mut(&id) {
                held.typed = true;
                held.shell.write(typed.as_bytes().to_vec());
            }
        });
    }

    /// The terminal is laid out as large as this.
    pub(crate) fn resize_terminal(&self, id: TerminalId, size: TerminalSize) {
        self.terminals.with(|terminals| {
            terminals.size = size;
            if let Some(held) = terminals.held.get(&id) {
                held.shell.resize(size);
            }
        });
    }

    // The keyboard, which a terminal has while it is shown.

    /// The window shows a terminal from now on.
    pub(super) fn enter_terminal(&self, window: WindowId) {
        let focused = self.peek(|model| select::focused(model, window));
        let wrote = focused
            .and_then(Kind::thread)
            .filter(|&thread| self.composer(thread).written.get_untracked());
        self.terminals.with(|terminals| {
            terminals.wrote.remove(&window);
            terminals.wrote.extend(wrote.map(|thread| (window, thread)));
        });
    }

    /// It shows none any more: the keyboard goes back to where it was.
    pub(super) fn leave_terminal(&self, window: WindowId) {
        let wrote = self
            .terminals
            .with(|terminals| terminals.wrote.remove(&window));
        let Some(kind) = self.peek(|model| select::focused(model, window)) else {
            return;
        };
        match wrote.filter(|&thread| kind == Kind::Thread(thread)) {
            Some(thread) => self.focus_composer(thread),
            None => self.focus_pane(window, kind),
        }
    }
}
