//! More than one agent: what a profile's gives a thread, and what a thread
//! that has begun keeps of it.

use super::*;
use crate::agent::{Agent, Effort, Offered, Permission, Slash, Slashes};
use crate::model::capri;
use crate::model::catalog::{self, Asked, Catalog, Message as OfferMessage};
use crate::model::chrome;
use crate::model::commands;
use crate::model::settings::{Message as SettingsMessage, Profile};
use crate::model::threads::stays_with;

/// A profile of the test world, given to Pi.
const PIS: ProfileId = ProfileId(1);

fn settings(model: &mut Model, message: SettingsMessage) -> Outcome {
    update(model, 0, Message::Settings(message))
}

/// Gives the profile to `agent`, as its page does.
fn give(model: &mut Model, profile: ProfileId, agent: Agent) -> Outcome {
    let mut profile = model.settings.profile(profile).unwrap().clone();
    profile.give_to(agent);
    settings(model, SettingsMessage::ProfileChanged(profile))
}

/// Pi offers one model, and begins with it.
fn offer(model: &mut Model) -> Outcome {
    let catalog = Catalog {
        models: vec![Offered {
            selector: "acme/one".into(),
            name: "Acme One".into(),
            provider: "Anthropic".into(),
            context: 1_000,
            efforts: vec![Effort::Off],
        }],
        default: Some(("acme/one".into(), Effort::Off)),
        ..Catalog::default()
    };
    let told = OfferMessage::Told(Agent::Pi, Ok(catalog));
    update(model, 0, Message::Offers(told))
}

/// The test world, whose second profile is Pi's.
fn both() -> Model {
    let mut model = model();
    give(&mut model, PIS, Agent::Pi);
    offer(&mut model);
    model
}

fn profile(model: &Model) -> &Profile {
    model.settings.profile(PIS).unwrap()
}

#[test]
fn a_profile_given_to_another_agent_takes_the_model_and_permission_of_that() {
    let mut model = model();
    give(&mut model, PIS, Agent::Pi);
    // What Pi has is not known yet.
    assert_eq!(profile(&model).model.as_str(), "");
    assert_eq!(profile(&model).permission, Permission::Full);
    let told = offer(&mut model);
    assert!(told.effects.contains(&Effect::SaveSettings));
    assert_eq!(profile(&model).model.as_str(), "acme/one");
    // Another's profiles have nothing of it.
    let first = model.settings.default_profile();
    assert_eq!(first.model.as_str(), "anthropic/opus");

    // Full access was no choice of the user's: it does not go on to one that
    // asks. What OMP begins with is known at once.
    give(&mut model, PIS, Agent::Omp);
    assert_eq!(profile(&model).permission, Permission::Ask);
    assert_eq!(profile(&model).model.as_str(), "anthropic/opus");
}

#[test]
fn a_thread_with_a_session_keeps_its_agent_and_another_does_not() {
    let mut model = both();
    let choose = |model: &mut Model, thread| {
        threads(model, ThreadMessage::ProfileChosen(thread, PIS));
        model.threads[&thread].desk.setup.agent
    };
    let new = |model: &mut Model| {
        model.start(0, MAIN, None, None);
        select::current(model, MAIN).unwrap()
    };
    // Nothing keeps one that nothing was said in.
    let empty = new(&mut model);
    assert_eq!(choose(&mut model, empty), Agent::Pi);

    let begun = new(&mut model);
    report(&mut model, begun, [Event::SessionNamed("s-1".into())]);
    let stays = |model: &Model, profile| stays_with(model, begun, profile);
    assert_eq!(stays(&model, PIS), Some(Agent::Omp));
    assert_eq!(stays(&model, ProfileId(0)), None);
    let before = model.threads[&begun].desk.setup.clone();
    assert_eq!(choose(&mut model, begun), Agent::Omp);
    assert_eq!(model.threads[&begun].desk.setup, before);
    // The profile may go to another agent, and the thread does not.
    give(&mut model, ProfileId(0), Agent::Pi);
    let sent = say(&mut model, begun, "Go");
    let [Command::Prompt { setup, .. }] = orders(&sent)[..] else {
        panic!("one prompt goes out, not {:?}", sent.effects);
    };
    assert_eq!(setup.agent, Agent::Omp);

    // One whose first message failed before there was a session is free.
    give(&mut model, PIS, Agent::Omp);
    let failed = new(&mut model);
    say(&mut model, failed, "Go");
    let stays = |model: &Model| stays_with(model, failed, PIS);
    assert_eq!(stays(&model), Some(Agent::Pi), "it works");
    let why = TurnOutcome::Failed("Pi was not found.".into());
    report(&mut model, failed, [Event::TurnEnded(why)]);
    assert_eq!(stays(&model), None);
}

#[test]
fn a_message_that_was_not_taken_is_a_draft_after_a_restart() {
    let mut model = both();
    model.start(0, MAIN, None, None);
    let id = select::current(&model, MAIN).unwrap();
    let again = |model: &Model| {
        let work = serde_json::to_string(&model.work(0)).unwrap();
        let settings = model.settings.clone();
        Model::new(settings, &serde_json::from_str(&work).unwrap(), 0, None)
    };
    let refused = || {
        let why = TurnOutcome::Failed("No API key found.".into());
        [Event::NotTaken, Event::TurnEnded(why)]
    };
    say(&mut model, id, "Go");
    report(&mut model, id, refused());
    threads(
        &mut model,
        ThreadMessage::DraftChanged(id, "Then rest".into()),
    );
    let kept = again(&model);
    let thread = &kept.threads[&id];
    assert_eq!(thread.desk.draft.text, "Go\n\nThen rest");
    // It can go to another agent and to another folder.
    assert!(!thread.is_kept() && !thread.begun());

    // It is taken the next time.
    threads(&mut model, ThreadMessage::DraftChanged(id, String::new()));
    say(&mut model, id, "Go");
    let taken = [
        Event::SessionNamed("s-1".into()),
        Event::TurnEnded(TurnOutcome::Finished),
    ];
    report(&mut model, id, taken);
    let kept = again(&model);
    assert!(kept.threads[&id].desk.draft.is_empty());
}

#[test]
fn what_is_typed_after_a_slash_is_what_the_threads_agent_has() {
    let mut model = both();
    let id = ThreadId(10);
    model.desk_mut(id).unwrap().setup.agent = Agent::Pi;
    let slash = |name: &'static str| Slash {
        name: name.into(),
        about: "Does it".into(),
        takes: SharedString::default(),
        skill: false,
    };
    let slashes = Slashes {
        offered: vec![slash("greet")],
    };
    report(&mut model, id, [Event::Slashes(slashes)]);
    let names = |model: &Model| -> Vec<String> {
        let all = commands::of(model, id).into_iter();
        all.map(|of| of.name.to_string()).collect()
    };
    // With one permission there is nothing to set.
    assert_eq!(names(&model), ["new", "model", "effort", "attach", "greet"]);
    model.desk_mut(id).unwrap().setup.agent = Agent::Omp;
    let omps = ["new", "model", "effort", "permission", "attach", "btw"];
    assert_eq!(names(&model), omps);

    // What one refuses another takes.
    let mut refused = |agent, text: &str| {
        let desk = model.desk_mut(id).unwrap();
        desk.setup.agent = agent;
        desk.draft.text = text.to_owned();
        commands::refused(&model, id).is_some()
    };
    assert!(refused(Agent::Pi, "/login") && !refused(Agent::Omp, "/login"));
    assert!(refused(Agent::Omp, "/move") && !refused(Agent::Pi, "/move"));
}

#[test]
fn a_thread_of_an_agent_without_limits_is_told_of_none() {
    let mut model = both();
    assert!(chrome::limit_of(&model, LOGIN, 0).is_some());
    let setup = &mut model.desk_mut(LOGIN).unwrap().setup;
    (setup.agent, setup.model) = (Agent::Pi, "acme/one".into());
    // OMP tells of Anthropic's, but of its own account there.
    assert_eq!(chrome::limit_of(&model, LOGIN, 0), None);
    model.threads.get_mut(&LOGIN).unwrap().context_used = 500;
    assert_eq!(select::context_share(&model, LOGIN), Some(0.5));
    // Nor is it asked for them as a turn of it ends.
    let done = [Event::TurnEnded(TurnOutcome::Finished)];
    let asks = |ended: Outcome| ended.effects.contains(&Effect::AskUsage);
    assert!(!asks(report(&mut model, LOGIN, done.clone())));
    say(&mut model, RESTING, "Go");
    assert!(asks(report(&mut model, RESTING, done)));
}

#[test]
fn an_agent_that_is_not_there_leaves_the_others_as_they_are() {
    let mut model = model();
    let why = "Pi was not found on this computer.";
    let told = OfferMessage::Told(Agent::Pi, Err(why.into()));
    update(&mut model, 0, Message::Offers(told));
    assert_eq!(model.offers.of(Agent::Pi).asked, Asked::Failed(why.into()));
    assert_eq!(model.offers.of(Agent::Omp).asked, Asked::Told);
    assert!(catalog::offered(&model, Agent::Omp, "anthropic/opus").is_some());
    assert!(catalog::offered(&model, Agent::Pi, "anthropic/opus").is_none());
}

#[test]
fn capri_borrows_no_model_of_an_agent_that_is_not_hers() {
    let mut model = both();
    let borrowed = |model: &Model| capri::model_of(model).to_string();
    assert_eq!(borrowed(&model), "anthropic/opus");
    // Nor of the default profile, once that is Pi's.
    let mut omps = model.settings.default_profile().clone();
    omps.model = "anthropic/sonnet".into();
    settings(&mut model, SettingsMessage::ProfileChanged(omps));
    settings(&mut model, SettingsMessage::DefaultProfileChosen(PIS));
    assert_eq!(borrowed(&model), "anthropic/sonnet");
    // With none of OMP's left, it is what OMP begins with.
    give(&mut model, ProfileId(0), Agent::Pi);
    assert_eq!(borrowed(&model), "anthropic/opus");
}

#[test]
fn a_thread_goes_by_its_profiles_name_only_while_that_is_its_agents() {
    let mut model = model();
    let called = |model: &Model| select::line(model, LOGIN).agent.to_string();
    assert_eq!(called(&model), "Claude");
    // The thread stays with OMP as its profile goes to Pi, or goes for good.
    give(&mut model, ProfileId(0), Agent::Pi);
    assert_eq!(called(&model), "OMP");
    give(&mut model, ProfileId(0), Agent::Omp);
    assert_eq!(called(&model), "Claude");
    settings(&mut model, SettingsMessage::ProfileRemoved(ProfileId(0)));
    assert_eq!(called(&model), "OMP");
}

#[test]
fn a_profile_called_after_its_agent_is_called_after_the_next_one() {
    let mut profile = crate::model::settings::Settings::default().profiles[0].clone();
    assert_eq!(profile.name.as_str(), "OMP");
    profile.give_to(Agent::Pi);
    assert_eq!(profile.name.as_str(), "Pi");
    // A name of the user's own is theirs.
    profile.name = "Quick".into();
    profile.give_to(Agent::Omp);
    assert_eq!(profile.name.as_str(), "Quick");
}

#[test]
fn an_agent_that_a_thread_goes_away_from_is_let_go_of() {
    let mut model = both();
    model.start(0, MAIN, None, None);
    let id = select::current(&model, MAIN).unwrap();
    let mut choose = |profile| {
        let chosen = threads(&mut model, ThreadMessage::ProfileChosen(id, profile));
        orders(&chosen).contains(&&Command::Leave)
    };
    assert!(choose(PIS));
    // Its own again is no reason to.
    assert!(!choose(PIS));
    assert!(choose(ProfileId(0)));
}
