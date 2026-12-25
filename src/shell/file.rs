//! The tab of a file, only to be read: its text in the colors of its
//! language, or its changes, since the last commit or in the last turn of a
//! thread. It follows the file as that changes.

mod changes;

use std::rc::Rc;
use std::time::Duration;

use nsh_base::editor::{EditorApi, EditorClasses, EditorEvent};
use nsh_base::{Editor, editor, theme};
use nsh_core::prelude::*;

use super::chat::{MONO, code_line_height, code_text_size};
use super::parts::{BAR_CELL_WIDTH, changed_lines};
use super::{Here, here};
use crate::files::Contents;
use crate::model::Message;
use crate::model::editors::{self, Message as EditorMessage};
use crate::model::folders::{self, FileId, Message as FolderMessage, View as FileView, parted};
use crate::model::select;
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, Tone, chrome_button, hint, strip};

const BAR_HEIGHT: f32 = 28.0;
const PADDING: f32 = 10.0;
const GAP: f32 = 8.0;
const NAME_SIZE: f32 = 11.0;
const FOLDER_SIZE: f32 = 10.0;
const EDITOR_ICON_SIZE: f32 = 12.0;

type Shown = Memo<Option<Rc<Contents>>>;

/// What a tab has under its bar.
#[derive(Debug, Clone, PartialEq)]
enum Shape {
    Text,
    Changes,
    Nothing(SharedString),
}

pub(super) fn file(id: FileId) -> impl IntoElement {
    let Here { store, .. } = here();
    let contents: Shown = store.select(move |model| folders::open(model, id)?.contents.clone());
    let shape = computed(move || {
        contents.with(|contents| {
            Some(match &**contents.as_ref()? {
                Contents::Text { .. } => Shape::Text,
                Contents::Changes { .. } => Shape::Changes,
                Contents::Nothing(why) => Shape::Nothing(why.clone()),
            })
        })
    });
    let cut = computed(move || {
        contents.with(|contents| {
            matches!(
                contents.as_deref(),
                Some(Contents::Text { cut: true, .. } | Contents::Changes { cut: true, .. })
            )
        })
    });
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(bar(id, contents))
        .child(when(cut, || {
            strip("This is long: only its beginning is shown.")
                .border_b_1()
                .border_color(move || theme().border)
        }))
        // It stays as the contents change, and with it where it is scrolled.
        .child(dynamic(move || {
            let shape = shape.get()?;
            Some(untracked(|| match shape {
                Shape::Text => text_of(id, contents).into_element(),
                Shape::Changes => changes::changes(id, contents).into_element(),
                Shape::Nothing(why) => strip(why).into_element(),
            }))
        }))
}

/// What the file is called, the folder it is in, how many lines it has or
/// how many changed, and the way to the user's editor.
fn bar(id: FileId, contents: Shown) -> View {
    let Here { store, .. } = here();
    let path = store.select(move |model| {
        let open = folders::open(model, id);
        open.map(|open| open.path.clone()).unwrap_or_default()
    });
    let name = move || SharedString::from(path.with(|path| parted(path).1.to_owned()));
    // Where it is and, if so, whose last turn changed it.
    let within = store.select(move |model| {
        let Some(open) = folders::open(model, id) else {
            return SharedString::default();
        };
        let (within, _) = parted(&open.path);
        let FileView::Turn(thread) = open.view else {
            return within.to_owned().into();
        };
        let title = select::line(model, thread).title;
        let whose = format!("last turn of \u{201c}{title}\u{201d}");
        match within {
            "" => whose,
            _ => format!("{within} \u{b7} {whose}"),
        }
        .into()
    });
    let figure = move || {
        let small = |says: String| {
            text(says)
                .flex_shrink_0()
                .text_size(px(FOLDER_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().muted_foreground)
                .into_element()
        };
        contents.with(|contents| match contents.as_deref()? {
            Contents::Text { lines: 1, .. } => Some(small("1 line".to_owned())),
            Contents::Text { lines, cut, .. } => (!cut).then(|| small(format!("{lines} lines"))),
            &Contents::Changes { added, removed, .. } => {
                Some(changed_lines(move || Some((added, removed)), FOLDER_SIZE).into_element())
            }
            Contents::Nothing(_) => None,
        })
    };
    let editor = store.select(|model| editors::in_use(model).map(|editor| editor.name));
    let opens = computed(move || {
        contents.with(|contents| !matches!(contents.as_deref(), None | Some(Contents::Nothing(_))))
    });
    let named = view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(GAP))
        .px(px(PADDING))
        .role(AccessibilityRole::Header)
        .label(move || path.get())
        .tooltip(hint(move || path.get()))
        .child(
            text(name)
                .min_w(px(0.0))
                .text_size(px(NAME_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().foreground),
        )
        .child(
            text(move || within.get())
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(FOLDER_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().muted_foreground),
        )
        .child(dynamic(figure));
    view()
        .w_full()
        .h(px(BAR_HEIGHT + CHROME_BORDER_WIDTH))
        .flex_shrink_0()
        .flex_row()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
        .child(named)
        .child(dynamic(move || {
            let editor = editor.get().filter(|_| opens.get())?;
            Some(open_in(id, editor))
        }))
}

/// The cell that opens the file. Where the last thing that was to open did not,
/// it says so, as the bar's cell does, which may be hidden.
fn open_in(id: FileId, editor: &'static str) -> impl IntoElement {
    let Here { store, .. } = here();
    let failed = store.select(|model| model.editors.failed.clone());
    let open = move || {
        if let Some(path) = store.peek(|model| folders::full_path(model, id)) {
            store.dispatch(Message::Editors(EditorMessage::Open(path)));
        }
    };
    chrome_button(
        Icon::Code,
        EDITOR_ICON_SIZE,
        "Open file in editor",
        Tone::Quiet,
        open,
    )
    .w(px(BAR_CELL_WIDTH))
    .border_l_1()
    .border_color(move || theme().border)
    .style_when(
        move || failed.with(Option::is_some),
        |s| s.bg(tokens::failed_tint),
    )
    .tooltip(hint(move || {
        let failed = failed.get();
        failed.unwrap_or_else(|| format!("Open the file \u{b7} {editor}").into())
    }))
}

/// The text, its lines numbered.
fn text_of(id: FileId, contents: Shown) -> impl IntoElement {
    let Here { store, .. } = here();
    let language = store.peek(|model| {
        let open = folders::open(model, id);
        open.map(|open| SharedString::from(parted(&open.path).1.to_owned()))
    });
    let text = move || {
        contents.with(|contents| match contents.as_deref() {
            Some(Contents::Text { text, .. }) => Some(text.clone()),
            _ => None,
        })
    };
    let mut classes = EditorClasses::default();
    classes.line_number = Some("text-text-faint".into());
    classes.selection = Some("bg-primary/35".into());
    // Nothing is typed here.
    classes.caret = Some("bg-transparent".into());

    let shown = component_ref::<Editor>();
    let (across, down) = store.peek(|model| {
        let open = folders::open(model, id);
        open.map(|open| open.scroll).unwrap_or_default()
    });
    set_timeout(Duration::ZERO, move || {
        if let Some(editor) = shown.api::<EditorApi>() {
            editor.set_scroll_offset(point(px(across), px(down)));
        }
    });
    editor()
        .component_ref(&shown)
        .value(text)
        .language(language)
        .read_only(true)
        .folding(false)
        .active_line(false)
        .indent_guides(false)
        .scroll_beyond_last_line(false)
        .font_family(MONO)
        .font_size(px(code_text_size()))
        .line_height(px(code_line_height()))
        .classes(classes)
        .accessibility_label("Contents")
        .on_scroll(move |event: &EditorEvent| {
            if let EditorEvent::Scroll(at, ..) = event {
                let scrolled = FolderMessage::Scrolled(id, (at.x.0, at.y.0));
                store.dispatch(Message::Folders(scrolled));
            }
        })
        .flex_1()
        .min_h(px(0.0))
}
