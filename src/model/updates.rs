//! A newer release of the app than this one: whether there is one, how far it
//! is, and what the user says to it. It is looked for as the app starts and
//! every hour from then on ([`crate::updates`]).
//!
//! On a computer it comes by itself, unless the user wants to be asked first,
//! and takes the app's place as that quits. It is told of once it is only to be
//! started: until then there is nothing to do about it. On a phone, which pays
//! for its data and whose system asks again, it comes only as the user says so.

use nsh_core::prelude::SharedString;

use super::settings::{Updates, Updating};
use super::{Effect, Millis, Model, Outcome, Reach};
use crate::updates::Newest;

/// How long after the start it is first looked for: there is enough to do then.
const FIRST: Millis = 5_000;
/// And how long after that again.
const EVERY: Millis = 3_600_000;

#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) step: Step,
    /// The newer one, where there is one.
    pub(crate) release: Option<Release>,
    /// The user looks for it or has it come, and is told how that goes.
    by_user: bool,
    /// They said themselves that it is to come.
    wanted: bool,
    /// When it was last looked for.
    looked: Option<Millis>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Release {
    pub(crate) version: SharedString,
    /// What is new in it, as Markdown.
    pub(crate) news: SharedString,
    /// It can take the app's place. Else its page says how the user gets it.
    pub(crate) fits: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum Step {
    /// It was not looked for yet, or the user does not want the one there is.
    #[default]
    None,
    Looking,
    /// None is newer than this app.
    Newest,
    /// This app was built and not packaged: it is of no release.
    OfNoRelease,
    /// It could not be looked for, for this reason.
    NotLooked(SharedString),

    // From here on there is a release.
    /// It waits for the user.
    There,
    /// It is downloaded, of so many bytes.
    Coming {
        received: u64,
        total: Option<u64>,
    },
    /// It takes the app's place as that quits.
    Ready,
    /// It takes it now, or the phone's system has it.
    Starting,
    /// It did not come, or could not take the app's place, for this reason.
    Failed(SharedString),
}

/// What the user can say to a release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Answer {
    /// Not this one. The next one is told of again.
    Ignore,
    /// It is to come, or once more after it failed.
    Get,
    /// Its page is to open.
    Open,
    /// The app is to start again in it.
    Restart,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// It is time to look for one.
    Due,
    /// The user looks for one.
    Asked,
    /// What was found, and whether that can take the app's place.
    Looked(Result<(Newest, bool), SharedString>),
    Came {
        received: u64,
        total: Option<u64>,
    },
    /// It is all here and in its place, or what went wrong. A phone's system is
    /// done with it, whatever the user told that.
    IsReady(Result<(), SharedString>),
    /// The app could not start again in it.
    NotStarted(SharedString),
    Answered(Answer),
}

/// What is to be done about it, outside the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    Look,
    Get,
    Restart,
    /// What is here of it is to go.
    ThrowAway,
    OpenPage,
}

impl From<Order> for Effect {
    fn from(order: Order) -> Self {
        Self::Updates(order)
    }
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match message {
        Message::Due if is_due(model, now) => model.look_for_a_release(now, false),
        Message::Asked if can_look(model) => model.look_for_a_release(now, true),
        Message::Due | Message::Asked => return Reach::Nothing.into(),
        Message::Looked(found) => model.release_found(found),
        Message::Came { received, total } => {
            let state = &mut model.updates;
            // It may not be wanted any more.
            if !matches!(state.step, Step::Coming { .. }) {
                return Reach::Nothing.into();
            }
            state.step = Step::Coming { received, total };
            Vec::new()
        }
        Message::IsReady(done) => {
            let is_a_phone = model.computer.is_some();
            let state = &mut model.updates;
            if state.release.is_none() {
                return Reach::Nothing.into();
            }
            state.step = match done {
                // The user may have told the system no.
                Ok(()) if is_a_phone => Step::There,
                Ok(()) => Step::Ready,
                Err(why) => Step::Failed(why),
            };
            Vec::new()
        }
        Message::NotStarted(why) => {
            model.updates.step = Step::Failed(why);
            Vec::new()
        }
        Message::Answered(answer) if answers(model).contains(&answer) => model.answered(answer),
        Message::Answered(_) => return Reach::Nothing.into(),
    }
    .into()
}

impl State {
    /// Whether the release there is has this version.
    fn is_of(&self, version: &SharedString) -> bool {
        let release = self.release.as_ref();
        release.is_some_and(|release| release.version == *version)
    }
}

impl Model {
    fn look_for_a_release(&mut self, now: Millis, by_user: bool) -> Vec<Effect> {
        if self.updates.step == Step::Ready {
            self.updates.looked = Some(now);
            return vec![Order::Look.into()];
        }
        self.updates = State {
            step: Step::Looking,
            release: None,
            by_user,
            wanted: false,
            looked: Some(now),
        };
        vec![Order::Look.into()]
    }

    fn release_found(&mut self, found: Result<(Newest, bool), SharedString>) -> Vec<Effect> {
        let Updates { how, ignored } = &self.settings.updates;
        let state = &mut self.updates;
        match (&state.step, &found) {
            (Step::Looking, _) => {}
            // It is not the newest any more, or was taken back: it is not to
            // take the app's place.
            (Step::Ready, Ok((Newest::Newer(version, _), true)))
                if !state.is_of(version) && version != ignored => {}
            (Step::Ready, Ok((Newest::This, _))) => {
                state.step = Step::Newest;
                state.release = None;
                return vec![Order::ThrowAway.into()];
            }
            // The user said something to it meanwhile, or it is still the one.
            _ => return Vec::new(),
        }
        let unwanted = |version| !state.by_user && (*how == Updating::Never || version == ignored);
        let step = match found {
            Err(why) => Step::NotLooked(why),
            Ok((Newest::OfNoRelease, _)) => Step::OfNoRelease,
            Ok((Newest::This, _)) => Step::Newest,
            Ok((Newest::Newer(version, _), _)) if unwanted(&version) => Step::None,
            Ok((Newest::Newer(version, news), fits)) => {
                state.release = Some(Release {
                    version,
                    news,
                    fits,
                });
                Step::There
            }
        };
        state.step = step;
        self.release_comes_by_itself()
    }

    /// What the user chose to become of releases holds for the one that is there
    /// too, unless they had that one come.
    pub(super) fn updating_chosen(&mut self) -> Vec<Effect> {
        let how = self.settings.updates.how;
        let state = &mut self.updates;
        if how == Updating::ByItself || state.wanted || state.release.is_none() {
            return self.release_comes_by_itself();
        }
        state.step = Step::There;
        if how == Updating::Never {
            state.step = Step::None;
            state.release = None;
        }
        vec![Order::ThrowAway.into()]
    }

    /// Has the release come that waits for the user, where that is not for them
    /// to say, or was said of the one before it.
    fn release_comes_by_itself(&mut self) -> Vec<Effect> {
        let state = &self.updates;
        let fits = state.release.as_ref().is_some_and(|of| of.fits);
        let asks = self.settings.updates.how != Updating::ByItself && !state.wanted;
        let by_itself = !asks && self.computer.is_none();
        if state.step != Step::There || !fits || !by_itself {
            return Vec::new();
        }
        self.get_release()
    }

    fn get_release(&mut self) -> Vec<Effect> {
        self.updates.step = if self.computer.is_some() {
            Step::Starting
        } else {
            Step::Coming {
                received: 0,
                total: None,
            }
        };
        vec![Order::Get.into()]
    }

    fn answered(&mut self, answer: Answer) -> Vec<Effect> {
        self.updates.by_user = true;
        self.updates.wanted |= matches!(answer, Answer::Get | Answer::Restart);
        match answer {
            Answer::Get => self.get_release(),
            Answer::Open => vec![Order::OpenPage.into()],
            Answer::Restart => {
                self.updates.step = Step::Starting;
                vec![Order::Restart.into()]
            }
            Answer::Ignore => {
                let state = &mut self.updates;
                state.step = Step::None;
                if let Some(release) = state.release.take() {
                    self.settings.updates.ignored = release.version;
                }
                vec![Order::ThrowAway.into(), Effect::SaveSettings]
            }
        }
    }
}

// Selects.

/// Whether it is time to look for a newer release. One that failed is looked
/// for again too, and comes again by itself; and one that is ready may not be
/// the newest any more, in an app that runs for weeks.
pub(crate) fn is_due(model: &Model, now: Millis) -> bool {
    let state = &model.updates;
    let looks = match state.step {
        Step::Looking | Step::OfNoRelease => false,
        Step::Failed(_) | Step::Ready => true,
        _ => state.release.is_none(),
    };
    looks
        && model.settings.updates.how != Updating::Never
        && now >= state.looked.map_or(FIRST, |at| at + EVERY)
}

/// Whether the user can have a newer release looked for.
pub(crate) fn can_look(model: &Model) -> bool {
    let state = &model.updates;
    state.release.is_none() && !matches!(state.step, Step::Looking | Step::OfNoRelease)
}

/// The release there is something to do about, or that the user had come: what
/// is told of outside Settings.
pub(crate) fn told(model: &Model) -> Option<&Release> {
    let state = &model.updates;
    let is_told = match state.step {
        Step::There | Step::Ready | Step::Starting => true,
        Step::Coming { .. } | Step::Failed(_) => state.by_user,
        _ => false,
    };
    state.release.as_ref().filter(|_| is_told)
}

/// What the user can say to it now, what it is for last.
pub(crate) fn answers(model: &Model) -> &'static [Answer] {
    let Some(release) = &model.updates.release else {
        return &[];
    };
    match model.updates.step {
        Step::There if !release.fits => &[Answer::Ignore, Answer::Open],
        Step::There | Step::Failed(_) => &[Answer::Ignore, Answer::Get],
        Step::Coming { .. } => &[Answer::Ignore],
        Step::Ready => &[Answer::Ignore, Answer::Restart],
        _ => &[],
    }
}

/// How much of it is here, from 0 to 1.
pub(crate) fn share(model: &Model) -> f32 {
    match model.updates.step {
        Step::Coming {
            received,
            total: Some(total),
        } if total > 0 => received.min(total) as f32 / total as f32,
        Step::Ready | Step::Starting => 1.0,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::settings::Message as SettingsMessage;
    use crate::model::{Message as ModelMessage, update as update_model};
    use crate::testing::world;

    fn send(model: &mut Model, now: Millis, message: Message) -> Vec<Effect> {
        update_model(model, now, ModelMessage::Updates(message)).effects
    }

    fn chooses(model: &mut Model, how: Updating) -> Vec<Effect> {
        let chosen = SettingsMessage::UpdatingChosen(how);
        update_model(model, 0, ModelMessage::Settings(chosen)).effects
    }

    fn finds(model: &mut Model, version: &'static str) -> Vec<Effect> {
        let newer = Newest::Newer(version.into(), "- Faster".into());
        send(model, FIRST, Message::Looked(Ok((newer, true))))
    }

    fn asks(order: Order) -> Vec<Effect> {
        vec![order.into()]
    }

    #[test]
    fn a_newer_release_comes_by_itself_and_is_told_of_once_it_only_has_to_start() {
        let mut model = world();
        assert!(!is_due(&model, FIRST - 1));
        assert_eq!(send(&mut model, FIRST, Message::Due), asks(Order::Look));
        assert_eq!(finds(&mut model, "0.2.0"), asks(Order::Get));
        let half = Message::Came {
            received: 5,
            total: Some(10),
        };
        send(&mut model, FIRST, half);
        assert_eq!((told(&model), share(&model)), (None, 0.5));

        send(&mut model, FIRST, Message::IsReady(Ok(())));
        assert_eq!(told(&model).unwrap().version, "0.2.0");
        let restart = Message::Answered(Answer::Restart);
        assert_eq!(
            send(&mut model, FIRST, restart.clone()),
            asks(Order::Restart)
        );
        // It is pressed once more.
        assert_eq!(send(&mut model, FIRST, restart), []);
        send(&mut model, FIRST, Message::NotStarted("No room".into()));
        assert_eq!(answers(&model), [Answer::Ignore, Answer::Get]);
        // Nobody has to say so.
        let later = FIRST + EVERY;
        assert_eq!(send(&mut model, later, Message::Due), asks(Order::Look));
        assert_eq!(finds(&mut model, "0.2.0"), asks(Order::Get));
        assert_eq!(told(&model), None);
    }

    #[test]
    fn one_that_is_ready_gives_way_to_a_newer_one_and_goes_where_it_is_taken_back() {
        let mut model = world();
        send(&mut model, FIRST, Message::Due);
        finds(&mut model, "0.2.0");
        send(&mut model, FIRST, Message::IsReady(Ok(())));
        assert!(!is_due(&model, FIRST + EVERY - 1));
        let later = FIRST + EVERY;
        // It stays in sight meanwhile, and as long as nothing else is found.
        assert_eq!(send(&mut model, later, Message::Due), asks(Order::Look));
        assert!(told(&model).is_some());
        assert_eq!(finds(&mut model, "0.2.0"), []);
        send(&mut model, later, Message::Looked(Err("No network".into())));
        assert_eq!(answers(&model), [Answer::Ignore, Answer::Restart]);

        assert_eq!(finds(&mut model, "0.3.0"), asks(Order::Get));
        send(&mut model, later, Message::IsReady(Ok(())));
        assert_eq!(told(&model).unwrap().version, "0.3.0");
        let this = Message::Looked(Ok((Newest::This, true)));
        assert_eq!(send(&mut model, later, this), asks(Order::ThrowAway));
        assert_eq!(told(&model), None);
        // What is found once the user said something else is of no use.
        assert_eq!(finds(&mut model, "0.2.0"), []);

        // They had one come, and so its successor.
        let mut model = world();
        chooses(&mut model, Updating::Asks);
        send(&mut model, FIRST, Message::Due);
        finds(&mut model, "0.2.0");
        send(&mut model, FIRST, Message::Answered(Answer::Get));
        send(&mut model, FIRST, Message::IsReady(Ok(())));
        assert_eq!(send(&mut model, later, Message::Due), asks(Order::Look));
        assert_eq!(finds(&mut model, "0.3.0"), asks(Order::Get));
    }

    #[test]
    fn it_waits_for_the_user_where_they_want_to_be_asked() {
        let mut model = world();
        chooses(&mut model, Updating::Asks);
        send(&mut model, FIRST, Message::Due);
        assert_eq!(finds(&mut model, "0.2.0"), []);
        assert!(told(&model).is_some());
        // They do not after all, and do again.
        let effects = chooses(&mut model, Updating::ByItself);
        assert!(effects.contains(&Order::Get.into()));
        send(&mut model, FIRST, Message::IsReady(Ok(())));
        let effects = chooses(&mut model, Updating::Asks);
        assert!(effects.contains(&Order::ThrowAway.into()));
        assert_eq!(answers(&model), [Answer::Ignore, Answer::Get]);
        // What they had come stays, whatever is to become of others.
        send(&mut model, FIRST, Message::Answered(Answer::Get));
        send(&mut model, FIRST, Message::IsReady(Ok(())));
        chooses(&mut model, Updating::Never);
        assert_eq!(answers(&model), [Answer::Ignore, Answer::Restart]);

        // To look for one is not to have it come.
        for (how, left) in [(Updating::Asks, 2), (Updating::Never, 0)] {
            let mut model = world();
            send(&mut model, FIRST, Message::Asked);
            assert_eq!(finds(&mut model, "0.2.0"), asks(Order::Get));
            assert!(chooses(&mut model, how).contains(&Order::ThrowAway.into()));
            assert_eq!(answers(&model).len(), left);
            assert_ne!(model.updates.step, Step::Ready);
        }

        // A package of the system's is not the app's to replace.
        let mut model = world();
        send(&mut model, FIRST, Message::Due);
        let newer = Newest::Newer("0.2.0".into(), "".into());
        let found = Message::Looked(Ok((newer, false)));
        assert_eq!(send(&mut model, FIRST, found), []);
        assert_eq!(answers(&model), [Answer::Ignore, Answer::Open]);
    }

    #[test]
    fn one_that_is_ignored_goes_and_is_told_of_only_to_who_looks_for_it() {
        let mut model = world();
        send(&mut model, FIRST, Message::Due);
        finds(&mut model, "0.2.0");
        send(&mut model, FIRST, Message::Answered(Answer::Ignore));
        // What still comes of it is of no use.
        let late = Message::Came {
            received: 9,
            total: None,
        };
        send(&mut model, FIRST, late);
        send(&mut model, FIRST, Message::IsReady(Ok(())));
        assert_eq!((told(&model), &model.updates.step), (None, &Step::None));

        let later = FIRST + EVERY;
        assert_eq!(send(&mut model, later, Message::Due), asks(Order::Look));
        assert_eq!(finds(&mut model, "0.2.0"), []);
        assert_eq!(send(&mut model, later, Message::Asked), asks(Order::Look));
        assert_eq!(finds(&mut model, "0.2.0"), asks(Order::Get));
        send(&mut model, later, Message::Answered(Answer::Ignore));
        send(&mut model, later + EVERY, Message::Due);
        assert_eq!(finds(&mut model, "0.3.0"), asks(Order::Get));
    }

    #[test]
    fn it_is_looked_for_again_after_an_hour_and_never_where_the_user_says_so() {
        let mut model = world();
        send(&mut model, FIRST, Message::Due);
        send(&mut model, FIRST, Message::Looked(Err("No network".into())));
        assert!(!is_due(&model, FIRST + EVERY - 1));
        assert!(is_due(&model, FIRST + EVERY));
        send(&mut model, FIRST + EVERY, Message::Due);
        // One that is found only now is not wanted any more.
        chooses(&mut model, Updating::Never);
        assert_eq!(finds(&mut model, "0.2.0"), []);
        assert_eq!(told(&model), None);
        assert!(!is_due(&model, FIRST + 3 * EVERY));
        // But for them.
        assert_eq!(send(&mut model, FIRST, Message::Asked), asks(Order::Look));

        // One that was built has none.
        let mut model = world();
        send(&mut model, FIRST, Message::Due);
        let none = Message::Looked(Ok((Newest::OfNoRelease, false)));
        send(&mut model, FIRST, none);
        assert!(!is_due(&model, FIRST + EVERY));
    }

    #[test]
    fn on_a_phone_it_comes_only_as_the_user_says_so() {
        let mut model = world();
        model.computer = Some(crate::model::computer::State::default());
        send(&mut model, FIRST, Message::Due);
        assert_eq!(finds(&mut model, "0.2.0"), []);
        assert!(told(&model).is_some());
        let get = Message::Answered(Answer::Get);
        assert_eq!(send(&mut model, FIRST, get), asks(Order::Get));
        assert_eq!(answers(&model), []);
        // They told the system no.
        send(&mut model, FIRST, Message::IsReady(Ok(())));
        assert_eq!(answers(&model), [Answer::Ignore, Answer::Get]);
    }
}
