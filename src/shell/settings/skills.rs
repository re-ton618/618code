//! Skills and MCP servers: those the agent has in a folder, whence each
//! comes, and a switch for all folders beside one for that folder; then what
//! adds one. Which agent, is said by what it can
//! ([`crate::agent::Ability::ManageSkills`]).
//!
//! ```text
//! ┌────────┬──────────────────────────────┬──────────────┐
//! │ Folder │ harbor                       │  Look again  │
//! ├────────┴────────┬─────────────┬───────┴┬─────────────┤
//! │ SKILLS          │ ALL FOLDERS │ HARBOR │             │  rows
//! │ tides  OMP      │     On      │  Off   │      ✕      │
//! │ When the tide…  │             │        │             │
//! ├─────────────────┴─────────────┴────────┴─────────────┤
//! │ ADD A SKILL                                          │  add
//! ```

mod add;
mod question;
mod rows;

use nsh_base::theme;
use nsh_core::prelude::*;

use super::picker::picker;
use crate::model::catalog::Asked;
use crate::model::projects::ProjectId;
use crate::model::skills::{self, Ask, Kind, Message as SkillMessage};
use crate::model::{Message, Model};
use crate::shell::{Here, here};
use crate::store::Store;
use crate::ui::{accent_button, button, edged, label_column_row, strip, warning_strip};

/// The most that is said of what is wrong with OMP's files.
const PROBLEMS: usize = 4;

pub(super) fn page() -> View {
    let Here { store, .. } = here();
    // The page may show with nobody having pressed its category.
    set_timeout(std::time::Duration::ZERO, move || {
        tell(store, SkillMessage::Wanted);
    });
    let name = store.select(|model| skills::agent(model).map_or("", |of| of.name()));
    let refused = store.select(|model| model.skills.refused.clone());
    let problems = store.select(|model| {
        let mut problems = model.skills.problems.clone();
        let more = problems.len().saturating_sub(PROBLEMS);
        problems.truncate(PROBLEMS);
        if more > 0 {
            problems.push(format!("And {more} more.").into());
        }
        problems
    });
    view()
        .w_full()
        .child(lined(strip(move || {
            format!(
                "What {0} can use beside its own tools. The first switch is for all folders, the \
                 second only for the folder chosen here. A skill turned on or off reaches every \
                 thread with its next message. All else reaches new threads, and the others once \
                 {0} was started again for them: after ten minutes at rest, or with the app.",
                name.get()
            )
        })))
        .child(folder_row())
        .child(dynamic(move || {
            let why = refused.get();
            why.map(|why| lined(warning_strip(why)).into_element())
        }))
        .child(each(
            problems,
            |problem| problem.clone(),
            |problem, _| lined(warning_strip(problem.get_untracked())),
        ))
        .child(rows::section(Kind::Skill))
        .child(add::skill())
        .child(rows::section(Kind::Server))
        .child(add::server())
}

fn tell(store: Store, message: SkillMessage) {
    store.dispatch(Message::Skills(message));
}

fn ask(store: Store, ask: Ask) {
    tell(store, SkillMessage::Asked(ask));
}

/// A strip with the line under it that a block of a page owns.
fn lined(strip: View) -> View {
    strip.border_b_1().border_color(move || theme().border)
}

/// Whether a change is being made: no other is taken until it is done.
fn is_busy(store: Store) -> Memo<bool> {
    store.select(|model| model.skills.doing.is_some())
}

/// The folder the second switches are for.
fn folder_row() -> View {
    let Here { store, .. } = here();
    let all = store.select(|model: &Model| {
        let projects = model.projects.iter();
        projects
            .map(|of| (SharedString::from(of.id.0.to_string()), of.name.clone()))
            .collect::<Vec<_>>()
    });
    let chosen = store.select(|model| -> SharedString {
        let id = model.skills.project.map(|id| id.0.to_string());
        id.unwrap_or_default().into()
    });
    let choose = move |id: SharedString| {
        if let Ok(id) = id.parse() {
            tell(store, SkillMessage::FolderChosen(ProjectId(id)));
        }
    };
    let asked = store.select(|model| model.skills.asked.clone());
    let looking = store.select(|model| model.skills.looking);
    let again = move || tell(store, SkillMessage::Wanted);
    view()
        .w_full()
        .child(label_column_row("Folder").child(dynamic(move || {
            let all = all.get();
            untracked(|| {
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex_row()
                    .child(picker("Folder", all, move || chosen.get(), choose).flex_1())
                    .child(dynamic(move || {
                        let says = if looking.get() {
                            "Looking\u{2026}"
                        } else {
                            "Look again"
                        };
                        untracked(|| edged(button(says, again)).into_element())
                    }))
                    .into_element()
            })
        })))
        .child(dynamic(move || match asked.get() {
            Asked::Failed(why) => Some(untracked(|| {
                view()
                    .w_full()
                    .child(lined(warning_strip(why)))
                    .child(label_column_row("List").child(edged(accent_button("Ask again", again))))
                    .into_element()
            })),
            Asked::Waiting | Asked::Told => None,
        }))
}
