use crate::model::ThreadId;
use nsh_core::prelude::*;
pub(super) fn composer(id: ThreadId) -> View {
    view().w_full().flex_shrink_0().child(
        crate::shell::chat::composer::composer(id)
            .into_iter()
            .collect::<Vec<_>>(),
    )
}
