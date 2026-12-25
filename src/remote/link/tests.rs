//! Both ends on this computer alone, without relays or the lookup.

use std::net::UdpSocket;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use super::computer::{Event as Hears, Order as Tells};
use super::net::Net;
use super::phone::{Event, Order};
use super::{Line, door, on_a_thread, seek};
use crate::format::in_digits;
use crate::remote::pairing::{Code, Computer, Key, Secret};
use crate::remote::wire::{Act, ToComputer, ToPhone, Want};
use crate::testing::Folder;

const SECRET: Secret = Secret([5; 16]);

/// The data of one of the two.
fn folder() -> Folder {
    static LAST: AtomicU32 = AtomicU32::new(0);
    let number = LAST.fetch_add(1, Ordering::Relaxed);
    Folder::new(&format!("link-{number}"), &[("a", "")])
}

type Desk = Line<Tells, Hears>;
type Pocket = Line<Order, Event>;

fn desk(at: &Path) -> Desk {
    // One that is free, and stays the same if the computer comes back.
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let net = Net::Here(socket.local_addr().unwrap().port());
    let data = at.to_owned();
    on_a_thread(move |orders, events| door::run(data, net, orders, events))
}

fn pocket(at: &Path) -> Pocket {
    let data = at.to_owned();
    on_a_thread(move |orders, events| seek::run(data, Net::Here(0), orders, events))
}

/// The next event that `picks` knows; those before it are passed over.
fn until<O, E: std::fmt::Debug, T>(line: &mut Line<O, E>, picks: impl Fn(&E) -> Option<T>) -> T {
    let since = Instant::now();
    let mut passed = Vec::new();
    while since.elapsed() < Duration::from_secs(20) {
        match line.events.try_recv() {
            Ok(event) => match picks(&event) {
                Some(picked) => return picked,
                None => passed.push(event),
            },
            Err(_) => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    panic!("it did not come; only {passed:?}");
}

macro_rules! hears {
    ($line:expr, $event:pat => $picked:expr) => {
        until(&mut $line, |event| match event {
            $event => Some($picked),
            _ => None,
        })
    };
    ($line:expr, $event:pat) => {
        hears!($line, $event => ())
    };
}

fn opens(desk: &Desk, phones: Vec<Key>) {
    let relay = String::new();
    desk.orders.send(Tells::Open { phones, relay }).unwrap();
}

fn shows(desk: &mut Desk) -> Code {
    desk.orders.send(Tells::Show(Some(SECRET))).unwrap();
    hears!(*desk, Hears::Shown(code) => code.clone())
}

fn pairs(pocket: &Pocket, code: Code) {
    let name = "Pocket\n one".to_owned();
    pocket.orders.send(Order::Pair(code, name)).unwrap();
}

/// A computer and a phone that are paired and in touch.
struct Both {
    desk: Desk,
    pocket: Pocket,
    phone: Key,
    computer: Computer,
    here: Folder,
    there: Folder,
}

fn both() -> Both {
    let (here, there) = (folder(), folder());
    let (mut desk, mut pocket) = (desk(&here), pocket(&there));
    opens(&desk, Vec::new());
    let code = shows(&mut desk);
    pairs(&pocket, code);
    let phone = hears!(desk, Hears::Paired(key, name) => {
        assert_eq!(name, "Pocket one");
        *key
    });
    hears!(desk, Hears::Came(_));
    let computer = hears!(pocket, Event::Paired(computer) => computer.clone());
    hears!(pocket, Event::Came);
    opens(&desk, vec![phone]);
    Both {
        desk,
        pocket,
        phone,
        computer,
        here,
        there,
    }
}

#[test]
fn a_code_lets_one_phone_in_once_and_a_phone_that_is_removed_is_put_out() {
    let mut both = both();
    let code = Code {
        computer: both.computer.clone(),
        secret: SECRET,
    };
    let elsewhere = folder();
    let mut other = pocket(&elsewhere);
    // It was used up by the first.
    pairs(&other, code.clone());
    hears!(other, Event::NotPaired(_));
    // Nor does another secret do, or none.
    shows(&mut both.desk);
    let secret = Secret([6; 16]);
    pairs(&other, Code { secret, ..code });
    hears!(other, Event::NotPaired(_));
    let reach = |computer: &Computer| Order::Reach {
        computer: computer.clone(),
        eager: true,
    };
    other.orders.send(reach(&both.computer)).unwrap();
    hears!(other, Event::Refused);

    // What was told before still gets there.
    let last = Tells::Tell(both.phone, ToPhone::Unpaired);
    both.desk.orders.send(last).unwrap();
    opens(&both.desk, Vec::new());
    hears!(both.pocket, Event::Told(ToPhone::Unpaired));
    hears!(both.pocket, Event::Refused);
    hears!(both.desk, Hears::Left(_));
    both.pocket.orders.send(reach(&both.computer)).unwrap();
    hears!(both.pocket, Event::Refused);
}

#[test]
fn a_phone_that_cannot_keep_a_key_says_so_as_it_is_paired() {
    let folder = folder();
    // There is a file where its data would go.
    let mut pocket = pocket(&folder.join("a"));
    let (computer, secret) = (crate::testing::desk(), SECRET);
    pairs(&pocket, Code { computer, secret });
    let why = hears!(pocket, Event::NotPaired(why) => why.clone());
    assert!(why.starts_with("The key of this device could not be"));
}

#[test]
fn what_is_said_comes_in_order_whatever_its_length() {
    let mut both = both();
    // Hard to deflate, and more than what is sent without being taken.
    let mut noise = vec![0; 2_000_000];
    getrandom::fill(&mut noise).unwrap();
    let long = in_digits(&noise);
    let said = |number: u64| ToPhone::Done {
        number,
        came: Err(if number == 3 {
            long.clone()
        } else {
            "no".repeat(number as usize)
        }),
    };
    let done = |number| ToComputer::Do {
        number,
        run: 1,
        what: Act::Stop { thread: 7 },
    };
    for number in 0..200 {
        both.desk
            .orders
            .send(Tells::Tell(both.phone, said(number)))
            .unwrap();
        both.pocket.orders.send(Order::Tell(done(number))).unwrap();
    }
    for number in 0..200 {
        let told = hears!(both.pocket, Event::Told(told) => told.clone());
        assert!(told == said(number), "{number}");
        let told = hears!(both.desk, Hears::Told(_, told) => told.clone());
        assert_eq!(told, done(number));
    }
    let way = hears!(both.pocket, Event::Way(way) => *way);
    assert!(way.direct);
}

#[test]
fn pictures_come_and_files_go_beside_the_line() {
    let mut both = both();
    let want = |entry| Want::Entry { thread: 1, entry };
    // More than come at once.
    for number in 0..7 {
        both.pocket
            .orders
            .send(Order::Ask(number, want(number as u32)))
            .unwrap();
    }
    let picture: Vec<u8> = (0..3_000_000_u32)
        .map(|at| (at.wrapping_mul(at) >> 7) as u8)
        .collect();
    let mut answered = 0;
    while answered < 7 {
        let (asked, entry) = hears!(both.desk, Hears::Wants(_, asked, Want::Entry { entry, .. }) => (*asked, *entry));
        let given = if entry == 2 {
            Err("It is gone.".to_owned())
        } else {
            Ok(picture.clone())
        };
        both.desk.orders.send(Tells::Give(asked, given)).unwrap();
        let (number, given) =
            hears!(both.pocket, Event::Given(number, given) => (*number, given.clone()));
        if number == 2 {
            assert_eq!(given, Err("It is gone.".to_owned()));
        } else {
            assert!(given.unwrap() == picture);
        }
        answered += 1;
    }

    let file = both.there.join("a \"photo\".png");
    std::fs::write(&file, &picture).unwrap();
    both.pocket.orders.send(Order::Put(8, file)).unwrap();
    let path = hears!(both.pocket, Event::IsPut(8, put) => put.clone()).unwrap();
    let path = std::path::PathBuf::from(path);
    assert!(path.starts_with(both.here.join("from-phones")));
    assert!(path.to_str().unwrap().ends_with("-a__photo_.png"));
    assert!(std::fs::read(&path).unwrap() == picture);
    both.pocket
        .orders
        .send(Order::Put(9, both.there.join("none")))
        .unwrap();
    let there = hears!(both.pocket, Event::IsPut(9, put) => put.clone());
    assert!(there.unwrap_err().starts_with("The file could not be read"));

    // Without a line there is an answer too.
    both.pocket.orders.send(Order::Rest).unwrap();
    hears!(both.desk, Hears::Left(_));
    both.pocket.orders.send(Order::Ask(10, want(0))).unwrap();
    assert!(hears!(both.pocket, Event::Given(10, given) => given.is_err()));
}

#[test]
fn a_phone_is_back_once_the_computer_is_and_takes_its_own_place() {
    let mut both = both();
    both.desk.orders.send(Tells::Close).unwrap();
    hears!(both.desk, Hears::Left(_));
    hears!(both.pocket, Event::Left(_));
    opens(&both.desk, vec![both.phone]);
    hears!(both.pocket, Event::Came);
    hears!(both.desk, Hears::Came(_));

    // As if it was the same phone, whose first line nobody heard end.
    let mut again = pocket(&both.there);
    let computer = both.computer.clone();
    let eager = true;
    again.orders.send(Order::Reach { computer, eager }).unwrap();
    hears!(again, Event::Came);
    let came = hears!(both.desk, came @ (Hears::Came(_) | Hears::Left(_)) => matches!(came, Hears::Came(_)));
    assert!(came, "it did not leave in between");
}

/// Connects as the device with its key in this folder, by hand.
async fn connects(from: &Folder, to: &Computer) -> (iroh::Endpoint, iroh::endpoint::Connection) {
    let key = super::net::key(from).unwrap();
    let phone = super::net::phone(Net::Here(0), key, None).await;
    let endpoint = phone.unwrap().endpoint;
    let id = iroh::EndpointId::from_bytes(&to.key.0).unwrap();
    let ips = to.place.addresses.iter();
    let at = iroh::EndpointAddr::from_parts(id, ips.map(|at| iroh::TransportAddr::Ip(*at)));
    let connection = endpoint.connect(at, super::net::ALPN).await.unwrap();
    (endpoint, connection)
}

#[test]
fn a_frame_out_of_bounds_ends_the_connection() {
    let mut both = both();
    both.pocket.orders.send(Order::Rest).unwrap();
    hears!(both.desk, Hears::Left(_));
    let runs = tokio::runtime::Runtime::new().unwrap();
    runs.block_on(async {
        let (endpoint, connection) = connects(&both.there, &both.computer).await;
        let (mut send, _recv) = connection.open_bi().await.unwrap();
        let line = super::frames::Own::Line {
            secret: None,
            name: String::new(),
        };
        send.write_all(&super::frames::own(&line)).await.unwrap();
        send.write_all(&[255; 5]).await.unwrap();
        connection.closed().await;
        assert_eq!(super::line::why_closed(&connection), Some(4));
        endpoint.close().await;
    });
    hears!(both.desk, Hears::Left(_));
}

#[test]
fn a_stranger_who_says_nothing_is_closed_on_while_no_code_is_shown() {
    let both = both();
    let elsewhere = folder();
    let runs = tokio::runtime::Runtime::new().unwrap();
    runs.block_on(async {
        let (endpoint, connection) = connects(&elsewhere, &both.computer).await;
        connection.closed().await;
        let why = super::line::why_closed(&connection);
        assert_eq!(why, Some(super::line::REFUSED));
        endpoint.close().await;
    });
}
