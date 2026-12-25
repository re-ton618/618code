//! The app as it is laid out on a phone, headless.

use std::sync::Arc;

use nsh_core::prelude::*;
use nsh_testing::{Headless, MemoryStorage};

use super::config_of;
use crate::model::Model;
use crate::storage::LAYOUT_KEY;
use crate::testing::{self, Fake};

/// As large as a Galaxy S Ultra, in points.
const SCREEN: Size<Points> = Size {
    width: px(412.0),
    height: px(915.0),
};

/// The app on the test world with the `tab` in front (`thread-1`, `agents`),
/// `fake` in OMP's place and `change` made to the model it begins with.
pub(super) fn phone(tab: &str, fake: Arc<Fake>, change: fn(&mut Model)) -> Headless {
    let layout = format!(r#"{{"windows":[{{"id":0,"layout":"h(t({tab}*))","focus":"{tab}"}}]}}"#);
    let storage = MemoryStorage::new([(LAYOUT_KEY.to_owned(), layout)]);
    let mut config = config_of(testing::phone_root(fake, false, change), storage, None);
    config.viewport = SCREEN;
    Headless::start(config).unwrap()
}

#[test]
fn a_thread_shows_on_a_phone_and_back_leads_to_the_list() {
    let mut app = phone("thread-1", Arc::default(), |_| {});
    app.wait_for("label:Message").unwrap();
    app.press("label:Back").unwrap();
    app.wait_for_gone("label:Message", super::SOON).unwrap();
}
