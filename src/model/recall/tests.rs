use super::*;
use crate::model::field::{Field, Message as FieldMessage, byte_at};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, hints, update};

const BUSY: ThreadId = ThreadId(1);
const UP: isize = -1;
const DOWN: isize = 1;

fn text(model: &Model) -> &str {
    &model.desk(BUSY).unwrap().draft.text
}

/// The user, or the field for the app, makes it this.
fn typed(model: &mut Model, text: &str) {
    let caret = units(text);
    let changed = ThreadMessage::DraftChanged(BUSY, text.to_owned());
    update(model, 0, Message::Threads(changed));
    let field = Field {
        selected: Some((caret, caret)),
        focused: true,
        composing: false,
    };
    update(model, 0, Message::Field(FieldMessage::Changed(BUSY, field)));
}

fn press(model: &mut Model, by: isize) -> Vec<Effect> {
    update(model, 0, Message::Field(FieldMessage::Recalled(BUSY, by))).effects
}

/// The arrow is pressed, and the field writes what it brings.
fn arrow(model: &mut Model, by: isize) {
    for effect in press(model, by) {
        let Effect::Write(_, written) = effect else {
            panic!("{effect:?}");
        };
        let mut draft = text(model).to_owned();
        let over = written.over.unwrap();
        let (from, to) = (byte_at(&draft, over.start), byte_at(&draft, over.end));
        draft.replace_range(from..to, &written.text);
        typed(model, &draft);
    }
}

fn say(model: &mut Model, text: &str) {
    typed(model, text);
    let sent = Message::Threads(ThreadMessage::Sent(BUSY));
    update(model, 0, sent);
}

/// A thread that works, was told its title twice, and has two that wait.
fn world() -> Model {
    let mut model = crate::testing::world();
    say(&mut model, "One\nmore \u{1f600}");
    say(&mut model, "/compact");
    model
}

#[test]
fn the_arrows_go_through_what_was_sent_and_back_to_the_empty_box() {
    let mut model = world();
    for (by, there) in [
        (DOWN, ""),
        (UP, "/compact"),
        (UP, "One\nmore \u{1f600}"),
        (UP, "Fix login"),
        // Said twice, it is told once; there is nothing before it.
        (UP, "Fix login"),
        (DOWN, "One\nmore \u{1f600}"),
        (DOWN, "/compact"),
        (DOWN, ""),
        (UP, "/compact"),
    ] {
        assert!(takes_arrows(&model, BUSY), "{there}");
        arrow(&mut model, by);
        assert_eq!(text(&model), there);
        // The menu of commands would take the arrows.
        assert!(hints::rows(&model, BUSY).is_empty(), "{there}");
    }
}

#[test]
fn what_is_written_keeps_the_arrows_to_itself() {
    let mut model = world();
    typed(&mut model, "Half");
    assert!(!takes_arrows(&model, BUSY));
    assert_eq!(press(&mut model, UP), []);

    // So does a message that came back, once it is changed.
    typed(&mut model, "");
    arrow(&mut model, UP);
    typed(&mut model, "/compact all");
    assert!(!takes_arrows(&model, BUSY));
    assert_eq!(press(&mut model, DOWN), []);
    typed(&mut model, "/compact");
    assert!(!takes_arrows(&model, BUSY));
}

#[test]
fn an_arrow_waits_for_what_the_last_one_brings() {
    let mut model = world();
    assert_eq!(press(&mut model, UP).len(), 1);
    assert!(takes_arrows(&model, BUSY));
    assert_eq!(press(&mut model, UP), []);
}

#[test]
fn a_message_that_is_sent_again_is_the_last_one() {
    let mut model = world();
    arrow(&mut model, UP);
    arrow(&mut model, UP);
    let sent = Message::Threads(ThreadMessage::Sent(BUSY));
    update(&mut model, 0, sent);
    assert_eq!(text(&model), "");
    arrow(&mut model, UP);
    assert_eq!(text(&model), "One\nmore \u{1f600}");
    arrow(&mut model, UP);
    assert_eq!(text(&model), "/compact");
}

#[test]
fn the_arrows_go_on_from_there_once_the_past_is_read() {
    use crate::agent::{Event, Past, Report};
    use crate::model::thread::Known;

    let mut model = crate::testing::world();
    let thread = model.threads.get_mut(&BUSY).unwrap();
    thread.conversation = Default::default();
    thread.known = Known::Reading;
    say(&mut model, "First");
    say(&mut model, "Second");
    arrow(&mut model, UP);
    let past = ["Old", "Older still"].map(|text| Past::Prompt {
        at: 0,
        text: text.into(),
    });
    let report = Report {
        thread: BUSY,
        at: 0,
        event: Event::Remembered(Ok(past.into())),
    };
    update(&mut model, 0, Message::Agents(vec![report]));
    for (by, there) in [
        (UP, "First"),
        (UP, "Older still"),
        (UP, "Old"),
        (DOWN, "Older still"),
        (DOWN, "First"),
        (DOWN, "Second"),
        (DOWN, ""),
    ] {
        arrow(&mut model, by);
        assert_eq!(text(&model), there);
    }
}
