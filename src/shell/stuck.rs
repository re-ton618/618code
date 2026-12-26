//! What a start of the app shows where one runs on the same data already and
//! does not answer: a small window that says so, and can have that one
//! ended. It has no store. What the app keeps is not to be read before the
//! other is gone, its theme neither.

use std::path::PathBuf;

use nsh_base::theme;
use nsh_core::desktop::{QuitMode, WindowAttributes, WindowFrameStyle};
use nsh_core::element::desktop::{quit, set_quit_mode, window};
use nsh_core::prelude::*;

use super::leaving::{cell, panel};
use crate::instance::{self, Claim, Ours};
use crate::ui::{accent_button, button};
use crate::{TITLE, theme as tokens};

const WINDOW: (f32, f32) = (460.0, 160.0);
const WIDTH: f32 = 420.0;

/// How far the user is with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Told,
    /// Pressed once: the next press ends it.
    Asked,
    Ending,
    /// It is there still.
    Failed,
}

/// The window, until the app that has the folder `data` is gone: then
/// `taken` is given that. Closed, this start of the app ends.
pub(crate) fn stuck(data: PathBuf, taken: impl Fn(Ours) + Clone + 'static) -> impl IntoElement {
    tokens::apply(tokens::Id::default());
    // Its window may go before the app's own is there.
    set_quit_mode(QuitMode::Explicit);
    let step = signal(Step::Told);
    let owner = Owner::current();
    let end = move || {
        if step.get_untracked() != Step::Asked {
            step.set(Step::Asked);
            return;
        }
        step.set(Step::Ending);
        let (data, taken) = (data.clone(), taken.clone());
        owner.run(|| {
            spawn(async move {
                match blocking(move || instance::end(&data)).await {
                    Ok(Claim::Ours(ours)) => taken(ours),
                    // It came to itself, or another start was first.
                    #[cfg(unix)]
                    Ok(Claim::Theirs) => quit(),
                    Ok(Claim::Stuck) | Err(_) => step.set(Step::Failed),
                }
            });
        });
    };
    let mut attributes = WindowAttributes::default();
    attributes.frame = Some(WindowFrameStyle::None);
    window()
        .id("stuck")
        .title(TITLE)
        .default_size(size(px(WINDOW.0), px(WINDOW.1)))
        .attributes(attributes)
        .on_open_change(|change| {
            if !change.open {
                quit();
            }
        })
        .content(move || body(step, end.clone()))
}

fn body(step: Signal<Step>, end: impl Fn() + Clone + 'static) -> View {
    let cells = dynamic(move || {
        let end = end.clone();
        let ends = match step.get() {
            Step::Told => Some(button("End it", end)),
            Step::Asked => Some(accent_button("Press again to end it", end)),
            Step::Ending | Step::Failed => None,
        };
        let close = cell(button("Close", quit)).into_element();
        let ends = ends.filter(|_| cfg!(unix)).map(cell);
        [Some(close), ends.map(IntoElement::into_element)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
    });
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .bg(move || theme().background)
        .window_drag(true)
        .child(
            panel(
                "618code runs already, and does not answer",
                move || says(step.get()).into(),
                vec![cells.into_element()],
            )
            .window_drag(false)
            .w_full()
            .max_w(px(WIDTH)),
        )
}

fn says(step: Step) -> &'static str {
    match step {
        _ if cfg!(windows) => {
            "Two cannot run on the same data. End 618code in the Task Manager, then start it again."
        }
        Step::Told | Step::Asked => {
            "Two cannot run on the same data. Ending it stops its agents and terminals; what was \
             said in the threads stays."
        }
        Step::Ending => "Ending it\u{2026}",
        Step::Failed => "It could not be ended. End its process yourself, then start 618code.",
    }
}
