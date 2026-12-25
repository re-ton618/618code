//! What is new in the threads, as the store tells the user
//! ([`crate::model::news`] says what and when): by notifications of the
//! system's, which are asked for one after the other as it answers each, and
//! by sounds of the app's own. The system is told to make none.

use std::any::Any;
use std::time::Duration;

use nsh_core::element::desktop::quit;
use nsh_core::notifications::{Notification, NotificationPermission};
use nsh_core::prelude::*;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::Store;
use crate::agent::{Agent, ThreadId};
use crate::model::Message;
use crate::model::news::{self, Message as NewsMessage, Notice, Order};
use crate::omp::sound;

/// What the name of a thread's notification begins with.
const NAME: &str = "thread-";
/// How long the system may take to have the notifications go as the app ends.
const LEAVES: Duration = Duration::from_millis(500);

pub(super) struct Telling {
    system: UnboundedSender<ToSystem>,
    /// The last sound, which ends as this is dropped.
    sound: Option<Box<dyn Any>>,
}

/// What the system is to do, in this order.
pub(super) enum ToSystem {
    Ask,
    Show(Notice),
    Close(ThreadId),
}

/// And what the system is to do, for [`Store::run_news`].
pub(super) fn new() -> (Stored<Telling>, UnboundedReceiver<ToSystem>) {
    let (system, told) = unbounded_channel();
    let sound = None;
    (stored(Telling { system, sound }), told)
}

impl Store {
    pub(super) fn order_news(&self, order: Order) {
        let store = *self;
        match order {
            Order::Show(notice) => self.tell_system(ToSystem::Show(notice)),
            Order::Close(thread) => self.tell_system(ToSystem::Close(thread)),
            Order::AskSystem => self.tell_system(ToSystem::Ask),
            Order::Sound(kind) => {
                let volume = self.peek(|model| model.settings.volume);
                let programs = self.reached.with(|of| of.of(Agent::OF_THE_APP).clone());
                let sound = programs
                    .play(sound::news(kind, volume), Box::new(|_| {}))
                    .inspect_err(|error| log::info!("618code: a sound is not played: {error}"));
                self.telling.with(|telling| telling.sound = sound.ok());
            }
            Order::Quiet => self.telling.with(|telling| telling.sound = None),
            Order::LookAfter(wait) => {
                spawn(async move {
                    timer(Duration::from_millis(wait.unsigned_abs())).await;
                    store.dispatch(Message::News(NewsMessage::Due));
                });
            }
        }
    }

    fn tell_system(&self, what: ToSystem) {
        // Nobody takes it in any more as the app ends.
        let _ = self.telling.with(|telling| telling.system.send(what));
    }

    /// Has the system do what it is to, and hears what is pressed, for as
    /// long as the app is there.
    pub(super) fn run_news(&self, mut told: UnboundedReceiver<ToSystem>) {
        let store = *self;
        self.tell_system(ToSystem::Ask);
        spawn(async move {
            while let Some(what) = told.recv().await {
                match what {
                    ToSystem::Ask => {
                        store.system_told(notification_permission().await);
                    }
                    ToSystem::Show(notice) => store.show_notice(notice).await,
                    ToSystem::Close(thread) => close_notification(name(thread)),
                }
            }
        });
        spawn(async move {
            loop {
                let pressed = next_notification_press().await;
                let thread = pressed.strip_prefix(NAME).and_then(|id| id.parse().ok());
                if let Some(id) = thread {
                    store.dispatch(Message::News(NewsMessage::Pressed(ThreadId(id))));
                }
            }
        });
    }

    async fn show_notice(self, notice: Notice) {
        // The user is asked the first time, where the system does that.
        let shows = request_notification_permission().await;
        self.system_told(shows);
        if shows != NotificationPermission::Granted {
            return;
        }
        let Notice {
            thread,
            title,
            says,
        } = notice;
        let notification = Notification::new(name(thread), title, says).silent(true);
        if !show_notification(notification).await {
            log::warn!("618code: the system did not take a notification");
        }
    }

    fn system_told(&self, shows: NotificationPermission) {
        self.dispatch(Message::News(NewsMessage::SystemTold(shows)));
    }

    /// Ends the app once its notifications are gone: without it, a press on
    /// one does nothing.
    pub(super) fn quit_without_notices(&self) {
        if !self.peek(news::has_shown) {
            return quit();
        }
        close_all_notifications();
        self.owner.run(|| {
            spawn(async {
                // It is asked after they went.
                notification_permission().await;
                quit();
            });
            set_timeout(LEAVES, quit);
        });
    }
}

/// What the notification of this thread goes by.
pub(crate) fn name(thread: ThreadId) -> String {
    format!("{NAME}{}", thread.0)
}
