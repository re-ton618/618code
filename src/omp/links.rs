//! How a thread comes to its process: one is started where it has none, and
//! another takes the place of one that cannot go on with what the thread is to
//! run with now. That is so of a permission and of limits: OMP has them from
//! its start on.

use nsh_core::prelude::SharedString;
use serde_json::json;

use super::context::Asking;
use super::process::{Ends, Frame, Line};
use super::{HEARD, Link, Omp, STATE, approvals, power, spending};
use crate::agent::{Agent, Event, Limits, Millis, ThreadId, TurnOutcome, TurnSetup};
use crate::agents::Heard;
use crate::instance;

impl Omp {
    /// The process of the thread, to run with `setup`: the one it has or,
    /// where that cannot, another in its place.
    pub(super) fn link(
        &mut self,
        now: Millis,
        thread: ThreadId,
        setup: &TurnSetup,
    ) -> Result<&mut Link, String> {
        let fits = |link: &Link| {
            let of = &link.setup;
            of.permission == setup.permission
                && of.folder == setup.folder
                && of.limits == setup.limits
        };
        match self.links.get_mut(&thread) {
            Some(link) if !fits(link) => link.gives_way(setup.clone()),
            Some(_) => {}
            None => {
                let link = self.start(now, thread, setup.clone())?;
                self.links.insert(thread, link);
            }
        }
        Ok(self.links.get_mut(&thread).expect("it has one now"))
    }

    /// The user chose what the thread may do without asking. A process that has
    /// more goes once nothing works in it, at once where nothing does.
    pub(super) fn permit(
        &mut self,
        now: Millis,
        thread: ThreadId,
        setup: TurnSetup,
        tell: &mut impl FnMut(Event),
    ) {
        let Some(link) = self.links.get_mut(&thread) else {
            return tell(Event::RunsWith(None));
        };
        let has_more = link.setup.permission > setup.permission;
        if !has_more {
            link.lowered = None;
            // It may go on with what woke it after all.
            return link.go_on();
        }
        if link.pipe.is_none() {
            // The next one is still to begin.
            link.setup.permission = setup.permission;
        } else {
            link.lowered = Some(setup);
        }
        tell(link.runs_with());
        self.settle(now, thread, tell);
    }

    /// Lets go of a process that has more access than it may have, once nothing
    /// works in it. Where something woke the agent meanwhile, another goes on
    /// with that.
    pub(super) fn settle(&mut self, now: Millis, thread: ThreadId, tell: &mut impl FnMut(Event)) {
        let Some(link) = self.links.get_mut(&thread) else {
            return;
        };
        if link.lowered.is_none() {
            return;
        }
        // What an agent left running and is told of by itself is waited for. It
        // is no more once that woke it: a server would never end.
        let works = !link.is_free() || (link.busy && !link.resumes);
        let subagents = self.subagents.get(&thread);
        if works || !subagents.is_none_or(|of| of.are_done(now)) {
            return;
        }
        let Some(setup) = link.lowered.take() else {
            return;
        };
        if link.resumes {
            link.gives_way(setup);
            tell(link.runs_with());
        } else {
            self.links.remove(&thread);
            tell(Event::RunsWith(None));
        }
    }

    /// A process of the thread, or the link of one that begins once it is known
    /// what the thread cost so far.
    pub(super) fn start(
        &mut self,
        now: Millis,
        thread: ThreadId,
        setup: TurnSetup,
    ) -> Result<Link, String> {
        let limited = setup.limits != Limits::default();
        let Some(session) = setup.session.clone().filter(|_| limited) else {
            return self.begin(now, thread, setup, 0.0);
        };
        let run = self.numbers.next();
        let (heard, sessions) = (self.heard.clone(), self.programs.sessions());
        // They may be long.
        std::thread::spawn(move || {
            let spent = spending::of_subagents(&sessions, &session);
            let _ = heard.send(Heard {
                agent: Agent::Omp,
                thread,
                run,
                frame: Frame::Said(spending::found(spent)),
            });
        });
        self.subagents.entry(thread).or_default();
        Ok(Link::new(run, None, setup, now))
    }

    pub(super) fn begin(
        &mut self,
        now: Millis,
        thread: ThreadId,
        setup: TurnSetup,
        spent: f64,
    ) -> Result<Link, String> {
        let run = self.numbers.next();
        let heard = self.heard.clone();
        let pipe = self.programs.start(
            &setup.folder,
            &[
                launch(&setup)?,
                spending::args(setup.limits, spent),
                power::args(),
            ]
            .concat(),
            &instance::mark(thread),
            Ends::ByItself,
            Box::new(move |frame| {
                // Nobody listens any more as the app closes.
                let _ = heard.send(Heard {
                    agent: Agent::Omp,
                    thread,
                    run,
                    frame,
                });
            }),
        )?;
        for line in [
            json!({ "type": "negotiate_protocol", "protocolVersion": 2 }),
            json!({ "type": "set_event_filter", "events": HEARD, "messageUpdates": "delta" }),
            json!({ "type": "set_subagent_subscription", "level": "progress" }),
            json!({ "id": STATE, "type": "get_state" }),
        ] {
            pipe.send(Line::Json(line));
        }
        let subagents = self.subagents.entry(thread).or_default();
        subagents.start(&setup.folder);
        Ok(Link {
            spent_before: spent,
            ..Link::new(run, Some(pipe), setup, now)
        })
    }

    /// Has the link that `begun` in the place of `ended` do what that was still
    /// to.
    pub(super) fn follow(
        &mut self,
        thread: ThreadId,
        mut ended: Link,
        begun: Result<Link, String>,
        tell: &mut impl FnMut(Event),
    ) {
        // What was told of it so far is not all.
        let wants_past = ended.wants_past || ended.past.is_some();
        match begun {
            Ok(link) => {
                let asks = ended.asking != Asking::No;
                let link = Link {
                    waiting: ended.waiting,
                    turn: ended.turn,
                    steering: ended.steering,
                    side: ended.side,
                    local: ended.local,
                    resumes: ended.resumes,
                    wants_past,
                    asking: if asks { Asking::Soon } else { Asking::No },
                    ..link
                };
                self.links.insert(thread, link);
            }
            Err(why) => {
                let why = SharedString::from(why);
                ended.parts_lost(&why, tell);
                ended.side.gone(&why, tell);
                if wants_past {
                    tell(Event::Remembered(Err(why.clone())));
                }
                if ended.resumes {
                    tell(Event::Woke);
                } else if ended.waiting.is_some() {
                    tell(Event::NotTaken);
                }
                if ended.turn.is_some() || ended.resumes {
                    ended.gives_up(tell);
                    tell(Event::TurnEnded(TurnOutcome::Failed(why)));
                }
            }
        }
    }
}

impl Link {
    /// Another process is to take its place, with `setup`: that begins as this
    /// one is gone.
    fn gives_way(&mut self, setup: TurnSetup) {
        self.pipe = None;
        self.lowered = None;
        let session = self.setup.session.take();
        self.setup = setup;
        self.setup.session = self.setup.session.take().or(session);
    }

    fn runs_with(&self) -> Event {
        Event::RunsWith(Some((self.setup.permission, self.setup.limits)))
    }
}

/// What a process is started with.
fn launch(setup: &TurnSetup) -> Result<Vec<String>, String> {
    let mut args = vec!["--mode".to_owned(), "rpc-ui".to_owned()];
    args.extend(approvals::args(setup.permission)?);
    let mut add = |more: &[&str]| args.extend(more.iter().map(|arg| (*arg).to_owned()));
    if !setup.model.is_empty() {
        add(&["--model", &setup.model, "--thinking", setup.effort.slug()]);
    }
    if let Some(session) = &setup.session {
        add(&["--session-id", session]);
    }
    Ok(args)
}
