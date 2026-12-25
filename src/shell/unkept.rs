//! The strip between the top bar and the workspace that says that what changes
//! now is not kept ([`unkept`]): it is of no one tab.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::parts::dismiss;
use super::{Here, here};
use crate::model::Message;
use crate::model::unkept::{self, Message as UnkeptMessage};
use crate::theme as tokens;
use crate::ui::strip;

pub(super) fn unkept() -> impl IntoElement {
    let Here { store, .. } = here();
    let told = store.select(unkept::told);
    let border = move || theme().border;
    dynamic(move || {
        let why = told.get()?;
        let put_away = move || store.dispatch(Message::Unkept(UnkeptMessage::PutAway));
        let row = view()
            .w_full()
            .flex_shrink_0()
            .flex_row()
            .bg(tokens::warning_tint)
            .border_1()
            .border_color(border)
            .child(strip(why).flex_1().min_w(px(0.0)))
            .child(dismiss(put_away));
        Some(row.into_element())
    })
}
