//! The agents behind the boundary to them ([`crate::agent`]): which there are,
//! what each can do, and who a thread's orders go to.
//!
//! An agent is a module of its own, as [`crate::omp`] and [`crate::pi`] are,
//! which runs a process a thread and speaks its protocol. One more is a
//! variant of [`Agent`], such a module with its [`Facts`], and an arm in the
//! matches here. Nothing about a thread names one anywhere else.
//!
//! What the app does itself is no thread's: speech, Capri and the usage limits
//! are asked of [`Agent::OF_THE_APP`], and the store talks to the modules of
//! [`crate::omp`] that are for those.
//!
//! What a thread is told goes to the agent it was last set up with
//! ([`TurnSetup`]). The model sees to it that this stays the same once an
//! agent has the conversation, and that one is told to leave
//! ([`Command::Leave`]) before a thread goes to another.
//!
//! What was said in a thread before is read from the file its agent keeps, where
//! no process runs for it yet ([`crate::kept`]): one that is started for it takes
//! half a second to be there. It is asked where the file does not do. A thread
//! that is only looked at so has none, and gets one with the first letter that
//! is typed to it ([`Command::Ready`]), or with whatever else needs one.

mod kept;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::agent::{
    Ability, Agent, Command, Event, Millis, Order, Permission, Refused, Report, SideOrder, Slashes,
    ThreadId, Trust, TurnSetup, Untold,
};
use crate::kept::Mark;
use crate::model::catalog::Catalog;
use crate::model::skills::{Ask, Told};
use crate::omp::process::{self, Frame, Installed, Programs};
/// How a message with files is told, by all of them.
pub(crate) use crate::omp::process::{AN_IMAGE, with_files};
use crate::omp::{self, Omp};
use crate::pi::{self, Pi};
use kept::{Reading, Why};

/// What is so of an agent whatever it runs.
pub(crate) struct Facts {
    /// As it is written.
    pub(crate) name: &'static str,
    pub(crate) abilities: &'static [Ability],
    /// Those a thread can be given, one at least.
    pub(crate) permissions: &'static [Permission],
    /// Why those are not all there are; empty where they are.
    pub(crate) no_others: &'static str,
    pub(crate) refused: Refused,
}

impl Agent {
    const fn facts(self) -> &'static Facts {
        match self {
            Self::Omp => &omp::FACTS,
            Self::Pi => &pi::FACTS,
        }
    }

    pub(crate) const fn name(self) -> &'static str {
        self.facts().name
    }

    pub(crate) fn can(self, what: Ability) -> bool {
        self.facts().abilities.contains(&what)
    }

    pub(crate) const fn permissions(self) -> &'static [Permission] {
        self.facts().permissions
    }

    /// Why it can be given no other permission, for the user; none where
    /// there is a choice.
    pub(crate) fn why_no_others(self) -> Option<&'static str> {
        Some(self.facts().no_others).filter(|why| !why.is_empty())
    }

    /// Why nothing keeps what it costs, for the user; none where a limit does.
    pub(crate) fn why_no_limit(self) -> Option<String> {
        let can = self.can(Ability::SpendingLimit);
        (!can).then(|| format!("{} has no limit for what a thread may cost.", self.name()))
    }

    /// The commands of its own that are never to be sent to it.
    pub(crate) const fn refused(self) -> Refused {
        self.facts().refused
    }
}

/// How the program of each agent is reached.
#[derive(Clone)]
pub(crate) struct Reached {
    pub(crate) omp: Arc<dyn Programs>,
    pub(crate) pi: Arc<dyn Programs>,
}

impl Reached {
    /// The ones on this computer.
    pub(crate) fn installed() -> Self {
        Self {
            omp: Arc::new(Installed(&omp::process::PROGRAM)),
            pi: Arc::new(Installed(&pi::PROGRAM)),
        }
    }

    pub(crate) fn of(&self, agent: Agent) -> &Arc<dyn Programs> {
        match agent {
            Agent::Omp => &self.omp,
            Agent::Pi => &self.pi,
        }
    }

    /// All that `agent` offers. It waits for the answers.
    pub(crate) fn catalog(&self, agent: Agent) -> Result<Catalog, String> {
        let program = &**self.of(agent);
        let mut catalog = match agent {
            Agent::Omp => omp::offers::catalog(program)?,
            Agent::Pi => pi::offers::catalog(program)?,
        };
        catalog.program = program.path().unwrap_or_default().into();
        Ok(catalog)
    }

    /// Has `agent` do what is asked of its skills and MCP servers, in `folder`
    /// or, without one, for all. It waits for the answer.
    pub(crate) fn skills(
        &self,
        agent: Agent,
        folder: Option<&str>,
        ask: &Ask,
    ) -> Result<Told, String> {
        let program = &**self.of(agent);
        match agent {
            Agent::Omp => omp::skills::ask(program, folder, ask),
            Agent::Pi => Err(format!("{} manages its skills itself.", agent.name())),
        }
    }

    /// What can be typed after a slash to `agent` in `folder`. It waits for
    /// the answer.
    pub(crate) fn commands(
        &self,
        agent: Agent,
        folder: &str,
        trust: Option<&Trust>,
    ) -> Result<Slashes, Untold> {
        let program = &**self.of(agent);
        match agent {
            Agent::Omp => omp::commands::ask(program, folder, trust),
            Agent::Pi => pi::commands::ask(program, folder).map_err(Untold::Failed),
        }
    }
}

/// Something the process of a thread said, and whose it is.
#[derive(Debug)]
pub(crate) struct Heard {
    pub(crate) agent: Agent,
    pub(crate) thread: ThreadId,
    /// The number of the process: an earlier one of the thread has nothing
    /// more to say.
    pub(crate) run: u32,
    pub(crate) frame: Frame,
}

/// Numbers that an agent gives once: of processes, calls, requests and
/// prompts.
#[derive(Default)]
pub(crate) struct Numbers(u32);

impl Numbers {
    pub(crate) fn next(&mut self) -> u32 {
        self.0 += 1;
        self.0
    }
}

/// The threads' agents.
pub(crate) struct Agents {
    omp: Omp,
    pi: Pi,
    /// What the agent of a thread was last asked with, who it is among that.
    threads: BTreeMap<ThreadId, TurnSetup>,
    reached: Reached,
    heard: UnboundedSender<Heard>,
    /// The threads whose file is being read.
    reading: BTreeMap<ThreadId, Reading>,
    /// What the file was as all was told, of those that nothing runs for since.
    marks: BTreeMap<ThreadId, Mark>,
    /// Whose files do not answer: one is still being read.
    hangs: BTreeMap<Agent, Arc<AtomicBool>>,
}

impl Agents {
    /// What the processes say goes to whoever gives it to [`Agents::take`].
    /// `epoch` is when the app started, in milliseconds of the system's clock.
    pub(crate) fn new(reached: &Reached, heard: &UnboundedSender<Heard>, epoch: Millis) -> Self {
        Self {
            omp: Omp::new(reached.omp.clone(), heard.clone(), epoch),
            pi: Pi::new(reached.pi.clone(), heard.clone(), epoch),
            threads: BTreeMap::new(),
            reached: reached.clone(),
            heard: heard.clone(),
            reading: BTreeMap::new(),
            marks: BTreeMap::new(),
            hangs: BTreeMap::new(),
        }
    }

    /// The system's clock was set anew: the app started at `epoch` by it.
    pub(crate) fn clock_set(&mut self, epoch: Millis) {
        self.omp.clock_set(epoch);
        self.pi.clock_set(epoch);
    }

    /// Takes a command for the agent of a thread. What that has to say of it
    /// at once is added to `reports`.
    pub(crate) fn order(&mut self, now: Millis, order: Order, reports: &mut Vec<Report>) {
        let thread = order.thread;
        if let Command::Remember(setup)
        | Command::Ready(setup)
        | Command::TellContext(setup)
        | Command::Side(SideOrder::Remember(setup) | SideOrder::Ask { setup, .. })
        | Command::Prompt { setup, .. } = &order.command
        {
            self.threads.insert(thread, setup.clone());
        }
        let agent = self.threads.get(&thread).map(|setup| setup.agent);
        match &order.command {
            Command::Remember(setup)
                if setup.session.is_some() && !self.runs(thread, setup.agent) =>
            {
                return self.read(thread, setup.clone(), Why::Shown);
            }
            Command::Ready(setup) => {
                let mark = self.begins(thread);
                let is_read = self.reading.contains_key(&thread);
                let runs = is_read || self.runs(thread, setup.agent);
                if setup.session.is_some() && (mark.is_some() || !runs) {
                    return self.read(thread, setup.clone(), Why::Readied(mark));
                }
                reports.push(Report {
                    thread,
                    at: now,
                    event: Event::Abreast,
                });
            }
            // It is told what comes of it.
            Command::Prompt { .. } => drop(self.begins(thread)),
            Command::Leave => {
                self.reading.remove(&thread);
                self.marks.remove(&thread);
                self.threads.remove(&thread);
            }
            // One that is asked after all is asked with what was chosen meanwhile.
            Command::Permit(setup) => {
                if let Some(reading) = self.reading.get_mut(&thread) {
                    reading.setup.clone_from(setup);
                }
            }
            Command::Trust(trust) => {
                if let Some(reading) = self.reading.get_mut(&thread) {
                    reading.setup.trust = Some(trust.clone());
                }
            }
            _ => {}
        }
        match agent {
            Some(agent) => {
                let is_ready = matches!(order.command, Command::Ready(_));
                self.ask(agent, now, order, reports);
                if is_ready {
                    self.may_rest(thread);
                }
            }
            // One that was told nothing yet has nothing to stop or to leave,
            // nor a turn that could take a message.
            None => {
                if let Command::Steer { message, .. } = order.command {
                    reports.push(Report {
                        thread,
                        at: now,
                        event: Event::NotSteered(message),
                    });
                }
            }
        }
    }

    /// Takes in what the processes said, beginning with `first`, in the order
    /// it came: all that waits in `hears`, or as much as is done `within` that
    /// time.
    pub(crate) fn hear(
        &mut self,
        now: Millis,
        first: Heard,
        hears: &mut UnboundedReceiver<Heard>,
        within: Duration,
        reports: &mut Vec<Report>,
    ) {
        let began = nsh_core::time::now();
        self.take(now, first, reports);
        while !hears.is_empty()
            && nsh_core::time::now() - began < within
            && let Ok(more) = hears.try_recv()
        {
            self.take(now, more, reports);
        }
    }

    fn ask(&mut self, agent: Agent, now: Millis, order: Order, reports: &mut Vec<Report>) {
        match agent {
            Agent::Omp => self.omp.order(now, order, reports),
            Agent::Pi => self.pi.order(now, order, reports),
        }
    }

    /// Whether the thread has a process, or one is about to begin.
    fn runs(&self, thread: ThreadId, agent: Agent) -> bool {
        match agent {
            Agent::Omp => self.omp.runs(thread),
            Agent::Pi => self.pi.runs(thread),
        }
    }

    /// Takes in what a process said, and adds what that is to `reports`.
    pub(crate) fn take(&mut self, now: Millis, heard: Heard, reports: &mut Vec<Report>) {
        let Heard { agent, thread, .. } = heard;
        let heard = match heard.frame {
            Frame::Said(said) if kept::is_read(&said) => {
                self.take_read(now, thread, &said, reports);
                return process::let_go(said);
            }
            frame => Heard { frame, ..heard },
        };
        let ran = matches!(heard.frame, Frame::Gone(_)) || self.runs(thread, agent);
        let before = reports.len();
        match agent {
            Agent::Omp => self.omp.take(now, heard, reports),
            Agent::Pi => self.pi.take(now, heard, reports),
        }
        for report in &reports[before..] {
            if let Event::SessionNamed(session) = &report.event
                && let Some(setup) = self.threads.get_mut(&thread)
            {
                setup.session = Some(session.clone());
            }
        }
        if ran {
            self.may_rest(thread);
        }
    }

    /// The app ends, and the processes with it, once this was told them.
    pub(crate) fn quits(&self) {
        self.pi.quits();
    }

    /// Lets go of what rested for long enough. To be called now and then.
    pub(crate) fn tidy(&mut self, now: Millis, reports: &mut Vec<Report>) {
        self.omp.tidy(now, reports);
        self.pi.tidy(now, reports);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tokio::sync::mpsc::unbounded_channel;

    use super::*;
    use crate::agent::{Effort, Limits};
    use crate::testing::Fake;

    fn prompt(agent: Agent) -> Command {
        Command::Prompt {
            text: "Go".into(),
            files: Vec::new(),
            setup: TurnSetup {
                agent,
                folder: "/home/me/app".into(),
                session: None,
                model: "acme/one".into(),
                effort: Effort::High,
                permission: Permission::Full,
                limits: Limits::default(),
                trust: None,
            },
        }
    }

    #[test]
    fn a_threads_orders_go_to_the_agent_it_was_last_set_up_with() {
        let (omp, pi) = (Arc::new(Fake::default()), Arc::new(Fake::default()));
        let reached = Reached {
            omp: omp.clone(),
            pi: pi.clone(),
        };
        let (heard, _hears) = unbounded_channel();
        let mut agents = Agents::new(&reached, &heard, 0);
        let mut order = |command| {
            let thread = ThreadId(1);
            agents.order(0, Order { thread, command }, &mut Vec::new());
        };
        order(Command::Stop);
        order(prompt(Agent::Pi));
        assert_eq!((omp.started(), pi.started()), (0, 1));
        assert!(!pi.ended(0));
        // Nothing keeps it there yet: another may take it.
        order(Command::Leave);
        order(prompt(Agent::Omp));
        assert_eq!((omp.started(), pi.started()), (1, 1));
        assert!(pi.ended(0));
        order(Command::Leave);
        assert!(omp.ended(0));
    }

    /// However much waits, what was taken in so far can be shown.
    #[test]
    fn what_waits_is_taken_in_by_parts_and_all_of_it_in_its_order() {
        let fake = Arc::new(Fake::default());
        let reached = Reached {
            omp: fake.clone(),
            pi: Arc::new(Fake::default()),
        };
        let (heard, mut hears) = unbounded_channel();
        let mut agents = Agents::new(&reached, &heard, 0);
        for thread in [ThreadId(1), ThreadId(2)] {
            let command = prompt(Agent::Omp);
            agents.order(0, Order { thread, command }, &mut Vec::new());
            fake.is_ready("acme/one");
        }
        let mut hear = |within| {
            let mut reports = Vec::new();
            let first = hears.try_recv().ok()?;
            agents.hear(0, first, &mut hears, within, &mut reports);
            Some(reports)
        };
        let whole = Duration::from_secs(60);
        hear(whole);
        let says = |line: usize| {
            let event = json!({ "type": "text_delta", "delta": line.to_string() });
            let said = json!({ "type": "message_update", "assistantMessageEvent": event });
            fake.says_from(line % 2, said);
        };
        let told = |reports: Vec<Report>| {
            let line = |of: Report| match of.event {
                Event::TextChunk(line) => (of.thread.0, line.parse::<usize>().unwrap()),
                other => panic!("nothing else was said: {other:?}"),
            };
            reports.into_iter().map(line).collect::<Vec<_>>()
        };
        let sent = |line: usize| (line as u32 % 2 + 1, line);

        (0..6).for_each(says);
        for line in 0..6 {
            assert_eq!(told(hear(Duration::ZERO).unwrap()), [sent(line)]);
        }
        (6..12).for_each(says);
        let rest: Vec<_> = (6..12).map(sent).collect();
        assert_eq!(told(hear(whole).unwrap()), rest);
        assert!(hear(whole).is_none());
    }

    #[test]
    fn what_an_agent_can_be_given_is_explained_where_it_is_no_choice() {
        for agent in Agent::ALL {
            let all = agent.permissions().len() == Permission::ALL.len();
            assert_eq!(agent.why_no_others().is_none(), all, "{agent:?}");
        }
        assert!(Agent::Omp.can(Ability::Subagents) && !Agent::Pi.can(Ability::Subagents));
    }
}
