//! OMP as what hears the microphone and writes down what is said: one
//! process for the whole app, apart from the threads', as dictation has to
//! be on in its settings.
//!
//! It is started as someone first speaks, kept so that the next time is
//! quick, and given up once it rested for [`RESTS`] or is to run with
//! something else. The microphone is open from when it says so to when it is
//! told to stop, and closes with the process, which is killed if it does not
//! leave: one that hangs may still have it. So nothing is waited for without
//! end ([`Link::until`]).

use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::own;
use super::process::{Ends, Frame, Line, Pipe, Programs};
use super::voice_engines::{self, Launch};
use crate::agent::Millis;
use crate::model::settings::Voice;
use crate::model::voice::{News, Order};

/// How long the process stays with nothing to do: it takes some hundred
/// megabytes.
const RESTS: Millis = 5 * 60_000;

/// How long the microphone may take to open: an engine may have to be
/// loaded first.
const OPENS: Millis = 60_000;
/// How long the words may take, once the microphone is told to close: they
/// may come from far away.
const WRITES: Millis = 60_000;
/// The same where nobody waits for them.
const DROPS: Millis = 2_000;

const NOT_OPEN: &str = "The microphone did not open in time.";

/// Something the process said.
#[derive(Debug)]
pub(crate) struct Heard {
    /// The number of the process: an earlier one has nothing more to say.
    run: u32,
    frame: Frame,
}

pub(crate) struct Dictation {
    programs: Arc<dyn Programs>,
    /// Takes what the process says to whoever gives it to [`Dictation::take`].
    heard: UnboundedSender<Heard>,
    link: Option<Link>,
    /// The number of the last process.
    run: u32,
    /// The capture that begins once the one under way is over, as OMP has
    /// one at a time, and once it is known what it runs with.
    next: Option<Next>,
}

struct Next {
    capture: u32,
    voice: Voice,
    launch: Option<Result<Launch, String>>,
}

/// The process.
struct Link {
    pipe: Box<dyn Pipe>,
    /// What it runs with.
    voice: Voice,
    launch: Launch,
    /// The capture under way, until it told how that ended.
    capture: Option<u32>,
    /// By when it has to answer, and what it did not do else.
    until: Option<(Millis, &'static str)>,
    rests_since: Millis,
}

impl Dictation {
    pub(crate) fn new(programs: Arc<dyn Programs>, heard: UnboundedSender<Heard>) -> Self {
        Self {
            programs,
            heard,
            link: None,
            run: 0,
            next: None,
        }
    }

    /// What it takes to run with `voice`, which is found out off the UI's
    /// thread, for [`Dictation::launched`].
    pub(crate) fn launch(voice: &Voice) -> Result<Launch, String> {
        voice_engines::launch(voice)
    }

    pub(crate) fn order(&mut self, now: Millis, order: Order) {
        match order {
            Order::Start(capture, voice) => {
                self.next = Some(Next {
                    capture,
                    voice,
                    launch: None,
                });
            }
            Order::Stop(capture) => {
                self.stop(capture, now + WRITES);
            }
            Order::Drop(capture) => {
                self.next.take_if(|next| next.capture == capture);
                self.stop(capture, now + DROPS);
            }
        }
    }

    /// Has the microphone closed; told again, it only has less time for it.
    fn stop(&mut self, capture: u32, until: Millis) {
        if let Some(link) = &mut self.link
            && link.capture == Some(capture)
        {
            link.pipe
                .send(Line::Json(json!({ "type": "dictation_stop" })));
            link.until = Some((until, "What was said was not written down in time."));
        }
    }

    /// What the capture is to run with is known.
    pub(crate) fn launched(
        &mut self,
        now: Millis,
        capture: u32,
        launch: Result<Launch, String>,
        news: &mut Vec<(u32, News)>,
    ) {
        // It may have been given up meanwhile.
        if let Some(next) = self.next.as_mut().filter(|next| next.capture == capture) {
            next.launch = Some(launch);
            self.go_on(now, news);
        }
    }

    /// Takes in what the process said.
    pub(crate) fn take(&mut self, now: Millis, heard: Heard, news: &mut Vec<(u32, News)>) {
        let Heard { run, frame } = heard;
        let Some(link) = self.link.as_mut().filter(|_| run == self.run) else {
            return;
        };
        let told = match frame {
            Frame::Gone(why) => {
                let capture = link.capture;
                self.link = None;
                let ended = News::Ended {
                    words: String::new(),
                    error: Some(why),
                };
                capture.map(|capture| (capture, ended))
            }
            Frame::Said(said) => link.capture.and_then(|capture| {
                let told = read(&said, capture)?;
                if told == News::Recording {
                    // Unless it is to stop already.
                    link.until.take_if(|(_, late)| *late == NOT_OPEN);
                }
                if matches!(told, News::Ended { .. }) {
                    link.capture = None;
                    link.until = None;
                    link.rests_since = now;
                }
                Some((capture, told))
            }),
        };
        let ended = matches!(told, Some((_, News::Ended { .. })));
        news.extend(told);
        if ended {
            self.go_on(now, news);
        }
    }

    /// Gives the process up once it rested, or `voice` is not what it runs
    /// with, and one that does not answer.
    pub(crate) fn tidy(&mut self, now: Millis, voice: &Voice, news: &mut Vec<(u32, News)>) {
        let late = |link: &mut Link| link.until.is_some_and(|(until, _)| now >= until);
        if let Some(link) = self.link.take_if(late) {
            link.pipe.kill();
            if let (Some(capture), Some((_, why))) = (link.capture, link.until) {
                let ended = News::Ended {
                    words: String::new(),
                    error: Some(why.to_owned()),
                };
                news.push((capture, ended));
            }
            self.go_on(now, news);
        }
        self.link.take_if(|link| {
            let rests = link.capture.is_none();
            rests && (now - link.rests_since >= RESTS || link.voice != *voice)
        });
    }

    /// The app ends, and could not see to it later that the microphone is
    /// closed.
    pub(crate) fn end(&mut self) {
        self.next = None;
        if let Some(link) = self.link.take() {
            link.pipe.kill();
        }
    }

    /// Begins the capture that waits, unless something keeps it.
    fn go_on(&mut self, now: Millis, news: &mut Vec<(u32, News)>) {
        let busy = |link: &Link| link.capture.is_some();
        if self.link.as_ref().is_some_and(busy) {
            return;
        }
        let Some(Next {
            capture,
            voice,
            launch: Some(launch),
        }) = self.next.take_if(|next| next.launch.is_some())
        else {
            return;
        };
        match launch.and_then(|launch| self.link(now, voice, launch)) {
            Ok(link) => {
                link.capture = Some(capture);
                link.until = Some((now + OPENS, NOT_OPEN));
                let id = capture.to_string();
                link.pipe.send(Line::Json(
                    json!({ "id": id, "type": "dictation_start", "captureId": id }),
                ));
            }
            Err(why) => news.push((
                capture,
                News::Ended {
                    words: String::new(),
                    error: Some(why),
                },
            )),
        }
    }

    /// The process, to run with `voice`: the one there is or, where that
    /// runs with something else, another.
    fn link(&mut self, now: Millis, voice: Voice, launch: Launch) -> Result<&mut Link, String> {
        let same = |link: &Link| {
            link.voice == voice && link.launch.args == launch.args && link.launch.env == launch.env
        };
        let link = match self.link.take() {
            Some(link) if same(&link) => link,
            // The old one is gone before the next one opens the microphone.
            old => {
                drop(old);
                self.start(now, voice, launch)?
            }
        };
        Ok(self.link.insert(link))
    }

    fn start(&mut self, now: Millis, voice: Voice, launch: Launch) -> Result<Link, String> {
        self.run += 1;
        let run = self.run;
        let heard = self.heard.clone();
        // It has nothing to do with any project.
        let folder = own::nowhere()?;
        let pipe = self.programs.start(
            &folder.to_string_lossy(),
            &launch.args,
            &launch.env,
            Ends::Soon,
            Box::new(move |frame| {
                // Nobody listens any more as the app closes.
                let _ = heard.send(Heard { run, frame });
            }),
        )?;
        Ok(Link {
            pipe,
            voice,
            launch,
            capture: None,
            until: None,
            rests_since: now,
        })
    }
}

/// What a frame tells of the capture of this number. The rest of what a
/// process says is of no use here.
fn read(said: &Value, capture: u32) -> Option<News> {
    let text = |key: &str| said[key].as_str().map(str::to_owned);
    let id = capture.to_string();
    if said["type"] == "response" {
        // One that began tells of its end itself.
        let refused = said["id"] == *id && said["success"] == false;
        return refused.then(|| News::Ended {
            words: String::new(),
            error: Some(text("error").unwrap_or_else(|| "It did not start.".to_owned())),
        });
    }
    if said["captureId"] != *id {
        return None;
    }
    match said["type"].as_str()? {
        "dictation_state" if said["state"] == "recording" => Some(News::Recording),
        "dictation_levels" => Some(News::Level(said["level"].as_f64()? as f32)),
        "dictation_transcript" => Some(News::Words(text("text")?)),
        "dictation_end" => Some(News::Ended {
            words: text("text").unwrap_or_default(),
            error: text("error"),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    use super::*;
    use crate::testing::Fake;

    struct Bench {
        fake: Arc<Fake>,
        dictation: Dictation,
        hears: UnboundedReceiver<Heard>,
        news: Vec<(u32, News)>,
    }

    impl Bench {
        fn new() -> Self {
            let fake = Arc::new(Fake::default());
            let (heard, hears) = unbounded_channel();
            Self {
                dictation: Dictation::new(fake.clone(), heard),
                fake,
                hears,
                news: Vec::new(),
            }
        }

        fn start(&mut self, capture: u32, voice: &Voice) {
            self.dictation
                .order(0, Order::Start(capture, voice.clone()));
            let launch = Launch {
                args: vec!["--mode".to_owned(), "rpc-ui".to_owned()],
                env: Vec::new(),
            };
            self.dictation
                .launched(0, capture, Ok(launch), &mut self.news);
        }

        fn tidy(&mut self, now: Millis, voice: &Voice) {
            self.dictation.tidy(now, voice, &mut self.news);
        }

        /// What came of all the processes said.
        fn news(&mut self) -> Vec<(u32, News)> {
            while let Ok(heard) = self.hears.try_recv() {
                self.dictation.take(0, heard, &mut self.news);
            }
            std::mem::take(&mut self.news)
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
    fn end(capture: &str, text: &str) -> Value {
        json!({ "type": "dictation_end", "captureId": capture, "text": text })
    }

    fn ended(words: &str, error: Option<&str>) -> News {
        News::Ended {
            words: words.to_owned(),
            error: error.map(str::to_owned),
        }
    }

    #[test]
    fn one_process_hears_one_capture_after_the_other() {
        let mut bench = Bench::new();
        let voice = Voice::default();
        bench.start(1, &voice);
        for said in [
            json!({ "type": "ready", "protocolVersion": 1 }),
            json!({ "type": "extension_ui_request", "id": "1600", "method": "setWidget", "widgetKey": "a" }),
            json!({ "type": "dictation_state", "captureId": "1", "state": "starting" }),
            json!({ "type": "dictation_state", "captureId": "1", "state": "recording" }),
            json!({ "id": "1", "type": "response", "command": "dictation_start", "success": true }),
            json!({ "type": "dictation_levels", "captureId": "1", "level": 0.25 }),
            json!({ "type": "dictation_transcript", "captureId": "1", "text": "and so" }),
        ] {
            bench.fake.says(said);
        }
        let news = [
            News::Recording,
            News::Level(0.25),
            News::Words("and so".to_owned()),
        ];
        assert_eq!(bench.news(), news.map(|news| (1, news)));

        // Another waits for the end of the first, and one that is given up
        // meanwhile never begins.
        bench.dictation.order(0, Order::Stop(1));
        bench.start(2, &voice);
        bench.dictation.order(0, Order::Drop(2));
        bench.start(3, &voice);
        assert_eq!(bench.told(), ["dictation_start", "dictation_stop"]);
        bench.fake.says(end("1", "And so."));
        assert_eq!(bench.news(), [(1, ended("And so.", None))]);
        assert_eq!(bench.told(), ["dictation_start"]);
        assert_eq!(bench.fake.started(), 1);
        // Not where others could put code for OMP to run.
        let nowhere = own::nowhere().unwrap();
        assert_eq!(bench.fake.folder(), nowhere.to_str().unwrap());
        bench.fake.says(end("3", "On."));
        assert_eq!(bench.news(), [(3, ended("On.", None))]);
    }

    #[test]
    fn a_capture_ends_as_it_is_refused_or_its_process_dies() {
        let mut bench = Bench::new();
        let voice = Voice::default();
        bench.start(1, &voice);
        bench.fake.says(json!({
            "id": "1", "type": "response", "command": "dictation_start",
            "success": false, "error": "No microphone",
        }));
        assert_eq!(bench.news(), [(1, ended("", Some("No microphone")))]);

        bench.start(2, &voice);
        bench.dictation.order(0, Order::Drop(2));
        bench.start(3, &voice);
        bench.fake.is_gone(0, "It broke.");
        assert_eq!(bench.news(), [(2, ended("", Some("It broke.")))]);
        // The one that waited has a process of its own, and what the first
        // still says is not of it.
        assert_eq!((bench.fake.started(), bench.told().len()), (2, 1));
        bench.fake.says_from(0, end("3", "Late"));
        assert_eq!(bench.news(), []);
    }

    #[test]
    fn a_process_goes_as_it_rested_or_is_to_run_with_something_else() {
        let mut bench = Bench::new();
        let voice = Voice::default();
        let other = Voice {
            language: "de".into(),
            ..voice.clone()
        };
        bench.start(1, &voice);
        bench
            .fake
            .says(json!({ "type": "dictation_state", "captureId": "1", "state": "recording" }));
        bench.news();
        // Never while it listens.
        bench.tidy(RESTS, &other);
        assert!(!bench.fake.ended(0));
        bench.fake.says(end("1", ""));
        bench.news();
        bench.tidy(RESTS - 1, &voice);
        assert!(!bench.fake.ended(0));
        bench.start(2, &other);
        assert!(bench.fake.ended(0));
        bench.fake.says(end("2", ""));
        bench.news();
        bench.tidy(RESTS, &other);
        assert!(bench.fake.ended(1));
    }

    #[test]
    fn one_that_does_not_answer_is_ended_and_the_next_one_begins() {
        let voice = Voice::default();
        // It never says that the microphone is open, that it wrote down what
        // was said, or that it is done with what nobody wants.
        for (order, patience, why) in [
            (None, OPENS, NOT_OPEN),
            (
                Some(Order::Stop(1)),
                WRITES,
                "What was said was not written down in time.",
            ),
            (
                Some(Order::Drop(1)),
                DROPS,
                "What was said was not written down in time.",
            ),
        ] {
            let mut bench = Bench::new();
            bench.start(1, &voice);
            if let Some(order) = order {
                bench.fake.says(
                    json!({ "type": "dictation_state", "captureId": "1", "state": "recording" }),
                );
                bench.news();
                // While one speaks nothing has to come.
                bench.tidy(10 * OPENS, &voice);
                bench.dictation.order(0, order);
            }
            bench.start(2, &voice);
            bench.tidy(patience - 1, &voice);
            assert!(!bench.fake.killed());
            assert_eq!(bench.news(), []);
            assert_eq!(bench.fake.started(), 1);
            bench.tidy(patience, &voice);
            assert_eq!(bench.news(), [(1, ended("", Some(why)))]);
            assert!(bench.fake.ended(0));
            assert_eq!(bench.fake.started(), 2);
            assert_eq!(bench.told(), ["dictation_start"]);
        }
    }

    #[test]
    fn who_gives_up_waiting_for_the_words_waits_no_longer_for_the_process() {
        let mut bench = Bench::new();
        let voice = Voice::default();
        bench.start(1, &voice);
        bench.dictation.order(0, Order::Stop(1));
        bench.dictation.order(5_000, Order::Drop(1));
        bench.tidy(5_000 + DROPS, &voice);
        assert!(bench.fake.ended(0));

        // Nor does the app as it ends.
        bench.start(2, &voice);
        bench.dictation.end();
        assert!(bench.fake.killed() && bench.fake.ended(1));
    }
}
