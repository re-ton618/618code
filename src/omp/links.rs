//! How a thread comes to its process: one is started where it has none, and
//! another takes the place of one that cannot go on with what the thread is to
//! run with now. That is so of a permission and of limits: OMP has them from
//! its start on.

use nsh_core::prelude::SharedString;
use serde_json::json;

use super::context::Asking;
use super::process::{Ends, Frame, Line};
use super::{HEARD, Link, Omp, STATE, power, spending};
use crate::agent::{Agent, Event, Limits, Millis, Permission, ThreadId, TurnOutcome, TurnSetup};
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
            Some(link) if !fits(link) => {
                // The one after it begins as it is gone.
                link.pipe = None;
                let session = link.setup.session.take();
                link.setup = setup.clone();
                link.setup.session = link.setup.session.take().or(session);
            }
            Some(_) => {}
            None => {
                let link = self.start(now, thread, setup.clone())?;
                self.links.insert(thread, link);
            }
        }
        Ok(self.links.get_mut(&thread).expect("it has one now"))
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
                launch(&setup),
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
                if ended.turn.is_some() {
                    if ended.waiting.is_some() {
                        tell(Event::NotTaken);
                    }
                    ended.gives_up(tell);
                    tell(Event::TurnEnded(TurnOutcome::Failed(why)));
                }
            }
        }
    }
}

/// What a process is started with.
fn launch(setup: &TurnSetup) -> Vec<String> {
    let permission = match setup.permission {
        Permission::Ask => "always-ask",
        Permission::Edit => "write",
        Permission::Full => "yolo",
    };
    let mut args = vec!["--mode", "rpc-ui", "--approval-mode", permission];
    if !setup.model.is_empty() {
        args.extend(["--model", &setup.model, "--thinking", setup.effort.slug()]);
    }
    if let Some(session) = &setup.session {
        args.extend(["--session-id", session]);
    }
    args.into_iter().map(str::to_owned).collect()
}
