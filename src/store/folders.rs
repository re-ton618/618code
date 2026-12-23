//! Looking at the folders the agents work in, off the UI's thread
//! ([`crate::files`]). When, is the model's to say
//! ([`crate::model::folders`]); how often at the most, is said here.

use std::path::Path;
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
            let Some(request) = store.peek(|model| folders::wanted(model, project)) else {
                return;
            };
            let nothing = Found {
                folder: request.folder.clone(),
                ..Found::default()
            };
            let request = Arc::new(request);
            // Both at once: `git` may take its time.
            let (first, second) = (request.clone(), request);
            let compared = blocking(move || files::compare(&second));
            if let Some(found) = result(blocking(move || files::find(&first))).await {
                tell(FolderMessage::Found(project, found));
            }
            // The look is over, whatever came of it.
            let found = result(compared).await.unwrap_or(nothing);
            store.looked.with(|looked| {
                looked.insert(project, nsh_core::time::now());
            });
            tell(FolderMessage::Looked(project, found));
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
        if let Some((project, request)) = self.peek(|model| folders::wanted_file(model, id)) {
            let shows_text = request.open.iter().any(|of| of.view == View::Text);
            let by = if shows_text {
                files::find
            } else {
                files::compare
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
