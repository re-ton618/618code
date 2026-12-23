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
    assert_eq!(effects, [Task::List.into(), download("local/two")]);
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

fn give(address: &'static str, key: Option<&str>) -> Message {
    Message::ServerGiven {
        address: address.into(),
        model: "whisper-1".into(),
        key: key.and_then(Secret::new),
    }
}

/// Whose key, as OMP is told, is kept as the last thing of `effects`.
fn kept(effects: &[Effect]) -> (Keeping, Secret) {
    match effects.last() {
        Some(Effect::VoiceEngines(Task::Keep(keeping, key))) => (keeping.clone(), key.clone()),
        other => panic!("a key is kept, not {other:?}"),
    }
}

fn address_of(model: &Model) -> Option<String> {
    let server = model.settings.voice.server.as_ref();
    server.map(|of| of.address.to_string())
}

#[test]
fn a_server_is_used_once_its_key_is_kept() {
    let mut model = world();
    let model = &mut model;
    let (keeping, key) = kept(&tell(model, give("http://one/v1", Some("sk-1"))));
    assert_eq!(key.tell(), "sk-1");
    assert_eq!(address_of(model), None);
    tell(model, Message::Kept(keeping.clone(), Err("No.".into())));
    assert_eq!(address_of(model), None);
    assert!(model.voice.engines.refused.is_some());
    tell(model, Message::Kept(keeping, Ok(())));
    assert_eq!(in_use(model).unwrap().ready, Ready::Yes);

    // The same one, with the key it has.
    let effects = tell(model, give("http://one/v1", None));
    assert_eq!(effects, [Effect::SaveSettings]);
    assert!(model.settings.voice.server.as_ref().unwrap().keyed);

    // Another one, and then none: what is left of a key is overwritten.
    let one = model.settings.voice.server.clone().unwrap();
    let (keeping, key) = kept(&tell(model, give("http://two/v1", None)));
    assert_eq!((keeping.of(), key), (one.provider(), Secret::none()));
    assert_eq!(address_of(model).as_deref(), Some("http://two/v1"));
    assert!(!model.settings.voice.server.as_ref().unwrap().keyed);
    tell(model, Message::Kept(keeping, Ok(())));
    tell(model, Message::ServerRemoved);
    assert_eq!(in_use(model), None);
    assert_eq!(all(model).count(), 2);
}

#[test]
fn every_address_has_a_name_and_so_a_key_of_its_own() {
    // A new app, which does not know that OMP has a key of the first.
    let name = |address| {
        let mut model = world();
        tell(&mut model, give(address, None));
        let selector = model.settings.voice.engine.to_string();
        let provider = model.settings.voice.server.unwrap().provider();
        assert_eq!(selector, format!("{provider}/whisper-1"));
        provider
    };
    let one = name("http://one/v1");
    // The name OMP has the key under is not to change with the app.
    assert_eq!(one, "618code-speech-55efdad3edaf6697");
    assert_eq!(one, name("http://one/v1"));
    for other in ["http://two/v1", "https://one/v1", "http://one:80/v1"] {
        assert_ne!(one, name(other), "{other}");
    }
}

#[test]
fn a_server_given_while_another_is_not_done_does_not_come_to_nothing_later() {
    let mut model = world();
    let model = &mut model;
    let (keeping, _) = kept(&tell(model, give("http://one/v1", Some("sk-1"))));
    // The page takes none until then.
    for early in [
        give("http://three/v1", None),
        give("http://four/v1", Some("sk-4")),
        Message::ServerRemoved,
        Message::KeyGiven("openai".into(), Secret::new("sk-5").unwrap()),
    ] {
        assert!(tell(model, early).is_empty());
    }
    tell(model, Message::Kept(keeping, Ok(())));
    assert_eq!(address_of(model).as_deref(), Some("http://one/v1"));
    tell(model, give("http://three/v1", None));
    assert_eq!(address_of(model).as_deref(), Some("http://three/v1"));
}

#[test]
fn a_model_is_one_name_and_nothing_omp_reads_more_into() {
    for whole in [
        "whisper-1",
        "Systran/faster-whisper-small.en",
        "whisper:latest",
    ] {
        assert_eq!(model_name(&format!(" {whole} ")).unwrap(), whole);
    }
    for wrong in [
        "", "a,b", "a b", "a\tb", "whisper*", "wh?sper", "[ab]", "^a", "@smol", "a:high", "a:MAX",
    ] {
        assert_eq!(model_name(wrong), None, "{wrong}");
    }
}

#[test]
fn what_is_there_as_a_download_ends_is_asked_again() {
    let mut model = world();
    let model = &mut model;
    let whole = || {
        let mut whole = told();
        whole[0].ready = Ready::Yes;
        whole
    };
    tell(model, Message::Take("local/one".into()));
    let effects = tell(model, Message::Ended("local/one".into(), Ok(())));
    assert_eq!(effects, [Task::List.into()]);
    // A list from before the end comes after it, and then the one asked for.
    tell(model, Message::Told(Ok(told())));
    tell(model, Message::Told(Ok(whole())));
    assert_eq!(ready(model, "local/one"), Ready::Yes);

    // Cancelled as it was whole already.
    tell(model, Message::Told(Ok(told())));
    tell(model, Message::Take("local/one".into()));
    tell(model, Message::Cancel("local/one".into()));
    let effects = tell(model, Message::Ended("local/one".into(), Ok(())));
    assert_eq!(effects, [Task::List.into()]);
    tell(model, Message::Told(Ok(whole())));
    assert_eq!(ready(model, "local/one"), Ready::Yes);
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
