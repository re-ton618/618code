use super::*;
use crate::agent::{CallId, Event, Report, ThreadId, Tool};
use crate::files::Item;
use crate::git::Changed;
use crate::model::projects::{Message as ProjectMessage, Purpose};
use crate::model::tabs::Message as TabMessage;
use crate::model::windows::Message as WindowMessage;
use crate::model::{Message as ModelMessage, update};

const MAIN: WindowId = WindowId::MAIN;
/// It runs, in [`HARBOR`].
const LOGIN: ThreadId = ThreadId(1);
const HARBOR: ProjectId = ProjectId(0);
/// Where the thread in the second tab works.
const PLAYER: ProjectId = ProjectId(1);

/// What is to be read of the folders after the message.
fn reads(model: &mut Model, message: ModelMessage) -> Vec<Effect> {
    let mut effects = update(model, 0, message).effects;
    effects.retain(|effect| {
        matches!(
            effect,
            Effect::LookAtFolder(..) | Effect::ListFolder(..) | Effect::ReadFile(_)
        )
    });
    effects
}

/// The projects that are to be looked at after the message.
fn looks(model: &mut Model, message: ModelMessage) -> Vec<ProjectId> {
    let effects = reads(model, message);
    let looks = effects.into_iter().filter_map(|effect| match effect {
        Effect::LookAtFolder(project, _) => Some(project),
        _ => None,
    });
    looks.collect()
}

fn folders(model: &mut Model, message: Message) -> Vec<ProjectId> {
    looks(model, ModelMessage::Folders(message))
}

fn windows(model: &mut Model, message: WindowMessage) -> Vec<ProjectId> {
    looks(model, ModelMessage::Windows(message))
}

fn toggle(model: &mut Model) -> Vec<ProjectId> {
    windows(model, WindowMessage::SidebarToggled(MAIN, Region::Folder))
}

/// What is found of the project's folder, with nothing in it yet.
fn nothing(model: &Model, project: ProjectId) -> Found {
    Found {
        folder: model.project(project).unwrap().folder.clone(),
        ..Found::default()
    }
}

/// A look at all of the folder comes and finds nothing.
fn looked(model: &mut Model, project: ProjectId) -> Vec<ProjectId> {
    let look = |part| {
        folders(model, Message::LookBegan(project, part));
        let found = nothing(model, project);
        folders(model, Message::Looked(project, part, found))
    };
    Part::ALL.into_iter().flat_map(look).collect()
}

/// Calls of the tool, one after another, each reported by itself.
fn calls(model: &mut Model, tool: &Tool, count: u32) -> Vec<ProjectId> {
    let mut asked = Vec::new();
    for call in (9_000..9_000 + count).map(CallId) {
        let tool = tool.clone();
        let ended = Event::ToolEnded {
            call,
            succeeded: false,
        };
        for event in [Event::ToolStarted { call, tool }, ended] {
            let report = Report {
                thread: LOGIN,
                at: 0,
                event,
            };
            asked.extend(looks(model, ModelMessage::Agents(vec![report])));
        }
    }
    asked
}

/// The file at this path of [`HARBOR`] is pressed; what is read for it.
fn pressed(model: &mut Model, path: &'static str) -> (FileId, Vec<Effect>) {
    let opened = Message::Opened {
        window: MAIN,
        project: HARBOR,
        path: path.into(),
        view: View::Text,
    };
    let reads = reads(model, ModelMessage::Folders(opened));
    let Some(Kind::File(id)) = select::focused(model, MAIN) else {
        panic!("the file is in front");
    };
    (id, reads)
}

#[test]
fn a_folder_is_looked_at_only_while_someone_sees_it() {
    let mut model = crate::testing::world();
    let make = Tool::Command {
        line: "make".into(),
    };
    assert_eq!(calls(&mut model, &make, 1), []);
    assert_eq!(windows(&mut model, WindowMessage::Focused(MAIN)), []);

    assert_eq!(toggle(&mut model), [HARBOR]);
    looked(&mut model, HARBOR);
    assert_eq!(windows(&mut model, WindowMessage::Focused(MAIN)), [HARBOR]);
    looked(&mut model, HARBOR);
    // It goes with the thread in front.
    let next = |direction| WindowMessage::Tabs(MAIN, TabMessage::Cycle(direction));
    let forward = next(crate::model::tabs::Direction::Forward);
    assert_eq!(windows(&mut model, forward), [PLAYER]);
    assert_eq!(calls(&mut model, &make, 1), []);
    let back = next(crate::model::tabs::Direction::Backward);
    assert_eq!(windows(&mut model, back), [HARBOR]);
    looked(&mut model, HARBOR);

    // A file that is open is followed though the sidebar is not there.
    assert_eq!(toggle(&mut model), []);
    let (file, reads) = pressed(&mut model, "a.rs");
    assert_eq!(reads, [Effect::ReadFile(file)]);
    let request = wanted(&model, HARBOR).unwrap();
    assert!(request.list.is_empty() && !request.status && request.open[0].id == file);
    assert_eq!(calls(&mut model, &make, 1), [HARBOR]);
    looked(&mut model, HARBOR);
    windows(
        &mut model,
        WindowMessage::Tabs(MAIN, TabMessage::CloseActive),
    );
    assert!(open(&model, file).is_none());
    assert_eq!(calls(&mut model, &make, 1), []);
}

#[test]
fn tools_that_end_in_a_row_make_one_look_and_one_more() {
    let mut model = crate::testing::world();
    let edit = Tool::Edit([].into());
    toggle(&mut model);
    looked(&mut model, HARBOR);
    // Those that end before it begins are seen by it.
    assert_eq!(calls(&mut model, &edit, 5), [HARBOR]);
    let seen = [Part::Files, Part::Changes];
    for part in seen {
        folders(&mut model, Message::LookBegan(HARBOR, part));
    }
    // Those that end while it is under way are not.
    assert_eq!(calls(&mut model, &edit, 5), []);
    for part in seen {
        let found = Message::Looked(HARBOR, part, nothing(&model, HARBOR));
        let more = reads(&mut model, ModelMessage::Folders(found));
        assert_eq!(more, [Effect::LookAtFolder(HARBOR, vec![part])]);
    }
    assert_eq!(looked(&mut model, HARBOR), []);

    let read = Tool::Read {
        path: "a.rs".into(),
        lines: None,
    };
    assert_eq!(calls(&mut model, &read, 1), []);
}

#[test]
fn a_file_is_open_once_and_where_it_is() {
    let mut model = crate::testing::world();
    let (first, _) = pressed(&mut model, "a.rs");
    let (second, _) = pressed(&mut model, "b.rs");
    assert_ne!(first, second);
    windows(&mut model, WindowMessage::Moved(Kind::File(first), None));
    update(
        &mut model,
        0,
        ModelMessage::Folders(Message::Opened {
            window: MAIN,
            project: HARBOR,
            path: "a.rs".into(),
            view: View::Text,
        }),
    );
    let home = model.windows.window_of(Kind::File(first));
    assert!(home.is_some_and(|home| !home.is_main()));
    assert_eq!(select::focused(&model, MAIN), Some(Kind::File(second)));
}

#[test]
fn a_file_is_read_as_it_shows_and_not_while_another_hides_it() {
    let mut model = crate::testing::world();
    toggle(&mut model);
    // Though a look is under way, and may take long.
    folders(&mut model, Message::LookBegan(HARBOR, Part::Files));
    let (first, reads_first) = pressed(&mut model, "a.rs");
    assert_eq!(reads_first, [Effect::ReadFile(first)]);
    let (second, _) = pressed(&mut model, "b.rs");
    let open = |model: &Model| {
        let open = wanted(model, HARBOR).unwrap().open;
        open.iter().map(|of| of.id).collect::<Vec<_>>()
    };
    assert_eq!(open(&model), [second]);

    let (_, reads_again) = pressed(&mut model, "a.rs");
    assert_eq!(reads_again, [Effect::ReadFile(first)]);
    assert_eq!(open(&model), [first]);
}

#[test]
fn what_is_found_of_a_folder_that_was_removed_is_not_the_next_ones() {
    let mut model = crate::testing::world();
    let notes = ProjectId(3);
    let mut found = nothing(&model, notes);
    found.listings = vec![(SharedString::default(), items(&["a.rs"]))];
    model
        .threads
        .retain(|_, thread| thread.desk.project != notes);
    let send = |model: &mut Model, message| {
        update(model, 0, ModelMessage::Projects(message));
    };
    send(&mut model, ProjectMessage::Removed(notes));
    let other = ProjectMessage::Chosen("/nowhere/other".into(), Purpose::List);
    send(&mut model, other);
    assert_eq!(model.project(notes).unwrap().name.as_str(), "other");
    model.folders.folders.entry(notes).or_default();
    folders(&mut model, Message::Found(notes, found.clone()));
    folders(&mut model, Message::Looked(notes, Part::Files, found));
    assert!(rows(&model, notes).unwrap().is_empty());
}

fn items(names: &[&'static str]) -> Listing {
    let item = |name: &&'static str| Item {
        name: name.trim_end_matches('/').into(),
        is_folder: name.ends_with('/'),
    };
    Ok(names.iter().map(item).collect())
}

/// The tree, a line each, as a person would write it down.
fn drawn(model: &Model) -> Vec<String> {
    let line = |row: &Row| {
        let (mark, letter) = match row.of {
            Of::Folder { unfolded: true } => ("v ", ""),
            Of::Folder { unfolded: false } => ("> ", ""),
            Of::File(what) => ("", what.map_or("", What::letter)),
            Of::Trouble => ("! ", ""),
        };
        let indent = "  ".repeat(row.depth.into());
        format!("{indent}{mark}{} {letter}", row.name)
            .trim_end()
            .to_owned()
    };
    rows(model, HARBOR).unwrap().iter().map(line).collect()
}

#[test]
fn a_tree_unfolds_and_tells_what_happened_to_its_files() {
    let mut model = crate::testing::world();
    toggle(&mut model);
    folders(&mut model, Message::LookBegan(HARBOR, Part::Files));
    let changed = |path: &'static str, what| Changed {
        path: path.into(),
        was: None,
        what,
        lines: None,
    };
    let status = Status {
        branch: "main".into(),
        files: vec![
            changed("a.rs", What::Modified),
            changed("b.rs", What::Deleted),
            changed("src/gone.rs", What::Deleted),
            changed("src/new.rs", What::Added),
        ],
    };
    let harbor = nothing(&model, HARBOR);
    let listed = |path: &'static str, listing| {
        let mut found = harbor.clone();
        found.listings = vec![(path.into(), listing)];
        found
    };
    let found = |status: Status| {
        let mut found = listed("", items(&["docs/", "src/", "a.rs", "c.rs"]));
        found.status = Some(Ok(status));
        ModelMessage::Folders(Message::Looked(HARBOR, Part::Files, found))
    };
    update(&mut model, 0, found(status.clone()));
    let folded = ["> docs", "> src", "a.rs M", "b.rs D", "c.rs"];
    assert_eq!(drawn(&model), folded);

    let press = |path: &'static str| ModelMessage::Folders(Message::Pressed(HARBOR, path.into()));
    let list = |path: &'static str| Effect::ListFolder(HARBOR, path.into());
    assert_eq!(reads(&mut model, press("src")), [list("src")]);
    let src = listed("src", items(&["app/", "main.rs", "new.rs"]));
    folders(&mut model, Message::Found(HARBOR, src));
    let unfolded = [
        "> docs",
        "v src",
        "  > app",
        "  gone.rs D",
        "  main.rs",
        "  new.rs A",
        "a.rs M",
        "b.rs D",
        "c.rs",
    ];
    assert_eq!(drawn(&model), unfolded);
    // What is found again is no news.
    assert_eq!(update(&mut model, 0, found(status)).reach, Reach::Nothing);
    assert_eq!(drawn(&model), unfolded);
    let lists = |model: &Model| wanted(model, HARBOR).unwrap().list;
    assert_eq!(lists(&model), ["", "src"]);

    // What is unfolded in a folder that is folded is not looked at, and is
    // there again with it.
    assert_eq!(reads(&mut model, press("src/app")), [list("src/app")]);
    let app = listed("src/app", items(&["a.rs"]));
    folders(&mut model, Message::Found(HARBOR, app));
    assert_eq!(lists(&model), ["", "src", "src/app"]);
    assert_eq!(reads(&mut model, press("src")), []);
    assert_eq!(drawn(&model), folded);
    assert_eq!(lists(&model), [""]);
    let both = [list("src"), list("src/app")];
    assert_eq!(reads(&mut model, press("src")), both);

    // One that cannot be read says so.
    let secret = listed("src/app", Err("You may not read it.".into()));
    folders(&mut model, Message::Found(HARBOR, secret));
    let lines = drawn(&model);
    assert_eq!(lines[2..4], ["  v app", "    ! You may not read it."]);
}
