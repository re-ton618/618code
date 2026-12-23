//! The Voice page of Settings.

use super::*;

/// The engines as OMP prints them with a key for OpenAI.
const ENGINES: &str = r#"{"models":[{"provider":"openai","kind":"stt","id":"whisper-1",
    "selector":"openai/whisper-1","name":"Whisper 1"}]}"#;

fn prints(fake: &Fake, args: &str, printed: &str) {
    let knows = (args.to_owned(), printed.to_owned());
    fake.prints.lock().unwrap().extend([knows]);
}

#[test]
fn a_key_brings_the_engines_and_is_neither_shown_nor_saved() {
    let storage = MemoryStorage::new(None);
    let fake = Arc::<Fake>::default();
    prints(&fake, "models --kind stt --json", r#"{"models":[]}"#);
    let mut app = start_on(storage.clone(), fake.clone(), false);
    app.press("label:Settings").unwrap();
    app.press("label:Voice").unwrap();
    app.wait_for("text:OPENAI").unwrap();

    prints(&fake, "auth import -", "");
    prints(&fake, "models --kind stt --json", ENGINES);
    let field = "label:API key >> nth=0";
    app.type_text(field, "sk-very-secret").unwrap();
    app.press("label:Save >> nth=0").unwrap();
    app.wait_for("text:Whisper 1").unwrap();
    app.wait_for("text:OMP has one").unwrap();
    assert!(!app.shows("sk-very-secret"));
    assert!(fake.given.lock().unwrap()[0].contains("sk-very-secret"));

    app.press("label:Use").unwrap();
    app.wait_for("text:In use").unwrap();
    app.press("label:Hidden").unwrap();
    seconds(&mut app, 1);
    let saved = storage.entries();
    assert!(saved[SETTINGS_KEY].contains(r#""voice":{"on":false,"engine":"openai/whisper-1""#));
    assert!(saved.values().all(|kept| !kept.contains("very-secret")));

    // It is as it was the next time.
    let mut app = start_on(storage.clone(), fake, true);
    app.press("label:Settings").unwrap();
    app.press("label:Voice").unwrap();
    app.wait_for("text:In use").unwrap();
}

#[test]
fn what_cannot_be_a_key_stays_in_its_field_and_says_so() {
    let fake = Arc::<Fake>::default();
    prints(&fake, "models --kind stt --json", r#"{"models":[]}"#);
    prints(&fake, "auth import -", "");
    let mut app = start_on(MemoryStorage::new(None), fake.clone(), false);
    app.press("label:Settings").unwrap();
    app.press("label:Voice").unwrap();
    app.wait_for("text:OPENAI").unwrap();
    let typed = |app: &Headless, field: &str| {
        let typed = app.screen().input_text(field).unwrap();
        typed.map(str::to_owned)
    };
    let odd = "text:/^This is not a key/";

    let field = "label:API key >> nth=0";
    app.type_text(field, "Bearer sk-1").unwrap();
    app.press("label:Save >> nth=0").unwrap();
    app.wait_for(odd).unwrap();
    assert_eq!(typed(&app, field).as_deref(), Some("Bearer sk-1"));
    app.clear(field).unwrap();
    app.type_text(field, "sk-1").unwrap();
    app.press("label:Save >> nth=0").unwrap();
    gone(&mut app, odd);
    seconds(&mut app, 1);

    // No server is used without the key that was meant for it.
    app.type_text("label:Address", "http://one/v1").unwrap();
    app.type_text("label:Model", "a,b").unwrap();
    app.press("label:Use this server").unwrap();
    app.wait_for("text:/^It needs an address/").unwrap();
    app.clear("label:Model").unwrap();
    app.type_text("label:Model", "whisper-1").unwrap();
    app.type_text("label:Server key", "Bearer sk-2").unwrap();
    app.press("label:Use this server").unwrap();
    app.wait_for(odd).unwrap();
    assert_eq!(
        typed(&app, "label:Server key").as_deref(),
        Some("Bearer sk-2")
    );
    assert_eq!(count(&app, "text:In use"), 0);
    assert_eq!(fake.given.lock().unwrap().len(), 1);
    app.clear("label:Server key").unwrap();
    app.type_text("label:Server key", "sk-2").unwrap();
    app.press("label:Use this server").unwrap();
    app.wait_for("text:In use").unwrap();
    gone(&mut app, odd);
}
