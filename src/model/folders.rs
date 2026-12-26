//! What the app shows of the folders the agents work in: the tree of files
//! and the changes of the sidebar on the right, and the files that are open
//! in tabs. What the last turn of a thread changed is in [`last_turn`], and
//! looked up with the rest.
//!
//! None of it is followed all the time. A folder is looked at when someone
//! comes to see its tree ([`Model::see_folders`]), as a window gets the
//! keyboard, and as an agent's tool that may have changed it ends; of what
//! nothing shows, nothing is read. While it is looked at, or about to be,
//! all that is asked for in a row becomes one more look. Each [`Part`] is
//! looked at by itself, as `git` may take long: what it is slow to tell holds
//! back nothing else. A file that comes in sight, and a folder that unfolds,
//! waits for no look: it is read by itself.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use nsh_core::prelude::SharedString;

use super::projects::ProjectId;
use super::select;
use super::tabs::Kind;
use super::windows::{Page, Region, Since};
use super::{Effect, Model, Outcome, Reach, ThreadId, WindowId, last_turn};
use crate::files::{self, Contents, Found, Listing, Request, Wanted, WantedTurn};
use crate::git::{Status, What};

/// A file that is open in a tab. Given once in a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct FileId(pub(crate) u32);

/// What a tab shows of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    Text,
    /// How it differs from the last commit.
    Changes,
    /// What the last turn of the thread changed in it.
    Turn(ThreadId),
}

pub(crate) struct Open {
    pub(crate) project: ProjectId,
    /// From the project's folder on, as all paths here.
    pub(crate) path: SharedString,
    pub(crate) view: View,
    /// None until it was read.
    pub(crate) contents: Option<Rc<Contents>>,
    /// How far it is scrolled, across and down.
    pub(crate) scroll: (f32, f32),
}

/// A line of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) path: SharedString,
    pub(crate) name: SharedString,
    /// How many folders it is in.
    pub(crate) depth: u16,
    pub(crate) of: Of,
}

/// What a line of the tree is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Of {
    Folder {
        unfolded: bool,
    },
    /// What happened to it since the last commit, if anything did.
    File(Option<What>),
    /// Why there is no telling what is in the folder of its path: its name.
    Trouble,
}

/// What is looked at by itself of a folder, with the open files that show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Part {
    /// What is in it.
    Files,
    /// How it differs from its last commit.
    Changes,
    /// What the last turns changed.
    Turns,
}

impl Part {
    const ALL: [Self; 3] = [Self::Files, Self::Changes, Self::Turns];

    /// The one that has what a tab shows of a file.
    pub(crate) fn of(view: View) -> Self {
        match view {
            View::Text => Self::Files,
            View::Changes => Self::Changes,
            View::Turn(_) => Self::Turns,
        }
    }
}

/// How far a look at a part of a folder is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Look {
    #[default]
    Rest,
    /// It will begin: what changes until then, it sees.
    Asked,
    /// It is under way, and whether another is to follow.
    UnderWay { again: bool },
}

/// A list of the sidebar.
pub(crate) type Place = (Page, Since);

/// What there is to see of a project's folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Sight {
    /// Its tree, or its changes since the last commit.
    Whole,
    File(FileId),
    /// What the last turn of the thread changed.
    Turn(ThreadId),
}

#[derive(Default)]
struct Folder {
    unfolded: HashSet<SharedString>,
    /// What is in the folders that were unfolded, and in itself, the empty
    /// path.
    listings: HashMap<SharedString, Listing>,
    status: Option<Result<Rc<Status>, SharedString>>,
    rows: Rc<[Row]>,
    /// The first line of each page that was in sight.
    first: HashMap<Place, usize>,
    /// By [`Part`].
    looks: [Look; Part::ALL.len()],
}

#[derive(Default)]
pub(crate) struct State {
    folders: BTreeMap<ProjectId, Folder>,
    open: BTreeMap<FileId, Open>,
    /// The number of the next file that is opened.
    next: u32,
    /// What was in sight when this was last asked.
    seen: Vec<(ProjectId, Sight)>,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// A folder of the tree was pressed: it unfolds, or folds.
    Pressed(ProjectId, SharedString),
    /// A file is to be shown: where it is open, or in the focused group of
    /// this window.
    Opened {
        window: WindowId,
        project: ProjectId,
        path: SharedString,
        view: View,
    },
    Scrolled(FileId, (f32, f32)),
    /// The first line in sight of a page of the sidebar is this one.
    PageScrolled(ProjectId, Place, usize),
    /// Something of the project's folder was read.
    Found(ProjectId, Found),
    /// This part of the project's folder is being looked at.
    LookBegan(ProjectId, Part),
    /// The same as [`Self::Found`], and the look at this part is over.
    Looked(ProjectId, Part, Found),
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    match message {
        Message::Pressed(project, path) => {
            let folder = model.folders.folders.entry(project).or_default();
            let unfolds = !folder.unfolded.remove(&path);
            if unfolds {
                folder.unfolded.insert(path.clone());
            }
            folder.draw();
            // With it, what was unfolded in it is there again.
            let mut unfolded = folder.unfolded_rows();
            unfolded.retain(|row| is_within(row, &path));
            let list = |path| Effect::ListFolder(project, path);
            unfolded.into_iter().map(list).collect::<Vec<_>>().into()
        }
        Message::Opened {
            window,
            project,
            path,
            view,
        } => {
            let id = model.folders.file(project, path, view);
            model.show(window, Kind::File(id)).into()
        }
        Message::Scrolled(id, scroll) => {
            if let Some(open) = model.folders.open.get_mut(&id) {
                open.scroll = scroll;
            }
            Reach::Nothing.into()
        }
        Message::PageScrolled(project, page, first) => {
            if let Some(folder) = model.folders.folders.get_mut(&project) {
                folder.first.insert(page, first);
            }
            Reach::Nothing.into()
        }
        Message::Found(project, found) => {
            if !model.is_folder(project, &found.folder) {
                return Reach::Nothing.into();
            }
            model.take_found(project, found).into()
        }
        Message::LookBegan(project, part) => {
            if let Some(folder) = model.folders.folders.get_mut(&project) {
                folder.looks[part as usize] = Look::UnderWay { again: false };
            }
            Reach::Nothing.into()
        }
        Message::Looked(project, part, found) => {
            if !model.is_folder(project, &found.folder) {
                return Reach::Nothing.into();
            }
            let reach = model.take_found(project, found);
            let Some(folder) = model.folders.folders.get_mut(&project) else {
                return reach.into();
            };
            let look = std::mem::take(&mut folder.looks[part as usize]);
            let again = look == Look::UnderWay { again: true };
            let effects = again.then(|| model.folders.look_at(project, &[part]));
            Outcome {
                reach,
                effects: effects.flatten().into_iter().collect(),
            }
        }
    }
}

impl Folder {
    /// Takes in what is in a folder of it; whether that is news.
    fn list(&mut self, path: SharedString, listing: Listing) -> bool {
        let differs = self.listings.get(&path) != Some(&listing);
        if differs {
            self.listings.insert(path, listing);
        }
        differs
    }

    /// The folders whose contents are in the tree, but for itself.
    fn unfolded_rows(&self) -> Vec<SharedString> {
        let unfolded = |row: &&Row| row.of == Of::Folder { unfolded: true };
        let rows = self.rows.iter().filter(unfolded);
        rows.map(|row| row.path.clone()).collect()
    }

    /// Makes the lines of the tree anew.
    fn draw(&mut self) {
        let status = match &self.status {
            Some(Ok(status)) => Some(&**status),
            _ => None,
        };
        // What was deleted is in no listing: it stands where it was.
        let mut gone = BTreeMap::<&str, Vec<&str>>::new();
        for file in status.iter().flat_map(|status| &status.files) {
            if file.what == What::Deleted {
                let (within, name) = parted(&file.path);
                gone.entry(within).or_default().push(name);
            }
        }
        let mut rows = Vec::new();
        self.draw_into(&mut rows, "", 0, status, &gone);
        self.rows = rows.into();
    }

    fn draw_into(
        &self,
        rows: &mut Vec<Row>,
        within: &str,
        depth: u16,
        status: Option<&Status>,
        gone: &BTreeMap<&str, Vec<&str>>,
    ) {
        let items = match self.listings.get(within) {
            Some(Ok(items)) => items,
            Some(Err(why)) => {
                rows.push(Row {
                    path: within.to_owned().into(),
                    name: why.clone(),
                    depth,
                    of: Of::Trouble,
                });
                return;
            }
            None => return,
        };
        let path_of = |name: &str| match within {
            "" => name.to_owned(),
            _ => format!("{within}/{name}"),
        };
        let files_from = items.partition_point(|item| item.is_folder);
        for item in &items[..files_from] {
            let path = SharedString::from(path_of(&item.name));
            let unfolded = self.unfolded.contains(&path);
            rows.push(Row {
                path: path.clone(),
                name: item.name.clone(),
                depth,
                of: Of::Folder { unfolded },
            });
            if unfolded {
                self.draw_into(rows, &path, depth + 1, status, gone);
            }
        }
        let first = rows.len();
        let mut file = |name: SharedString, what: Option<What>| {
            let path = SharedString::from(path_of(&name));
            rows.push(Row {
                of: Of::File(what.or_else(|| Some(status?.file(&path)?.what))),
                path,
                name,
                depth,
            });
        };
        for item in &items[files_from..] {
            file(item.name.clone(), None);
        }
        if let Some(gone) = gone.get(within) {
            // One git was told to forget is still there.
            let there = |name: &str| items.iter().any(|item| item.name == *name);
            for name in gone.iter().filter(|name| !there(name)) {
                file((*name).to_owned().into(), Some(What::Deleted));
            }
            rows[first..].sort_by_cached_key(|row| row.name.to_lowercase());
        }
    }
}

impl State {
    /// The file as it is open, or opened now.
    fn file(&mut self, project: ProjectId, path: SharedString, view: View) -> FileId {
        let same = |of: &Open| of.project == project && of.path == path && of.view == view;
        if let Some((&id, _)) = self.open.iter().find(|(_, of)| same(of)) {
            return id;
        }
        let id = FileId(self.next);
        self.next += 1;
        let open = Open {
            project,
            path,
            view,
            contents: None,
            scroll: (0.0, 0.0),
        };
        self.open.insert(id, open);
        id
    }

    /// The files of the project that are open.
    pub(super) fn files_of(&self, project: ProjectId) -> Vec<FileId> {
        let of = self.open.iter().filter(|(_, open)| open.project == project);
        of.map(|(&id, _)| id).collect()
    }

    /// Forgets the files that are open no more.
    pub(super) fn keep(&mut self, is_open: impl Fn(FileId) -> bool) {
        self.open.retain(|&id, _| is_open(id));
    }

    pub(super) fn forget(&mut self, project: ProjectId) {
        self.folders.remove(&project);
    }

    /// Looks at those of the parts that are seen.
    fn look_at(&mut self, project: ProjectId, parts: &[Part]) -> Option<Effect> {
        let mut begin = Vec::new();
        for &part in parts {
            let shows = |sight| match sight {
                Sight::Whole => part != Part::Turns,
                Sight::Turn(_) => part == Part::Turns,
                Sight::File(id) => {
                    let open = self.open.get(&id);
                    open.is_some_and(|open| Part::of(open.view) == part)
                }
            };
            if !self
                .seen
                .iter()
                .any(|&(of, sight)| of == project && shows(sight))
            {
                continue;
            }
            let look = &mut self.folders.entry(project).or_default().looks[part as usize];
            match look {
                Look::Rest => {
                    *look = Look::Asked;
                    begin.push(part);
                }
                Look::Asked => {}
                Look::UnderWay { again } => *again = true,
            }
        }
        (!begin.is_empty()).then_some(Effect::LookAtFolder(project, begin))
    }

    /// Takes in what was found. Most looks find nothing new, and then no
    /// one is to hear of it.
    fn take(&mut self, project: ProjectId, found: Found) -> Reach {
        let mut news = false;
        for (id, contents) in found.open {
            if let Some(open) = self.open.get_mut(&id)
                && open.contents.as_deref() != Some(&contents)
            {
                open.contents = Some(contents.into());
                news = true;
            }
        }
        if let Some(folder) = self.folders.get_mut(&project) {
            let mut differs = false;
            for (path, listing) in found.listings {
                differs |= folder.list(path, listing);
            }
            if let Some(status) = found.status {
                let same = match (&folder.status, &status) {
                    (Some(Ok(old)), Ok(new)) => **old == *new,
                    (Some(Err(old)), Err(new)) => old == new,
                    _ => false,
                };
                if !same {
                    folder.status = Some(status.map(Rc::new));
                    differs = true;
                }
            }
            if differs {
                folder.draw();
                news = true;
            }
        }
        if news { Reach::Model } else { Reach::Nothing }
    }
}

impl Model {
    /// Reads what came in sight since this was last called: a tree, as the
    /// sidebar of a window shows or goes to another thread, and a file, as
    /// its tab shows.
    pub(super) fn see_folders(&mut self) -> Vec<Effect> {
        // Without a window nothing is.
        let there = !self.background.away;
        let windows = || self.windows.iter().filter(move |_| there);
        let trees = windows().filter_map(|window| {
            let shown = window.sidebar(Region::Folder).is_shown();
            let whole = shown.then(|| project(self, window.id)).flatten()?;
            Some((whole, Sight::Whole))
        });
        let turns = windows().filter_map(|window| {
            let shown = window.sidebar(Region::Folder).is_shown()
                && (window.page, window.since) == (Page::Git, Since::Turn);
            let thread = select::current(self, window.id).filter(|_| shown)?;
            Some((self.desk(thread)?.project, Sight::Turn(thread)))
        });
        let files = self.folders.open.iter().filter_map(|(&id, open)| {
            let shown = windows().any(|window| window.tabs.shows(Kind::File(id)));
            shown.then_some((open.project, Sight::File(id)))
        });
        let mut seen: Vec<_> = trees.chain(turns).chain(files).collect();
        seen.sort_unstable();
        seen.dedup();
        let before = std::mem::replace(&mut self.folders.seen, seen);
        let mut new = self.folders.seen.clone();
        new.retain(|sight| !before.contains(sight));
        new.into_iter()
            .filter_map(|(project, sight)| match sight {
                Sight::File(file) => Some(Effect::ReadFile(file)),
                Sight::Whole | Sight::Turn(_) => self.look_at(project),
            })
            .collect()
    }

    /// Takes in what was found of the project's folder.
    fn take_found(&mut self, project: ProjectId, mut found: Found) -> Reach {
        let mut reach = Reach::Nothing;
        for (thread, noted, status) in std::mem::take(&mut found.turns) {
            if self.last_turns.take(thread, noted, status) {
                reach = Reach::Model;
            }
        }
        reach.max(self.folders.take(project, found))
    }

    /// Whether the project is there and has this folder still: the number
    /// of one that was removed may be another's.
    fn is_folder(&self, project: ProjectId, folder: &str) -> bool {
        let project = self.project(project);
        project.is_some_and(|project| project.folder == *folder)
    }

    /// Looks at every folder that is seen.
    pub(super) fn look_at_seen(&mut self) -> Vec<Effect> {
        let mut seen: Vec<_> = self.folders.seen.iter().map(|sight| sight.0).collect();
        seen.dedup();
        seen.into_iter()
            .filter_map(|project| self.look_at(project))
            .collect()
    }

    /// Looks at the project's folder, which may have changed, if it is seen.
    pub(super) fn look_at(&mut self, project: ProjectId) -> Option<Effect> {
        self.hints.folder_changed(project);
        self.folders.look_at(project, &Part::ALL)
    }
}

// Selects.

/// The project a window's sidebar on the right is about.
pub(crate) fn project(model: &Model, window: WindowId) -> Option<ProjectId> {
    Some(model.desk(select::current(model, window)?)?.project)
}

/// What there is to look up of the project's folder: what is in sight; none
/// once it is gone.
pub(crate) fn wanted(model: &Model, project: ProjectId) -> Option<Request> {
    let State { folders, seen, .. } = &model.folders;
    let folder = folders.get(&project)?;
    let tree = seen.contains(&(project, Sight::Whole));
    let mut list = Vec::new();
    if tree {
        list.push(SharedString::default());
        list.extend(folder.unfolded_rows());
    }
    let seen = seen.iter().filter(|sight| sight.0 == project);
    let mut open = Vec::new();
    let mut shown = Vec::new();
    for (_, sight) in seen {
        match *sight {
            Sight::Whole => {}
            Sight::File(id) => open.extend(file(model, id)),
            Sight::Turn(thread) => shown.push(thread),
        }
    }
    Some(Request {
        folder: model.project(project)?.folder.clone(),
        list,
        status: tree,
        turns: turns(model, &open, &shown),
        open,
        noted_in: None,
    })
}

/// What there is to look up of the last turns whose changes are `shown`, and
/// of those the files that are `open` show.
fn turns(model: &Model, open: &[Wanted], shown: &[ThreadId]) -> Vec<WantedTurn> {
    let of_file = |of: &Wanted| match of.view {
        View::Turn(thread) => Some(thread),
        View::Text | View::Changes => None,
    };
    let mut threads: Vec<_> = open.iter().filter_map(of_file).collect();
    threads.extend(shown);
    threads.sort_unstable();
    threads.dedup();
    let wanted = |thread| {
        let status = shown.contains(&thread) && !last_turn::is_settled(model, thread);
        let shows = status || open.iter().any(|of| of_file(of) == Some(thread));
        Some(WantedTurn {
            thread,
            noted: last_turn::noted(model, thread).filter(|_| shows)?,
            status,
        })
    };
    threads.into_iter().filter_map(wanted).collect()
}

/// Where an open file is, from the root on.
pub(crate) fn full_path(model: &Model, id: FileId) -> Option<SharedString> {
    let open = open(model, id)?;
    let folder = &model.project(open.project)?.folder;
    Some(files::whole(folder, &open.path).into())
}

/// What there is to look up of an open file, by itself.
pub(crate) fn wanted_file(model: &Model, id: FileId) -> Option<(ProjectId, Request)> {
    let project = open(model, id)?.project;
    let open: Vec<_> = file(model, id).into_iter().collect();
    let request = Request {
        folder: model.project(project)?.folder.clone(),
        turns: turns(model, &open, &[]),
        open,
        ..Request::default()
    };
    Some((project, request))
}

fn file(model: &Model, id: FileId) -> Option<Wanted> {
    let open = open(model, id)?;
    let status = match open.view {
        View::Turn(thread) => last_turn::status(model, thread),
        View::Text | View::Changes => status(model, open.project),
    };
    let status = status.and_then(Result::ok);
    Some(Wanted {
        id,
        path: open.path.clone(),
        was: status.and_then(|of| of.file(&open.path)?.was.clone()),
        view: open.view,
    })
}

/// The lines of the tree, or why there are none.
pub(crate) fn rows(model: &Model, project: ProjectId) -> Result<Rc<[Row]>, SharedString> {
    let Some(folder) = model.folders.folders.get(&project) else {
        return Ok(Rc::default());
    };
    match folder.listings.get("") {
        Some(Err(why)) => Err(why.clone()),
        _ => Ok(folder.rows.clone()),
    }
}

/// How the folder stands against its last commit, or why there is no
/// telling; none until it was looked at.
pub(crate) fn status(
    model: &Model,
    project: ProjectId,
) -> Option<Result<Rc<Status>, SharedString>> {
    model.folders.folders.get(&project)?.status.clone()
}

/// The line a page of the sidebar begins with as it shows the folder again.
pub(crate) fn first_row(model: &Model, project: ProjectId, page: Place) -> usize {
    let folder = model.folders.folders.get(&project);
    folder
        .and_then(|folder| folder.first.get(&page).copied())
        .unwrap_or(0)
}

pub(crate) fn open(model: &Model, id: FileId) -> Option<&Open> {
    model.folders.open.get(&id)
}

/// What the tab of an open file is called.
pub(crate) fn title(open: &Open) -> SharedString {
    let (_, name) = parted(&open.path);
    match open.view {
        View::Text => name.to_owned().into(),
        View::Changes => format!("{name} \u{b7} changes").into(),
        View::Turn(_) => format!("{name} \u{b7} last turn").into(),
    }
}

/// The folder a path is in, empty for the project's own, and its name there.
pub(crate) fn parted(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// Whether `path` is `folder`, or in it.
pub(super) fn is_within(path: &str, folder: &str) -> bool {
    let rest = path.strip_prefix(folder);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

#[cfg(test)]
mod tests;
