use super::bar::*;
use crate::model::ThreadId;
use nsh_core::prelude::*;
pub(super) fn page(id: ThreadId) -> View {
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(bar().child(back_cell()).child(title("Thread")))
        .child(crate::shell::chat::chat(id))
}
