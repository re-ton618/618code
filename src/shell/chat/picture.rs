//! A picture in an answer: as large as it is or as there is room for, under a
//! line of its own, over what the agent says it shows. Pressed, it opens over
//! the window ([`crate::shell::picture`]).

use std::cell::RefCell;
use std::collections::HashMap;

use nsh_base::text_view::{CustomNode, Inline};
use nsh_base::{button, theme};
use nsh_core::ResizeMode;
use nsh_core::prelude::*;

use super::find::Place;
use crate::markdown::{HERE, picture_address};
use crate::model::pictures::{Large, Message as PictureMessage};
use crate::model::{EntryId, Message, ThreadId};
use crate::shell::{Here, here, phone};
use crate::store::Picture;
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::hint;

/// The tallest one is drawn: what is said around it stays in sight.
fn most_height() -> f32 {
    phone::size(420.0, 560.0)
}

/// On a phone one this wide is as wide as the text.
const WIDE: f32 = 160.0;
const CAPTION_GAP: f32 = 4.0;

fn caption_size() -> f32 {
    phone::size(11.0, 13.0)
}

fn caption_line_height() -> f32 {
    phone::size(16.0, 18.0)
}

/// What stands in the place of one that is not there, or not yet.
const STRIP_PADDING_X: f32 = 10.0;
const STRIP_PADDING_Y: f32 = 5.0;
const STRIP_GAP: f32 = 8.0;

/// The pictures of a text. Each is asked for once, however often the text view
/// draws it: a quote is made anew with each word that comes to it, and one that
/// is not there would be looked for each time.
pub(super) struct Pictures {
    thread: ThreadId,
    entry: EntryId,
    here: Here,
    place: Option<Place>,
    asked: RefCell<HashMap<SharedString, Memo<Picture>>>,
    /// Of the text view.
    owner: Owner,
}

impl Pictures {
    pub(super) fn of(thread: ThreadId, entry: EntryId) -> Self {
        Self {
            thread,
            entry,
            here: here(),
            place: use_context::<Place>(),
            asked: RefCell::default(),
            owner: Owner::current(),
        }
    }

    fn at(&self, address: &SharedString) -> Picture {
        let Here { store, .. } = self.here;
        let known = self.asked.borrow().get(address).copied();
        let picture = known.unwrap_or_else(|| {
            let ask = || store.picture(self.thread, self.entry, address.clone());
            let picture = self.owner.run(ask);
            self.asked.borrow_mut().insert(address.clone(), picture);
            picture
        });
        picture.get()
    }

    /// The one that `node` stands for ([`crate::markdown::set_apart`]).
    pub(super) fn draw(&self, node: &CustomNode) -> View {
        let Here { store, window } = self.here;
        let (thread, entry) = (self.thread, self.entry);
        let address = SharedString::from(picture_address(node).to_owned());
        let caption = caption(&node.content, self.place);
        let (file, named, width, height) = match self.at(&address) {
            Picture::Shown {
                file,
                named,
                width,
                height,
            } => (file, named, width, height),
            Picture::Looking => return strip(caption, None),
            Picture::Missing(why) => return strip(caption, Some(why)).tooltip(hint(address)),
        };
        let says = node.content.iter().map(Inline::plain_text);
        let large = Large {
            file,
            named,
            width,
            height,
            says: says.collect::<String>().into(),
        };
        let opened = large.clone();
        let open = move || {
            let opened = PictureMessage::Opened(window, opened.clone());
            store.dispatch(Message::Pictures(opened));
        };
        view()
            .w_full()
            .gap(px(CAPTION_GAP))
            .items_start()
            .child(drawn(large, open, move || {
                store.picture_broke(thread, entry, &address);
            }))
            .child(caption)
    }
}

/// In a line of one point, and in its own ratio however narrow the text is.
fn drawn(
    of: Large,
    on_press: impl Fn() + 'static,
    on_error: impl Fn() + 'static,
) -> impl IntoElement {
    let (width, height) = (of.width as f32, of.height as f32);
    let ratio = width / height;
    let own = if phone::is_drawn() && width >= WIDE {
        f32::MAX
    } else {
        width
    };
    let across = own.min(most_height() * ratio) + 2.0 * CHROME_BORDER_WIDTH;
    button()
        .w(px(across))
        .max_w(relative(1.0))
        .border_1()
        .border_color(move || theme().border)
        .hover(|s| s.border_color(move || theme().muted_foreground))
        .focus_visible(|s| s.outline(px(1.0)).outline_color(move || theme().ring))
        .accessibility_label(format!("Open {}", of.says))
        .on_press(on_press)
        .child(
            image(of.file)
                .w_full()
                .aspect_ratio(ratio)
                // It is as tall as whole points allow: nothing is to show beside it.
                .object_fit(ResizeMode::Cover)
                .on_error(move |_: &str| on_error()),
        )
}

fn strip(says: Text, why: Option<SharedString>) -> View {
    view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .gap_x(px(STRIP_GAP))
        .px(px(STRIP_PADDING_X))
        .py(px(STRIP_PADDING_Y))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .child(says)
        .child(why.map(|why| small(text(why)).text_color(tokens::text_faint)))
}

/// What it shows, as the agent says, with what is looked for marked in it.
fn caption(content: &[Inline], place: Option<Place>) -> Text {
    let pieces = content.iter().filter_map(|piece| match piece {
        Inline::Custom(node) if node.name == HERE => Some(place?.mark().into_element()),
        Inline::SearchMatch { current, .. } => {
            let tint = if *current {
                tokens::found_now_tint
            } else {
                tokens::found_tint
            };
            Some(text(piece.plain_text()).bg(tint).into_element())
        }
        _ => Some(text(piece.plain_text()).into_element()),
    });
    small(text("").children(pieces.collect::<Vec<_>>()))
        .text_color(move || theme().muted_foreground)
}

fn small(says: Text) -> Text {
    says.text_size(px(caption_size()))
        .line_height(px(caption_line_height()))
}
