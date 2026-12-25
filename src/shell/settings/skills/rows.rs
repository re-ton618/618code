//! The skills or the servers there are, a row each: what it is and whence it
//! comes, its two switches, for a server whether it answers, and what
//! removes it, which asks once more.

use nsh_base::{ButtonElement, button, theme};
use nsh_core::prelude::*;

use super::{ask, is_busy, lined, tell};
use crate::model::catalog::Asked;
use crate::model::skills::{
    self, Ask, Check, Item, ItemId, Kind, Message as SkillMessage, Scope, Why,
};
use crate::shell::{Here, here};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::{Icon, Tone, caption, glyph, hint, pressable, strip, tag, warning_strip};

const HEADER_HEIGHT: f32 = 29.0;
/// A row, its line included; the cell that removes it is square to it.
const ROW_HEIGHT: f32 = 45.0;
const PADDING: f32 = 10.0;
/// A column of switches, its edge included.
const SWITCH_WIDTH: f32 = 88.0;
const CHECK_WIDTH: f32 = 68.0;
const NAME_SIZE: f32 = 12.0;
const LINE_SIZE: f32 = 11.0;
const NOTE_SIZE: f32 = 10.0;
const NAME_GAP: f32 = 8.0;
/// The most of its line that is said of whence it comes: the name, which may
/// be long, gives way before that.
const FROM_SHARE: f32 = 0.6;
const REMOVE_ICON_SIZE: f32 = 12.0;

/// All of this kind, under the titles of their columns.
pub(super) fn section(kind: Kind) -> View {
    let Here { store, .. } = here();
    let ids = store.select(move |model| skills::ids(model, kind));
    let asked = store.select(|model| model.skills.asked.clone());
    let none = move || -> Option<&'static str> {
        if !ids.with(Vec::is_empty) {
            return None;
        }
        match asked.get() {
            Asked::Waiting => Some("Looking\u{2026}"),
            Asked::Failed(_) => None,
            Asked::Told => Some("There are none."),
        }
    };
    view()
        .w_full()
        .role(AccessibilityRole::List)
        .label(title(kind))
        .child(titles(kind))
        .child(dynamic(move || {
            none().map(|says| lined(strip(says)).into_element())
        }))
        .child(each(ids, |id| id.clone(), |id, _| row(id.get_untracked())))
}

const fn title(kind: Kind) -> &'static str {
    match kind {
        Kind::Skill => "Skills",
        Kind::Server => "MCP servers",
    }
}

fn titles(kind: Kind) -> View {
    let Here { store, .. } = here();
    let folder = store.select(skills::folder);
    let column = |says: Text, width: f32| {
        view()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .px(px(PADDING / 2.0))
            .items_center()
            .justify_center()
            .border_l_1()
            .border_color(move || theme().border)
            .child(says.number_of_lines(1))
    };
    let name = move || folder.get().unwrap_or_default().to_uppercase();
    view()
        .w_full()
        .h(px(HEADER_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .px(px(PADDING))
                .justify_center()
                .child(tag(title(kind).to_uppercase())),
        )
        .child(column(tag("ALL FOLDERS"), SWITCH_WIDTH))
        .child(when(
            move || folder.with(Option::is_some),
            move || column(tag(name), SWITCH_WIDTH),
        ))
        .children((kind == Kind::Server).then(|| column(tag("ANSWERS"), CHECK_WIDTH)))
        .child(column(tag(""), ROW_HEIGHT))
}

fn row(id: ItemId) -> View {
    let Here { store, .. } = here();
    let kind = id.kind;
    let of = id.clone();
    let item = store.select(move |model| skills::item(model, &of).cloned());
    let folder = store.select(skills::folder);
    let of = id.clone();
    let check = store.select(move |model| skills::check(model, &of));
    let failed = computed(move || match check.get() {
        Some(Check::Failed(why)) => Some(why),
        _ => None,
    });
    let other = computed(move || {
        item.with(|item| match item.as_ref().map(|of| &of.why) {
            Some(Why::Other(why)) => Some(why.clone()),
            _ => None,
        })
    });
    let of = id.clone();
    let asks = store.select(move |model| skills::asks_to_go(model, &of));
    let (all, mine, tries, goes) = (id.clone(), id.clone(), id.clone(), id.clone());
    view()
        .w_full()
        .child(
            view()
                .w_full()
                .h(px(ROW_HEIGHT))
                .flex_shrink_0()
                .flex_row()
                .border_b_1()
                .border_color(move || theme().border)
                .child(about(&id, item))
                .child(switch(all, item, Scope::All))
                .child(when(
                    move || folder.with(Option::is_some),
                    move || switch(mine.clone(), item, Scope::Folder),
                ))
                .children((kind == Kind::Server).then(|| answers(tries, item, check)))
                .child(remove(goes, item)),
        )
        .child(dynamic(move || {
            let says = asks.get();
            says.map(|says| lined(warning_strip(says)).into_element())
        }))
        .child(dynamic(move || {
            let why = other.get();
            why.map(|why| lined(strip(why)).into_element())
        }))
        .child(dynamic(move || {
            let why = failed.get();
            let why = why.map(|why| format!("It does not answer. {why}"));
            why.map(|why| lined(warning_strip(why)).into_element())
        }))
}

/// Its name and whence it is, over what it is for or how it is reached.
fn about(id: &ItemId, item: Memo<Option<Item>>) -> View {
    let Here { store, .. } = here();
    let folder = store.select(skills::folder);
    let from = move || {
        item.with(|item| {
            let Some(item) = item else {
                return String::new();
            };
            let place = match item.level {
                Scope::All => "all folders".to_owned(),
                Scope::Folder => folder.get().unwrap_or_default().to_string(),
            };
            match item.by.as_str() {
                "" => place,
                by => format!("{by}, {place}"),
            }
        })
    };
    let line = move || {
        item.with(|item| {
            let Some(item) = item else {
                return SharedString::default();
            };
            if item.given.is_empty() {
                return match item.id.kind {
                    Kind::Skill => item.about.clone(),
                    Kind::Server => item.reached.clone(),
                };
            }
            format!("{} \u{b7} given {}", item.reached, item.given.join(", ")).into()
        })
    };
    let (name, full, path) = (id.name.clone(), id.name.clone(), id.path.clone());
    view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .overflow_hidden()
        .px(px(PADDING))
        .justify_center()
        .tooltip(hint(move || format!("{full}\n{}\n{path}", line())))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(NAME_GAP))
                .child(
                    text(name)
                        .min_w(px(0.0))
                        .flex_shrink_1()
                        .text_size(px(NAME_SIZE))
                        .number_of_lines(1)
                        .text_color(move || theme().foreground),
                )
                .child(
                    caption(from, NOTE_SIZE)
                        .flex_shrink_0()
                        .max_w(relative(FROM_SHARE))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            text(line)
                .text_size(px(LINE_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().muted_foreground),
        )
}

/// A cell of a row with what it `says`, as wide as its column.
fn cell(width: f32, says: impl IntoElement) -> ButtonElement {
    let cell = button()
        .group()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .border_l(px(CHROME_BORDER_WIDTH))
        .border_color(move || theme().border);
    pressable!(cell, card).child(says)
}

/// Whether it is on for `scope`, which a press changes.
fn switch(id: ItemId, item: Memo<Option<Item>>, scope: Scope) -> View {
    let Here { store, .. } = here();
    let busy = is_busy(store);
    // None where the switch has nothing to say.
    let on = computed(move || {
        item.with(|item| {
            let item = item.as_ref()?;
            match scope {
                Scope::All => item.everywhere,
                Scope::Folder => Some(item.here),
            }
        })
    });
    let locked = computed(move || {
        let held = |item: &Item| scope == Scope::Folder && item.why != Why::Plain;
        item.with(|item| item.as_ref().is_some_and(held))
    });
    let name = id.name.clone();
    let place = match scope {
        Scope::All => "all folders",
        Scope::Folder => "this folder",
    };
    let label = move || match on.get() {
        Some(on) => {
            let says = if on { "on" } else { "off" };
            Some(SharedString::from(format!("{name} in {place}: {says}")))
        }
        None => Some(format!("{name} is only in this folder").into()),
    };
    let this = id.clone();
    let turns = store.select(move |model| {
        matches!(&model.skills.doing, Some(Ask::Turn { item, scope: of, .. })
            if *item == this && *of == scope)
    });
    let says = text(move || match on.get() {
        _ if turns.get() => "\u{2026}",
        Some(true) => "On",
        Some(false) => "Off",
        None => "\u{2013}",
    })
    .text_size(px(LINE_SIZE))
    .number_of_lines(1)
    .text_color(move || match (on.get(), locked.get()) {
        (Some(true), _) => theme().primary,
        (_, true) | (None, _) => tokens::text_faint(),
        (Some(false), false) => theme().muted_foreground,
    });
    let press = move || {
        let Some(on) = on.get_untracked() else { return };
        if locked.get_untracked() || busy.get_untracked() {
            return;
        }
        let item = id.clone();
        let on = !on;
        ask(store, Ask::Turn { item, scope, on });
    };
    let off_for_all = computed(move || {
        item.with(|item| item.as_ref().is_some_and(|of| of.why == Why::OffForAll))
    });
    let tip = move || match (scope, on.get()) {
        (_, None) => "It is only in this folder.",
        (Scope::Folder, _) if off_for_all.get() => {
            "It is off for all folders. OMP cannot turn a server on for one folder alone."
        }
        (Scope::Folder, _) if locked.get() => "This switch does not decide it.",
        (Scope::All, Some(true)) => "Turn it off for all folders",
        (Scope::All, Some(false)) => "Turn it on for all folders",
        (Scope::Folder, Some(true)) => "Turn it off for this folder only",
        (Scope::Folder, Some(false)) => "Turn it on for this folder only",
    };
    view().h_full().flex_shrink_0().child(
        cell(SWITCH_WIDTH, says)
            .style_when(
                move || on.get() == Some(true),
                |s| s.bg(tokens::chosen_tint),
            )
            .selected(move || on.get() == Some(true))
            .disabled(move || on.get().is_none() || locked.get())
            .accessibility_label(label)
            .tooltip(hint(tip))
            .on_press(press),
    )
}

/// Whether a server answers, which is only known once it was tried.
fn answers(id: ItemId, item: Memo<Option<Item>>, check: Memo<Option<Check>>) -> View {
    let Here { store, .. } = here();
    let on = computed(move || item.with(|item| item.as_ref().is_some_and(|of| of.here)));
    let label = format!("Check {}", id.name);
    let says = text(move || -> SharedString {
        match check.get() {
            _ if !on.get() => "\u{2013}".into(),
            None => "Check".into(),
            Some(Check::Tries) => "Trying\u{2026}".into(),
            Some(Check::Tools(1)) => "1 tool".into(),
            Some(Check::Tools(count)) => format!("{count} tools").into(),
            Some(Check::Failed(_)) => "No".into(),
        }
    })
    .text_size(px(LINE_SIZE))
    .number_of_lines(1)
    .text_color(move || match check.get() {
        _ if !on.get() => tokens::text_faint(),
        Some(Check::Tools(_)) => tokens::success(),
        Some(Check::Failed(_)) => tokens::warning(),
        None | Some(Check::Tries) => theme().foreground,
    });
    let name = id.name;
    let tip = move || {
        item.with(|item| match item {
            Some(item) if item.here => format!("Starts it once to see: {}", item.reached),
            _ => "It is off.".to_owned(),
        })
    };
    view().h_full().flex_shrink_0().child(
        cell(CHECK_WIDTH, says)
            .disabled(move || !on.get())
            .accessibility_label(label)
            .tooltip(hint(tip))
            .on_press(move || ask(store, Ask::Check(name.clone()))),
    )
}

/// Removes what was added there. The first press asks, the second one means
/// it, and a pointer that leaves does not.
fn remove(id: ItemId, item: Memo<Option<Item>>) -> View {
    let Here { store, .. } = here();
    let of = id.clone();
    let goes = store.select(
        move |model| matches!(&model.skills.doing, Some(Ask::Remove(item, _)) if *item == of),
    );
    let of = id.clone();
    let asks = store.select(move |model| skills::asks_to_go(model, &of).is_some());
    let removable =
        computed(move || item.with(|item| item.as_ref().is_some_and(|of| of.goes.is_some())));
    let kind = id.kind;
    let label = format!("Remove {}", id.name);
    let place = view().w(px(ROW_HEIGHT)).h_full().flex_shrink_0();
    place.child(dynamic(move || {
        if !removable.get() {
            let empty = view()
                .size_full()
                .border_l_1()
                .border_color(move || theme().border)
                .tooltip(hint("It was not added in OMP: remove it where it is from."));
            return empty.into_element();
        }
        let (id, label) = (id.clone(), label.clone());
        untracked(|| {
            let says = dynamic(move || {
                if asks.get() || goes.get() {
                    text(if goes.get() { "\u{2026}" } else { "Sure?" })
                        .text_size(px(LINE_SIZE))
                        .number_of_lines(1)
                        .text_color(move || theme().destructive)
                        .into_element()
                } else {
                    glyph(Icon::Close, REMOVE_ICON_SIZE, Tone::Danger).into_element()
                }
            });
            cell(ROW_HEIGHT, says)
                .accessibility_label(label)
                .tooltip(hint(match kind {
                    Kind::Skill => "Move the skill to the trash",
                    Kind::Server => "Take the server out of OMP's file",
                }))
                .on_mouse_leave(move |_: &MouseEvent| tell(store, SkillMessage::RemoveLeft))
                .on_press(move || tell(store, SkillMessage::RemovePressed(id.clone())))
                .into_element()
        })
    }))
}
