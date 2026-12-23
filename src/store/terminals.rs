//! The terminals, as the store has them: the shell of each and its screen,
//! which goes on while nothing shows it.
//!
//! What the shells write is taken in at most once a frame, for all of them
//! together and for no longer than a part of it: what is left waits, and the
//! program that wrote it does too ([`crate::terminals::Output`]).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nsh_base::TerminalSize;
use nsh_core::element::desktop::on_app_quit;
use nsh_core::prelude::*;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::{FRAME, Store};
use crate::model::tabs::Kind;
use crate::model::terminals::{Message as TerminalMessage, TerminalId};
use crate::model::{Message, ThreadId, WindowId, select};
use crate::terminals::screen::{Screen, Told};
use crate::terminals::{Output, Shell, Shells};

/// What a frame has for what the shells wrote, and how much of it is taken
/// at once, in bytes.
const BUDGET: Duration = Duration::from_millis(4);
const SLICE: usize = 16 * 1024;

pub(super) struct Terminals {
    shells: Arc<dyn Shells>,
    held: HashMap<TerminalId, Held>,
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
}

/// How often each terminal was written to: what draws one follows it.
pub(super) type Written = Signal<BTreeMap<TerminalId, u64>>;

impl Terminals {
    pub(super) fn new(shells: Arc<dyn Shells>) -> (Self, UnboundedReceiver<TerminalId>) {
        let (heard, hears) = unbounded_channel();
        let terminals = Self {
            shells,
            held: HashMap::new(),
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
        let mut told = Vec::new();
        while !waiting.is_empty() && began.elapsed() < BUDGET {
            waiting.retain(|&id| {
                self.terminals.with(|terminals| {
                    let Some(held) = terminals.held.get_mut(&id) else {
                        return false;
                    };
                    let taken = held.output.take(SLICE);
                    held.writes = true;
                    let news = held.screen.borrow_mut().feed(&taken.bytes);
                    for news in news {
                        match news {
                            Told::Reply(bytes) => held.shell.write(bytes),
                            Told::Title(title) => {
                                told.push(TerminalMessage::Titled(id, title.into()));
                            }
                            Told::Ended(code) => told.push(TerminalMessage::CommandEnded(id, code)),
                        }
                    }
                    if taken.gone && !taken.more {
                        told.push(TerminalMessage::Gone(id));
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
        for message in told {
            if let TerminalMessage::Gone(id) = message {
                self.forget_terminal(id);
            }
            tell(*self, message);
        }
        waiting
    }

    pub(super) fn start_terminal(&self, id: TerminalId, folder: &str) {
        let started = self.terminals.with(|terminals| {
            let heard = terminals.heard.clone();
            let output = Output::new(move || {
                // The app that hears it may be gone.
                let _ = heard.send(id);
            });
            let size = terminals.size;
            let shell = terminals.shells.start(folder, size, output.clone())?;
            let name = shell.name().to_owned();
            let held = Held {
                shell,
                output,
                screen: Screen::new(size),
                writes: false,
                unsettled: false,
            };
            terminals.held.insert(id, held);
            Ok::<_, String>(name)
        });
        tell(
            *self,
            match started {
                Ok(name) => TerminalMessage::Started(id, name.into()),
                Err(why) => TerminalMessage::Failed(id, why.into()),
            },
        );
    }

    /// Ends all that runs in the terminal, which is not there any more.
    pub(super) fn end_terminal(&self, id: TerminalId) {
        if let Some(held) = self.forget_terminal(id) {
            drop(blocking(move || held.end()));
        }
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
        let held = self
            .terminals
            .with(|terminals| std::mem::take(&mut terminals.held));
        let ends = held.into_values().map(|held| {
            held.output.close();
            std::thread::spawn(move || held.shell.end())
        });
        for end in ends.collect::<Vec<_>>() {
            drop(end.join());
        }
    }

    /// Once a second: what each has in front, and which came to rest.
    pub(super) fn look_at_terminals(&self) {
        let (mut shells, mut settled) = (Vec::new(), Vec::new());
        self.terminals.with(|terminals| {
            for (&id, held) in &mut terminals.held {
                shells.push((id, held.shell.clone()));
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
        let store = *self;
        spawn(async move {
            let look = move || {
                let all = shells.iter();
                all.map(|(id, shell)| (*id, shell.foreground())).collect()
            };
            if let Ok(looked) = blocking(look).await {
                tell(store, TerminalMessage::Looked(looked));
            }
            for id in settled {
                tell(store, TerminalMessage::Settled(id));
            }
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
            if let Some(held) = terminals.held.get(&id) {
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
