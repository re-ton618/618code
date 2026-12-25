//! Looking at the folders the agents work in, off the UI's thread
//! ([`crate::files`]). When, is the model's to say
//! ([`crate::model::folders`]); how often at the most, is said here.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use nsh_core::prelude::*;
use tokio::task::JoinHandle;

use super::Store;
use crate::files::{self, Found, Request};
use crate::git;
use crate::model::folders::{self, FileId, Message as FolderMessage, View};
use crate::model::projects::Message as ProjectMessage;
use crate::model::{Message, ProjectId};

/// The least time from the end of a look at a folder to the next one: an
/// agent may change files many times a second.
const LOOKS_APART: Duration = Duration::from_millis(400);

impl Store {
    /// Which branches are checked out: a file or two each, read at once.
    pub(super) fn read_branches(&self) {
        let branches = self.peek(|model| {
            let projects = model.projects.iter();
            projects
                .map(|project| {
                    let branch = git::branch(Path::new(project.folder.as_str()));
                    (project.id, branch.into())
                })
                .collect()
        });
        self.dispatch(Message::Projects(ProjectMessage::BranchesRead(branches)));
    }

    pub(super) fn look_at_folder(&self, project: ProjectId) {
        let store = *self;
        let tell = move |message| store.dispatch(Message::Folders(message));
        let looked = self.looked.with(|looked| looked.get(&project).copied());
        let since = looked.map(|at| nsh_core::time::now().saturating_duration_since(at));
        let wait = since.and_then(|since| LOOKS_APART.checked_sub(since));
        spawn(async move {
            if let Some(wait) = wait {
                timer(wait).await;
            }
            tell(FolderMessage::LookBegan(project));
            let Some(mut request) = store.peek(|model| folders::wanted(model, project)) else {
                return;
            };
            request.noted_in = store.noted_in.get();
            let nothing = Found {
                folder: request.folder.clone(),
                ..Found::default()
            };
            let request = Arc::new(request);
            // All at once, and each is told as it comes: `git` may take its
            // time. The look is over with the last of them, whatever came of
            // them.
            let mut parts: Vec<fn(&Request) -> Found> = vec![files::find, files::compare];
            if !request.turns.is_empty() {
                parts.push(files::compare_turns);
            }
            let left = Rc::new(Cell::new(parts.len()));
            for part in parts {
                let (request, left) = (request.clone(), left.clone());
                let nothing = nothing.clone();
                spawn(async move {
                    let found = result(blocking(move || part(&request))).await;
                    let found = found.unwrap_or(nothing);
                    left.set(left.get() - 1);
                    if left.get() > 0 {
                        tell(FolderMessage::Found(project, found));
                        return;
                    }
                    store.looked.with(|looked| {
                        looked.insert(project, nsh_core::time::now());
                    });
                    tell(FolderMessage::Looked(project, found));
                });
            }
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
            let by = match request.open.first().map(|of| of.view) {
                Some(View::Changes) => files::compare,
                Some(View::Turn(_)) => files::compare_turns,
                _ => files::find,
            };
            self.look_up(project, request, by);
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

/// What the task found; none where it broke down, which is a fault of the
/// app's.
async fn result(task: JoinHandle<Found>) -> Option<Found> {
    task.await
        .inspect_err(|error| log::error!("618code: a folder is not looked at: {error}"))
        .ok()
}
