//! The editors the user's folders and files open in: which there are, and
//! the one in use.

use nsh_core::prelude::SharedString;

use super::{Effect, Model, Outcome, Reach};
use crate::editors::Editor;

#[derive(Debug, Default)]
pub(crate) struct State {
    /// The ones on this computer, the preferred first.
    pub(crate) found: Vec<Editor>,
    /// Why the last thing that was to open did not.
    pub(crate) failed: Option<SharedString>,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// These are on this computer.
    Found(Vec<Editor>),
    /// The folder or the file at this path, from the root on, is to open in
    /// the editor in use.
    Open(SharedString),
    /// It did not, and why.
    Failed(SharedString),
    /// The editor of this slug is the one in use from now on.
    Chosen(&'static str),
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    match message {
        Message::Found(found) => {
            model.editors.found = found;
            Reach::Model.into()
        }
        Message::Open(path) => {
            let Some(editor) = in_use(model).cloned() else {
                return Reach::Nothing.into();
            };
            let reach = match model.editors.failed.take() {
                Some(_) => Reach::Model,
                None => Reach::Nothing,
            };
            Outcome {
                reach,
                effects: vec![Effect::OpenIn(editor, path)],
            }
        }
        Message::Failed(why) => {
            model.editors.failed = Some(why);
            Reach::Model.into()
        }
        Message::Chosen(slug) => {
            model.settings.editor = Some(slug.into());
            model.editors.failed = None;
            vec![Effect::SaveSettings].into()
        }
    }
}

// Selects.

/// The editor things open in: the one that was chosen or, without it, the
/// preferred of those there are. None where there is none at all.
pub(crate) fn in_use(model: &Model) -> Option<&Editor> {
    let found = &model.editors.found;
    let chosen = model.settings.editor.as_ref();
    chosen
        .and_then(|slug| found.iter().find(|editor| *slug == editor.slug))
        .or(found.first())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Message as ModelMessage, update};

    #[test]
    fn things_open_in_the_chosen_editor_and_without_it_in_the_preferred_one() {
        let mut model = crate::testing::world();
        let mut send = |message| update(&mut model, 0, ModelMessage::Editors(message)).effects;
        let open = || Message::Open("/nowhere/harbor".into());
        assert_eq!(send(open()), []);

        let editor = |slug| Editor {
            slug,
            name: slug,
            program: slug.into(),
        };
        let opens_in = |slug| [Effect::OpenIn(editor(slug), "/nowhere/harbor".into())];
        send(Message::Found(vec![editor("default"), editor("zed")]));
        assert_eq!(send(open()), opens_in("default"));
        assert_eq!(send(Message::Chosen("zed")), [Effect::SaveSettings]);
        assert_eq!(send(open()), opens_in("zed"));
        // It was removed from the computer.
        send(Message::Found(vec![editor("default")]));
        assert_eq!(send(open()), opens_in("default"));
    }
}
