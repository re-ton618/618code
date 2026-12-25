//! A phone's app on a line that the test is the other end of, with no more on
//! its screen than the model says.

use std::cell::{Cell, RefCell};
use std::sync::Mutex;

use nsh_core::platform::{Network, NetworkKind};
use nsh_engine::{CacheLocation, CacheOptions, Clock, EngineConfig, Root};
use nsh_testing::{Headless, MemoryStorage};
use serde_json::json;
use tokio::sync::mpsc::unbounded_channel;

use super::*;
use crate::agents::Reached as Agents;
use crate::model::threads::Message as ThreadMessage;
use crate::model::windows::Message as WindowMessage;
use crate::model::{EntryId, Model, ThreadId, WindowId};
use crate::remote::docs::Change;
use crate::remote::link::{Carrier, Line, computer as desk};
use crate::remote::pairing::{Code, Computer, Key, Place, Secret};
use crate::remote::wire::{Act, Said, ToPhone};
use crate::store::Picture;
use crate::testing::{Fake, Folder};
use crate::ui::button;

/// How long what the disk or a thread has to do may take.
const SOON: Duration = Duration::from_secs(5);

/// The other end.
struct Far {
    orders: UnboundedReceiver<LineOrder>,
    events: UnboundedSender<Event>,
}

/// Each app of the tests, by its number, leaves its own here.
static ENDS: Mutex<Vec<Option<Far>>> = Mutex::new(Vec::new());

struct Wire(usize);

impl Carrier for Wire {
    fn computer(&self, _: std::path::PathBuf) -> Line<desk::Order, desk::Event> {
        unreachable!("this is the phone's app")
    }

    fn phone(&self, _: std::path::PathBuf) -> Line<LineOrder, Event> {
        let (orders, told) = unbounded_channel();
        let (events, hears) = unbounded_channel();
        let far = Far {
            orders: told,
            events,
        };
        ENDS.lock().unwrap()[self.0] = Some(far);
        Line {
            orders,
            events: hears,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Props)]
struct PocketProps {
    end: Prop<u32>,
}

#[component]
fn Pocket(props: PocketProps) -> impl IntoElement {
    let end = props.end.get_untracked() as usize;
    let epoch = Store::epoch();
    let settings = storage::load_settings();
    let mut model = Model::new(settings, &storage::load_work(), epoch, None);
    model.restore_computer(storage::load_computer(), storage::load_copy(), epoch);
    let fake: Arc<Fake> = Arc::default();
    let computer = crate::Computer {
        editors: fake.clone(),
        shells: fake.clone(),
        awake: fake.clone(),
        places: crate::ledger::Places::default(),
        carrier: Arc::new(Wire(end)),
    };
    let reached = Agents {
        omp: fake.clone(),
        pi: fake,
    };
    let store = Store::new(model, epoch, reached, computer, unbounded_channel().1);
    let id = ThreadId(1);
    let press = |label: &'static str, does: Vec<Message>| {
        button(label, move || {
            does.iter().cloned().for_each(|of| store.dispatch(of));
        })
    };
    let tab = crate::model::tabs::Kind::Thread(id);
    let titles = store.select(|model| {
        let titles = model.threads.values().map(|of| of.title.to_string());
        format!("list: {}", titles.collect::<Vec<_>>().join(", "))
    });
    let waits = store.select(|model| format!("waits: {}", computer::on_its_way(model)));
    let says = store.last_line(id);
    let stays = store.stays_in_touch();
    // The same address, in two texts.
    let pictures = [0, 1].map(|entry| {
        let picture = store.picture(id, EntryId(entry), "shot.png".into());
        text(move || match picture.get() {
            Picture::Looking => format!("picture {entry}: looks"),
            Picture::Shown { width, height, .. } => format!("picture {entry}: {width} x {height}"),
            Picture::Missing(why) => format!("picture {entry}: {why}"),
        })
    });
    view()
        .child(text(move || titles.get()))
        .child(text(move || waits.get()))
        .child(text(move || format!("says: {}", says.get())))
        .child(text(move || format!("stays: {:?}", stays.get())))
        .children(pictures)
        .child(press(
            "Scan",
            vec![Message::Computer(ComputerMessage::CodeGiven(
                code().to_string(),
            ))],
        ))
        .child(press(
            "Open",
            vec![Message::Windows(WindowMessage::Show(WindowId::MAIN, tab))],
        ))
        .child(press(
            "Send",
            vec![
                Message::Threads(ThreadMessage::DraftChanged(id, "Hello.".to_owned())),
                Message::Threads(ThreadMessage::Sent(id)),
            ],
        ))
}

struct Phone {
    app: Headless,
    far: Far,
}

impl Phone {
    fn start(storage: Arc<MemoryStorage>) -> Self {
        Self::start_in(storage, None)
    }

    /// With a folder for what it can get again.
    fn start_in(storage: Arc<MemoryStorage>, cache: Option<PathBuf>) -> Self {
        let end = {
            let mut ends = ENDS.lock().unwrap();
            ends.push(None);
            ends.len() - 1
        };
        let root = Root::new::<Pocket>(move || PocketProps {
            end: (end as u32).into(),
        });
        let mut config = EngineConfig::new(root);
        config.storage = Some(storage);
        config.cache = CacheOptions::at(cache.map_or(CacheLocation::Off, CacheLocation::Dir));
        let began = std::time::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        config.clock = Clock::manual(began);
        let mut app = Headless::start(config).unwrap();
        app.wait_for("label:Open").unwrap();
        let far = ENDS.lock().unwrap()[end].take().unwrap();
        Self { app, far }
    }

    fn tells(&mut self, events: impl IntoIterator<Item = Event>) {
        for event in events {
            self.far.events.send(event).unwrap();
        }
        self.app.run_for(Duration::from_millis(100)).unwrap();
    }

    fn orders(&mut self) -> Vec<LineOrder> {
        self.app.run_for(Duration::from_millis(100)).unwrap();
        std::iter::from_fn(|| self.far.orders.try_recv().ok()).collect()
    }

    /// The picture that is asked for, once it was looked for on the phone, which
    /// takes its time on a computer that is busy.
    fn asks(&mut self) -> (u64, u32) {
        let (orders, found) = (&mut self.far.orders, Cell::new(None));
        let orders = RefCell::new(orders);
        let is_asked = |_: &nsh_testing::Screen| {
            let new = std::iter::from_fn(|| orders.borrow_mut().try_recv().ok());
            found.set(found.get().or_else(|| asked(new.collect())));
            found.get().is_some()
        };
        let took = self
            .app
            .wait_until("a picture is asked for", SOON, is_asked);
        took.unwrap();
        found.get().unwrap()
    }
}

fn desk() -> Computer {
    Computer {
        key: Key([7; 32]),
        name: "Desk".into(),
        place: Place::default(),
    }
}

fn code() -> Code {
    // Any key that is one.
    let key = iroh::SecretKey::from_bytes(&[7; 32]).public();
    Code {
        computer: Computer {
            key: Key(*key.as_bytes()),
            ..desk()
        },
        secret: Secret([1; 16]),
    }
}

fn all() -> [Event; 2] {
    let set = crate::remote::docs::fields(&json!({"project": 0, "title": "Fix login",
        "setup": {"profile": 0, "agent": "omp", "model": "a", "effort": "low",
            "permission": "ask"},
        "status": "idle", "begun": true, "says": "All done."}));
    let change = |name: &str, set| Change {
        name: name.to_owned(),
        set,
        ..Change::default()
    };
    let project = crate::remote::docs::fields(&json!({"folder": "/a/harbor"}));
    let docs = vec![change("project/0", project), change("thread/1", set)];
    [ToPhone::Is(docs), ToPhone::Whole].map(Event::Told)
}

fn number_of(orders: &[LineOrder]) -> Option<u64> {
    orders.iter().find_map(|order| match order {
        LineOrder::Tell(ToComputer::Do {
            number,
            what: Act::Send { text, .. },
            ..
        }) if text == "Hello." => Some(*number),
        _ => None,
    })
}

#[test]
fn a_phone_is_paired_by_a_code_and_a_message_outlives_the_app_that_had_no_line() {
    let storage = MemoryStorage::new(None);
    let mut phone = Phone::start(storage.clone());
    // Nothing is on the network before there is a computer.
    assert!(phone.orders().is_empty());
    let code = code();
    phone.app.press("label:Scan").unwrap();
    let orders = phone.orders();
    assert!(
        matches!(&orders[..], [LineOrder::Pair(of, _)] if *of == code),
        "{orders:?}"
    );
    phone.tells([Event::Paired(desk()), Event::Came]);
    phone.tells(all());
    phone.app.wait_for("text:list: Fix login").unwrap();
    phone.app.wait_for("text:says: All done.").unwrap();
    let orders = phone.orders();
    assert!(
        orders
            .iter()
            .any(|of| matches!(of, LineOrder::Reach { eager: true, .. }))
    );
    assert!(
        orders
            .iter()
            .any(|of| matches!(of, LineOrder::Tell(ToComputer::Hello { .. })))
    );

    phone.app.press("label:Open").unwrap();
    let orders = phone.orders();
    let opens = |of: &LineOrder| matches!(of, LineOrder::Tell(ToComputer::Open { .. }));
    assert!(orders.iter().any(opens), "{orders:?}");
    let entry = json!({"at": 0, "kind": {"assistant": {"text": "First.", "streaming": false}}});
    phone.tells([Event::Told(ToPhone::Said(Said {
        thread: 1,
        length: 1,
        changes: 1,
        anew: true,
        entries: vec![(0, serde_json::from_value(entry).unwrap())],
        ..Said::default()
    }))]);
    phone.app.wait_for("text:says: First.").unwrap();
    phone.app.run_for(COPY_KEEPS).unwrap();

    phone.tells([Event::Left("No network.".to_owned())]);
    phone.app.press("label:Send").unwrap();
    phone.app.wait_for("text:waits: 1").unwrap();
    assert_eq!(number_of(&phone.orders()), None);
    // The system ends it without a word.
    drop(phone);

    let mut phone = Phone::start(storage);
    phone.app.wait_for("text:list: Fix login").unwrap();
    phone.app.wait_for("text:waits: 1").unwrap();
    let orders = phone.orders();
    assert!(
        matches!(&orders[..], [LineOrder::Reach { computer, eager: true }] if *computer == desk()),
        "{orders:?}"
    );
    phone.tells([Event::Came]);
    phone.tells(all());
    let number = number_of(&phone.orders()).expect("it is told");
    let came = Ok(None);
    phone.tells([Event::Told(ToPhone::Done { number, came })]);
    phone.app.wait_for("text:waits: 0").unwrap();
}

#[test]
fn the_line_rests_in_the_background_and_is_looked_for_as_the_user_or_a_network_is_back() {
    let mut phone = Phone::start(MemoryStorage::new(None));
    phone.tells([Event::Paired(desk())]);
    let eager = |orders: &[LineOrder]| match orders {
        [LineOrder::Reach { eager, .. }] => *eager,
        _ => panic!("{orders:?}"),
    };
    assert!(eager(&phone.orders()));
    let is = |phone: &mut Phone, state| {
        phone
            .app
            .set_environment("it changes", |of| of.lifecycle = state)
            .unwrap();
    };
    is(&mut phone, Lifecycle::Background);
    assert!(!eager(&phone.orders()));
    phone.app.run_for(RESTS).unwrap();
    let orders = phone.orders();
    assert!(matches!(orders[..], [LineOrder::Rest]), "{orders:?}");
    is(&mut phone, Lifecycle::Active);
    assert!(eager(phone.orders().last_chunk::<1>().unwrap()));
    phone
        .app
        .set_environment("it changes", |of| {
            of.network = Network::new(NetworkKind::Cellular)
        })
        .unwrap();
    assert!(eager(&phone.orders()));
    phone.tells([Event::Refused]);
    assert!(matches!(phone.orders()[..], [LineOrder::Rest]));
}

#[test]
fn the_app_stays_until_what_came_of_the_last_agent_was_told() {
    let mut phone = Phone::start(MemoryStorage::new(None));
    phone.tells([Event::Paired(desk()), Event::Came]);
    phone.tells(all());
    phone.app.wait_for("text:stays: None").unwrap();
    let mut is = |status: &str, stays: &str| {
        let set = crate::remote::docs::fields(&json!({ "status": status }));
        let change = Change {
            name: "thread/1".to_owned(),
            set,
            ..Change::default()
        };
        phone.tells([Event::Told(ToPhone::Is(vec![change]))]);
        phone.app.wait_for(stays).unwrap();
    };
    is("running", "text:stays: Some(1)");
    is("idle", "text:stays: Some(0)");
    is("running", "text:stays: Some(1)");
    is("idle", "text:stays: Some(0)");
    phone.app.run_for(LINGERS).unwrap();
    phone.app.wait_for("text:stays: None").unwrap();
}

#[test]
fn the_computer_is_looked_for_again_once_another_did_not_let_the_phone_in() {
    let mut phone = Phone::start(MemoryStorage::new(None));
    phone.tells([Event::Paired(desk()), Event::Came]);
    phone.orders();
    phone.app.press("label:Scan").unwrap();
    assert!(matches!(phone.orders()[..], [LineOrder::Pair(..)]));
    // That would have the line give up the pairing.
    phone
        .app
        .set_environment("it changes", |of| {
            of.network = Network::new(NetworkKind::Cellular)
        })
        .unwrap();
    assert!(phone.orders().is_empty());
    phone.tells([Event::NotPaired("Too old.".to_owned())]);
    let orders = phone.orders();
    assert!(
        matches!(&orders[..], [LineOrder::Reach { computer, .. }] if *computer == desk()),
        "{orders:?}"
    );
}

fn png(width: u32) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let drawn = image::DynamicImage::new_rgb8(width, 3);
    drawn.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// Texts of the thread that say these, of which the last may go on.
fn says(texts: &[&str], goes_on: bool) -> Event {
    let entry = |(at, text): (usize, &&str)| {
        let streaming = goes_on && at + 1 == texts.len();
        let kind = json!({ "assistant": { "text": text, "streaming": streaming } });
        json!([at, { "at": 5, "kind": kind }])
    };
    let entries: Vec<_> = texts.iter().enumerate().map(entry).collect();
    let said = json!({ "thread": 1, "length": texts.len(), "anew": true, "entries": entries });
    Event::Told(ToPhone::Said(serde_json::from_value(said).unwrap()))
}

/// The picture that is asked for, by the entry it is in.
fn asked(orders: Vec<LineOrder>) -> Option<(u64, u32)> {
    orders.into_iter().find_map(|order| match order {
        LineOrder::Ask(number, Want::Picture { entry, address, .. }) => {
            assert_eq!(address, "shot.png");
            Some((number, entry))
        }
        _ => None,
    })
}

#[test]
fn a_picture_is_asked_for_as_the_line_is_there_and_never_again() {
    let folder = Folder::new("phone-pictures", &[("a", "")]);
    let storage = MemoryStorage::new(None);
    let mut phone = Phone::start_in(storage.clone(), Some(folder.to_path_buf()));
    phone.tells([Event::Paired(desk())]);
    assert_eq!(asked(phone.orders()), None);
    phone.app.wait_for("text:picture 0: looks").unwrap();
    phone.tells([Event::Came]);
    phone.tells(all());
    phone.app.press("label:Open").unwrap();
    phone.tells([says(&["One."], false)]);
    let (number, _) = phone.asks();
    phone.tells([Event::Given(number, Ok(png(4)))]);
    phone.app.wait_for("text:picture 0: 4 x 3").unwrap();

    // Another text has another one at the same address, also as it is written.
    phone.tells([says(&["One.", "Two"], true)]);
    let (number, entry) = phone.asks();
    assert_eq!(entry, 1);
    phone.tells([Event::Given(number, Ok(png(6)))]);
    phone.app.wait_for("text:picture 1: 6 x 3").unwrap();
    // The one it ends with may be another still, and is there until that is.
    phone.tells([says(&["One.", "Two."], false)]);
    let (number, entry) = phone.asks();
    assert_eq!(entry, 1);
    assert_eq!(
        phone
            .app
            .screen()
            .texts()
            .iter()
            .filter(|of| **of == "picture 1: 6 x 3")
            .count(),
        1
    );
    phone.tells([Event::Given(number, Ok(png(8)))]);
    phone.app.wait_for("text:picture 1: 8 x 3").unwrap();
    phone.app.wait_for("text:picture 0: 4 x 3").unwrap();
    drop(phone);

    let mut phone = Phone::start_in(storage, Some(folder.to_path_buf()));
    phone.tells([Event::Came]);
    phone.app.press("label:Open").unwrap();
    phone.tells([says(&["One.", "Two."], false)]);
    phone.app.wait_for("text:picture 0: 4 x 3").unwrap();
    phone.app.wait_for("text:picture 1: 8 x 3").unwrap();
    assert_eq!(asked(phone.orders()), None);
    // The computer started again and has another text under that number.
    phone.tells([says(&["One.", "Else."], false)]);
    assert_eq!(phone.asks().1, 1);
}
