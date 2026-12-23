use super::*;
use crate::model::voice::Message as VoiceMessage;
use crate::model::{Message as ModelMessage, update};

fn engine(selector: &str, ready: Ready) -> Engine {
    let place = match selector.split_once('/') {
        Some((LOCAL, _)) => Place::Here,
        _ => Place::Cloud("OpenAI".into()),
    };
    Engine {
        selector: selector.to_owned().into(),
        name: selector.to_owned().into(),
        about: SharedString::default(),
        place,
        hears: Hears::Told,
        ready,
    }
}

fn tell(model: &mut Model, message: Message) -> Vec<Effect> {
    let message = ModelMessage::Voice(VoiceMessage::Engines(message));
    update(model, 0, message).effects
}

fn told() -> Vec<Engine> {
    ["local/one", "local/two"]
        .map(|selector| engine(selector, Ready::Missing(80)))
        .into()
}

fn world() -> Model {
    let mut model = crate::testing::world();
    model.settings.voice.engine = SharedString::default();
    tell(&mut model, Message::Told(Ok(told())));
    model
}

fn ready(model: &Model, selector: &str) -> Ready {
    super::engine(model, selector).unwrap().ready.clone()
}

fn download(selector: &'static str) -> Effect {
    Task::Download(selector.into()).into()
}

#[test]
fn one_downloads_at_a_time_and_the_next_begins_once_that_is_over() {
    let mut model = world();
    let model = &mut model;
    let effects = tell(model, Message::Take("local/one".into()));
    assert_eq!(effects, [Effect::SaveSettings, download("local/one")]);
    assert_eq!(in_use(model).unwrap().selector, "local/one");
    let effects = tell(model, Message::Take("local/two".into()));
    assert_eq!(effects, [Effect::SaveSettings]);
    assert!(!downloads_now(model, "local/two"));

    tell(model, Message::Loaded("local/one".into(), 40));
    // Its size is on the disk as before: that it loads is known here.
    tell(model, Message::Told(Ok(told())));
    let share = Ready::Downloading(Some(0.4));
    assert_eq!(ready(model, "local/one"), share);

    // Ended, it is missing at once, but the next has to wait for its end.
    let effects = tell(model, Message::Cancel("local/one".into()));
    assert_eq!(effects, [Task::List.into(), Task::EndDownload.into()]);
    assert!(!downloads_now(model, "local/one"));
    tell(model, Message::Loaded("local/one".into(), 41));
    let effects = tell(
        model,
        Message::Ended(
            "local/one".into(),
            Err("stt worker connection closed.".into()),
        ),
    );
    assert_eq!(effects, [download("local/two")]);
    assert!(matches!(ready(model, "local/one"), Ready::Missing(_)));

    let why = SharedString::from("Unable to connect.");
    tell(model, Message::Ended("local/two".into(), Err(why.clone())));
    assert_eq!(ready(model, "local/two"), Ready::Failed(why.clone()));
    tell(model, Message::Told(Ok(told())));
    assert_eq!(ready(model, "local/two"), Ready::Failed(why));
    let effects = tell(model, Message::Take("local/two".into()));
    assert_eq!(effects, [Effect::SaveSettings, download("local/two")]);
    tell(model, Message::Ended("local/two".into(), Ok(())));
    assert_eq!(ready(model, "local/two"), Ready::Yes);
}

#[test]
fn a_chosen_engine_that_is_not_told_of_says_what_it_needs() {
    let mut model = world();
    assert_eq!(in_use(&model), None);
    // None of the list is the suggested one: any on this computer is.
    assert_eq!(suggested(&model).unwrap().selector, "local/one");
    tell(&mut model, Message::Take("openai/whisper-1".into()));
    assert_eq!(in_use(&model).unwrap().ready, Ready::NeedsKey);

    let mut with_key = told();
    with_key.push(engine("openai/gpt-transcribe", Ready::Yes));
    tell(&mut model, Message::Told(Ok(with_key.clone())));
    assert!(has_key(&model, "OpenAI"));
    assert!(matches!(in_use(&model).unwrap().ready, Ready::Failed(_)));
    with_key.push(engine("openai/whisper-1", Ready::Yes));
    tell(&mut model, Message::Told(Ok(with_key)));
    assert_eq!(in_use(&model).unwrap().ready, Ready::Yes);
    assert_eq!(all(&model).count(), 4);

    stand_in(&mut model, Ready::Yes);
    assert_eq!(in_use(&model).unwrap().ready, Ready::Yes);
    tell(&mut model, Message::Told(Ok(told())));
    assert!(matches!(in_use(&model).unwrap().ready, Ready::Failed(_)));
}

#[test]
fn a_server_is_used_once_its_key_is_kept_and_never_gets_that_of_another() {
    let mut model = world();
    let model = &mut model;
    let give = |address: &'static str, key: Option<&str>| Message::ServerGiven {
        address: address.into(),
        model: "whisper-1".into(),
        key: key.and_then(Secret::new),
    };
    let kept = |effects: &[Effect]| match effects {
        [Effect::VoiceEngines(Task::Keep(keeping, key))] => (keeping.clone(), key.clone()),
        other => panic!("a key is kept first, not {other:?}"),
    };

    let (keeping, key) = kept(&tell(model, give("http://one/v1", Some("sk-1"))));
    assert_eq!(key.tell(), "sk-1");
    assert_eq!(model.settings.voice.server, None);
    tell(model, Message::Kept(keeping.clone(), Err("No.".into())));
    assert_eq!(model.settings.voice.server, None);
    assert!(model.voice.engines.refused.is_some());
    tell(model, Message::Kept(keeping, Ok(())));
    assert_eq!(in_use(model).unwrap().ready, Ready::Yes);

    // The same one, with the key it has.
    assert_eq!(
        tell(model, give("http://one/v1", None)),
        [Effect::SaveSettings]
    );
    assert!(model.settings.voice.server.as_ref().unwrap().keyed);
    // Another one: the key goes before the address changes.
    let (keeping, key) = kept(&tell(model, give("http://two/v1", None)));
    assert_eq!(key, Secret::none());
    let address = |model: &Model| {
        model
            .settings
            .voice
            .server
            .as_ref()
            .unwrap()
            .address
            .clone()
    };
    assert_eq!(address(model), "http://one/v1");
    tell(model, Message::Kept(keeping, Ok(())));
    assert_eq!(address(model), "http://two/v1");

    tell(model, Message::ServerRemoved);
    assert_eq!(in_use(model), None);
    assert_eq!(all(model).count(), 2);
}

#[test]
fn an_address_is_taken_as_far_as_the_protocols_paths_and_without_a_password() {
    let at = |typed: &str| address(typed).map(|at| at.to_string());
    let whole = Some("http://localhost:8080/v1".to_owned());
    assert_eq!(at(" http://localhost:8080/v1/ "), whole);
    let path = "http://localhost:8080/v1/audio/transcriptions";
    assert_eq!(at(path), whole);
    for wrong in [
        "localhost:8080",
        "https://",
        "https://me:secret@host/v1",
        "http://host/v1?key=secret",
        "http://a host/v1",
        "",
    ] {
        assert_eq!(at(wrong), None, "{wrong}");
    }
}

#[test]
fn a_key_is_not_told_with_what_carries_it() {
    let key = Secret::new(" sk-very-secret\n").unwrap();
    assert_eq!(key.tell(), "sk-very-secret");
    let message = Message::KeyGiven("openai".into(), key.clone());
    let effect = Effect::from(Task::Keep(Keeping::Provider("openai".into()), key));
    assert!(!format!("{message:?} {effect:?}").contains("very-secret"));
    assert_eq!(Secret::new("two words"), None);
}
