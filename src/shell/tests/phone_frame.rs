//! The phone's frame: the list, a thread that begins, the settings, the
//! pairing, and the ways back.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use nsh_core::MountItem;
use nsh_core::prelude::*;
use nsh_testing::Headless;
use serde_json::json;

use super::on_a_phone::phone;
use super::{bounds, count, gone, seconds};
use crate::agent::{Agent, ApprovalRequest, Effort, Event, RequestId, Tool};
use crate::model::catalog::{Asked, Offers};
use crate::model::computer::{Line, Pairing, State};
use crate::model::{Model, Status, ThreadId};
use crate::remote::link::Way;
use crate::remote::link::phone::{Event as LineEvent, Order};
use crate::remote::pairing::{Code, Computer, Key, Place, Secret};
use crate::remote::wire::{Act, Folder, Folders, ToComputer, ToPhone, Want};
use crate::testing::{Fake, document};

const LOGIN: &str = "Fix login";
const CHART: &str = "Chart axis";
const AUDIO: &str = "Gapless playback of Opus";

fn paired(line: Line) -> State {
    let mut state = State::default();
    state.paired = Some(Computer {
        key: Key([1; 32]),
        name: "tower".to_owned(),
        place: Place::default(),
    });
    state.line = line;
    state.version = "0.1.0".into();
    state
}

pub(super) fn there(model: &mut Model) {
    model.computer = Some(paired(Line::There(Way {
        direct: true,
        takes: 23,
        sent: 1_500_000,
        came: 34_200,
    })));
}

fn list(change: fn(&mut Model)) -> Headless {
    let mut app = phone("agents", Arc::default(), change);
    app.wait_for("label:Search threads").unwrap();
    app
}

fn row(title: &str) -> String {
    format!("label:{title}")
}

#[test]
fn the_list_has_who_waits_first_and_answers_it_in_place() {
    let mut app = list(there);
    app.wait_for("text:tower").unwrap();
    app.wait_for("text:3 running").unwrap();
    app.wait_for("text:2 waiting").unwrap();
    let top = |app: &Headless, selector: &str| bounds(app, selector).origin.y.0;
    let asks = top(&app, &format!("label:Open {AUDIO}"));
    let answer = top(&app, "label:Allow once");
    let folder = top(&app, "label:Collapse harbor");
    assert!(asks < answer && answer < folder);
    // Who waits is there once, and not in its folder too.
    let limits = "Rate limit the token endpoint";
    assert_eq!(count(&app, &format!("text:{limits}")), 1);
    assert_eq!(count(&app, &row(limits)), 0);
    assert!(folder < top(&app, &row(LOGIN)));

    app.press("label:Allow once").unwrap();
    gone(&mut app, "label:Allow once");
    gone(&mut app, &format!("label:Open {AUDIO}"));
    app.wait_for(&row(AUDIO)).unwrap();
    app.wait_for("text:4 running").unwrap();
    // It was answered from the list, which still shows.
    assert_eq!(count(&app, "label:Message"), 0);
}

#[test]
fn a_command_is_allowed_from_the_list_only_where_its_end_shows() {
    fn asks(model: &mut Model, words: usize) {
        there(model);
        let asked = ApprovalRequest {
            request: RequestId(9),
            call: None,
            tool: Tool::Command {
                line: format!("echo {}; rm -r .", "a ".repeat(words)).into(),
            },
            reason: "".into(),
            always: true,
        };
        let thread = model.threads.get_mut(&ThreadId(1)).unwrap();
        thread.apply(0, Event::ApprovalAsked(asked));
        assert_eq!(thread.status, Status::AwaitsApproval);
    }
    // The one that waited before is the other.
    let app = list(|model| asks(model, 150));
    assert_eq!(count(&app, "label:Allow once"), 2);
    let app = list(|model| asks(model, 300));
    assert_eq!(count(&app, "label:Allow once"), 1);
    assert_eq!(count(&app, "text:/^This is too long to show here/"), 1);
}

#[test]
fn the_limit_of_a_threads_model_is_in_its_menu_and_leads_to_all_of_them() {
    let mut app = phone("thread-1", Arc::default(), there);
    app.wait_for("label:Message").unwrap();
    app.press("label:What to do with it").unwrap();
    app.press("label:/^Limit: Anthropic 62% . 5 hours . 1h left/")
        .unwrap();
    app.wait_for("text:ANTHROPIC").unwrap();
    app.wait_for("text:87%").unwrap();
    app.back().unwrap();
    gone(&mut app, "text:ANTHROPIC");
    app.wait_for("label:Message").unwrap();
    app.back().unwrap();
    app.press("label:Settings").unwrap();
    app.press("label:/^Usage limits: OpenAI 87%/").unwrap();
    app.wait_for("text:ANTHROPIC").unwrap();
    app.press("label:Back >> nth=1").unwrap();
    gone(&mut app, "text:ANTHROPIC");
    app.wait_for("text:Direct, 23 ms").unwrap();
}

/// The first of what the phone tells its line that `read` knows.
fn told<T>(app: &mut Headless, fake: &Fake, read: impl Fn(Order) -> Option<T>) -> T {
    for _ in 0..100 {
        if let Some(told) = fake.computer_is_told().into_iter().find_map(&read) {
            return told;
        }
        app.run_for(Duration::from_millis(20)).unwrap();
    }
    panic!("it is not told");
}

#[test]
fn a_folder_that_is_in_no_list_is_gone_to_and_added_for_the_new_thread() {
    let fake = Arc::<Fake>::default();
    let mut app = phone("agents", fake.clone(), there);
    app.wait_for("label:New thread").unwrap();
    app.press("label:New thread").unwrap();
    app.press("label:/^Folder: /").unwrap();
    app.press("label:Another folder\u{2026}").unwrap();
    let gives = |app: &mut Headless, asked: &str, folder: &str, found: &[&str]| {
        let (number, want) = told(app, &fake, |order| match order {
            Order::Ask(number, want) => Some((number, want)),
            _ => None,
        });
        let typed = asked.to_owned();
        assert_eq!(want, Want::Folders { typed });
        let found = found.iter().map(|name| Folder {
            name: (*name).to_owned(),
            branch: Some("main".to_owned()),
        });
        let folders = Folders {
            folder: Some(folder.to_owned()),
            found: found.collect(),
            ..Folders::default()
        };
        let given = serde_json::to_vec(&folders).unwrap();
        fake.computer_tells(LineEvent::Given(number, Ok(given)));
    };
    // It begins where the last one was added.
    gives(&mut app, "/nowhere/", "/nowhere", &["orchard"]);
    app.wait_for("label:Add nowhere").unwrap();
    app.press("label:orchard: main").unwrap();
    // What was told is of the folder before.
    assert_eq!(count(&app, "label:Add nowhere"), 0);
    gives(&mut app, "/nowhere/orchard/", "/nowhere/orchard", &[]);
    let adds = |app: &mut Headless| {
        app.wait_for("label:Add orchard").unwrap();
        app.press("label:Add orchard").unwrap();
        app.wait_for("text:Adding it\u{2026}").unwrap();
        told(app, &fake, |order| match order {
            Order::Tell(ToComputer::Do { number, what, .. }) => Some((number, what)),
            _ => None,
        })
    };
    let (number, what) = adds(&mut app);
    let path = "/nowhere/orchard".to_owned();
    assert_eq!(what, Act::AddFolder { path });
    let came = Err("There is no folder there.".to_owned());
    fake.computer_tells(LineEvent::Told(ToPhone::Done { number, came }));
    app.wait_for("text:There is no folder there.").unwrap();

    let (number, _) = adds(&mut app);
    gone(&mut app, "text:There is no folder there.");
    let project = document("project/9", json!({ "folder": "/nowhere/orchard" }));
    fake.computer_tells(LineEvent::Told(project));
    let came = Ok(Some(9));
    fake.computer_tells(LineEvent::Told(ToPhone::Done { number, came }));
    gone(&mut app, "label:Path of the folder");
    let of = "label:orchard";
    app.wait_for(of).unwrap();
    assert!(app.screen().selected(of).unwrap());
}

#[test]
fn the_search_leaves_what_it_finds_and_back_brings_all_again() {
    let mut app = list(there);
    app.press("label:Search threads").unwrap();
    app.type_text("label:Search threads", "axis").unwrap();
    gone(&mut app, &row(LOGIN));
    app.wait_for(&row(CHART)).unwrap();
    // One that waits is found as any other.
    app.clear("label:Search threads").unwrap();
    app.type_text("label:Search threads", "rate limit").unwrap();
    app.wait_for(&row("Rate limit the token endpoint")).unwrap();
    app.type_text("label:Search threads", "nothing is called this")
        .unwrap();
    app.wait_for("text:No threads found.").unwrap();
    app.back().unwrap();
    app.wait_for(&row(LOGIN)).unwrap();
    app.wait_for("text:tower").unwrap();
}

#[test]
fn a_thread_begins_in_the_folder_it_is_begun_in_and_goes_unless_something_is_said() {
    let mut app = list(there);
    let before = count(&app, "label:New thread here");
    app.press("label:New thread here >> nth=1").unwrap();
    app.wait_for("label:Folder: 618player").unwrap();
    app.wait_for("label:Profile: Claude").unwrap();
    app.press("label:Folder: 618player").unwrap();
    app.press("label:lattice").unwrap();
    app.wait_for("label:Folder: lattice").unwrap();
    app.press("label:Profile: Claude").unwrap();
    app.press("label:Google").unwrap();
    app.wait_for("label:Model: Gemini Flash").unwrap();
    app.press("label:Back").unwrap();
    app.wait_for("text:tower").unwrap();
    assert_eq!(count(&app, "label:New thread here"), before);
    assert_eq!(count(&app, "label:New thread"), 1);

    app.press("label:New thread").unwrap();
    app.type_text("label:Message", "Tidy up the logs").unwrap();
    app.press("label:Send").unwrap();
    gone(&mut app, "label:Profile: Claude");
    app.back().unwrap();
    app.wait_for(&row("Tidy up the logs")).unwrap();
}

/// Pi is on the computer too, and no profile is its.
fn beside_pi(model: &mut Model) {
    there(model);
    model.threads.get_mut(&ThreadId(10)).unwrap().session = Some("kept".into());
    let mut catalog = model.offers.of(Agent::Omp).catalog.clone();
    catalog.models.truncate(1);
    catalog.models[0].selector = "acme/one".into();
    catalog.models[0].name = "Acme One".into();
    catalog.default = Some(("acme/one".into(), Effort::Low));
    let asked = Asked::Told;
    *model.offers.of_mut(Agent::Pi) = Offers { catalog, asked };
}

#[test]
fn a_model_of_another_agent_takes_a_new_thread_to_that_one() {
    let mut app = list(beside_pi);
    app.press("label:New thread").unwrap();
    app.press("label:Model: Opus").unwrap();
    app.press("label:Pi").unwrap();
    app.press("label:Acme One").unwrap();
    app.wait_for("label:Model: Acme One").unwrap();
    app.wait_for("label:Profile: Pi").unwrap();
}

#[test]
fn a_begun_thread_says_why_another_agent_cannot_have_it_and_begins_one_with_it() {
    let mut app = phone("thread-10", Arc::default(), beside_pi);
    app.wait_for("label:Message").unwrap();
    app.press("label:What to do with it").unwrap();
    app.press("label:/^Model: /").unwrap();
    app.press("label:Pi").unwrap();
    app.wait_for("text:/^OMP keeps the conversation.* Pi can only begin a new one/")
        .unwrap();
    assert_eq!(count(&app, "label:Acme One"), 0);
    app.press("label:Start a new thread").unwrap();
    app.wait_for("label:Model: Acme One").unwrap();
}

#[test]
fn the_profile_is_in_a_threads_menu_only_where_it_could_have_another() {
    let menu = |change| {
        let mut app = phone("thread-10", Arc::default(), change);
        app.wait_for("label:Message").unwrap();
        app.press("label:What to do with it").unwrap();
        app.wait_for("label:/^Model: /").unwrap();
        count(&app, "label:/^Profile: /")
    };
    assert_eq!(menu(there), 1);
    assert_eq!(menu(|model| model.settings.profiles.truncate(1)), 0);
}

#[test]
fn back_closes_what_is_open_then_the_page_and_ends_at_the_list() {
    let mut app = list(there);
    app.press("label:Settings").unwrap();
    app.wait_for("text:Direct, 23 ms").unwrap();
    app.wait_for("text:1.5 MB sent, 34.2 KB received").unwrap();
    app.press("label:Theme: Dark Modern").unwrap();
    app.wait_for("label:Light Modern").unwrap();
    app.back().unwrap();
    gone(&mut app, "label:Light Modern");
    app.wait_for("text:Direct, 23 ms").unwrap();
    app.back().unwrap();
    app.wait_for(&row(LOGIN)).unwrap();
    // There it is Home's to do, and the app stays as it is.
    app.back().unwrap();
    seconds(&mut app, 1);
    app.wait_for(&row(LOGIN)).unwrap();
}

#[test]
fn a_long_press_opens_the_menu_and_not_the_thread() {
    let mut app = list(there);
    app.long_press(&format!("text:{LOGIN}")).unwrap();
    app.press("label:Snooze").unwrap();
    app.press("text:/^Tomorrow/").unwrap();
    gone(&mut app, &row(LOGIN));
    app.press("label:Expand Snoozed \u{b7} 1").unwrap();
    app.press("label:Bring back").unwrap();
    app.wait_for(&row(LOGIN)).unwrap();
    assert_eq!(count(&app, "label:Message"), 0);
}

#[test]
fn the_computer_is_told_of_while_it_is_not_there_and_is_forgotten_by_a_second_press() {
    let mut app = list(|model| {
        let why = "The network has no way to it.".into();
        model.computer = Some(paired(Line::Away { since: 0, why }));
    });
    app.wait_for("text:/^Offline since/").unwrap();
    app.wait_for("text:/^The network has no way to it\\. What you do here reaches it/")
        .unwrap();
    app.press("label:Settings").unwrap();
    app.press("label:Forget this computer\u{2026}").unwrap();
    app.wait_for("label:Forget tower").unwrap();
    app.press("label:Keep it").unwrap();
    gone(&mut app, "label:Forget tower");
}

#[test]
fn a_phone_that_knows_no_computer_says_how_to_pair_and_why_it_did_not() {
    let mut app = phone("agents", Arc::default(), |model| {
        let mut state = State::default();
        state.pairing = Pairing::Failed("The code is too old.".into());
        model.computer = Some(state);
    });
    app.wait_for("text:The code is too old.").unwrap();
    assert_eq!(count(&app, "label:Pair"), 0);
    app.type_text("label:Code", "618").unwrap();
    app.wait_for("label:Pair").unwrap();
    app.back().unwrap();
    app.wait_for("label:Code").unwrap();
}

#[test]
fn a_link_shows_whose_computer_it_is_of_and_what_goes_before_anything_is_done() {
    let mut app = phone("agents", Arc::default(), |model| {
        there(model);
        let computer = Computer {
            key: Key([2; 32]),
            name: "elsewhere".to_owned(),
            place: Place::default(),
        };
        let secret = Secret([1; 16]);
        let code = Box::new(Code { computer, secret });
        model.computer.as_mut().unwrap().pairing = Pairing::Asked(code);
    });
    app.wait_for("text:/pair with \u{201c}elsewhere\u{201d}/")
        .unwrap();
    app.wait_for("text:/^This phone would leave tower\\./")
        .unwrap();
    assert_eq!(count(&app, &row(LOGIN)), 0);
    app.wait_for("label:Pair with elsewhere").unwrap();
    app.back().unwrap();
    app.wait_for(&row(LOGIN)).unwrap();
    app.wait_for("text:tower").unwrap();
}

#[test]
fn nothing_is_under_the_keyboard_or_the_systems_bars_however_large_the_text() {
    let mut app = list(there);
    app.set_environment("a phone", |environment| {
        environment.safe_area.top = px(30.0);
        environment.safe_area.bottom = px(24.0);
        environment.font_scale = 2.0;
    })
    .unwrap();
    let ends = |app: &Headless, selector: &str| {
        let of = bounds(app, selector);
        (of.origin.y + of.size.height).0
    };
    assert_eq!(bounds(&app, "label:Settings").origin.y.0, 30.0);
    assert_eq!(ends(&app, "label:New thread"), 915.0 - 24.0);
    // A row grows with what it says.
    let time = format!("{} >> text:Working", row(LOGIN));
    assert!(ends(&app, &time) < ends(&app, &row(LOGIN)));
    assert!(bounds(&app, &row(LOGIN)).size.height.0 > 62.0);
    app.press("label:New thread").unwrap();
    app.wait_for("label:Message").unwrap();
    // What is over it goes along with it, laid out once.
    let slides = Arc::new(AtomicUsize::new(0));
    let seen = slides.clone();
    app.observe(move |_, batch| {
        let slide = |item: &&MountItem| {
            let MountItem::LayoutAnimation(animation) = item else {
                return false;
            };
            animation.update.is_some_and(|of| of.duration_ms == 250.0)
        };
        seen.fetch_add(batch.items.iter().filter(slide).count(), Ordering::Relaxed);
    });
    app.set_environment("the keyboard", |environment| {
        environment.keyboard_height = px(320.0);
        environment.keyboard_duration = 250.0;
    })
    .unwrap();
    assert_eq!(slides.load(Ordering::Relaxed), 1);
    assert!(ends(&app, "label:Message") <= 915.0 - 320.0);
}
