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
//! half a second to be there. It is asked where the file does not do.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::agent::{
    Ability, Agent, Command, Event, Millis, Order, Permission, Refused, Report, SideOrder, Slashes,
    ThreadId, Trust, TurnSetup, Untold,
};
use crate::kept;
use crate::model::catalog::Catalog;
use crate::model::skills::{Ask, Told};
use crate::omp::process::{self, Frame, Installed, Programs};
/// How a message with files is told, by all of them.
pub(crate) use crate::omp::process::{AN_IMAGE, with_files};
use crate::omp::{self, Omp};
use crate::pi::{self, Pi};
use crate::search::Keeper;

/// What was read of the file of a session, as if a process said so: it comes the
/// way that takes.
const KEPT: &str = "618code_kept";
/// How long a file may take, on a slow disk or a network that does not answer,
/// before the agent is asked instead.
const PATIENCE: Duration = Duration::from_secs(3);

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

    /// What `agent`, in `folder`, would answer if it were asked for all that is
    /// kept of the `session`. It reads that from the file; none where only the
    /// agent can tell.
    fn kept(&self, agent: Agent, session: &str, folder: &str) -> Option<Value> {
        let sessions = self.of(agent).sessions();
        let (files, format) = match agent {
            Agent::Omp => (
                omp::sessions::within(sessions).files(),
                &omp::sessions::FORMAT,
            ),
            Agent::Pi => (
                pi::sessions::within(sessions).files(),
                &pi::sessions::FORMAT,
            ),
        };
        let kept = kept::read(&files, format, session, folder);
        kept.inspect_err(|why| {
            log::info!("618code: {} is asked for a past: {why}", agent.name());
        })
        .ok()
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
    /// Who the orders of a thread go to.
    threads: BTreeMap<ThreadId, Agent>,
    reached: Reached,
    heard: UnboundedSender<Heard>,
    /// The threads whose past is being read from a file, and what their agent is
    /// asked with if that does not do.
    reading: BTreeMap<ThreadId, TurnSetup>,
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
        if let Command::Remember(TurnSetup { agent, .. })
        | Command::TellContext(TurnSetup { agent, .. })
        | Command::Side(SideOrder::Remember(TurnSetup { agent, .. }))
        | Command::Side(SideOrder::Ask {
            setup: TurnSetup { agent, .. },
            ..
        })
        | Command::Prompt {
            setup: TurnSetup { agent, .. },
            ..
        } = order.command
        {
            self.threads.insert(thread, agent);
        }
        // One that is asked after all is asked with what was chosen meanwhile.
        let reading = self.reading.get_mut(&thread);
        match (&order.command, reading) {
            (Command::Permit(setup), Some(reading)) => reading.clone_from(setup),
            (Command::Trust(trust), Some(reading)) => reading.trust = Some(trust.clone()),
            _ => {}
        }
        let agent = match order.command {
            Command::Leave => {
                self.reading.remove(&thread);
                self.threads.remove(&thread)
            }
            _ => self.threads.get(&thread).copied(),
        };
        if let Command::Remember(setup) = &order.command
            && let Some(session) = &setup.session
            && !self.runs(thread, setup.agent)
        {
            self.read(thread, session.to_string(), setup);
            // It is there for what comes next.
            return match setup.agent {
                Agent::Omp => self.omp.looked_at(now, thread, setup),
                Agent::Pi => self.pi.looked_at(now, thread, setup),
            };
        }
        match agent {
            Some(agent) => self.ask(agent, now, order, reports),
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

    /// Reads what is kept of the `session` of a thread, on a thread of its own.
    fn read(&mut self, thread: ThreadId, session: String, setup: &TurnSetup) {
        self.reading.insert(thread, setup.clone());
        let (agent, folder) = (setup.agent, setup.folder.to_string());
        let heard = self.heard.clone();
        let tell = move |kept: Option<Value>| {
            let mut said = json!({ "type": KEPT });
            if let Some(kept) = kept {
                said["data"] = kept;
            }
            // Nobody listens any more as the app closes.
            let _ = heard.send(Heard {
                agent,
                thread,
                run: 0,
                frame: Frame::Said(said),
            });
        };
        let hangs = self.hangs.entry(agent).or_default().clone();
        // Another would only hang beside it.
        if hangs.load(Ordering::Relaxed) {
            return tell(None);
        }
        let (says, said) = channel();
        let (reached, over) = (self.reached.clone(), hangs.clone());
        thread::spawn(move || {
            let _ = says.send(reached.kept(agent, &session, &folder));
            over.store(false, Ordering::Relaxed);
        });
        thread::spawn(move || {
            tell(said.recv_timeout(PATIENCE).unwrap_or_else(|_| {
                hangs.store(true, Ordering::Relaxed);
                // It may be there just now.
                let late = said
                    .try_recv()
                    .inspect(|_| hangs.store(false, Ordering::Relaxed));
                late.unwrap_or_default()
            }));
        });
    }

    /// Tells of the past that was read, or asks the agent for it.
    fn take_kept(
        &mut self,
        now: Millis,
        thread: ThreadId,
        kept: &Value,
        reports: &mut Vec<Report>,
    ) {
        // It may have left meanwhile.
        let Some(setup) = self.reading.remove(&thread) else {
            return;
        };
        let agent = setup.agent;
        if kept.is_null() {
            let command = Command::Remember(setup);
            return self.ask(agent, now, Order { thread, command }, reports);
        }
        let past = match agent {
            Agent::Omp => self.omp.past(kept, &setup.folder),
            Agent::Pi => self.pi.past(kept, &setup.folder),
        };
        reports.push(Report {
            thread,
            at: now,
            event: Event::Remembered(Ok(past)),
        });
    }

    /// Takes in what a process said, and adds what that is to `reports`.
    pub(crate) fn take(&mut self, now: Millis, heard: Heard, reports: &mut Vec<Report>) {
        let heard = match heard.frame {
            Frame::Said(said) if said["type"] == KEPT => {
                self.take_kept(now, heard.thread, &said["data"], reports);
                return process::let_go(said);
            }
            frame => Heard { frame, ..heard },
        };
        match heard.agent {
            Agent::Omp => self.omp.take(now, heard, reports),
            Agent::Pi => self.pi.take(now, heard, reports),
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
    use tokio::sync::mpsc::unbounded_channel;

    use super::*;
    use crate::agent::{Effort, Limits, Past};
    use crate::omp::process::Line;
    use crate::testing::{Fake, Folder};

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

    /// The one thread of an app, whose agent keeps this in a file, if anything.
    struct Bench {
        omp: Arc<Fake>,
        agents: Agents,
        hears: UnboundedReceiver<Heard>,
        folder: Option<Folder>,
    }

    impl Bench {
        fn new(name: &str, kept: Option<&str>) -> Self {
            let folder = kept.map(|kept| {
                let answer = json!({ "entries": [{
                    "type": "message", "id": "a", "parentId": null,
                    "message": { "role": "user", "timestamp": 5, "content": kept },
                }] });
                let text = kept::file_of(&answer, "s", "/home/me/app");
                Folder::new(name, &[("-app/2026_s.jsonl", &text)])
            });
            let omp = Arc::new(Fake::default());
            if let Some(folder) = &folder {
                *omp.sessions.lock().unwrap() = folder.to_path_buf();
            }
            let reached = Reached {
                omp: omp.clone(),
                pi: Arc::new(Fake::default()),
            };
            let (heard, hears) = unbounded_channel();
            Self {
                agents: Agents::new(&reached, &heard, 0),
                omp,
                hears,
                folder,
            }
        }

        fn order(&mut self, command: Command) -> Vec<Event> {
            let mut reports = Vec::new();
            let thread = ThreadId(1);
            self.agents
                .order(0, Order { thread, command }, &mut reports);
            reports.into_iter().map(|report| report.event).collect()
        }

        /// What comes of the next thing that is heard.
        fn hears(&mut self) -> Vec<Event> {
            let mut reports = Vec::new();
            let heard = self.hears.blocking_recv().unwrap();
            self.agents.take(0, heard, &mut reports);
            reports.into_iter().map(|report| report.event).collect()
        }

        fn is_ready(&mut self) -> Vec<Line> {
            self.omp.is_ready("acme/one");
            self.hears();
            self.omp.told()
        }
    }

    fn in_folder(folder: &'static str) -> TurnSetup {
        TurnSetup {
            agent: Agent::Omp,
            folder: folder.into(),
            session: Some("s".into()),
            model: "acme/one".into(),
            effort: Effort::High,
            permission: Permission::Full,
            limits: Limits::default(),
            trust: None,
        }
    }

    fn remember() -> Command {
        Command::Remember(in_folder("/home/me/app"))
    }

    fn asks_past(told: &[Line]) -> bool {
        let asks = |line: &Line| matches!(line, Line::Json(line) if line["type"] == "get_entries");
        told.iter().any(asks)
    }

    fn says_go(events: &[Event]) -> bool {
        matches!(events, [Event::Remembered(Ok(past))]
            if matches!(&past[0], Past::Prompt { text, .. } if *text == *"Go"))
    }

    #[test]
    fn a_past_comes_from_the_file_and_the_process_is_there_for_what_comes_next() {
        let mut bench = Bench::new("agents-file", Some("Go"));
        assert!(bench.order(remember()).is_empty());
        assert_eq!(bench.omp.started(), 1);
        assert!(says_go(&bench.hears()));
        assert!(!asks_past(&bench.is_ready()));
        // One that runs has more to tell than the file may have yet.
        bench.order(remember());
        assert!(asks_past(&bench.omp.told()));
        assert_eq!(bench.omp.started(), 1);
    }

    #[test]
    fn the_agent_is_asked_where_there_is_no_file() {
        let mut bench = Bench::new("agents-none", None);
        bench.order(remember());
        assert!(bench.hears().is_empty());
        assert!(asks_past(&bench.is_ready()));
        assert_eq!(bench.omp.started(), 1);
    }

    #[test]
    fn it_is_asked_with_the_permission_that_was_chosen_meanwhile() {
        let mut bench = Bench::new("agents-lowered", None);
        bench.order(remember());
        let mut setup = in_folder("/home/me/app");
        setup.permission = Permission::Ask;
        bench.order(Command::Permit(setup));
        bench.hears();
        assert!(bench.omp.args().contains("--approval-mode always-ask"));
    }

    #[test]
    fn a_past_is_there_whatever_becomes_of_the_agent() {
        // It ends as it starts.
        let mut bench = Bench::new("agents-ends", Some("Go"));
        bench.order(remember());
        bench.omp.is_gone(0, "No.");
        let told = [bench.hears(), bench.hears()].concat();
        assert!(says_go(&told), "{told:?}");
        // It cannot be started: that is said without a file, or to who writes.
        let gone = in_folder("/home/me/gone");
        let why = "/home/me/gone is not there.";
        let mut bench = Bench::new("agents-gone", None);
        bench.order(Command::Remember(gone.clone()));
        assert_eq!(bench.hears(), [Event::Remembered(Err(why.into()))]);
        let text = kept_in(&gone.folder);
        let folder = Folder::new("agents-gone-file", &[("-app/2026_s.jsonl", &text)]);
        *bench.omp.sessions.lock().unwrap() = folder.to_path_buf();
        assert!(bench.order(Command::Remember(gone.clone())).is_empty());
        assert!(matches!(&bench.hears()[..], [Event::Remembered(Ok(_))]));
        let told = bench.order(Command::Prompt {
            text: "Go".into(),
            files: Vec::new(),
            setup: gone,
        });
        assert_eq!(told[0], Event::NotTaken);
    }

    fn kept_in(folder: &str) -> String {
        kept::file_of(&json!({ "entries": [] }), "s", folder)
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_does_not_answer_is_waited_for_once() {
        let mut bench = Bench::new("agents-hangs", Some("Go"));
        // It opens once somebody writes to it, which nobody does.
        let folder = bench.folder.as_ref().unwrap();
        let pipe = folder.join("-app/2027_later.jsonl");
        let made = std::process::Command::new("mkfifo").arg(pipe).status();
        assert!(made.unwrap().success());
        bench.order(remember());
        assert!(bench.hears().is_empty());
        assert!(asks_past(&bench.is_ready()));
        // The next one is not waited for.
        let began = std::time::Instant::now();
        let thread = ThreadId(2);
        let command = remember();
        let order = Order { thread, command };
        bench.agents.order(0, order, &mut Vec::new());
        bench.hears();
        assert!(began.elapsed() < PATIENCE);
        assert_eq!(bench.omp.started(), 2);
    }

    #[test]
    fn one_that_left_meanwhile_is_told_nothing() {
        let mut bench = Bench::new("agents-left", Some("Go"));
        bench.order(remember());
        bench.order(Command::Leave);
        assert!(bench.hears().is_empty());
        assert!(bench.omp.ended(0));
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
