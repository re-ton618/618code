//! The cell of the user's phones, in the accent while one is there, and its
//! panel: what goes wrong, the phones, the code that pairs one more, and the
//! settings one is likely to want at hand. The rest is on a page of Settings
//! ([`crate::shell::settings::phone`]).

use std::time::Duration;

use nsh_base::{ButtonElement, theme};
use nsh_core::prelude::*;

use crate::model::chrome::{Category, Message as ChromeMessage};
use crate::model::phones::{self, Message as PhoneMessage, Shown};
use crate::model::tabs::Kind;
use crate::model::{Message, Model};
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE, live_square};
use crate::shell::settings::phone::{access, awake, phones, trouble};
use crate::shell::{Here, here};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{
    self, Icon, Popup, ROW_HEIGHT, Tone, bar_popup, chrome_cell, glyph, hint, qr, section_title,
    strip,
};

const POPUP_WIDTH: f32 = 320.0;
/// The code with its white, and what is around that. One of the length these
/// have gets four pixels a module on a plain screen.
const CODE_SIDE: f32 = 244.0;
const CODE_MARGIN: f32 = 16.0;
/// The line under the code.
const LINE_HEIGHT: f32 = 28.0;
/// All of where the code shows, which stands still whatever shows there.
const CODE_HEIGHT: f32 =
    CODE_SIDE + 2.0 * CODE_MARGIN + LINE_HEIGHT + ROW_HEIGHT + 2.0 * CHROME_BORDER_WIDTH;
const TEXT_SIZE: f32 = 11.0;
const SAYS_GAP: f32 = 8.0;
const DONE_ICON_SIZE: f32 = 16.0;
/// How long it tells that a phone was paired, and that the code was copied.
const TAKEN_SHOWN: Duration = Duration::from_secs(3);
const COPIED_SHOWN: Duration = Duration::from_millis(1600);

/// The cell. `popup` is its panel, which the File menu opens too.
pub(super) fn cell(popup: Popup) -> impl IntoElement {
    let Here { store, .. } = here();
    let overview = store.select(phones::overview);
    let there = computed(move || overview.with(|(there, _)| *there));
    let says = move || overview.with(|(_, says)| says.clone());
    let trigger = chrome_cell(says)
        .w(px(BAR_CELL_WIDTH))
        .border_l_1()
        .border_color(move || theme().border)
        .tooltip(hint(says))
        .style_when(
            move || popup.is_open(),
            |s| s.bg(move || theme().background),
        )
        .child(
            when(there, || glyph(Icon::Phone, BAR_ICON_SIZE, Tone::Accent))
                .otherwise(|| glyph(Icon::Phone, BAR_ICON_SIZE, Tone::Quiet)),
        );
    bar_popup(popup, POPUP_WIDTH, trigger, move || {
        panel(popup).into_element()
    })
}

fn panel(popup: Popup) -> impl IntoElement {
    let here = here();
    let store = here.store;
    let on = store.select(|model| model.settings.phones.on);
    let none = store.select(|model| model.phones.paired.is_empty());
    // The code shows at once where there is no phone yet, and stays for a
    // moment after the first one came in by it, to tell so.
    let pairs = signal(false);
    effect(move || {
        if none.get() {
            pairs.set(true);
        }
    });
    let shows_code = computed(move || on.get() && pairs.get());
    effect(move || {
        if shows_code.get() {
            let wanted =
                move |wanted| store.dispatch(Message::Phones(PhoneMessage::CodeWanted(wanted)));
            untracked(|| wanted(true));
            cleanup(move || untracked(|| wanted(false)));
        }
    });
    let taken = store.select(|model| matches!(model.phones.code, Shown::Taken(_)));
    effect(move || {
        if taken.get() {
            set_timeout(TAKEN_SHOWN, move || {
                if taken.get_untracked() {
                    pairs.set(false);
                }
            });
        }
    });

    let lined = |row: ButtonElement| row.border_b_1().border_color(move || theme().border);
    let another = move || {
        let press = move |to| move || pairs.set(to);
        when(shows_code, move || {
            lined(wide(ui::button("Hide the code", press(false))))
        })
        .otherwise(move || lined(wide(ui::button("Pair another", press(true)))))
    };
    let all = move || {
        popup.close();
        let page = ChromeMessage::CategoryPressed(Category::Phone);
        here.dispatch(Message::Chrome(page));
        here.show(Kind::Settings);
    };
    view()
        .w_full()
        .child(trouble())
        .child(when(
            move || !none.get(),
            move || {
                view()
                    .w_full()
                    .child(section_title("Phones"))
                    .child(phones(false))
                    .child(when(on, another))
            },
        ))
        .child(when(shows_code, code))
        .child(when(
            move || none.get() && !on.get(),
            || {
                strip("Turn phone access on to pair a phone.")
                    .border_b_1()
                    .border_color(move || theme().border)
            },
        ))
        .child(section_title("Settings"))
        .child(access())
        .child(awake())
        .child(wide(ui::button("All settings", all)))
}

/// `cell` as a row of its own.
fn wide(cell: ButtonElement) -> ButtonElement {
    cell.w_full()
        .h(px(ROW_HEIGHT + CHROME_BORDER_WIDTH))
        .justify_center()
}

/// Where the code shows, as it is made and once a phone came in by it.
fn code() -> View {
    let shown = here()
        .store
        .select(|model: &Model| model.phones.code.clone());
    view()
        .w_full()
        .h(px(CODE_HEIGHT))
        .flex_shrink_0()
        .border_b_1()
        .border_color(move || theme().border)
        .child(dynamic(move || {
            let shown = shown.get();
            untracked(|| match shown {
                Shown::Code { text, .. } => scanned(text),
                Shown::Taken(name) => says(
                    Icon::Check
                        .view(DONE_ICON_SIZE)
                        .text_color(tokens::success)
                        .into_element(),
                    format!("{name} is paired").into(),
                ),
                Shown::None | Shown::Waiting => {
                    says(live_square().into_element(), "Making a code\u{2026}".into())
                }
            })
            .into_element()
        }))
}

/// One line in the middle of it, under a mark.
fn says(mark: AnyElement, said: SharedString) -> View {
    view()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .gap(px(SAYS_GAP))
        .px(px(CODE_MARGIN))
        .child(mark)
        .child(line(said))
}

fn line(said: SharedString) -> Text {
    text(said)
        .text_size(px(TEXT_SIZE))
        .number_of_lines(1)
        .text_color(move || theme().popover_foreground)
}

/// The code itself, what to do with it, and the cell that copies it, for a
/// phone whose camera does not read it.
fn scanned(text: SharedString) -> View {
    let copied = signal(false);
    let drawn = qr("The code to scan", &text, CODE_SIDE);
    let copy = move || {
        drop(set_clipboard_text(text.to_string()));
        copied.set(true);
        set_timeout(COPIED_SHOWN, move || copied.set(false));
    };
    view()
        .w_full()
        .h_full()
        .items_center()
        .pt(px(CODE_MARGIN))
        .child(drawn)
        .child(
            view()
                .h(px(LINE_HEIGHT + CODE_MARGIN))
                .justify_center()
                .child(line("Scan it with 618code on your phone.".into())),
        )
        .child(copy_row(copied, copy))
}

fn copy_row(copied: Signal<bool>, copy: impl Fn() + Clone + 'static) -> View {
    view()
        .w_full()
        .h(px(ROW_HEIGHT + CHROME_BORDER_WIDTH))
        .border_t_1()
        .border_color(move || theme().border)
        .child(dynamic(move || {
            let label = if copied.get() {
                "Copied"
            } else {
                "Copy the code"
            };
            let copy = copy.clone();
            untracked(|| ui::button(label, copy).w_full().justify_center()).into_element()
        }))
}
