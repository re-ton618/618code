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

    // It is as it was the next time, and one from before all this begins
    // with the microphone shown.
    let mut app = start_on(storage.clone(), fake, false);
    app.press("label:Settings").unwrap();
    app.press("label:Voice").unwrap();
    app.wait_for("text:In use").unwrap();
}
