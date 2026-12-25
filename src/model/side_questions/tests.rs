use super::*;
use crate::agent::{Agent, Report};
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, Outcome, Status, WindowId, select, subagents, update};
use crate::testing::world;

/// One that works.
const BUSY: ThreadId = ThreadId(1);

fn threads(model: &mut Model, message: ThreadMessage) -> Outcome {
    update(model, 2_000, Message::Threads(message))
}

fn tell(model: &mut Model, event: Event) -> Outcome {
    let report = Report {
        thread: BUSY,
        at: 3_000,
        event: Event::Side(Box::new(event)),
    };
    update(model, 3_000, Message::Agents(vec![report]))
}

fn asks(model: &mut Model, text: &str) -> Outcome {
    let id = of(model, BUSY).unwrap();
    let draft = Draft {
        text: text.to_owned(),
        ..Draft::default()
    };
    threads(model, ThreadMessage::Prompted(id, draft))
}

/// What the agent is told of them, and that it is told by the thread.
fn orders(outcome: Outcome) -> Vec<SideOrder> {
    let effects = outcome.effects.into_iter();
    let orders = effects.filter_map(|effect| match effect {
        Effect::Order(order) => match order.command {
            Command::Side(side) => {
                assert_eq!(order.thread, BUSY);
                Some(side)
            }
            _ => None,
        },
        _ => None,
    });
    orders.collect()
}

fn questions(outcome: Outcome) -> Vec<SharedString> {
    let orders = orders(outcome).into_iter();
    let asked = orders.filter_map(|order| match order {
        SideOrder::Ask { question, .. } => Some(question),
        _ => None,
    });
    asked.collect()
}

#[test]
fn a_question_waits_for_what_was_asked_before_and_for_the_answer_under_way() {
    let mut model = world();
    let opened = orders(threads(&mut model, ThreadMessage::AskOnSide(BUSY)));
    assert!(matches!(&opened[..], [SideOrder::Remember(_)]));
    let id = of(&model, BUSY).unwrap();
    let front = select::focused(&model, WindowId::MAIN);
    assert_eq!(front, Some(Kind::Thread(id)));

    assert!(questions(asks(&mut model, "One")).is_empty());
    let read = questions(tell(&mut model, Event::Remembered(Ok(Vec::new()))));
    assert_eq!(read, ["One"]);
    assert!(questions(asks(&mut model, "Two")).is_empty());
    let ended = tell(&mut model, Event::TurnEnded(TurnOutcome::Finished));
    assert_eq!(questions(ended), ["Two"]);

    // One that is stopped takes what waits with it, and nothing late counts.
    asks(&mut model, "Three");
    let stopped = orders(threads(&mut model, ThreadMessage::Stopped(id)));
    assert_eq!(stopped, [SideOrder::Stop]);
    assert!(!model.threads[&id].status.in_turn());
    assert_eq!(select::unsent(&model, id), "Three");
    let rows = model.threads[&id].conversation.len();
    tell(&mut model, Event::TurnEnded(TurnOutcome::Finished));
    assert_eq!(model.threads[&id].conversation.len(), rows);
    assert_eq!(model.threads[&BUSY].status, Status::Running);
}

#[test]
fn it_is_no_thread_of_the_user_and_no_subagent_and_is_there_after_a_restart() {
    let mut model = world();
    let listed = select::listed(&model).count();
    let counts = subagents::counts(&model, BUSY);
    threads(&mut model, ThreadMessage::AskOnSide(BUSY));
    let id = of(&model, BUSY).unwrap();
    threads(&mut model, ThreadMessage::DraftChanged(id, "Why?".into()));
    assert_eq!(select::listed(&model).count(), listed);
    assert_eq!(subagents::counts(&model, BUSY), counts);

    let kept = serde_json::to_string(&model.work(0)).unwrap();
    let work = serde_json::from_str(&kept).unwrap();
    let layout = model.layout();
    let mut again = Model::new(model.settings.clone(), &work, 0, Some(&layout));
    let side = &again.threads[&id];
    assert_eq!(
        (&side.known, side.is_side_questions()),
        (&Known::Unread, true)
    );
    assert_eq!(select::unsent(&again, id), "Why?");
    assert_eq!(
        again.windows.window_of(Kind::Thread(id)),
        Some(WindowId::MAIN)
    );
    assert!(again.next_thread > id.0);

    threads(&mut again, ThreadMessage::Archived(BUSY));
    assert!(!again.threads.contains_key(&id));
}

#[test]
fn what_could_not_be_read_is_asked_for_again_before_the_next_question() {
    let mut model = world();
    threads(&mut model, ThreadMessage::AskOnSide(BUSY));
    let id = of(&model, BUSY).unwrap();
    asks(&mut model, "One");
    tell(&mut model, Event::Remembered(Err("It broke".into())));
    assert_eq!(select::unsent(&model, id), "One");

    let again = orders(asks(&mut model, "Two"));
    assert!(matches!(&again[..], [SideOrder::Remember(_)]), "{again:?}");
    let read = tell(&mut model, Event::Remembered(Ok(Vec::new())));
    assert_eq!(questions(read), ["Two"]);
    assert_eq!(model.threads[&id].known, Known::Whole);
}

#[test]
fn it_is_no_answer_to_what_the_thread_asks_and_goes_without_its_name_in_its_own_tab() {
    /// It asks the user something.
    const ASKS: ThreadId = ThreadId(4);
    let mut model = world();
    let types = |model: &mut Model, id, text: &str| {
        threads(model, ThreadMessage::DraftChanged(id, text.into()));
        threads(model, ThreadMessage::Sent(id))
    };
    let sent = types(&mut model, ASKS, "/btw Why does it ask?");
    let replies = |effect: &Effect| matches!(effect, Effect::Order(order) if matches!(order.command, Command::Reply { .. }));
    assert!(!sent.effects.iter().any(replies));
    assert_eq!(model.threads[&ASKS].status, Status::AwaitsAnswer);
    assert!(of(&model, ASKS).is_some());
    // An agent that has no such thing is told nothing of it either.
    model.desk_mut(ASKS).unwrap().setup.agent = Agent::Pi;
    let sent = types(&mut model, ASKS, "/btw Why?");
    assert!(!sent.effects.iter().any(replies));

    threads(&mut model, ThreadMessage::AskOnSide(BUSY));
    tell(&mut model, Event::Remembered(Ok(Vec::new())));
    let id = of(&model, BUSY).unwrap();
    assert_eq!(
        questions(types(&mut model, id, "/btw And here?")),
        ["And here?"]
    );
    assert!(questions(types(&mut model, id, "/btw ")).is_empty());
}
