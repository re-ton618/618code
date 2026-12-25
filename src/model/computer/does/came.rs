//! What came of what is on its way: a file is there, an act is done or refused,
//! a thread that began here has its number.

use super::{OnItsWay, TRIES};
use crate::model::conversation::Conversation;
use crate::model::tabs::{Kind, Message as TabMessage};
use crate::model::thread::{Draft, Known, Status, Thread, UNTITLED};
use crate::model::{Effect, Millis, Model, ThreadId};
use crate::remote::wire::Act;

impl Model {
    /// A file of a message is on the computer, or could not be put there.
    pub(in crate::model::computer) fn file_is_put(
        &mut self,
        now: Millis,
        number: u64,
        put: Result<String, String>,
    ) -> Vec<Effect> {
        let Some(of) = &mut self.computer else {
            return Vec::new();
        };
        let Some((_, act, file)) = of.does.puts.take_if(|(of, ..)| *of == number) else {
            return Vec::new();
        };
        let mut acts = of.does.acts.iter_mut();
        let Some(of_file) = acts.find(|of| of.number == act) else {
            return Vec::new();
        };
        match put {
            Ok(there) => {
                of_file.files[file].there = Some(there);
                of.unkept = true;
            }
            Err(why) => {
                of_file.tries += 1;
                if of_file.tries >= TRIES {
                    let why = format!("A file could not be sent. {why}");
                    return self.is_done(now, act, Err(why));
                }
            }
        }
        Vec::new()
    }

    /// The computer did it, and told all that is new by it; or did not, and why.
    pub(in crate::model::computer) fn is_done(
        &mut self,
        now: Millis,
        number: u64,
        came: Result<Option<u32>, String>,
    ) -> Vec<Effect> {
        let Some(of) = &mut self.computer else {
            return Vec::new();
        };
        let does = &mut of.does;
        let Some(at) = does.acts.iter().position(|act| act.number == number) else {
            return Vec::new();
        };
        let act = does.acts.remove(at);
        let id = act.thread();
        of.unkept = true;
        if let Act::AddFolder { .. } = act.act {
            return self.folder_came(act.works_there, came);
        }
        let why = match (came, act.begins) {
            (Ok(Some(begun)), Some(_)) => return self.begun_there(now, id, ThreadId(begun)),
            (Ok(_), _) => return self.make_anew(now, id, false),
            (Err(why), _) => why,
        };
        does.refused.insert(id, why.into());
        let mut refused = vec![act];
        if refused[0].begins.is_some() {
            // What was said after it has no thread to go to.
            let is = |act: &mut OnItsWay| act.thread() == id;
            refused.extend(does.acts.extract_if(.., is));
        }
        refused.retain(|act| act.text().is_some());
        // What is here of the thread may be what led to that.
        of.open_anew(id);
        let mut effects = self.make_anew(now, id, false);
        self.type_again(id, refused.iter().map(OnItsWay::draft));
        effects.push(Effect::SaveWork);
        effects
    }

    /// The thread that began here as `own` is `id` on the computer: its page goes
    /// over to that one, with what is typed.
    fn begun_there(&mut self, now: Millis, own: ThreadId, id: ThreadId) -> Vec<Effect> {
        if let Some(of) = &mut self.computer {
            for act in of.does.acts.iter_mut().filter(|act| act.thread() == own) {
                act.is_for(id);
            }
        }
        let Some(mut begun) = self.threads.remove(&own) else {
            return self.make_anew(now, id, false);
        };
        if let Some(there) = self.threads.remove(&id) {
            if !there.conversation.is_empty() {
                begun.conversation = there.conversation;
            }
            // It was in the list already, and may have been typed in.
            let typed = std::mem::take(&mut begun.desk.draft);
            begun.desk.draft = Draft::join([typed], there.desk.draft);
        }
        begun.id = id;
        if let Some(of) = &mut self.computer {
            of.lengths.insert(id, begun.conversation.len() as u32);
        }
        begun.known = Known::Whole;
        self.threads.insert(id, begun);
        self.recent.retain(|of| *of != id);
        for of in self.recent.iter_mut().filter(|of| **of == own) {
            *of = id;
        }
        let (old, new) = (Kind::Thread(own), Kind::Thread(id));
        let mut effects = Vec::new();
        if let Some(window) = self.windows.window_of(old) {
            effects.extend(self.arrange(window, TabMessage::Replace { old, new }));
            if self.field.of(own).focused {
                effects.push(Effect::FocusComposer(id));
            }
        }
        effects.extend(self.make_anew(now, id, false));
        effects.push(Effect::SaveWork);
        effects
    }
}

impl Thread {
    /// Nothing was said in it: what was is typed again.
    pub(in crate::model::computer) fn is_empty_again(&mut self) {
        self.conversation = Conversation::after(&self.conversation);
        self.title = UNTITLED.into();
        (self.status, self.doing) = (Status::Idle, "No messages yet".into());
        self.known = Known::Whole;
        (self.archived, self.aside) = (false, None);
        self.turn_began = None;
        self.queue.clear();
        self.steered.clear();
        self.began_with = None;
    }
}
