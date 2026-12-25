//! What the tab of the questions about a thread has around them: over them
//! which thread that is, under them a field for one more.

use nsh_core::prelude::*;

use super::{composer, subagent};
use crate::model::ThreadId;
use crate::ui::strip;

/// What is over the conversation of `thread`, and what is under it.
pub(super) fn frame(thread: ThreadId) -> [AnyElement; 2] {
    let over = subagent::whose(thread, "About").flex_shrink_0();
    [over.into_element(), composer::asking(thread).into_element()]
}

/// While nothing was asked.
pub(super) fn empty() -> AnyElement {
    let says = "Ask anything about the thread. It works on meanwhile, and is told nothing of it.";
    view().flex_1().child(strip(says)).into_element()
}
