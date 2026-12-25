//! The two apps as their stores run them, and what is between them.

use super::*;

impl Both {
    pub(super) fn at_desk(&mut self, message: ModelMessage) {
        let now = self.clock - self.desk_began;
        for effect in update_model(&mut self.desk, now, message).effects {
            match effect {
                Effect::Order(order) => self.ordered(order),
                Effect::Phones(order) => self.order_phones(order),
                Effect::SendSoon(id, way) => self.at_desk(sent(id, way)),
                _ => {}
            }
        }
    }

    pub(super) fn desk_thread(&mut self, message: ThreadMessage) {
        self.at_desk(ModelMessage::Threads(message));
    }

    /// As the store does it.
    pub(super) fn order_phones(&mut self, order: phones::Order) {
        let (after_act, told) = match order {
            phones::Order::Answer { number, came, .. } => (true, ToPhone::Done { number, came }),
            phones::Order::News(_, news) => (false, ToPhone::News(news)),
        };
        self.tell_news(after_act);
        self.tell(vec![told]);
    }

    pub(super) fn tell(&mut self, told: Vec<ToPhone>) {
        if self.up && self.there {
            self.to_phone.extend(told.iter().map(json));
        }
    }

    pub(super) fn tell_news(&mut self, after_act: bool) -> bool {
        let told = self
            .telling
            .tell(KEY, &self.desk, self.desk_began, after_act);
        let is_new = !told.is_empty();
        self.tell(told);
        is_new
    }

    pub(super) fn hear_phone(&mut self, told: ToComputer) {
        self.note(|| format!("the computer hears {told:?}"));
        match told {
            ToComputer::Hello { .. } => {}
            ToComputer::Looks { at, in_front } => {
                let looks = phones::Message::Looks {
                    phone: KEY,
                    at: at.map(ThreadId),
                    in_front,
                };
                self.at_desk(ModelMessage::Phones(looks));
                self.tell_news(false);
            }
            ToComputer::Open { thread, has } => {
                let thread = ThreadId(thread);
                if self.desk.threads.contains_key(&thread) {
                    self.desk_thread(ThreadMessage::Shown(thread));
                }
                self.telling.open(KEY, &self.desk, thread, has);
                self.tell_news(false);
            }
            ToComputer::Earlier { thread } => {
                let id = ThreadId(thread);
                let told = self.telling.earlier(KEY, &self.desk, id, self.desk_began);
                self.tell(told);
            }
            ToComputer::Do { number, run, what } => {
                let did = phones::Message::Did {
                    phone: KEY,
                    number,
                    of_this_run: run == self.run,
                    act: what,
                };
                self.at_desk(ModelMessage::Phones(did));
            }
        }
    }

    pub(super) fn at_phone(&mut self, message: ModelMessage) {
        let now = self.clock - self.phone_began;
        for effect in update_model(&mut self.phone, now, message).effects {
            match effect {
                Effect::Computer(order) => self.order_computer(order),
                Effect::SendSoon(id, way) => self.at_phone(sent(id, way)),
                _ => {}
            }
        }
    }

    pub(super) fn phone_thread(&mut self, message: ThreadMessage) {
        self.note(|| format!("on the phone {message:?}"));
        self.at_phone(ModelMessage::Threads(message));
    }

    pub(super) fn order_computer(&mut self, order: Order) {
        match order {
            Order::Tell(told) if self.up => self.to_desk.push_back(json(&told)),
            Order::Put(number, file) if self.up => self.beside.push(Beside::Put(number, file)),
            Order::AskEntry(thread, entry) if self.up => {
                self.beside.push(Beside::Asked(thread, entry));
            }
            Order::Keep => self.kept = json(&self.phone.kept_of_computer()),
            Order::KeepCopy if self.dice.one_in(2) => {
                self.copy = json(&self.phone.copy_of_computer());
            }
            _ => {}
        }
    }

    pub(super) fn hears(&mut self, heard: Vec<Heard>) {
        self.note(|| format!("the phone hears {heard:?}"));
        self.at_phone(ModelMessage::Computer(Message::Heard(heard)));
    }

    pub(super) fn comes(&mut self) {
        if self.up {
            return;
        }
        self.desk_knows_it_left();
        self.note(|| "the line is there".into());
        (self.up, self.there) = (true, true);
        self.hears(vec![Heard::Came]);
        let told = self
            .telling
            .came(KEY, "Desk".into(), &self.desk, self.desk_began, self.clock);
        self.tell(told);
        // How long this one takes is how far the clocks seem apart.
        self.deliver(1, 0);
        let came = phones::Message::Came(KEY, self.clock);
        self.at_desk(ModelMessage::Phones(came));
    }

    /// The computer's clock is set `by` this much later.
    pub(super) fn desk_clock_set(&mut self, by: Millis) {
        self.note(|| format!("the computer's clock is set by {by}"));
        self.clock += by;
        self.desk_began += by;
        self.phone_began += by;
        self.behind += by;
        self.at_desk(ModelMessage::ClockSet(by));
        if self.there {
            let told =
                self.telling
                    .clock_set(KEY, "Desk".into(), &self.desk, self.desk_began, self.clock);
            self.tell(told);
            self.deliver(usize::MAX, 0);
        }
    }

    pub(super) fn desk_knows_it_left(&mut self) {
        if std::mem::take(&mut self.there) {
            self.telling.left(KEY);
            let left = phones::Message::Left(KEY, self.clock);
            self.at_desk(ModelMessage::Phones(left));
        }
    }

    pub(super) fn breaks(&mut self) {
        if !self.up {
            return;
        }
        self.note(|| "the line breaks".into());
        self.up = false;
        self.to_phone.clear();
        self.to_desk.clear();
        // Who asked hears that there is no answer; a file is asked for anew.
        let beside = std::mem::take(&mut self.beside).into_iter();
        let beside = beside.filter_map(|of| match of {
            Beside::Put(..) => None,
            Beside::Asked(id, entry) | Beside::Whole(id, entry, _) => {
                Some(Heard::Whole(id, entry, Err("It is away.".into())))
            }
        });
        let left = match self.dice.one_in(4) {
            true => Heard::Rests,
            false => Heard::Left("Gone.".into()),
        };
        let heard = [left].into_iter().chain(beside).collect();
        self.hears(heard);
        if self.dice.one_in(2) {
            self.desk_knows_it_left();
        }
    }

    /// So many of what is on its way get there; whether there were any.
    pub(super) fn deliver(&mut self, to_phone: usize, to_desk: usize) -> bool {
        let phones = to_phone.min(self.to_phone.len());
        let heard: Vec<_> = self.to_phone.drain(..phones).collect();
        if !heard.is_empty() {
            let heard = heard.iter().map(|of| Heard::Told(read(of)));
            self.hears(heard.collect());
        }
        let desks = to_desk.min(self.to_desk.len());
        let told: Vec<_> = self.to_desk.drain(..desks).collect();
        for told in &told {
            self.hear_phone(read(told));
        }
        phones + desks > 0
    }

    /// Something beside the line gets there.
    pub(super) fn deliver_beside(&mut self) -> bool {
        if self.beside.is_empty() {
            return false;
        }
        let at = self.dice.below(self.beside.len());
        match self.beside.remove(at) {
            Beside::Put(number, file) => {
                let put = match self.dice.one_in(6) {
                    true => Err("It is full.".into()),
                    false => Ok(format!("/there{file}")),
                };
                self.hears(vec![Heard::IsPut(number, put)]);
            }
            Beside::Asked(id, entry) => {
                let thread = self.desk.threads.get(&id);
                let whole = thread.and_then(|of| of.conversation.get(entry));
                let whole = whole.map(|of| Box::new(Entry::of(of, self.desk_began)));
                let whole = whole.ok_or_else(|| "It is not there.".to_owned());
                self.beside.push(Beside::Whole(id, entry, whole));
            }
            Beside::Whole(id, entry, whole) => self.hears(vec![Heard::Whole(id, entry, whole)]),
        }
        true
    }

    pub(super) fn desk_starts_anew(&mut self) {
        self.note(|| "the computer's app is started anew".into());
        let work = json(&self.desk.work(self.desk_began));
        let layout = json(&self.desk.layout());
        self.breaks();
        self.there = false;
        // Which acts were done is not kept: one that was not answered is done again.
        let on_their_way = self.phone.computer.iter().flat_map(|of| &of.does.acts);
        let texts = on_their_way.filter_map(does::OnItsWay::text);
        self.again.extend(texts.flat_map(words));
        // What came back for the phone may be there by now, and is typed here too.
        let returned = self.desk.threads.values().flat_map(|of| &of.returned);
        let texts = returned.map(|of| &of.draft.text);
        self.again.extend(texts.flat_map(|text| words(text)));
        // One without a session was not begun by then, as far as is known there.
        let is_new = |of: &&Thread| of.session.is_none();
        let new: Vec<_> = self.desk.threads.values().filter(is_new).collect();
        for id in new.into_iter().map(|of| of.id).collect::<Vec<_>>() {
            self.agents.remove(&id);
            let typed = self.phone.threads.get(&id);
            let typed = typed.map(|of| of.desk.draft.text.clone());
            self.drops(&typed.unwrap_or_default());
            for of in waiting(&self.phone, id) {
                self.drops(&of.says);
            }
        }
        self.clock += 1_000;
        self.desk_began = self.clock;
        self.run += 1;
        self.requests = 0;
        let paired = std::mem::take(&mut self.desk.phones.paired);
        let settings = self.desk.settings.clone();
        let layout = read(&layout);
        self.desk = Model::new(settings, &read(&work), self.desk_began, Some(&layout));
        self.desk.phones.paired = paired;
        self.telling = Telling::new(self.run);
        for agent in self.agents.values_mut() {
            if agent.works {
                let event = Event::TurnEnded(TurnOutcome::Stopped);
                agent.past.push(Past::Event {
                    at: self.clock,
                    event,
                });
            }
            let past = std::mem::take(&mut agent.past);
            *agent = Agent {
                past,
                ..Agent::default()
            };
        }
    }

    pub(super) fn phone_starts_anew(&mut self) {
        self.note(|| "the phone's app is started anew".into());
        let work = json(&self.phone.work(self.phone_began - self.behind));
        self.breaks();
        self.beside.clear();
        self.clock += 1_000;
        self.phone_began = self.clock;
        let began = self.phone_began - self.behind;
        self.phone = Model::new(Settings::default(), &read(&work), began, None);
        self.phone
            .restore_computer(read(&self.kept), read(&self.copy), began);
    }
}
