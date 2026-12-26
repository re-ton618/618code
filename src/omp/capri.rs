//! OMP as what Capri thinks and speaks with ([`crate::model::capri`]).
//!
//! She thinks in a process of her own, apart from the threads': without
//! tools, folder or session, with her character in place of an agent's.
//! What was said is forgotten before each question, as that brings all she
//! needs to know. It is given up once it rested for [`RESTS`], or has a
//! question nobody waits for any more.
//!
//! How she speaks is in [`speech`]. The voice is downloaded by OMP as it is
//! first used.

mod speech;

use std::any::Any;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use self::speech::Speech;
use super::own;
use super::process::{Ends, Frame, Line, Pipe, Programs};
use super::sound;
use crate::agent::{Effort, Millis};
use crate::model::capri::brief::CHARACTER;
use crate::model::capri::{Message, Order, Question};

/// How long the process stays with nothing to do.
const RESTS: Millis = 10 * 60_000;

/// What came of what she was told to do.
#[derive(Debug)]
pub(crate) enum Heard {
    /// Something the process of this number said: an earlier one has nothing
    /// more to say.
    Thought { run: u32, frame: Frame },
    /// What came of a part of a speech.
    Spoke(speech::News),
}

pub(crate) struct Capri {
    programs: Arc<dyn Programs>,
    /// Takes that to whoever gives it to [`Capri::take`].
    heard: UnboundedSender<Heard>,
    link: Option<Link>,
    /// The number of the last process.
    run: u32,
    speech: Option<Speech>,
    /// The last cue, which ends as this is dropped.
    cue: Option<Box<dyn Any>>,
}

/// The process.
struct Link {
    pipe: Box<dyn Pipe>,
    /// What it runs with.
    model: String,
    effort: Effort,
    /// The question it has.
    ask: Option<u32>,
    /// What it said to that last.
    said: String,
    rests_since: Millis,
}

impl Capri {
    pub(crate) fn new(programs: Arc<dyn Programs>, heard: UnboundedSender<Heard>) -> Self {
        Self {
            programs,
            heard,
            link: None,
            run: 0,
            speech: None,
            cue: None,
        }
    }

    /// Does what she is told, as loud as `volume` has it.
    pub(crate) fn order(&mut self, now: Millis, order: Order, volume: u8, news: &mut Vec<Message>) {
        match order {
            Order::Ask(question) => {
                let number = question.number;
                if let Err(why) = self.ask(now, question) {
                    news.push(Message::Answered(number, Err(why.into())));
                }
            }
            Order::Say(number, what) => {
                // One at a time.
                self.speech = None;
                match Speech::begin(&self.programs, &self.heard, number, &what) {
                    Ok(speech) => self.speech = Some(speech),
                    Err(why) => news.push(mute(number, &why)),
                }
            }
            Order::Quiet => self.speech = None,
            Order::Hush => {
                self.speech = None;
                if let Some(link) = self.link.take_if(|link| link.ask.is_some()) {
                    link.pipe.kill();
                }
            }
            Order::Cue(cue) => {
                let samples = sound::at_volume(sound::cue(cue), volume);
                // She does without one.
                self.cue = self
                    .programs
                    .play(samples, Box::new(|_| {}))
                    .inspect_err(|error| log::info!("618code: a cue is not played: {error}"))
                    .ok();
            }
        }
    }

    fn ask(&mut self, now: Millis, question: Question) -> Result<(), String> {
        let Question {
            number,
            model,
            effort,
            prompt,
        } = question;
        let fits =
            |link: &Link| *link.model == *model && link.effort == effort && link.ask.is_none();
        let link = match self.link.take() {
            Some(link) if fits(&link) => link,
            _ => self.start(now, model.to_string(), effort)?,
        };
        let link = self.link.insert(link);
        link.ask = Some(number);
        link.said.clear();
        for line in [
            json!({ "type": "clear_context" }),
            json!({ "id": number.to_string(), "type": "prompt", "message": prompt }),
        ] {
            link.pipe.send(Line::Json(line));
        }
        Ok(())
    }

    fn start(&mut self, now: Millis, model: String, effort: Effort) -> Result<Link, String> {
        let mut args = vec![
            "--mode",
            "rpc-ui",
            "--no-session",
            "--no-tools",
            "--no-lsp",
            "--no-skills",
            "--no-rules",
            "--no-context-files",
            "--no-title",
        ];
        if !model.is_empty() {
            args.extend(["--model", &model]);
        }
        args.extend(["--thinking", effort.slug()]);
        // In a file: it has many lines, which Windows takes in no argument of a
        // script, as npm puts one in OMP's place.
        let character = own::settings("character.md", CHARACTER)?;
        args.extend(["--system-prompt", &character]);
        let args: Vec<String> = args.into_iter().map(str::to_owned).collect();
        self.run += 1;
        let run = self.run;
        let heard = self.heard.clone();
        // It has nothing to do with any project.
        let folder = own::nowhere()?;
        let pipe = self.programs.start(
            &folder.to_string_lossy(),
            &args,
            &[],
            Ends::Soon,
            Box::new(move |frame| {
                // Nobody listens any more as the app closes.
                let _ = heard.send(Heard::Thought { run, frame });
            }),
        )?;
        // Whole messages do: each is spoken once it is there.
        pipe.send(Line::Json(
            json!({ "type": "set_event_filter", "events": ["message_end"] }),
        ));
        Ok(Link {
            pipe,
            model,
            effort,
            ask: None,
            said: String::new(),
            rests_since: now,
        })
    }

    /// Takes in what came of it.
    pub(crate) fn take(&mut self, now: Millis, heard: Heard, volume: u8, news: &mut Vec<Message>) {
        let (run, frame) = match heard {
            Heard::Thought { run, frame } => (run, frame),
            Heard::Spoke(part) => {
                let Some(speech) = &mut self.speech else {
                    return;
                };
                let sounded = speech.sounds;
                let how = speech.take(&self.programs, &self.heard, volume, part);
                if speech.sounds && !sounded {
                    news.push(Message::Sounds(speech.number));
                }
                let over = match how {
                    Ok(false) => return,
                    Ok(true) => Message::Spoken(speech.number, Ok(())),
                    Err(why) => mute(speech.number, &why),
                };
                self.speech = None;
                news.push(over);
                return;
            }
        };
        let Some(link) = self.link.as_mut().filter(|_| run == self.run) else {
            return;
        };
        let (ask, answer) = match frame {
            Frame::Gone(why) => {
                let ask = link.ask;
                self.link = None;
                (ask, Err(why))
            }
            Frame::Said(said) => {
                let Some(answer) = link.read(&said) else {
                    return;
                };
                link.rests_since = now;
                (link.ask.take(), answer)
            }
        };
        if let Some(number) = ask {
            news.push(Message::Answered(number, answer.map_err(Into::into)));
        }
    }

    /// Gives the process up once it rested.
    pub(crate) fn tidy(&mut self, now: Millis) {
        self.link
            .take_if(|link| link.ask.is_none() && now - link.rests_since >= RESTS);
    }

    /// The app ends.
    pub(crate) fn end(&mut self) {
        self.speech = None;
        if let Some(link) = self.link.take() {
            link.pipe.kill();
        }
    }
}

impl Link {
    /// What came of the question, once that is told.
    fn read(&mut self, said: &Value) -> Option<Result<String, String>> {
        let ask = self.ask?.to_string();
        let why = |of: &Value| {
            let why = of.as_str().filter(|why| !why.is_empty());
            Err(why.unwrap_or("Her model did not answer.").to_owned())
        };
        match said["type"].as_str()? {
            "message_end" if said["message"]["role"] == "assistant" => {
                let parts = said["message"]["content"].as_array().into_iter().flatten();
                let texts = parts.filter(|part| part["type"] == "text");
                self.said = texts.filter_map(|part| part["text"].as_str()).collect();
                None
            }
            "prompt_result" if said["id"] == *ask => Some(match said["status"].as_str() {
                Some("completed") => Ok(std::mem::take(&mut self.said)),
                _ => why(&said["error"]["message"]),
            }),
            "response" if said["id"] == *ask && said["success"] == false => {
                Some(why(&said["error"]))
            }
            _ => None,
        }
    }
}

/// The speech of this number did not come to its end.
fn mute(number: u32, why: &str) -> Message {
    Message::Spoken(number, Err(format!("She could not speak: {why}").into()))
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    use super::*;
    use crate::model::capri::Cue;
    use crate::testing::Fake;

    const VOLUME: u8 = 50;

    struct Bench {
        fake: Arc<Fake>,
        capri: Capri,
        hears: UnboundedReceiver<Heard>,
        news: Vec<Message>,
    }

    impl Bench {
        fn new() -> Self {
            let fake = Arc::new(Fake::default());
            let (heard, hears) = unbounded_channel();
            Self {
                capri: Capri::new(fake.clone(), heard),
                fake,
                hears,
                news: Vec::new(),
            }
        }

        fn ask(&mut self, number: u32, model: &'static str) {
            let question = Question {
                number,
                model: model.into(),
                effort: Effort::Off,
                prompt: "What's up?".to_owned(),
            };
            self.order(Order::Ask(question));
        }

        fn order(&mut self, order: Order) {
            self.capri.order(0, order, VOLUME, &mut self.news);
        }

        /// What came of all that was said, in a line each.
        fn news(&mut self) -> Vec<String> {
            while let Ok(heard) = self.hears.try_recv() {
                self.capri.take(0, heard, VOLUME, &mut self.news);
            }
            let news = std::mem::take(&mut self.news);
            let told = news.into_iter().map(|news| match news {
                Message::Answered(number, Ok(said)) => format!("{number} {said}"),
                Message::Answered(number, Err(why)) => format!("{number} failed: {why}"),
                Message::Sounds(number) => format!("{number} sounds"),
                Message::Spoken(number, how) => format!("{number} spoken: {how:?}"),
                other => panic!("{other:?}"),
            });
            told.collect()
        }

        /// The types of what the last process was told.
        fn told(&self) -> Vec<String> {
            let told = self.fake.told().into_iter().map(|line| match line {
                Line::Json(line) => line["type"].as_str().unwrap().to_owned(),
                Line::Prompt { .. } => panic!("it is no agent"),
            });
            told.collect()
        }
    }

    /// As OMP says it.
    fn message(text: &str) -> Value {
        json!({ "type": "message_end", "message": { "role": "assistant", "content": [
            { "type": "thinking", "thinking": "He asks about everything." },
            { "type": "text", "text": text },
        ] } })
    }

    fn result(id: &str, status: &str) -> Value {
        json!({ "type": "prompt_result", "id": id, "agentInvoked": true, "status": status,
            "sessionSettled": true })
    }

    #[test]
    fn each_question_begins_anew_in_the_same_process() {
        let mut bench = Bench::new();
        bench.ask(1, "acme/fast");
        let args = bench.fake.args();
        assert!(args.contains("--no-tools"), "{args}");
        let (_, character) = args
            .split_once("--model acme/fast --thinking off --system-prompt ")
            .unwrap();
        let character = std::fs::read_to_string(character).unwrap();
        assert!(character.starts_with("You are Capri"));
        assert_eq!(
            bench.told(),
            ["set_event_filter", "clear_context", "prompt"]
        );
        // The user's own message ends as well, and thoughts are not spoken.
        bench.fake.says(json!({ "type": "message_end", "message": {
            "role": "user", "content": [{ "type": "text", "text": "What's up?" }] } }));
        bench.fake.says(message("All quiet."));
        bench.fake.says(result("1", "completed"));
        assert_eq!(bench.news(), ["1 All quiet."]);

        bench.ask(2, "acme/fast");
        assert_eq!(bench.told(), ["clear_context", "prompt"]);
        bench.fake.says(message("Still quiet."));
        bench.fake.says(result("2", "completed"));
        assert_eq!(bench.news(), ["2 Still quiet."]);
        assert_eq!(bench.fake.started(), 1);

        // Another model takes another process.
        bench.ask(3, "acme/smart");
        assert_eq!(bench.fake.started(), 2);
        assert!(bench.fake.ended(0));
    }

    #[test]
    fn a_question_that_fails_says_why() {
        let mut bench = Bench::new();
        bench.ask(1, "acme/fast");
        let mut failed = result("1", "error");
        failed["error"] = json!({ "message": "Overloaded", "retryable": true });
        bench.fake.says(failed);
        assert_eq!(bench.news(), ["1 failed: Overloaded"]);
        bench.ask(2, "acme/fast");
        bench.fake.says(
            json!({ "type": "response", "id": "2", "command": "prompt", "success": false,
                "error": "Busy" }),
        );
        assert_eq!(bench.news(), ["2 failed: Busy"]);
        bench.ask(3, "acme/fast");
        bench.fake.is_gone(0, "It broke.");
        assert_eq!(bench.news(), ["3 failed: It broke."]);
    }

    #[test]
    fn what_nobody_waits_for_is_given_up_and_so_is_what_rested() {
        let mut bench = Bench::new();
        bench.ask(1, "acme/fast");
        bench.order(Order::Hush);
        assert!(bench.fake.killed() && bench.fake.ended(0));
        bench.ask(2, "acme/fast");
        // The first one's end is not the second's.
        bench.fake.is_gone(0, "OMP stopped.");
        assert!(bench.news().is_empty());
        bench.capri.tidy(RESTS);
        assert!(!bench.fake.ended(1), "it has a question");
        bench.fake.says(message("Here."));
        bench.fake.says(result("2", "completed"));
        assert_eq!(bench.news(), ["2 Here."]);
        bench.capri.tidy(RESTS - 1);
        assert!(!bench.fake.ended(1));
        bench.capri.tidy(RESTS);
        assert!(bench.fake.ended(1));
    }

    const FIRST: &str = "The build one wants a yes from you, and only that.";
    const REST: &str = "The rest is fine.";

    #[test]
    fn a_speech_plays_its_first_part_while_the_rest_is_made() {
        let mut bench = Bench::new();
        bench.order(Order::Say(1, format!("{FIRST} {REST}").into()));
        assert_eq!(bench.fake.spoken(), [FIRST, REST]);
        // The rest may be there first, and waits.
        bench.fake.has_made(1, 8_000);
        assert!(bench.news().is_empty() && bench.fake.played().is_empty());
        bench.fake.has_made(0, 10_000);
        assert_eq!(bench.news(), ["1 sounds"]);
        // Half the volume is a quarter of the samples.
        assert_eq!(bench.fake.played(), [2_500]);
        bench.fake.has_played(0, None);
        assert!(bench.news().is_empty());
        assert_eq!(bench.fake.played(), [2_500, 2_000]);
        bench.fake.has_played(1, None);
        assert_eq!(bench.news(), ["1 spoken: Ok(())"]);

        // The cues follow it too.
        bench.order(Order::Cue(Cue::Listens));
        let whole = sound::peak(&sound::cue(Cue::Listens));
        let cue = bench.fake.played()[2];
        assert!((cue - whole / 4).abs() <= 1, "{cue} of {whole}");
    }

    #[test]
    fn what_plays_is_heard_to_its_end_though_the_rest_cannot_be_made() {
        let mut bench = Bench::new();
        bench.order(Order::Say(1, format!("{FIRST} {REST}").into()));
        bench.fake.has_made(0, 10_000);
        bench.fake.has_not_made(1, "No space left");
        assert_eq!(bench.news(), ["1 sounds"]);
        assert_eq!(bench.fake.plays(), 1);
        bench.fake.has_played(0, None);
        let failed = r#"1 spoken: Err("She could not speak: No space left")"#;
        assert_eq!(bench.news(), [failed]);
        assert!(bench.fake.sound_files().is_empty());
    }

    #[test]
    fn a_speech_is_cut_off_and_one_that_fails_says_why() {
        let mut bench = Bench::new();
        bench.order(Order::Say(1, "One.".into()));
        bench.fake.has_made(0, 1);
        bench.news();
        assert_eq!(bench.fake.plays(), 1);
        bench.order(Order::Say(2, "Two.".into()));
        assert_eq!(bench.fake.plays(), 0);
        // The end of the first is not the second's.
        bench.fake.has_played(0, Some("Killed"));
        assert!(bench.news().is_empty());
        bench.fake.has_made(1, 1);
        bench.news();
        bench.fake.has_played(1, Some("No speaker"));
        let failed = r#"2 spoken: Err("She could not speak: No speaker")"#;
        assert_eq!(bench.news(), [failed]);
        bench.order(Order::Say(3, "Three.".into()));
        bench.fake.has_made(2, 1);
        bench.news();
        assert_eq!(bench.fake.sound_files().len(), 1);
        bench.order(Order::Quiet);
        assert_eq!(bench.fake.plays(), 0);
        assert!(bench.fake.sound_files().is_empty());
    }
}
