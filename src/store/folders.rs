//! Looking at the folders the agents work in, off the UI's thread
//! ([`crate::files`]). When, is the model's to say
//! ([`crate::model::folders`]); how often at the most, is said here.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use nsh_core::prelude::*;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;

use super::{FRAME, Store};
use crate::files::{self, Found, Request};
use crate::git;
use crate::model::folders::{self, FileId, Message as FolderMessage, Part};
use crate::model::projects::Message as ProjectMessage;
use crate::model::{Message, ProjectId};

/// The least time from the end of a look at a part of a folder to the next
/// one: an agent may change files many times a second.
const LOOKS_APART: Duration = Duration::from_millis(400);

/// A project's folder, and the branch that is checked out in it.
type Branch = (SharedString, SharedString);

/// The reading of the projects' branches.
pub(super) struct Branches {
    /// The folders whose branch is being read, and whether it was asked for
    /// again since. By folder: the number of a project that was removed may
    /// be another's while its folder still does not answer.
    reads: HashMap<SharedString, bool>,
    /// Told of each branch as it was read.
    read: UnboundedSender<Branch>,
}

impl Branches {
    pub(super) fn new() -> (Self, UnboundedReceiver<Branch>) {
        let (read, hears) = unbounded_channel();
        let reads = HashMap::new();
        (Self { reads, read }, hears)
    }

    /// Reads the branch of the folder, by itself: one on another computer may
    /// be slow, or never answer. While that goes on it is only noted that it
    /// is to be read once more, so no folder ever takes a second thread.
    fn ask(&mut self, folder: SharedString) {
        if let Some(again) = self.reads.get_mut(&folder) {
            *again = true;
            return;
        }
        self.reads.insert(folder.clone(), false);
        let read = self.read.clone();
        drop(blocking(move || {
            let branch = git::branch(Path::new(folder.as_str()));
            // The app that hears it may be gone.
            let _ = read.send((folder, branch.into()));
        }));
    }

    /// The folder was read.
    fn done(&mut self, folder: &SharedString) {
        if self.reads.remove(folder) == Some(true) {
            self.ask(folder.clone());
        }
    }
}

impl Store {
    /// Looks up which branches are checked out.
    pub(super) fn read_branches(&self) {
        let folders: Vec<_> = self.peek(|model| {
            let projects = model.projects.iter();
            projects.map(|project| project.folder.clone()).collect()
        });
        self.branches.with(|branches| {
            for folder in folders {
                branches.ask(folder);
            }
        });
    }

    /// Takes in the branches for as long as the app is there, at most once a
    /// frame: most folders answer at the same moment.
    pub(super) async fn hear_branches(self, mut hears: UnboundedReceiver<Branch>) {
        while let Some(first) = hears.recv().await {
            let mut read = vec![first];
            while let Ok(more) = hears.try_recv() {
                read.push(more);
            }
            self.branches.with(|branches| {
                for (folder, _) in &read {
                    branches.done(folder);
                }
            });
            self.dispatch(Message::Projects(ProjectMessage::BranchesRead(read)));
            timer(FRAME).await;
        }
    }

    pub(super) fn look_at_folder(&self, project: ProjectId, part: Part) {
        let store = *self;
        let tell = move |message| store.dispatch(Message::Folders(message));
        let looked = self
            .looked
            .with(|looked| looked.get(&(project, part)).copied());
        let since = looked.map(|at| nsh_core::time::now().saturating_duration_since(at));
        let wait = since.and_then(|since| LOOKS_APART.checked_sub(since));
        spawn(async move {
            if let Some(wait) = wait {
                timer(wait).await;
            }
            tell(FolderMessage::LookBegan(project, part));
            let Some(mut request) = store.peek(|model| folders::wanted(model, project)) else {
                return;
            };
            request.noted_in = store.noted_in.get();
            let nothing = Found {
                folder: request.folder.clone(),
                ..Found::default()
            };
            let found = result(blocking(move || reads(part)(&request))).await;
            store.looked.with(|looked| {
                looked.insert((project, part), nsh_core::time::now());
            });
            // The look is over, whatever came of it.
            let found = found.unwrap_or(nothing);
            tell(FolderMessage::Looked(project, part, found));
        });
    }

    pub(super) fn list_folder(&self, project: ProjectId, path: SharedString) {
        let folder = self.peek(|model| Some(model.project(project)?.folder.clone()));
        if let Some(folder) = folder {
            let request = Request {
                folder,
                list: vec![path],
                ..Request::default()
            };
            self.look_up(project, request, files::find);
        }
    }

    pub(super) fn read_file(&self, id: FileId) {
        if let Some((project, mut request)) = self.peek(|model| folders::wanted_file(model, id)) {
            request.noted_in = self.noted_in.get();
            let part = request.open.first().map(|of| Part::of(of.view));
            self.look_up(project, request, reads(part.unwrap_or(Part::Files)));
        }
    }

    /// Looks up a single thing of the project's folder.
    fn look_up(&self, project: ProjectId, request: Request, by: fn(&Request) -> Found) {
        let store = *self;
        spawn(async move {
            if let Some(found) = result(blocking(move || by(&request))).await {
                let found = FolderMessage::Found(project, found);
                store.dispatch(Message::Folders(found));
            }
        });
    }
}

/// What looks the part up.
fn reads(part: Part) -> fn(&Request) -> Found {
    match part {
        Part::Files => files::find,
        Part::Changes => files::compare,
        Part::Turns => files::compare_turns,
    }
}

/// What the task found; none where it broke down, which is a fault of the
/// app's.
async fn result(task: JoinHandle<Found>) -> Option<Found> {
    task.await
        .inspect_err(|error| log::error!("618code: a folder is not looked at: {error}"))
        .ok()
}
