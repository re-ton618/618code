//! What the user does, at the computer and on the phone.

use super::*;

impl Both {
    /// A message with a word of its own.
    pub(super) fn writes(&mut self) -> String {
        self.words += 1;
        format!("Do m{}", self.words)
    }

    pub(super) fn drops(&mut self, text: &str) {
        self.dropped.extend(words(text));
    }

    /// What they do at the computer or on the phone, in this thread or with it.
    pub(super) fn acts(&mut self, on_phone: bool, id: ThreadId) {
        let model = if on_phone { &self.phone } else { &self.desk };
        let thread = &model.threads[&id];
        if thread.parent.is_some() {
            return;
        }
        let typed = thread.desk.draft.text.clone();
        let queue: Vec<_> = thread.queue.iter().map(|of| of.id).collect();
        let steered: Vec<_> = thread.steered.iter().map(|of| of.message.id).collect();
        let awaited = thread.awaited().and_then(|at| thread.conversation.get(at));
        let awaited = awaited.map(|of| of.kind.clone());
        let failed = thread.conversation.last().map(|(id, _)| id);
        let retry = failed.and_then(|end| chat::retry(model, id, end));
        let seen = aside::seen(model, id);
        let is_archived = thread.archived;
        let clock = self.clock;
        let mut does = Vec::new();
        // At the desk one is only brought back.
        let throws = if is_archived && !on_phone {
            30..32
        } else {
            0..34
        };
        match throws.start + self.dice.below(throws.len()) {
            0..=8 => {
                let text = [typed, self.writes()].join(" ");
                does.push(ThreadMessage::DraftChanged(id, text));
                does.push(match self.dice.one_in(4) {
                    true => ThreadMessage::SentOther(id),
                    false => ThreadMessage::Sent(id),
                });
            }
            9 => {
                let text = [typed, self.writes()].join(" ");
                does.push(ThreadMessage::DraftChanged(id, text));
            }
            10 if on_phone => {
                let file = format!("/pictures/{}.png", self.words).into();
                does.push(ThreadMessage::Attached(id, vec![file]));
            }
            11 | 12 => does.push(ThreadMessage::Stopped(id)),
            13..=18 => match awaited {
                Some(EntryKind::Approval { asked, .. }) => {
                    let all = [Decision::AllowOnce, Decision::AllowAlways, Decision::Deny];
                    let decision = self.dice.one_of(&all).unwrap();
                    does.push(ThreadMessage::Decided {
                        thread: id,
                        request: asked.request,
                        decision,
                    });
                }
                Some(EntryKind::Question { asked, .. }) => does.push(ThreadMessage::Replied {
                    thread: id,
                    request: asked.request,
                    text: "This".into(),
                }),
                _ => {}
            },
            19 | 20 => {
                let message = self.dice.one_of(&queue);
                does.extend(message.map(|message| ThreadMessage::QueuedSteered(id, message)));
            }
            21 => {
                if let Some(message) = self.dice.one_of(&queue) {
                    let model = if on_phone { &self.phone } else { &self.desk };
                    let mut queue = model.threads[&id].queue.iter();
                    let of = queue.find(|of| of.id == message);
                    let text = of.map(|of| of.draft.text.clone()).unwrap_or_default();
                    self.drops(&text);
                    does.push(ThreadMessage::Unqueued(id, message));
                }
            }
            22 => {
                if let Some(message) = self.dice.one_of(&steered) {
                    let model = if on_phone { &self.phone } else { &self.desk };
                    let mut steered = model.threads[&id].steered.iter();
                    let of = steered.find(|of| of.message.id == message);
                    let text = of.map(|of| of.message.draft.text.clone());
                    self.drops(&text.unwrap_or_default());
                    does.push(ThreadMessage::TakenBack(id, message));
                }
            }
            23 => {
                let effort = self.dice.one_of(&Effort::ALL).unwrap();
                does.push(ThreadMessage::EffortChosen(id, effort));
            }
            24 => {
                let permission = self.dice.one_of(&Permission::ALL).unwrap();
                does.push(ThreadMessage::PermissionChosen(id, permission));
            }
            25 | 26 => {
                let stop = Some(1.0 + self.dice.below(9) as f64);
                let limits = Limits { warn: None, stop };
                does.push(ThreadMessage::LimitsChosen(id, limits));
            }
            27 => does.push(ThreadMessage::LimitPutAway(id)),
            28 => {
                let muted = self.dice.one_in(2);
                does.push(ThreadMessage::Muted(id, muted));
            }
            29 if self.dice.one_in(3) => {
                if id.0 >= OWN_THREADS {
                    self.drops(&typed);
                    for of in waiting(&self.phone, id) {
                        self.drops(&of.says);
                    }
                }
                does.push(ThreadMessage::Archived(id));
            }
            30 | 31 => {
                let message = match self.dice.below(4) {
                    0 => AsideMessage::Settled(id, seen),
                    1 => AsideMessage::Snoozed(id, clock + 1_000_000, seen),
                    _ if is_archived || self.dice.one_in(2) => AsideMessage::BroughtBack(id),
                    _ => return,
                };
                self.note(|| format!("on the phone: {on_phone}, {message:?}"));
                let message = ModelMessage::Aside(message);
                match on_phone {
                    true => self.at_phone(message),
                    false => self.at_desk(message),
                }
                return;
            }
            32 | 33 => {
                if let Some(draft) = retry {
                    self.again.extend(words(&draft.text));
                    does.push(ThreadMessage::Prompted(id, draft));
                }
            }
            _ => {}
        }
        for message in does {
            if on_phone {
                self.phone_thread(message);
            } else {
                self.note(|| format!("at the desk {message:?}"));
                self.desk_thread(message);
            }
        }
    }

    pub(super) fn user_at_desk(&mut self) {
        let ids: Vec<_> = self.desk.threads.keys().copied().collect();
        let Some(id) = self.dice.one_of(&ids) else {
            return;
        };
        match self.dice.below(8) {
            0 => {
                let show = WindowMessage::Show(MAIN, Kind::Thread(id));
                self.at_desk(ModelMessage::Windows(show));
                self.desk_thread(ThreadMessage::Shown(id));
            }
            1 => {
                let project = Some(ProjectId(self.dice.below(2) as u32));
                self.desk_thread(ThreadMessage::Started {
                    window: MAIN,
                    profile: None,
                    project,
                });
            }
            2 => {
                let blurred = WindowMessage::Blurred(MAIN);
                self.at_desk(ModelMessage::Windows(blurred));
            }
            _ => {
                // It is on the screen, with all that was said in it.
                self.desk_thread(ThreadMessage::Shown(id));
                while self.pays(id) {}
                self.acts(false, id);
            }
        }
    }

    pub(super) fn front(&self) -> Option<ThreadId> {
        select::focused(&self.phone, MAIN).and_then(Kind::thread)
    }

    pub(super) fn user_on_phone(&mut self) {
        let ids: Vec<_> = self.phone.threads.keys().copied().collect();
        let some = self.dice.one_of(&ids);
        let front = self.front();
        match (self.dice.below(30), front, some) {
            (0..4, _, Some(id)) => self.opens(id),
            (4, ..) => {
                self.note(|| "the phone shows its list".into());
                let show = WindowMessage::Show(MAIN, Kind::Agents);
                self.at_phone(ModelMessage::Windows(show));
                if let Some(front) = front {
                    let close = TabMessage::Close(Kind::Thread(front));
                    let close = WindowMessage::Tabs(MAIN, close);
                    self.at_phone(ModelMessage::Windows(close));
                }
            }
            (5 | 6, ..) => {
                let in_front = self.phone.windows.focused().is_some();
                self.is_in_front(!in_front);
            }
            (7, ..) => {
                let project = Some(ProjectId(self.dice.below(2) as u32));
                self.phone_thread(ThreadMessage::Started {
                    window: MAIN,
                    profile: None,
                    project,
                });
            }
            (8, Some(id), _) => {
                let typed = self.phone.threads[&id].desk.draft.text.clone();
                self.drops(&typed);
                let text = format!("/new {}", self.writes());
                self.phone_thread(ThreadMessage::DraftChanged(id, text));
                self.phone_thread(ThreadMessage::Sent(id));
            }
            (9 | 10, Some(id), _) => {
                let conversation = &self.phone.threads[&id].conversation;
                let tools = conversation.iter().filter(|(_, of)| {
                    matches!(of.kind, EntryKind::Tool(_) | EntryKind::MadeRoom(_))
                });
                let tools: Vec<_> = tools.map(|(id, _)| id).collect();
                if let Some(entry) = self.dice.one_of(&tools) {
                    self.note(|| format!("{entry:?} is unfolded or folded"));
                    self.at_phone(ModelMessage::Chat(chat::Message::Flipped(id, entry)));
                }
            }
            (11, Some(id), _) => {
                self.note(|| "earlier is wanted".into());
                self.at_phone(ModelMessage::Computer(Message::EarlierWanted(id)));
            }
            (12, Some(id), _) if self.phone.threads.contains_key(&id) => {
                let folder = format!("/nowhere/{}", self.dice.below(4));
                self.note(|| format!("on the phone {folder} is added for {}", id.0));
                let chosen = ProjectMessage::Chosen(folder, Purpose::Thread(id));
                self.at_phone(ModelMessage::Projects(chosen));
            }
            (13..16, _, Some(id)) => self.acts(true, id),
            (_, Some(id), _) if self.phone.threads.contains_key(&id) => self.acts(true, id),
            _ => {}
        }
    }

    pub(super) fn opens(&mut self, id: ThreadId) {
        self.note(|| format!("the phone shows thread {}", id.0));
        let show = WindowMessage::Show(MAIN, Kind::Thread(id));
        self.at_phone(ModelMessage::Windows(show));
        self.phone_thread(ThreadMessage::Shown(id));
    }

    pub(super) fn is_in_front(&mut self, in_front: bool) {
        self.note(|| format!("the phone's app is in front: {in_front}"));
        let message = match in_front {
            true => WindowMessage::Focused(MAIN),
            false => WindowMessage::Blurred(MAIN),
        };
        self.at_phone(ModelMessage::Windows(message));
    }
}
