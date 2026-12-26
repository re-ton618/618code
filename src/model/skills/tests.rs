use super::typed::{typed, words};
use super::*;
use crate::model::{Message as ModelMessage, update};
use crate::testing::world;

fn send(model: &mut Model, message: Message) -> Vec<Order> {
    let effects = update(model, 0, ModelMessage::Skills(message)).effects;
    let orders = effects.into_iter().filter_map(|effect| match effect {
        Effect::Skills(order) => Some(order),
        _ => None,
    });
    orders.collect()
}

fn one(orders: Vec<Order>) -> Order {
    let [order] = orders.try_into().expect("one is asked for");
    order
}

fn server(name: &'static str, here: bool) -> Item {
    Item {
        id: ItemId {
            kind: Kind::Server,
            name: name.into(),
            path: "/home/.omp/agent/mcp.json".into(),
        },
        about: SharedString::default(),
        level: Scope::All,
        by: SharedString::default(),
        everywhere: Some(true),
        here,
        why: Why::Plain,
        goes: Some(Goes::Entry),
        reached: "npx one".into(),
        given: Vec::new(),
    }
}

fn told(items: Vec<Item>) -> Result<Told, SharedString> {
    Ok(Told::Items(items, Vec::new()))
}

fn turn(name: &'static str) -> Ask {
    Ask::Turn {
        item: server(name, true).id,
        scope: Scope::Folder,
        on: false,
    }
}

/// The page with one server on it.
fn shown() -> Model {
    let mut model = world();
    let asked = one(send(&mut model, Message::Wanted));
    send(
        &mut model,
        Message::Answered(asked, told(vec![server("a", true)])),
    );
    model
}

fn names(model: &Model) -> Vec<SharedString> {
    let ids = ids(model, Kind::Server).into_iter();
    ids.map(|id| id.name).collect()
}

#[test]
fn one_change_goes_at_a_time_and_a_list_from_before_it_is_not_shown() {
    let mut model = shown();
    let list = one(send(&mut model, Message::Wanted));
    let change = one(send(&mut model, Message::Asked(turn("a"))));
    assert!(send(&mut model, Message::Asked(turn("a"))).is_empty());
    let after = told(vec![server("a", false)]);
    assert!(send(&mut model, Message::Answered(change, after)).is_empty());
    let before = told(vec![server("a", true)]);
    send(&mut model, Message::Answered(list, before));
    assert!(!model.skills.items[0].here);
    assert_eq!(model.skills.doing, None);
}

#[test]
fn a_refused_change_tells_why_and_shows_what_is_so_after_it() {
    let mut model = shown();
    let change = one(send(&mut model, Message::Asked(turn("a"))));
    let refused = Message::Answered(change, Err("It is locked.".into()));
    let list = one(send(&mut model, refused));
    assert_eq!(list.ask, Ask::List);
    send(
        &mut model,
        Message::Answered(list, told(vec![server("a", false)])),
    );
    assert_eq!(model.skills.refused.as_deref(), Some("It is locked."));
    assert!(!model.skills.items[0].here);
    // It is over with the next one.
    send(&mut model, Message::Asked(turn("a")));
    assert_eq!(model.skills.refused, None);
}

#[test]
fn what_comes_late_of_another_folder_is_not_shown_as_this_ones() {
    let mut model = shown();
    let first = model.skills.project;
    let check = one(send(&mut model, Message::Asked(Ask::Check("a".into()))));
    let change = one(send(&mut model, Message::Asked(turn("a"))));
    let other = model.projects.iter().map(|of| of.id);
    let other = other.into_iter().find(|&id| Some(id) != first).unwrap();
    let list = one(send(&mut model, Message::FolderChosen(other)));
    assert_eq!(list.project, Some(other));
    // The change was for all, maybe: this folder is looked at once more.
    let late = Message::Answered(change, told(vec![server("a", false)]));
    assert!(send(&mut model, late).is_empty());
    let before = told(vec![server("a", true)]);
    let again = one(send(&mut model, Message::Answered(list, before)));
    assert_eq!((again.project, &again.ask), (Some(other), &Ask::List));
    assert!(names(&model).is_empty());
    let checked = Ok(Told::Checked(Check::Tools(3)));
    send(&mut model, Message::Answered(check, checked));
    send(
        &mut model,
        Message::Answered(again, told(vec![server("a", true), server("b", true)])),
    );
    assert_eq!(names(&model), ["a", "b"]);
    assert_eq!(super::check(&model, &server("a", true).id), None);
}

#[test]
fn a_new_server_is_tried_once_it_is_added_and_only_where_it_is_on() {
    for on in [true, false] {
        let mut model = shown();
        let server_b = NewServer {
            name: "b".to_owned(),
            how: How::Command(vec!["npx".to_owned()]),
            given: Vec::new(),
        };
        let add = Ask::AddServer {
            server: server_b,
            scope: Scope::All,
            project: model.skills.project,
        };
        let added = one(send(&mut model, Message::Asked(add)));
        let answer = told(vec![server("a", true), server("b", on)]);
        let next = send(&mut model, Message::Answered(added, answer));
        let tries: Vec<_> = next.into_iter().map(|of| of.ask).collect();
        assert_eq!(tries, [Ask::Check("b".into())][..usize::from(on)]);
        assert_eq!(model.skills.added, 1);
    }
}

#[test]
fn there_is_no_page_where_no_profile_runs_an_agent_that_has_them_managed() {
    use crate::model::chrome::{self, Category};
    let mut model = shown();
    model.chrome.category = Category::Skills;
    assert!(chrome::categories(&model).contains(&Category::Skills));
    for profile in &mut model.settings.profiles {
        profile.give_to(Agent::Pi);
    }
    assert!(!chrome::categories(&model).contains(&Category::Skills));
    assert_eq!(chrome::category(&model), Category::Appearance);
    assert!(send(&mut model, Message::Wanted).is_empty());
}

#[test]
fn a_command_is_taken_apart_as_a_shell_would() {
    let of = |typed| words(typed).unwrap_or_else(|| vec!["(open)".to_owned()]);
    assert_eq!(of("npx -y  @a/b"), ["npx", "-y", "@a/b"]);
    assert_eq!(of(r#"a "b c" 'd "e' """#), ["a", "b c", "d \"e", ""]);
    #[cfg(not(windows))]
    {
        assert_eq!(of(r"a\ b"), ["a b"]);
        assert_eq!(of(r#"a "b\"c\n""#), ["a", "b\"c\\n"]);
    }
    // There it is a path as it stands.
    #[cfg(windows)]
    assert_eq!(
        of(r#"C:\new\srv.exe "C:\my dir\\" '\'"#),
        [r"C:\new\srv.exe", r"C:\my dir\\", r"\"]
    );
    assert_eq!(of("a 'b"), ["(open)"]);
    assert_eq!(of("  "), Vec::<String>::new());
    let odd = [
        "a b",
        "it's",
        "",
        "$HOME",
        "x",
        r"C:\my dir\a",
        "${A} \"b\"",
    ];
    let odd = odd.map(str::to_owned);
    assert_eq!(words(&typed(&odd)).unwrap(), odd);
}

#[test]
fn an_answer_counts_though_no_profile_runs_the_agent_any_more() {
    let mut model = shown();
    let change = one(send(&mut model, Message::Asked(turn("a"))));
    let give = |model: &mut Model, agent| {
        for profile in &mut model.settings.profiles {
            profile.give_to(agent);
        }
    };
    give(&mut model, Agent::Pi);
    let answer = told(vec![server("a", false)]);
    send(&mut model, Message::Answered(change, answer));
    assert_eq!(model.skills.doing, None);
    give(&mut model, Agent::Omp);
    assert_eq!(send(&mut model, Message::Asked(turn("a"))).len(), 1);
}

#[test]
fn one_list_is_asked_for_at_a_time_and_one_more_after_it() {
    let mut model = shown();
    let first = one(send(&mut model, Message::Wanted));
    for _ in 0..5 {
        assert!(send(&mut model, Message::Wanted).is_empty());
    }
    let items = || told(vec![server("a", true)]);
    let second = one(send(&mut model, Message::Answered(first, items())));
    assert!(send(&mut model, Message::Answered(second, items())).is_empty());
}

#[test]
fn what_is_removed_is_told_first_and_a_double_press_is_one() {
    let mut model = shown();
    let id = server("a", true).id;
    let press = |model: &mut Model, now| {
        let pressed = ModelMessage::Skills(Message::RemovePressed(id.clone()));
        update(model, now, pressed).effects.len()
    };
    assert_eq!(press(&mut model, 1_000), 0);
    let says = asks_to_go(&model, &id).unwrap();
    assert!(says.contains("/home/.omp/agent/mcp.json"), "{says}");
    assert_eq!(press(&mut model, 1_200), 0);
    assert!(asks_to_go(&model, &id).is_some());
    send(&mut model, Message::RemoveLeft);
    assert_eq!(press(&mut model, 2_000), 0);
    assert_eq!(press(&mut model, 2_500), 1);
    let removes = Some(Ask::Remove(id.clone(), Goes::Entry));
    assert_eq!(model.skills.doing, removes);
    assert_eq!(asks_to_go(&model, &id), None);

    let folder = |leads: &'static str, link, repository| Goes::Folder {
        path: "/app/.omp/skills/a".into(),
        leads: leads.into(),
        link,
        repository,
    };
    let own = folder("/dotfiles/a", false, true).says(&id);
    assert!(own.contains("/dotfiles/a itself") && own.contains("repository"));
    let link = folder("/dotfiles/a", true, true).says(&id);
    assert!(link.contains("/dotfiles/a stays") && !link.contains("repository"));
}
