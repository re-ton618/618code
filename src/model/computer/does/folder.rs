//! A folder of the computer's that the user adds from the phone, for a thread
//! they are about to begin. The copy has it once the computer does: only that
//! gives it a number.

use crate::model::projects::ProjectId;
use crate::model::{Effect, Millis, Model, Outcome, Reach, ThreadId};
use crate::remote::wire::Act;

impl Model {
    /// The thread is to work in the folder at this path, which the computer adds
    /// where it is not in the list.
    pub(in crate::model) fn add_folder_there(
        &mut self,
        now: Millis,
        path: &str,
        thread: ThreadId,
    ) -> Outcome {
        let known = self.projects.iter().find(|of| of.folder == *path);
        if let Some(id) = known.map(|of| of.id) {
            self.work_in(thread, id);
            return vec![Effect::SaveWork].into();
        }
        let act = Act::AddFolder {
            path: path.to_owned(),
        };
        self.is_on_its_way(now, act, Vec::new(), None);
        if let Some(of) = &mut self.computer {
            of.does.refused.remove(&thread);
            if let Some(act) = of.does.acts.last_mut() {
                act.works_there = Some(thread);
            }
        }
        Reach::Model.into()
    }

    /// The computer has it, under this number, or not, and why.
    pub(super) fn folder_came(
        &mut self,
        thread: Option<ThreadId>,
        came: Result<Option<u32>, String>,
    ) -> Vec<Effect> {
        let Some(thread) = thread else {
            return Vec::new();
        };
        match (came, &mut self.computer) {
            (Ok(Some(number)), _) => self.work_in(thread, ProjectId(number)),
            (Err(why), Some(of)) => {
                of.does.refused.insert(thread, why.into());
            }
            _ => {}
        }
        vec![Effect::SaveWork]
    }
}

/// Whether the computer is to add a folder for the thread, and did not say yet
/// that it has.
pub(crate) fn adds_folder(model: &Model, thread: ThreadId) -> bool {
    let mut acts = model.computer.iter().flat_map(|of| &of.does.acts);
    acts.any(|act| act.works_there == Some(thread))
}
