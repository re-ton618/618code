//! The page over all others that a link of the app's opens: whose computer it wants
//! this phone to pair with, and what goes if the user does. Any page and any app can
//! open one, so nothing is done before they say so.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::bar::{bar, computers_name, title};
use super::pair::words;
use super::rows::{does, note, warning};
use crate::model::computer::{self, Message as ComputerMessage, Pairing};
use crate::model::{Message, Model};
use crate::shell::{Here, here};

/// What the page tells of.
#[derive(Debug, Clone, PartialEq)]
enum Says {
    /// The computer of the link is called so, and the phone would leave the other.
    Asks {
        name: SharedString,
        leaves: Option<SharedString>,
    },
    Tries,
    Failed(SharedString),
}

fn says(model: &Model) -> Option<Says> {
    Some(match computer::followed(model)? {
        Pairing::None => return None,
        Pairing::Asked(code) => {
            let paired = model.computer.as_ref()?.paired.as_ref();
            let other = paired.filter(|paired| paired.key != code.computer.key);
            Says::Asks {
                name: code.computer.name.clone().into(),
                leaves: other.map(|_| computers_name(model)),
            }
        }
        Pairing::Trying => Says::Tries,
        Pairing::Failed(why) => Says::Failed(why.clone()),
    })
}

pub(super) fn page() -> View {
    let Here { store, .. } = here();
    let says = store.select(says);
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(bar().child(title("Pair with a computer")))
        .child(scroll().flex_1().min_h(px(0.0)).child(dynamic(move || {
            let says = says.get()?;
            Some(untracked(|| match says {
                Says::Asks { name, leaves } => asks(&name, leaves).into_element(),
                Says::Tries => note("Pairing with the computer\u{2026}").into_element(),
                Says::Failed(why) => view()
                    .w_full()
                    .child(warning(why))
                    .child(answer("Go back".into(), || theme().foreground, false))
                    .into_element(),
            }))
        })))
}

fn asks(name: &SharedString, leaves: Option<SharedString>) -> View {
    view()
        .w_full()
        .child(words(format!(
            "A link asks this phone to pair with \u{201c}{name}\u{201d}."
        )))
        .children(leaves.map(|leaves| {
            warning(format!(
                "This phone would leave {leaves}. Nothing of it stays here, nor what you did that \
                 has not reached it yet."
            ))
        }))
        .child(note(
            "What you write here goes to 618code on that computer then. Go on only if you just \
             opened the code of a computer of your own.",
        ))
        .child(answer(
            format!("Pair with {name}").into(),
            || theme().primary,
            true,
        ))
        .child(answer("Do not pair".into(), || theme().foreground, false))
}

fn answer(label: SharedString, color: fn() -> AdaptiveColor, yes: bool) -> impl IntoElement {
    let Here { store, .. } = here();
    let label = stored(label);
    does(
        move || label.get(),
        color,
        move || store.dispatch(Message::Computer(ComputerMessage::LinkAnswered(yes))),
    )
}
