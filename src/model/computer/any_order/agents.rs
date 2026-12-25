//! What the agents are told and what they tell, as a script has it.

use super::*;

impl Both {
    pub(super) fn ordered(&mut self, Ordered { thread, command }: Ordered) {
        self.note(|| format!("agent {} is told {command:?}", thread.0));
        let at = self.clock;
        let refuses = self.dice.one_in(25);
        let changed = self.dice.one_in(6);
        let agent = self.agents.entry(thread).or_default();
        let owes = |event| Owed::Told(event);
        match command {
            Command::Prompt { text, files, .. } => {
                agent
                    .owes
                    .retain(|of| matches!(of, Owed::Past | Owed::Told(Event::Abreast)));
                if refuses && !agent.past.is_empty() {
                    let refused = [Event::NotTaken, Event::LimitReached { spent: None }];
                    return self.says(thread, refused);
                }
                agent.works = true;
                let files: Vec<_> = files.iter().map(ToString::to_string).collect();
                let text = with_files(&text, &files).into();
                agent.past.push(Past::Prompt { at, text });
                let session = format!("s{}", thread.0).into();
                self.says(thread, [Event::SessionNamed(session)]);
                return;
            }
            Command::Steer {
                message,
                text,
                files,
            } => {
                let files: Vec<_> = files.iter().map(ToString::to_string).collect();
                agent.steers.push((message, with_files(&text, &files)));
            }
            Command::TakeBack(message) if changed => {
                agent.steers.retain(|(of, _)| *of != message);
                agent.owes.push_back(owes(Event::NotSteered(message)));
            }
            Command::Stop => {
                let steers = std::mem::take(&mut agent.steers);
                if std::mem::take(&mut agent.works) {
                    let ended = Event::TurnEnded(TurnOutcome::Stopped);
                    let told = !steers.is_empty();
                    agent.past.push(Past::Event {
                        at,
                        event: ended.clone(),
                    });
                    for (message, _) in steers {
                        agent.owes.push_back(owes(Event::NotSteered(message)));
                    }
                    if told {
                        agent.owes.push_back(owes(ended));
                    }
                }
                (agent.asks, agent.runs) = (Vec::new(), None);
            }
            Command::Decide { request, .. } => agent.asks.retain(|of| *of != request),
            Command::Reply { request, text } => {
                agent.asks.retain(|of| *of != request);
                agent.past.push(Past::Answered {
                    at,
                    question: "Which?".into(),
                    answer: text,
                });
            }
            Command::Remember(_) => agent.owes.push_back(Owed::Past),
            Command::Ready(_) => {
                let changed = changed && !agent.works && !agent.past.is_empty();
                if changed {
                    // It went on in a terminal, from there or an earlier place.
                    let past = &mut agent.past;
                    if at % 2 == 0 {
                        let ends = |of: &Past| {
                            matches!(
                                of,
                                Past::Event {
                                    event: Event::TurnEnded(_),
                                    ..
                                }
                            )
                        };
                        past.pop();
                        while past.last().is_some_and(|of| !ends(of)) {
                            past.pop();
                        }
                    }
                    let event = |event| Past::Event { at, event };
                    past.push(Past::Prompt {
                        at,
                        text: "In a terminal".into(),
                    });
                    past.push(event(Event::TextChunk("Done there.".into())));
                    past.push(event(Event::TurnEnded(TurnOutcome::Finished)));
                }
                let told = if changed {
                    Event::Changed
                } else {
                    Event::Abreast
                };
                agent.owes.push_back(owes(told));
            }
            Command::Leave => {
                if agent.works {
                    let event = Event::TurnEnded(TurnOutcome::Stopped);
                    agent.past.push(Past::Event { at, event });
                }
                let past = std::mem::take(&mut agent.past);
                *agent = Agent {
                    past,
                    ..Agent::default()
                };
            }
            _ => {}
        }
        if changed
            && matches!(
                self.agents[&thread].owes.back(),
                Some(Owed::Told(Event::Changed))
            )
        {
            self.lost_in_terminal();
        }
    }

    /// What the user wrote before the place OMP went on from is gone there.
    pub(super) fn lost_in_terminal(&mut self) {
        let kept: BTreeSet<_> = self.all_in_pasts().collect();
        let gone = (1..=self.words).filter(|word| !kept.contains(word));
        self.dropped.extend(gone.collect::<Vec<_>>());
    }

    pub(super) fn all_in_pasts(&self) -> impl Iterator<Item = u32> {
        let pasts = self.agents.values().flat_map(|of| &of.past);
        let texts = pasts.filter_map(|of| match of {
            Past::Prompt { text, .. } | Past::Answered { answer: text, .. } => Some(text),
            Past::Event { .. } => None,
        });
        texts.flat_map(|text| words(text))
    }

    pub(super) fn says(&mut self, thread: ThreadId, events: impl IntoIterator<Item = Event>) {
        for event in events {
            self.note(|| format!("agent {} says {event:?}", thread.0));
            let at = self.clock - self.desk_began;
            let report = Report { thread, at, event };
            self.at_desk(ModelMessage::Agents(vec![report]));
        }
    }

    /// It tells what it owes; whether there was anything.
    pub(super) fn pays(&mut self, id: ThreadId) -> bool {
        let Some(agent) = self.agents.get_mut(&id) else {
            return false;
        };
        let Some(owed) = agent.owes.pop_front() else {
            return false;
        };
        let event = match owed {
            Owed::Told(event) => event,
            Owed::Past if self.dice.one_in(30) => {
                // Nor is it known then what the agent has of what is typed again.
                let typed = self.desk.threads.get(&id);
                let typed = typed.map(|of| of.desk.draft.text.clone());
                self.again.extend(words(&typed.unwrap_or_default()));
                Event::Remembered(Err("It is gone.".into()))
            }
            Owed::Past => {
                let began = self.desk_began;
                let past = agent.past.iter().cloned().map(|mut past| {
                    let (Past::Prompt { at, .. }
                    | Past::Answered { at, .. }
                    | Past::Event { at, .. }) = &mut past;
                    *at -= began;
                    past
                });
                Event::Remembered(Ok(past.collect()))
            }
        };
        self.says(id, [event]);
        true
    }

    /// The agent of some thread does something.
    pub(super) fn agent_goes(&mut self) {
        let ids: Vec<_> = self.desk.threads.keys().copied().collect();
        let Some(id) = self.dice.one_of(&ids) else {
            return;
        };
        if self.pays(id) {
            return;
        }
        let at = self.clock;
        let thread = &self.desk.threads[&id];
        let agent = self.agents.entry(id).or_default();
        if !agent.works {
            let rests = !thread.status.in_turn() && !agent.past.is_empty() && !thread.archived;
            if rests && thread.known == Known::Whole {
                match self.dice.below(12) {
                    0 => {
                        agent.works = true;
                        let event = Event::Woke;
                        agent.past.push(Past::Event { at, event });
                        self.says(id, [Event::Woke]);
                    }
                    1 | 2 => self.says(id, [Event::Rests]),
                    _ => {}
                }
            }
            return;
        }
        let throw = self.dice.below(100);
        if let Some(request) = agent.asks.first().copied() {
            if throw < 15 {
                agent.asks.remove(0);
                self.says(id, [Event::Withdrawn(request)]);
            }
            return;
        }
        if !agent.steers.is_empty() && throw < 60 {
            let (message, text) = agent.steers.remove(0);
            if throw < 45 {
                let text = text.into();
                agent.past.push(Past::Prompt { at, text });
                self.says(id, [Event::Steered(message)]);
            } else {
                self.says(id, [Event::NotSteered(message)]);
            }
            return;
        }
        if let Some((call, output)) = &mut agent.runs {
            let call = *call;
            if throw < 50 {
                output.push_str(&"line of it\n".repeat(1 + throw));
                let output = output.clone();
                self.says(id, [Event::ToolOutput { call, output }]);
            } else {
                agent.runs = None;
                let succeeded = throw < 90;
                let event = Event::ToolEnded { call, succeeded };
                agent.past.push(Past::Event {
                    at,
                    event: event.clone(),
                });
                self.says(id, [event]);
            }
            return;
        }
        self.requests += 1;
        let request = RequestId(self.requests);
        let tool = Tool::Command {
            line: format!("make {}", self.requests).into(),
        };
        let told = match throw {
            0..35 => vec![Event::TextChunk(format!("so {throw} "))],
            35..45 => vec![Event::ThinkingChunk(format!("what {throw} "))],
            45..50 => vec![Event::TextEnded],
            50..60 => {
                let call = CallId(self.requests);
                agent.runs = Some((call, String::new()));
                vec![Event::ToolStarted { call, tool }]
            }
            60..66 => {
                agent.asks.push(request);
                vec![Event::ApprovalAsked(ApprovalRequest {
                    request,
                    call: None,
                    tool,
                    reason: "It has to.".into(),
                    always: throw.is_multiple_of(2),
                })]
            }
            66..71 => {
                agent.asks.push(request);
                vec![Event::QuestionAsked(Question {
                    request,
                    text: format!("Which {throw}?").into(),
                    choices: vec!["This".into(), "That".into()],
                    many: false,
                })]
            }
            71..74 => {
                let step = |state| PlanStep {
                    text: "A step".into(),
                    state,
                };
                vec![Event::PlanChanged(vec![
                    step(StepState::Done),
                    step(StepState::Doing),
                ])]
            }
            74..77 => vec![Event::ContextChanged {
                used: throw as u32 * 100,
            }],
            77..79 => vec![Event::Titled(format!("Title {}", self.requests).into())],
            79..81 => vec![Event::MadeRoom(MadeRoom {
                before: 90_000,
                after: Some(10_000),
                summary: "All of it. ".repeat(throw - 60).into(),
            })],
            81..82 => vec![Event::LimitNear],
            82..83 => vec![
                Event::LimitReached { spent: Some(1.0) },
                Event::TurnEnded(TurnOutcome::Stopped),
            ],
            83..88 => vec![Event::TurnEnded(TurnOutcome::Failed("It broke.".into()))],
            _ => vec![Event::TurnEnded(TurnOutcome::Finished)],
        };
        if matches!(told.last(), Some(Event::TurnEnded(_))) {
            agent.works = false;
            for (message, _) in std::mem::take(&mut agent.steers) {
                agent.owes.push_back(Owed::Told(Event::NotSteered(message)));
            }
        }
        for event in &told {
            let lasts = !matches!(
                event,
                Event::ApprovalAsked(_)
                    | Event::QuestionAsked(_)
                    | Event::LimitNear
                    | Event::LimitReached { .. }
                    | Event::Titled(_)
            );
            if lasts {
                let event = event.clone();
                agent.past.push(Past::Event { at, event });
            }
        }
        self.says(id, told);
    }
}
