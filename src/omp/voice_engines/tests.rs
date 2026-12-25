use std::{env, fs};

use super::*;
use crate::testing::{Fake, Folder};

/// As OMP 19.8.12 prints them, but for the last one here.
const PRINTED: &str = r#"{"models":[
    {"provider":"local","kind":"stt","id":"whisper-base","selector":"local/whisper-base","name":"Whisper Base","input":["text"]},
    {"provider":"local","kind":"stt","id":"next-year","selector":"local/next-year","name":"Next Year"},
    {"provider":"local","kind":"stt","id":"fluid-speech-pro","selector":"local/fluid-speech-pro","name":"Fluid Speech Pro"},
    {"provider":"openai","kind":"stt","id":"whisper-1","selector":"openai/whisper-1","name":"Whisper 1"},
    {"provider":"openrouter","kind":"stt","id":"x-ai/grok-stt-2.0","selector":"openrouter/x-ai/grok-stt-2.0","name":"Grok STT 2.0"},
    {"provider":"openai","kind":"chat","id":"gpt","selector":"openai/gpt","name":"GPT"}]}"#;

#[test]
fn the_engines_are_told_with_what_is_known_of_them() {
    let ready = |id: &str| match id {
        "whisper-base" => Ready::Yes,
        _ => Ready::Missing(0),
    };
    let engines = read(PRINTED, ready).unwrap();
    let told: Vec<_> = engines
        .iter()
        .map(|of| {
            (
                of.name.as_str(),
                &of.place,
                of.hears,
                of.ready == Ready::Yes,
            )
        })
        .collect();
    let (openai, router) = (
        Place::Cloud("OpenAI".into()),
        Place::Cloud("OpenRouter".into()),
    );
    let expected = [
        ("Fluid Speech Pro", &Place::Here, Hears::Itself, false),
        ("Whisper Base", &Place::Here, Hears::Told, true),
        // One that OMP adds shows with its name alone.
        ("Next Year", &Place::Here, Hears::Told, false),
        ("Whisper 1", &openai, Hears::Told, true),
        ("Grok STT 2.0", &router, Hears::Told, true),
    ];
    assert_eq!(told, expected);
    let abouts: Vec<_> = engines[2..].iter().map(|of| of.about.as_str()).collect();
    assert_eq!(abouts, ["", "", "xAI"]);
    assert!(read("nonsense", ready).is_err());
}

#[test]
fn a_download_that_was_cut_short_is_not_taken_for_whole() {
    let at = "onnx-community/whisper-base";
    let small = [
        "tokenizer.json",
        "tokenizer_config.json",
        "generation_config.json",
        "config.json",
        "preprocessor_config.json",
        "onnx/encoder_model_quantized.onnx",
    ]
    .map(|file| format!("{at}/{file}"));
    let files: Vec<_> = small.iter().map(|file| (file.as_str(), "{}")).collect();
    let cache = Folder::new("speech-cache", &files);
    let known = Known::of("whisper-base").unwrap();
    assert_eq!(known.ready(&cache), Ready::Missing(80));
    assert_eq!(known.percent(&cache), 0);

    // The large one, as one of the two ways to load names it on the way.
    let large = cache
        .join(at)
        .join("onnx/decoder_model_merged_quantized.onnx");
    let part = large.with_file_name("decoder_model_merged_quantized.onnx.tmp.7.x1");
    let file = fs::File::create(&part).unwrap();
    file.set_len(40_000_000).unwrap();
    assert_eq!(known.ready(&cache), Ready::Missing(80));
    assert_eq!(known.percent(&cache), 50);
    known.sweep(&cache);
    assert!(!part.exists());
    assert_eq!(known.percent(&cache), 0);

    fs::File::create(&large)
        .unwrap()
        .set_len(53_693_315)
        .unwrap();
    assert_eq!(known.ready(&cache), Ready::Yes);
    // There, but not in use before OMP says that it is.
    assert!(known.percent(&cache) < 100);
}

fn read_yaml(launch: &Launch) -> Value {
    let at = launch
        .args
        .iter()
        .position(|arg| arg == "--config")
        .unwrap();
    serde_json::from_str(&fs::read_to_string(&launch.args[at + 1]).unwrap()).unwrap()
}

#[test]
fn a_process_listens_as_the_settings_say_and_with_no_other_engine() {
    let folder = Folder::new("speech-launch", &[("a", "")]);
    let own = folder.join("voice");
    let mut voice = Voice::default();
    assert!(launch_in(&own, &voice).is_err());

    voice.engine = "local/whisper-base".into();
    let launch = launch_in(&own, &voice).unwrap();
    // The files the app looks for are those of the engine's own precision.
    let precision = ("PI_TINY_DTYPE".to_owned(), String::new());
    assert_eq!(launch.env, std::slice::from_ref(&precision));
    let told = read_yaml(&launch);
    assert_eq!(told["stt"]["enabled"], true);
    assert_eq!(told["providers"]["tinyModelDtype"], "default");
    assert_eq!(told["stt"]["language"], "en");
    assert_eq!(told["modelRoles"]["dictation"], "local/whisper-base");
    assert_eq!(told["retry"]["fallbackChains"]["dictation"], json!([]));

    voice.language = ANY_LANGUAGE.into();
    voice.microphone = "alsa_input.usb".into();
    voice.server = Some(Server {
        address: "http://localhost:8080/v1".into(),
        model: "a\"b".into(),
        keyed: true,
    });
    // It is told of the server only to use it.
    let launch = launch_in(&own, &voice).unwrap();
    assert!(!launch.args.contains(&"--extension".to_owned()));
    assert_eq!(read_yaml(&launch)["stt"]["language"], "");
    let source = ("PULSE_SOURCE".to_owned(), "alsa_input.usb".to_owned());
    assert_eq!(launch.env, [source, precision]);

    voice.engine = voice.server.as_ref().unwrap().selector();
    let launch = launch_in(&own, &voice).unwrap();
    let at = launch.args.last().unwrap();
    let extension = fs::read_to_string(at).unwrap();
    assert!(extension.contains(r#""baseUrl":"http://localhost:8080/v1""#));
    assert!(extension.contains(r#""id":"a\"b""#));
    let provider = voice.server.as_ref().unwrap().provider();
    assert!(extension.contains(&format!("registerProvider(\"{provider}\"")));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |at: &Path| at.metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&own), mode(Path::new(at))), (0o700, 0o600));
    }
}

#[test]
fn a_key_goes_to_omp_over_its_input() {
    let fake = Fake::default();
    let key = Secret::new("sk-1").unwrap();
    // The stand-in knows these arguments only, and the key is not in them.
    let refused = keep_key(&fake, "openai", &key).unwrap_err();
    assert_eq!(refused, "OMP did not keep the key: It is not there.");
    let knows = ("auth import -".to_owned(), String::new());
    fake.prints.lock().unwrap().extend([knows]);
    keep_key(&fake, "openai", &key).unwrap();
    let given = fake.given.lock().unwrap().pop().unwrap();
    let given: Value = serde_json::from_str(&given).unwrap();
    let credential = &given["credentials"][0];
    assert_eq!(credential["provider"], "openai");
    assert_eq!(credential["credential"]["key"], "sk-1");
}

#[test]
fn what_listens_to_a_loudspeaker_is_no_microphone() {
    let fake = Fake::default();
    assert!(microphones(&fake).is_empty());
    // As pactl 17 prints them, the rest left out.
    let printed = r#"[
        {"name":"alsa_output.dac.monitor","description":"Monitor of DAC","properties":{"device.class":"monitor"}},
        {"name":"alsa_input.yeti","description":"Yeti X","properties":{"device.class":"sound"}}]"#;
    let knows = ("microphones".to_owned(), printed.to_owned());
    fake.prints.lock().unwrap().extend([knows]);
    let [microphone] = &microphones(&fake)[..] else {
        panic!("there is one");
    };
    assert_eq!(microphone.id, "alsa_input.yeti");
    assert_eq!(microphone.name, "Yeti X");
    // Unplugged, or with nobody to ask, no other one takes its place.
    assert_eq!(connected("alsa_input.yeti", printed), Ok(()));
    assert!(connected("alsa_input.other", printed).is_err());
    assert!(connected("alsa_input.yeti", "").is_err());
}

#[test]
fn a_download_takes_the_engine_as_it_is_and_works_apart_from_all_else() {
    let fake = Fake::default();
    let failed = downloads::download(&fake, "local/nothing-known").unwrap_err();
    assert_eq!(failed, "It is not there.");
    let ran = fake.ran.lock().unwrap();
    let [(setup, env), (end, _)] = &ran[..] else {
        panic!("it is run, and its worker ended: {ran:?}");
    };
    assert_eq!(setup, "setup speech");
    let set = |name: &str| {
        let mut set = env.iter().filter(|(of, _)| of == name);
        set.next().map(|(_, value)| value.clone()).unwrap()
    };
    assert_eq!(set("PI_TINY_DTYPE"), "");
    // By the device OMP names its worker: this is the one that is ended.
    let device = set("PI_TINY_DEVICE");
    assert_eq!(*end, format!("ps kill stt:{device}:auto"));
    assert!(!["", "auto", "cpu", "gpu"].contains(&device.as_str()));
    let overlays = set("PI_CONFIG_FILES");
    let overlay = env::split_paths(&overlays).last().unwrap();
    let told: Value = serde_json::from_str(&fs::read_to_string(overlay).unwrap()).unwrap();
    assert_eq!(told["providers"]["tinyModelDtype"], "default");
}

#[test]
fn a_file_is_written_by_many_at_once() {
    let folder = Folder::new("speech-many", &[("a", "")]);
    std::thread::scope(|scope| {
        for writer in 0..8 {
            let folder = &folder;
            scope.spawn(move || {
                for turn in 0..60 {
                    write(folder, "listen.yml", &format!("{writer} {turn}")).unwrap();
                }
            });
        }
    });
    assert_eq!(fs::read_dir(&*folder).unwrap().count(), 2);
}
