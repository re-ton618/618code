//! The app with the user's phones at the other end of the line: who is let in,
//! what goes over and when, and what comes of what is done there.

use std::sync::Arc;
use std::time::Duration;

use nsh_testing::{Headless, MemoryStorage};
use tokio::sync::mpsc::unbounded_channel;

use super::agents::{AUDIO, FRAME, chunk, draws_nothing_but_its_entry, result, send};
use super::clock::{BEGAN, HOUR, set};
use super::{SOON, seconds, start_with};
use crate::agent::ThreadId;
use crate::instance::said::{Answer, Pairing, Request, Why};
use crate::instance::{Asker, Call};
use crate::model::phones::CODE_HOLDS;
use crate::remote::link::computer::{Event, Order};
use crate::remote::pairing::{Code, Computer, Key, Place};
use crate::remote::wire::{Act, Entry, Folders, ToComputer, ToPhone, Want};
use crate::storage::PHONES_KEY;
use crate::testing::{Fake, Folder};

const PHONE: Key = Key([7; 32]);
/// "How does the audio thread work?", at rest.
const RESTING: u32 = 11;

struct Desk {
    app: Headless,
    fake: Arc<Fake>,
    storage: Arc<MemoryStorage>,
    /// Its data.
    data: Folder,
}

impl Desk {
    fn new(name: &str, kept: Option<String>, fake: Fake) -> Self {
        let fake = Arc::new(fake);
        let storage = MemoryStorage::new(kept.map(|kept| (PHONES_KEY.to_owned(), kept)));
        let data = Folder::new(name, &[("a", "")]);
        let files = Some(data.to_path_buf());
        let app = start_with(storage.clone(), fake.clone(), false, files);
        Self {
            app,
            fake,
            storage,
            data,
        }
    }

    /// One a phone is paired with, which is there and looks at this thread.
    fn paired(name: &str, thread: u32) -> Self {
        let phone = serde_json::json!({ "key": PHONE, "name": "Pocket", "since": 5 });
        let kept = serde_json::json!({ "paired": [phone] }).to_string();
        let mut desk = Self::new(name, Some(kept), Fake::default());
        assert!(matches!(&desk.orders()[..],
            [Order::Open { phones, .. }] if phones[..] == [PHONE]));
        desk.tells(Event::Came(PHONE));
        let told = desk.told();
        assert!(matches!(
            told[..],
            [ToPhone::Hello { .. }, ToPhone::Is(_), ToPhone::Whole, ..]
        ));
        let at = Some(thread);
        let in_front = true;
        desk.says(ToComputer::Looks { at, in_front });
        desk.says(ToComputer::Open { thread, has: None });
        desk
    }

    fn tells(&mut self, event: Event) {
        let line = self.fake.line.lock().unwrap();
        line.as_ref().unwrap().events.send(event).unwrap();
        drop(line);
        self.app.run_for(FRAME).unwrap();
    }

    fn says(&mut self, told: ToComputer) {
        self.tells(Event::Told(PHONE, told));
    }

    /// What the line was told since.
    fn orders(&self) -> Vec<Order> {
        let mut line = self.fake.line.lock().unwrap();
        let orders = &mut line.as_mut().unwrap().orders;
        std::iter::from_fn(|| orders.try_recv().ok()).collect()
    }

    /// What the phone was.
    fn told(&self) -> Vec<ToPhone> {
        let told = self.orders().into_iter().filter_map(|order| match order {
            Order::Tell(PHONE, told) => Some(told),
            _ => None,
        });
        told.collect()
    }

    fn wants(&mut self, want: Want) -> Result<Vec<u8>, String> {
        self.orders();
        self.tells(Event::Wants(PHONE, 5, want));
        for _ in 0..500 {
            self.app.run_for(FRAME).unwrap();
            for order in self.orders() {
                if let Order::Give(5, given) = order {
                    return given;
                }
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        panic!("it is not answered");
    }
}

#[test]
fn the_command_tells_the_user_a_code_and_who_comes_by_it_is_kept() {
    let (calls, hears) = unbounded_channel();
    let fake = Fake::default();
    *fake.calls.lock().unwrap() = Some(hears);
    let mut desk = Desk::new("line-pair", None, fake);
    assert!(desk.orders().is_empty(), "nothing is on the network");
    let ask = |desk: &mut Desk, from| {
        let (call, answered) = Call::new(Request::Pair, from, || false);
        assert!(calls.send(call).is_ok());
        seconds(&mut desk.app, 1);
        answered
    };
    for from in [Asker::Agent(ThreadId(1)), Asker::Unknown] {
        let refused = ask(&mut desk, from).try_recv().unwrap();
        assert_eq!(refused.read::<Pairing>().unwrap_err().why, Why::OnlyUser);
    }
    assert!(desk.orders().is_empty());

    let answered = ask(&mut desk, Asker::User);
    assert!(answered.try_recv().is_err());
    let secret = match desk.orders()[..] {
        [Order::Open { ref phones, .. }, Order::Show(Some(secret))] if phones.is_empty() => secret,
        ref others => panic!("{others:?}"),
    };
    let computer = Computer {
        key: Key([3; 32]),
        name: "Desk".into(),
        place: Place::default(),
    };
    let code = Code { computer, secret };
    desk.tells(Event::Shown(code.clone()));
    let told: Answer = answered.try_recv().unwrap();
    let told = told.read::<Pairing>().unwrap();
    assert_eq!(told.code, code.to_string());
    assert_eq!(told.until, 1_800_000_000 + CODE_HOLDS / 1_000 + 2);

    desk.tells(Event::Paired(PHONE, "Pocket".into()));
    desk.tells(Event::Came(PHONE));
    let orders = desk.orders();
    let lets_in =
        |order: &Order| matches!(order, Order::Open { phones, .. } if phones[..] == [PHONE]);
    assert!(orders.iter().any(lets_in));
    assert!(
        orders
            .iter()
            .any(|order| matches!(order, Order::Tell(PHONE, ToPhone::Whole)))
    );
    seconds(&mut desk.app, 1);
    let kept = desk.storage.entries()[PHONES_KEY].clone();
    assert!(
        kept.contains("Pocket") && kept.contains(&String::from(PHONE)),
        "{kept}"
    );
    let fake = desk.fake.clone();
    desk.app
        .wait_until("it is held", SOON, |_| fake.keeps_awake())
        .unwrap();
}

#[test]
fn a_phone_is_told_of_a_stream_once_a_second_and_at_once_of_what_it_did() {
    let mut desk = Desk::paired("line-stream", RESTING);
    send(&mut desk.app, &desk.fake, AUDIO, "Go on");
    desk.fake.says(chunk("One"));
    seconds(&mut desk.app, 2);
    desk.orders();
    for _ in 0..300 {
        desk.fake.says(chunk(" and more"));
        desk.app.run_for(FRAME).unwrap();
    }
    let told = desk.told();
    let grew = told.iter().map(|told| match told {
        ToPhone::Said(said) => said.grew.len(),
        _ => 0,
    });
    let grew = grew.sum::<usize>();
    assert!(
        (4..=6).contains(&grew) && told.len() <= 2 * grew,
        "{grew} of {}",
        told.len()
    );

    let act = |number| ToComputer::Do {
        number,
        run: 0,
        what: Act::Mute {
            thread: RESTING,
            muted: true,
        },
    };
    seconds(&mut desk.app, 2);
    desk.orders();
    for _ in 0..2 {
        desk.says(act(8));
        let told = desk.told();
        assert!(matches!(
            told.last(),
            Some(ToPhone::Done {
                number: 8,
                came: Ok(None)
            })
        ));
    }
    // At rest nothing goes over.
    seconds(&mut desk.app, 30);
    assert!(desk.told().is_empty());
}

#[test]
fn a_phone_that_looks_on_has_the_computer_draw_no_more() {
    let mut desk = Desk::paired("line-draws", RESTING);
    draws_nothing_but_its_entry(&mut desk.app, &desk.fake);
    let is_said = |told: &ToPhone| matches!(told, ToPhone::Said(_));
    assert!(desk.told().iter().any(is_said));
}

#[test]
fn a_phone_gets_an_entry_whole_the_names_of_files_and_pictures_and_no_other_file() {
    let mut desk = Desk::paired("line-wants", RESTING);
    let thread = RESTING;
    let entry = desk.wants(Want::Entry { thread, entry: 3 }).unwrap();
    let entry: Entry = serde_json::from_slice(&entry).unwrap();
    assert_eq!(entry.left_out, 0);
    assert!(desk.wants(Want::Entry { thread, entry: 999 }).is_err());
    // Its folder is nowhere.
    let names = |project, typed: &str| Want::Names {
        project,
        typed: typed.into(),
    };
    assert_eq!(desk.wants(names(0, "a")).unwrap(), b"[]");
    assert!(desk.wants(names(99, "a")).is_err());

    let picture = desk.data.join("shot.png");
    image::RgbImage::new(300, 200).save(&picture).unwrap();
    let mut asks = |name: &str| {
        let address = desk.data.join(name).to_string_lossy().into_owned();
        desk.wants(Want::Picture {
            thread,
            entry: 2,
            address,
            most: 100,
        })
    };
    let small = asks("shot.png").unwrap();
    let small = image::load_from_memory(&small).unwrap();
    assert_eq!((small.width(), small.height()), (100, 67));
    assert_eq!(asks("a"), Err("not a picture".to_owned()));
}

#[test]
fn a_phone_looks_for_a_folder_and_has_it_added_unless_it_is_none() {
    let mut desk = Desk::paired("line-folders", RESTING);
    let within = Folder::new("line-folders-of", &[("orchard/a", ""), ("notes", "")]);
    let path = |name: &str| within.join(name).to_string_lossy().into_owned();
    let typed = path("orch");
    let found = desk.wants(Want::Folders { typed }).unwrap();
    let found: Folders = serde_json::from_slice(&found).unwrap();
    assert_eq!((&*found.found[0].name, found.folder), ("orchard", None));

    let mut adds = |number, name: &str| {
        desk.told();
        let path = path(name);
        let what = Act::AddFolder { path };
        desk.says(ToComputer::Do {
            number,
            run: 0,
            what,
        });
        for _ in 0..500 {
            let came = desk.told().into_iter().find_map(|told| match told {
                ToPhone::Done { came, .. } => Some(came),
                _ => None,
            });
            if let Some(came) = came {
                return came;
            }
            std::thread::sleep(Duration::from_millis(4));
            desk.app.run_for(FRAME).unwrap();
        }
        panic!("it is not answered");
    };
    assert_eq!(adds(901, "orchard"), Ok(Some(4)));
    assert_eq!(adds(902, "orchard/"), Ok(Some(4)));
    assert!(adds(903, "notes").unwrap_err().contains("is a file"));
    assert!(adds(904, "none").unwrap_err().contains("no folder"));
    desk.app.wait_for("text:ORCHARD").unwrap();
}

#[test]
fn a_phone_gets_the_picture_an_answer_had_though_the_file_is_another_by_now() {
    let mut desk = Desk::paired("line-pictures", RESTING);
    let at = desk.data.join("shot.png");
    let shows = format!("![The chart]({})", at.display());
    let mut entries = Vec::new();
    for width in [60, 90] {
        image::RgbImage::new(width, 30).save(&at).unwrap();
        let prompt = send(&mut desk.app, &desk.fake, AUDIO, "Draw it");
        desk.fake.says(chunk(&shows));
        desk.fake.says(result(&prompt));
        seconds(&mut desk.app, 3);
        let told = desk.told().into_iter().filter_map(|told| match told {
            ToPhone::Said(said) => Some(said.entries),
            _ => None,
        });
        let shows = |entry: &Entry| serde_json::to_string(entry).unwrap().contains("The chart");
        let entry = told.flatten().rfind(|(_, entry)| shows(entry));
        entries.push((entry.expect("it is told").0, width));
        // The copy was made though nobody looks: the app may be in the tray.
        std::thread::sleep(Duration::from_millis(200));
        seconds(&mut desk.app, 1);
    }
    std::fs::remove_file(&at).unwrap();
    for (entry, width) in entries {
        let given = desk.wants(Want::Picture {
            thread: RESTING,
            entry,
            address: at.to_string_lossy().into_owned(),
            most: 1_000,
        });
        let given = image::load_from_memory(&given.unwrap()).unwrap();
        assert_eq!(given.width(), width, "{entry}");
    }
}

#[test]
fn a_phone_that_is_there_goes_by_the_clock_as_it_is_set_and_keeps_its_thread() {
    let mut desk = Desk::paired("line-clock", RESTING);
    seconds(&mut desk.app, 2);
    desk.orders();
    let back = BEGAN - 2 * HOUR;
    set(&mut desk.app, back);
    seconds(&mut desk.app, 3);
    let told = desk.told();
    let clock = told.iter().find_map(|told| match told {
        ToPhone::Hello { clock, .. } => *clock,
        _ => None,
    });
    let late = clock.expect("it is told") - (back * 1_000) as i64;
    assert!((0..5_000).contains(&late), "{late}");
    let is_said = |told: &ToPhone| matches!(told, ToPhone::Said(said) if said.anew);
    assert!(told.iter().any(is_said));
}

#[test]
fn a_phone_that_the_user_removes_hears_that_first_and_then_nothing() {
    let mut desk = Desk::paired("line-removed", RESTING);
    seconds(&mut desk.app, 1);
    desk.orders();
    desk.app.press("label:Pocket is connected").unwrap();
    desk.app.press("label:Remove Pocket").unwrap();
    desk.app.press("label:Remove Pocket?").unwrap();
    // The panel shows a code for the next one, until it closes.
    desk.app.press("label:Pair a phone").unwrap();
    seconds(&mut desk.app, 1);
    let orders = desk.orders();
    assert!(
        matches!(
            &orders[..],
            [
                Order::Tell(PHONE, ToPhone::Unpaired),
                Order::Close,
                Order::Open { phones, .. },
                Order::Show(Some(_)),
                // Else it would be good again as the line opens the next time.
                Order::Show(None),
                Order::Close,
            ] if phones.is_empty()
        ),
        "{orders:?}"
    );
    send(&mut desk.app, &desk.fake, AUDIO, "Go on");
    let muted = true;
    let what = Act::Mute {
        thread: RESTING,
        muted,
    };
    let (number, run) = (1, 0);
    desk.says(ToComputer::Do { number, run, what });
    seconds(&mut desk.app, 5);
    assert!(desk.orders().is_empty());
}
