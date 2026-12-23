//! What a message is written with, in two cells of the composer that open
//! upward: the profile with its model, effort and permission, and the
//! folder with its branch.

use nsh_base::{MenuEvent, theme};
use nsh_core::prelude::*;

use crate::agent::{Effort, Permission};
use crate::model::select;
use crate::model::thread::{Desk, Setup};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, ThreadId};
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE, INFO_WIDTH, info};
use crate::shell::{Here, here};
use crate::ui::{
    self, Icon, Popup, ROW_HEIGHT, Tone, bar_menu_above, bar_popup, choice, chrome_cell, glyph,
    hint, label_column_row, menu_choice, menu_divider, menu_title,
};

/// The panel of the model's cell: as wide as four profiles need.
const PANEL_WIDTH: f32 = 420.0;

/// What of the two cells is open.
#[derive(Clone, Copy)]
pub(super) struct Menus {
    model: Popup,
    folder: Popup,
}

impl Menus {
    pub(super) fn new() -> Self {
        Self {
            model: Popup::new(),
            folder: Popup::new(),
        }
    }

    pub(super) fn is_open(self) -> bool {
        self.model.is_open() || self.folder.is_open()
    }
}

/// Both cells: in words while `spoken`, else an icon each.
pub(super) fn cells(thread: ThreadId, spoken: Memo<bool>, menus: Menus) -> impl IntoElement {
    dynamic(move || {
        let spoken = spoken.get();
        untracked(|| {
            view()
                .h_full()
                .flex_row()
                .child(model(thread, spoken, menus.model))
                .child(folder(thread, spoken, menus.folder))
        })
    })
}

/// A cell that says `over` and, quieter, `under`, or shows `icon` for both;
/// all of it is in a tooltip.
fn cell(
    label: &'static str,
    icon: Icon,
    spoken: bool,
    says: Memo<(SharedString, SharedString)>,
) -> View {
    let cell = chrome_cell(label)
        .border_r_1()
        .border_color(move || theme().border)
        .tooltip(hint(move || {
            says.with(|(over, under)| SharedString::from(format!("{over} \u{b7} {under}")))
        }));
    if !spoken {
        return cell
            .w(px(BAR_CELL_WIDTH))
            .child(glyph(icon, BAR_ICON_SIZE, Tone::Quiet));
    }
    info(cell.flex_col().items_stretch().w(px(INFO_WIDTH)), says)
}

/// The model over the effort and the permission; its panel has them all.
fn model(thread: ThreadId, spoken: bool, popup: Popup) -> impl IntoElement {
    let Here { store, .. } = here();
    let says = store.select(move |model| select::runs_on(model, thread));
    let trigger = cell("Model", Icon::Model, spoken, says).style_when(
        move || popup.is_open(),
        |s| s.bg(move || theme().background),
    );
    bar_popup(popup, PANEL_WIDTH, trigger, move || {
        panel(thread).into_element()
    })
}

/// The profile, its model, the effort and the permission, a row each. It
/// stays up as they are chosen, for they are often chosen together.
fn panel(thread: ThreadId) -> impl IntoElement {
    let Here { store, .. } = here();
    let setup = store.select(move |model| model.desk(thread).map(|desk| desk.setup.clone()));
    let is =
        move |read: &dyn Fn(&Setup) -> bool| setup.with(|setup| setup.as_ref().is_some_and(read));
    let send = move |message| store.dispatch(Message::Threads(message));
    let profiles = store.select(select::profiles);
    let models = store.select(move |model| {
        let profile = model.desk(thread)?.setup.profile;
        Some(model.settings.profile(profile)?.models.clone())
    });

    let of_profile = move |(id, name)| {
        choice(
            name,
            move || is(&|setup| setup.profile == id),
            move || send(ThreadMessage::ProfileChosen(thread, id)),
        )
    };
    let of_model = move |name: SharedString| {
        let of = stored(name.clone());
        choice(
            name,
            move || is(&|setup| of.with(|name| setup.model == *name)),
            move || send(ThreadMessage::ModelChosen(thread, of.get())),
        )
    };
    let effort = move |of: Effort| {
        choice(
            of.label(),
            move || is(&|setup| setup.effort == of),
            move || send(ThreadMessage::EffortChosen(thread, of)),
        )
    };
    let permission = move |of: Permission| {
        choice(
            of.label(),
            move || is(&|setup| setup.permission == of),
            move || send(ThreadMessage::PermissionChosen(thread, of)),
        )
    };
    view()
        .w_full()
        .child(label_column_row("Profile").child(dynamic(move || {
            let profiles = profiles.get();
            untracked(|| ui::cells(profiles.into_iter().map(of_profile)))
        })))
        .child(label_column_row("Model").child(dynamic(move || {
            let models = models.get().unwrap_or_default();
            untracked(|| ui::cells(models.into_iter().map(of_model)))
        })))
        .child(label_column_row("Effort").children(Effort::ALL.map(effort)))
        // The panel's own line is under the last row.
        .child(
            label_column_row("Permission")
                .h(px(ROW_HEIGHT))
                .border_b(px(0.0))
                .children(Permission::ALL.map(permission)),
        )
}

/// The project over the branch; its menu has the projects and the branches.
fn folder(thread: ThreadId, spoken: bool, popup: Popup) -> impl IntoElement {
    let Here { store, .. } = here();
    let says = store.select(move |model| select::works_in(model, thread));
    bar_menu_above(cell("Folder", Icon::Folder, spoken, says))
        .on_open_change(move |event: &MenuEvent| {
            if let MenuEvent::OpenChange(open, _) = event {
                popup.set(*open);
            }
        })
        // Made as it opens, of what there is then.
        .child(dynamic(move || untracked(|| folder_rows(thread))))
}

fn folder_rows(thread: ThreadId) -> Vec<AnyElement> {
    let Here { store, .. } = here();
    let send = move |message| store.dispatch(Message::Threads(message));
    let Some((chosen, on, projects, branches)) = store.peek(|model| {
        let Desk {
            project, branch, ..
        } = model.desk(thread)?;
        let branches = model.project(*project)?.branches.clone();
        Some((*project, branch.clone(), select::projects(model), branches))
    }) else {
        return Vec::new();
    };
    let mut rows = vec![menu_title("Folder").into_element()];
    rows.extend(projects.into_iter().map(|(id, name)| {
        menu_choice(name, id == chosen, move || {
            send(ThreadMessage::ProjectChosen(thread, id));
        })
        .into_element()
    }));
    rows.push(menu_divider().into_element());
    rows.push(menu_title("Branch").into_element());
    rows.extend(branches.into_iter().map(|branch| {
        menu_choice(branch.clone(), branch == on, move || {
            send(ThreadMessage::BranchChosen(thread, branch.clone()));
        })
        .into_element()
    }));
    rows
}
