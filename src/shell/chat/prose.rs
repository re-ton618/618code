//! What an agent writes: Markdown in the 618 look, as it streams in.
//!
//! Code of its own lines is cut out of the text and drawn as a block of
//! this app's: a header with the language and Copy over the code. The rest
//! is NSH's text view, its parts styled by [`parts`].

use nsh_base::text_view::{
    Block, CodeBlock, CustomNode, Document, Inline, TextViewPart as Part, TextViewParts,
};
use nsh_base::{TextViewElement, text_view, theme};
use nsh_core::LineHeight;
use nsh_core::prelude::*;

use super::copy::copy_cell;
use super::find::{self, Place};
use super::links;
use super::picture::Pictures;
use super::row::{MONO, end_padding, mark_column};
use crate::markdown::{self, Code, HERE, PICTURE, Stretch, stretches};
use crate::model::conversation::EntryKind;
use crate::model::find::Part as Within;
use crate::model::{EntryId, ThreadId};
use crate::shell::{Here, here, phone};
use crate::theme as tokens;
use crate::ui::{MenuRows, caption, menu_row, subject_menu};
use crate::words::Marks;

/// The widest a line of prose gets: past it the eye loses the next line.
const MEASURE: f32 = 760.0;

pub(super) fn text_size() -> f32 {
    phone::size(13.0, 15.0)
}

pub(super) fn line_height() -> f32 {
    phone::size(20.0, 23.0)
}

/// Where it begins: a phone has no room to leave before it.
pub(super) fn left() -> f32 {
    phone::size(mark_column(), end_padding())
}

const PADDING_Y: f32 = 12.0;
const BLOCK_GAP: f32 = 10.0;
const HEADING_SIZES: [(Part, f32); 6] = [
    (Part::Heading1, 16.0),
    (Part::Heading2, 15.0),
    (Part::Heading3, 14.0),
    (Part::Heading4, 13.0),
    (Part::Heading5, 13.0),
    (Part::Heading6, 13.0),
];
const LIST_GAP: f32 = 4.0;
const LIST_INDENT: f32 = 18.0;
const TASK_BOX: f32 = 11.0;
const QUOTE_PADDING: f32 = 12.0;
const TABLE_PADDING_X: f32 = 10.0;
const TABLE_PADDING_Y: f32 = 5.0;
const CODE_PADDING_X: f32 = 10.0;
const CODE_PADDING_Y: f32 = 8.0;

pub(in crate::shell) fn code_text_size() -> f32 {
    phone::size(11.0, 12.5)
}

pub(in crate::shell) fn code_line_height() -> f32 {
    phone::size(17.0, 19.0)
}

/// Code in a line of text, a little smaller than it: monospaced letters
/// look larger.
fn inline_code_size() -> f32 {
    phone::size(11.5, 13.5)
}

fn table_text_size() -> f32 {
    phone::size(11.0, 13.0)
}

fn table_line_height() -> f32 {
    phone::size(16.0, 19.0)
}

/// The cell that copies the code is in it.
fn code_header_height() -> f32 {
    phone::size(26.0, phone::CELL_HEIGHT)
}

fn code_header_text_size() -> f32 {
    phone::size(10.0, 12.0)
}

/// The 618 look of a text view: square, its lines one point, its text the
/// app's. Provided over the whole conversation.
pub(super) fn parts() -> TextViewParts {
    let parts = TextViewParts::new()
        .part(Part::Root, |s| {
            s.gap(px(BLOCK_GAP))
                .text_size(px(text_size()))
                .line_height(px(line_height()))
        })
        .part(Part::Blockquote, |s| {
            s.gap(px(BLOCK_GAP))
                .ps(px(QUOTE_PADDING))
                .border_color(move || theme().border)
                .text_color(move || theme().muted_foreground)
        })
        .part(Part::Alert, |s| s.rounded(px(0.0)))
        .part(Part::List, |s| s.gap(px(LIST_GAP)))
        .part(Part::ListItem, |s| s.ps(px(LIST_INDENT)))
        .part(Part::ListItemContent, |s| s.gap(px(LIST_GAP)))
        .part(Part::TaskMarker, |s| {
            s.size(px(TASK_BOX))
                .mt(px((line_height() - TASK_BOX) / 2.0))
                .rounded(px(0.0))
        })
        .part(Part::Code, |s| {
            s.text_size(px(inline_code_size()))
                .bg(move || theme().muted)
                .rounded(px(0.0))
        })
        .part(Part::Keyboard, |s| s.rounded(px(0.0)))
        .part(Part::Highlight, |s| s.rounded(px(0.0)))
        .part(Part::SearchMatch, |s| {
            s.rounded(px(0.0)).bg(tokens::found_tint)
        })
        .part(Part::CurrentSearchMatch, |s| {
            s.rounded(px(0.0)).bg(tokens::found_now_tint)
        })
        .part(Part::Image, |s| s.rounded(px(0.0)))
        .part(Part::Table, |s| {
            s.text_size(px(table_text_size()))
                .line_height(px(table_line_height()))
        })
        .part(Part::TableHead, |s| s.bg(move || theme().card))
        .part(Part::TableCell, |s| {
            s.px(px(TABLE_PADDING_X)).py(px(TABLE_PADDING_Y))
        })
        .part(Part::TableHeaderCell, |s| {
            s.text_size(px(table_text_size()))
        })
        // Its frame is drawn by whoever shows the code.
        .part(Part::CodeBlock, |s| {
            s.rounded(px(0.0))
                .border(px(0.0))
                .bg(move || AdaptiveColor::TRANSPARENT)
                .text_size(px(code_text_size()))
                .line_height(px(code_line_height()))
        })
        .part(Part::CodeBlockCode, |s| {
            s.px(px(CODE_PADDING_X)).py(px(CODE_PADDING_Y))
        });
    HEADING_SIZES
        .into_iter()
        .fold(parts, |parts, (part, size)| {
            parts.part(part, move |s| {
                let line = line_height();
                let size = phone::size(size, size + 2.0);
                s.text_size(px(size)).line_height(px(line))
            })
        })
}

/// What the agent says, or goes on with once it made room, as Markdown.
pub(super) fn prose(thread: ThreadId, id: EntryId) -> View {
    let Here { store, .. } = here();
    let stretches = store.entry(thread, id, |entry| match &entry.kind {
        EntryKind::Assistant { text, streaming } => {
            let stretches = stretches(text, *streaming).into_iter();
            stretches.enumerate().collect::<Vec<_>>()
        }
        EntryKind::MadeRoom(room) => {
            let stretches = stretches(&room.summary, false).into_iter();
            stretches.enumerate().collect()
        }
        _ => Vec::new(),
    });
    // The app's own menu, in place of the system's for text.
    let body = element_ref();
    let selected = stored(SharedString::default());
    let menu = move |rows: MenuRows| {
        let copied = selected.get();
        rows.when(!copied.is_empty(), |rows| {
            rows.child(menu_row("Copy", move || {
                drop(set_clipboard_text(copied.to_string()));
            }))
        })
        .child(menu_row("Select All", move || body.select_all()))
    };
    let answer = view().w_full().child(
        view()
            .element_ref(&body)
            .w_full()
            .gap(px(BLOCK_GAP))
            .child(each(
                stretches,
                |(at, stretch): &(usize, Stretch)| (*at, matches!(stretch, Stretch::Code(_))),
                move |stretch, _| {
                    let (at, code) =
                        stretch.with_untracked(|(at, of)| (*at, matches!(of, Stretch::Code(_))));
                    let marks = find::marks(thread, id, Within::Text(at as u32));
                    if code {
                        code_block(computed(move || match stretch.get().1 {
                            Stretch::Code(code) => Shown::of(code, &marks.get()),
                            Stretch::Prose(_) => Shown::default(),
                        }))
                        .into_element()
                    } else {
                        let text = computed(move || match stretch.get().1 {
                            Stretch::Prose(text) => text,
                            Stretch::Code(_) => SharedString::default(),
                        });
                        when(
                            move || marks.with(Marks::is_empty),
                            move || markdown((thread, id), move || text.get()),
                        )
                        .otherwise(move || marked((thread, id), text, marks))
                        .into_element()
                    }
                },
            )),
    );
    view()
        .w_full()
        .pl(px(left()))
        .pr(px(end_padding()))
        .py(px(PADDING_Y))
        // The menu is asked for within what can be selected, or the system's
        // comes first.
        .child(
            view()
                .w_full()
                .max_w(px(MEASURE))
                .selectable(true)
                .on_text_selection_change(move |event: &TextSelectionEvent| {
                    selected.replace(event.text.clone().into());
                })
                // Held by a finger, text has the menu of the phone's own.
                .child(if phone::is_drawn() {
                    answer.into_element()
                } else {
                    subject_menu(answer, menu).into_element()
                }),
        )
}

/// Text that is no Markdown, laid out as [`prose`] is.
pub(in crate::shell) fn plain_prose(says: SharedString) -> View {
    view()
        .w_full()
        .pl(px(left()))
        .pr(px(end_padding()))
        .py(px(PADDING_Y))
        .child(
            text(says)
                .max_w(px(MEASURE))
                .text_size(px(text_size()))
                .line_height(px(line_height()))
                .select_text()
                .text_color(move || theme().foreground),
        )
}

/// Markdown that no agent wrote: what is new in a release of the app.
pub(in crate::shell) fn news_prose(says: SharedString) -> TextViewElement {
    provide_context(parts());
    let read = links::reader(markdown::options());
    text_view()
        .document(move || read(says.clone()))
        .options(markdown::options())
        .on_link_press(links::follow())
        .selectable(true)
}

/// `of` is the thread, and the entry the text is of.
fn markdown(of: (ThreadId, EntryId), text: impl Fn() -> SharedString + 'static) -> TextViewElement {
    let read = links::reader(markdown::options());
    dressed(of, text_view().document(move || read(text())))
}

/// The same with what is looked for marked.
fn marked(
    of: (ThreadId, EntryId),
    text: Memo<SharedString>,
    marks: Memo<Marks>,
) -> TextViewElement {
    let read = links::reader(markdown::options());
    let marked = text_view().document(move || {
        let document = read(text.get());
        marks.with(|marks| markdown::mark(document, marks))
    });
    dressed(of, marked)
}

fn dressed((thread, entry): (ThreadId, EntryId), view: TextViewElement) -> TextViewElement {
    let (pictures, place) = (Pictures::of(thread, entry), use_context::<Place>());
    view.options(markdown::options())
        .render_custom(move |node: &CustomNode| match node.name.as_str() {
            PICTURE => pictures.draw(node).into_element(),
            _ => in_marks(node, place),
        })
        .on_link_press(links::follow())
        // A link has the menu of the text around it, to copy what is selected.
        .context_menu(Vec::new())
        .selectable(true)
        .render_code_block(|block: &CodeBlock| {
            let shown = Shown {
                code: Code {
                    language: block.language.clone().unwrap_or_default().into(),
                    code: block.code.clone().into(),
                },
                marked: block.content.clone(),
            };
            code_block(computed(move || shown.clone()))
        })
}

/// What [`crate::markdown`] put in a text for its marks.
fn in_marks(node: &CustomNode, place: Option<Place>) -> AnyElement {
    match (node.name.as_str(), place) {
        (HERE, Some(place)) => place.mark().into_element(),
        // The only other one, code.
        _ => text(node.text.clone())
            .font_family(MONO)
            .text_size(px(inline_code_size()))
            .into_element(),
    }
}

/// Code as it is shown: with marks it is all in one color, as a text view
/// shows either.
#[derive(Debug, Clone, PartialEq, Default)]
struct Shown {
    code: Code,
    /// None of it without marks.
    marked: Vec<Inline>,
}

impl Shown {
    fn of(code: Code, marks: &Marks) -> Self {
        let marked = markdown::mark_code(&code.code, marks);
        Self { code, marked }
    }
}

/// Code in the colors of its language, as wide as it is given and scrolled
/// sideways where a line is longer.
pub(super) fn highlighted(
    language: impl Fn() -> SharedString + 'static,
    code: impl Fn() -> SharedString + 'static,
) -> TextViewElement {
    colored(move || Shown {
        code: Code {
            language: language(),
            code: code(),
        },
        marked: Vec::new(),
    })
}

fn colored(shown: impl Fn() -> Shown + 'static) -> TextViewElement {
    let place = use_context::<Place>();
    text_view()
        .document(move || {
            let Shown { code, marked } = shown();
            let language = Some(code.language.to_string()).filter(|name| !name.is_empty());
            let mut block = CodeBlock::new(language, code.code.to_string());
            block.content = marked;
            Document::new(vec![Block::CodeBlock(block)])
        })
        .options(markdown::options())
        .render_custom(move |node: &CustomNode| in_marks(node, place))
        .selectable(true)
}

/// A block of code under its language and a cell that copies it.
fn code_block(shown: Memo<Shown>) -> View {
    view()
        .w_full()
        .border_1()
        .border_color(move || theme().border)
        .child(
            view()
                .w_full()
                .h(px(code_header_height()))
                .flex_row()
                .items_center()
                .select_none()
                .bg(move || theme().card)
                .border_b_1()
                .border_color(move || theme().border)
                .child(
                    caption(
                        move || {
                            shown.with(|shown| match shown.code.language.as_str() {
                                "" => "text".into(),
                                _ => shown.code.language.clone(),
                            })
                        },
                        code_header_text_size(),
                    )
                    .flex_1()
                    .min_w(px(0.0))
                    .px(px(CODE_PADDING_X))
                    .text_color(move || theme().muted_foreground),
                )
                .child(copy_cell("Copy", move || {
                    shown.with_untracked(|shown| shown.code.code.to_string())
                })),
        )
        .child(colored(move || shown.get()))
}

/// Plain monospaced text, as it was printed, its long lines wrapped.
pub(super) fn printed(output: impl Fn() -> SharedString + 'static) -> Text {
    as_printed(text(output))
}

/// `text` in the look of that.
pub(super) fn as_printed(text: Text) -> Text {
    text.font_family(MONO)
        .text_size(px(code_text_size()))
        .line_height(LineHeight::from(px(code_line_height())))
        .select_text()
        .text_color(move || theme().muted_foreground)
}
