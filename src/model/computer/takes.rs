//! What the computer tells, into the phone's copy of its model. A thread that is
//! here already is changed and not made anew: how its page is looked at and what
//! is typed there are this phone's own.

use serde::Deserialize;

use nsh_core::prelude::SharedString;

use super::{Left, OWN_THREADS, State, Told};
use crate::agent::{Offered, Slash, Slashes, Task, Usage, UsageWindow};
use crate::model::aside::Aside;
use crate::model::catalog::{self, Asked, Catalog, Offers};
use crate::model::chat;
use crate::model::conversation::{Conversation, Entry, EntryKind};
use crate::model::projects::{Project, ProjectId};
use crate::model::settings::{Profile, ProfileId};
use crate::model::steering::Steered;
use crate::model::subagents::Parent;
use crate::model::tabs::Kind;
use crate::model::thread::{Abreast, Desk, Draft, Known, Queued, Setup, Thread, UNTITLED};
use crate::model::{Effect, EntryId, Millis, Model, Outcome, Reach, ThreadId};
use crate::remote::docs::Fields;
use crate::remote::told::{self, APP, End, MODELS, PROJECT, SLASHES, THREAD, USAGE, Waits};
use crate::remote::wire::{self, Said};

pub(super) fn name_of(id: ThreadId) -> String {
    format!("{THREAD}{}", id.0)
}

/// The document, or nothing where it is not one that is known here.
fn read<'a, T: Deserialize<'a>>(fields: &'a Fields) -> Option<T> {
    T::deserialize(fields)
        .inspect_err(|error| log::warn!("618code: a document is passed over: {error}"))
        .ok()
}

pub(super) fn setup(of: wire::Setup) -> Setup {
    Setup {
        profile: ProfileId(of.profile),
        agent: of.agent,
        model: of.model.into(),
        effort: of.effort,
        permission: of.permission,
        limits: of.limits,
    }
}

pub(super) fn wire_setup(of: &Setup) -> wire::Setup {
    wire::Setup {
        profile: of.profile.0,
        agent: of.agent,
        model: of.model.to_string(),
        effort: of.effort,
        permission: of.permission,
        limits: of.limits,
    }
}

impl State {
    /// Takes the entries as they are here. What of them was left out is noted,
    /// and asked for again where the user had all of it before them.
    fn entries(
        &mut self,
        id: ThreadId,
        thread: &Thread,
        told: Vec<(u32, wire::Entry)>,
    ) -> Vec<(EntryId, Entry)> {
        let epoch = self.epoch;
        told.into_iter()
            .map(|(number, entry)| {
                let number = EntryId(number);
                let letters = entry.left_out;
                let mut entry = entry.into_entry(epoch);
                if let EntryKind::User { files, .. } = &entry.kind {
                    for file in files {
                        self.does.knows_file(file);
                    }
                }
                let runs = super::still_runs(&entry.kind);
                if letters == 0 {
                    self.left_out.remove(&(id, number));
                    return (number, entry);
                }
                let by_hand = thread.view.is_flipped(number);
                if by_hand
                    && let Some(known) = thread.conversation.get(number)
                    && let (EntryKind::Tool(call), EntryKind::Tool(known)) =
                        (&mut entry.kind, &known.kind)
                    && call.output.is_empty()
                {
                    // Until all of it is here again.
                    call.output.clone_from(&known.output);
                }
                let left = Left {
                    letters,
                    // While it runs that would be each time it prints.
                    wanted: by_hand && !runs,
                    asked: false,
                };
                self.left_out.insert((id, number), left);
                (number, entry)
            })
            .collect()
    }
}

impl Model {
    /// All documents were told: a thread that has none is gone.
    pub(super) fn take_all(&mut self, now: Millis) -> Vec<Effect> {
        let mut effects = self.take_docs(now);
        let Some(of) = &self.computer else {
            return effects;
        };
        let of_computer = self.threads.keys().filter(|id| id.0 < OWN_THREADS);
        let gone = of_computer.filter(|id| of.docs.get(&name_of(**id)).is_none());
        for id in gone.copied().collect::<Vec<_>>() {
            effects.extend(self.thread_is_gone(id));
        }
        effects
    }

    /// Takes in all documents that are here.
    pub(super) fn take_docs(&mut self, now: Millis) -> Vec<Effect> {
        let Some(of) = &self.computer else {
            return Vec::new();
        };
        let mut names = vec![APP.to_owned(), USAGE.to_owned(), PROJECT.to_owned()];
        for of_all in [MODELS, SLASHES, THREAD] {
            let all = of.docs.all(of_all);
            names.extend(all.map(|(rest, _)| format!("{of_all}{rest}")));
        }
        let mut effects = Vec::new();
        for name in names {
            effects.extend(self.take_doc(now, &name));
        }
        self.sort_recent(now);
        effects
    }

    /// The document of this name is new, another or gone.
    pub(super) fn take_doc(&mut self, now: Millis, name: &str) -> Vec<Effect> {
        if let Some(id) = name.strip_prefix(THREAD) {
            let id = id
                .parse()
                .map(|id| self.make_anew(now, ThreadId(id), false));
            return id.unwrap_or_default();
        }
        if name.starts_with(PROJECT) {
            self.take_projects();
            return Vec::new();
        }
        let Some(of) = &self.computer else {
            return Vec::new();
        };
        let Some(fields) = of.docs.get(name) else {
            return Vec::new();
        };
        let epoch = of.epoch;
        if name == APP {
            if let Some(app) = read(fields) {
                self.take_app(app);
            }
        } else if name == USAGE {
            if let Some(told::Usage { providers }) = read(fields) {
                let usage = providers.into_iter().map(|of| usage(of, epoch)).collect();
                catalog::update(self, now, catalog::Message::UsageTold(usage));
            }
        } else if let Some(agent) = name.strip_prefix(MODELS) {
            if let (Some(agent), Some(models)) = (super::agent_called(agent), read(fields)) {
                *self.offers.of_mut(agent) = offers(models);
            }
        } else if let Some((project, agent)) = name
            .strip_prefix(SLASHES)
            .and_then(|name| name.split_once('/'))
            && let (Ok(project), Some(agent)) = (project.parse(), super::agent_called(agent))
            && let Some(told::Slashes { offered }) = read(fields)
        {
            let offered = offered.into_iter().map(|of| Slash {
                name: of.name.into(),
                about: of.about.into(),
                takes: of.takes.into(),
                skill: of.skill,
            });
            let slashes = Slashes {
                offered: offered.collect(),
            };
            self.commands.know(ProjectId(project), agent, slashes);
        }
        Vec::new()
    }

    fn take_app(&mut self, app: told::App) {
        let settings = &mut self.settings;
        if !app.profiles.is_empty() {
            let profiles = app.profiles.into_iter().map(|of| Profile {
                id: ProfileId(of.setup.profile),
                name: of.name.into(),
                agent: of.setup.agent,
                model: of.setup.model.into(),
                effort: of.setup.effort,
                permission: of.setup.permission,
                limits: of.setup.limits,
            });
            settings.profiles = profiles.collect();
        }
        settings.default_profile = ProfileId(app.default_profile);
        settings.sending = app.sending;
        settings.figures = app.figures;
    }

    fn take_projects(&mut self) {
        let Some(of) = &self.computer else {
            return;
        };
        let projects = of.docs.all(PROJECT).filter_map(|(id, fields)| {
            let told: told::Project = read(fields)?;
            let project = Project {
                branch: told.branch.map(Into::into),
                ..Project::new(ProjectId(id.parse().ok()?), told.folder)
            };
            Some((told.place, project))
        });
        let mut projects: Vec<_> = projects.collect();
        projects.sort_by_key(|(place, project)| (*place, project.id));
        self.projects = projects.into_iter().map(|(_, project)| project).collect();
    }

    /// Has the thread be what the computer told of it, with what is on its way on
    /// top. While the computer may have done some of that already, and did not
    /// say so, it stays as it is, but where it is to be made anew `anyway` or is not
    /// here yet.
    pub(super) fn make_anew(&mut self, now: Millis, id: ThreadId, anyway: bool) -> Vec<Effect> {
        let Some(of) = &self.computer else {
            return Vec::new();
        };
        if !anyway && of.does.may_be_done(id) && self.threads.contains_key(&id) {
            return Vec::new();
        }
        let mut effects = Vec::new();
        if id.0 >= OWN_THREADS {
            if let Some(thread) = self.threads.get_mut(&id) {
                thread.is_empty_again();
            }
        } else {
            let told = of.docs.get(&name_of(id)).map(read::<told::Thread>);
            if matches!(told, Some(None)) {
                // A later app tells it otherwise: it stays as far as it is known.
                return Vec::new();
            }
            let told = told.flatten();
            // An empty one is for who opened it at the computer.
            let is_empty = |of: &told::Thread| !of.begun && of.queue.is_empty();
            let Some(mut told) = told.filter(|of| of.status.in_turn() || !is_empty(of)) else {
                return self.thread_is_gone(id);
            };
            let returned = std::mem::take(&mut told.returned).into_iter();
            let returned: Vec<_> = returned.map(queued).collect();
            self.take_thread(id, told);
            effects = self.types_returned(now, id, returned);
        }
        self.do_again(now, id);
        effects
    }

    pub(super) fn thread_is_gone(&mut self, id: ThreadId) -> Vec<Effect> {
        if self.threads.remove(&id).is_none() {
            return Vec::new();
        }
        self.recent.retain(|of| *of != id);
        if let Some(of) = &mut self.computer {
            of.said.remove(&id);
            of.shows.remove(&id);
            of.lengths.remove(&id);
            of.says.remove(&id);
            of.left_out.retain(|(of, _), _| *of != id);
        }
        self.close_everywhere(Kind::Thread(id))
    }

    fn take_thread(&mut self, id: ThreadId, told: told::Thread) {
        let has_page = self.windows.window_of(Kind::Thread(id)).is_some();
        let Some(of) = &mut self.computer else {
            return;
        };
        of.shows.insert(id, of.run);
        let epoch = of.epoch;
        let files = told.queue.iter().chain(&told.steered);
        for file in files.flat_map(|waits| &waits.files) {
            of.does.knows_file(file);
        }
        let desk = Desk {
            draft: Draft::default(),
            setup: setup(told.setup),
            project: ProjectId(told.project),
        };
        let changed_at = told.changed_at - epoch;
        let thread = match self.threads.entry(id) {
            std::collections::btree_map::Entry::Occupied(known) => {
                let thread = known.into_mut();
                let draft = std::mem::take(&mut thread.desk.draft);
                thread.desk = Desk { draft, ..desk };
                thread
            }
            std::collections::btree_map::Entry::Vacant(new) => {
                new.insert(Thread::new(id, desk, changed_at))
            }
        };
        thread.title = match told.title.is_empty() {
            true => UNTITLED.into(),
            false => told.title.into(),
        };
        thread.title_written = true;
        // What it is called there is nothing to a phone, only that it is.
        thread.session = Some(SharedString::default());
        thread.status = told.status;
        thread.doing = told.doing.into();
        thread.turn_began = told.turn_began.map(|at| at - epoch);
        thread.changed_at = changed_at;
        thread.context_used = told.context_used;
        thread.archived = told.archived;
        thread.muted = told.muted;
        let ahead = of.ahead.unwrap_or_default();
        thread.aside = told.aside.map(|aside| match aside {
            Aside::Snoozed(until) => Aside::Snoozed(until - ahead),
            Aside::Settled => Aside::Settled,
        });
        thread.aside_at = told.aside_at - epoch;
        thread.queue = told.queue.into_iter().map(queued).collect();
        let steered = told.steered.into_iter();
        let steered = steered.map(|of| Steered::told(of.taken_back, queued(of)));
        thread.steered = steered.collect();
        thread.stopping = told.stopping;
        thread.limit = told.limit;
        thread.cost = told.cost;
        thread.of_folder = told.of_folder.map(wire::said::Asked::into_request);
        thread.parent = told.parent.map(|of| {
            let task = Task {
                about: of.about.into(),
                whole: of.whole.into(),
            };
            Parent::told(ThreadId(of.thread), task)
        });
        // What the app that runs the agent goes by.
        thread.abreast = Abreast::Yes;
        (thread.runs_with, thread.runs_on) = (None, None);
        (thread.began_with, thread.not_taken) = (None, None);
        thread.typed_again.clear();
        thread.outgrew = false;
        // The numbers of those that are only here are no other's.
        thread.next_queued = thread.next_queued.max(OWN_THREADS);
        of.says.insert(id, told.says.into());

        // What was done here on top goes.
        let length = of.lengths.get(&id).copied().unwrap_or_default();
        if thread.conversation.len() > length as usize {
            let first = thread.conversation.first().min(EntryId(length));
            thread.conversation.take_in(first, length, Vec::new());
        }
        if let Some(end) = told.end
            && of.open != Some(id)
        {
            of.take_end(id, thread, end, has_page);
        }
        let nothing = thread.conversation.is_empty();
        match told.lost {
            Some(why) if nothing => thread.known = Known::Lost(why.into()),
            _ if matches!(thread.known, Known::Lost(_)) => thread.known = Known::Unread,
            _ if nothing && thread.known == Known::Whole && of.open != Some(id) => {
                thread.known = Known::Unread;
                of.said.remove(&id);
            }
            _ => {}
        }
    }

    /// Why the computer could not tell what was said in the thread, if so.
    fn is_lost(&self, id: ThreadId) -> Option<Known> {
        let of = self.computer.as_ref()?;
        let why = of.docs.get(&name_of(id))?.get("lost")?.as_str()?;
        Some(Known::Lost(why.to_owned().into()))
    }

    /// Takes in what was said in a thread.
    pub(super) fn take_said(&mut self, now: Millis, said: Said) -> Outcome {
        let id = ThreadId(said.thread);
        let lost = self.is_lost(id).filter(|_| said.length == 0);
        let (Some(of), Some(thread)) = (&mut self.computer, self.threads.get_mut(&id)) else {
            return Reach::Nothing.into();
        };
        let (from, length) = (EntryId(said.from), said.length);
        if !said.anew && !of.said.contains_key(&id) {
            of.open_anew(id);
            return Reach::Nothing.into();
        }
        of.earlier.take_if(|of| *of == id);
        let entries = of.entries(id, thread, said.entries);
        let known = Told {
            run: of.run,
            changes: said.changes,
        };
        let conversation = &mut thread.conversation;
        if said.anew {
            let anew = Conversation::after(conversation);
            *conversation = anew;
        }
        let turns = conversation.turns().last().map(|turn| turn.end);
        let was = (conversation.first(), conversation.len());
        let only_grew = !said.anew && entries.is_empty() && was == (from, length as usize);
        let mut is_whole = only_grew || conversation.take_in(from, length, entries);
        for grew in said.grew {
            is_whole &= conversation.grow(EntryId(grew.entry), grew.at as usize, &grew.more);
        }
        of.lengths.insert(id, length);
        if is_whole {
            of.said.insert(id, known);
        } else {
            log::warn!("618code: something of thread {} is missing", id.0);
            of.open_anew(id);
        }
        let mut reach = Reach::Entries;
        if !only_grew || (is_whole && thread.known != Known::Whole) {
            let had = thread.known == Known::Whole && !said.anew;
            let last = conversation.turns().last().map(|turn| turn.end);
            if had && last > turns {
                thread.view.turn_ended(&thread.conversation);
            }
            if is_whole {
                thread.known = lost.unwrap_or(Known::Whole);
            }
            reach = Reach::Model;
        }
        if of.does.has(id) && !of.does.may_be_done(id) {
            return self.make_anew(now, id, false).into();
        }
        reach.into()
    }

    /// All of an entry is here, of which much was left out; or cannot be had.
    pub(super) fn take_whole(
        &mut self,
        id: ThreadId,
        entry: EntryId,
        whole: Result<Box<wire::Entry>, String>,
    ) -> Outcome {
        let Some(of) = &mut self.computer else {
            return Reach::Nothing.into();
        };
        let (whole, thread) = match (whole, self.threads.get_mut(&id)) {
            (Ok(whole), Some(thread)) => (whole, thread),
            (whole, _) => {
                if let Err(why) = whole {
                    log::warn!("618code: an entry is not told whole: {why}");
                }
                // On another line it is asked for again.
                if of.is_there()
                    && let Some(left) = of.left_out.get_mut(&(id, entry))
                {
                    (left.wanted, left.asked) = (false, false);
                }
                return Reach::Model.into();
            }
        };
        let whole = whole.into_entry(of.epoch);
        let known = thread.conversation.get(entry);
        if super::still_runs(&whole.kind) && known.is_some_and(|of| !super::still_runs(&of.kind)) {
            // It was asked for before that ended, and comes only now.
            return Reach::Nothing.into();
        }
        of.left_out.remove(&(id, entry));
        thread.conversation.replace(entry, whole);
        Reach::Model.into()
    }

    /// The threads the user did not look at here are behind the others, those that
    /// changed last first.
    pub(super) fn sort_recent(&mut self, now: Millis) {
        let threads = &self.threads;
        self.recent
            .retain(|id| threads.get(id).is_some_and(|of| !of.archived));
        let is_new =
            |of: &&Thread| !of.archived && of.parent.is_none() && !self.recent.contains(&of.id);
        let mut new: Vec<_> = threads.values().filter(is_new).collect();
        new.sort_by_key(|of| now - of.changed_at);
        let new: Vec<_> = new.into_iter().map(|of| of.id).collect();
        self.recent.extend(new);
    }
}

impl State {
    /// The last entries of a thread that is not open. Where some before them are
    /// missing here, only these stay; but not under a page that comes back to
    /// what it had, and is told the rest then.
    fn take_end(&mut self, id: ThreadId, thread: &mut Thread, end: End, has_page: bool) {
        let conversation = &thread.conversation;
        let first = conversation.first().0;
        let follows =
            !conversation.is_empty() && (first..=conversation.len() as u32).contains(&end.from);
        if !follows && has_page && thread.known == Known::Whole {
            return;
        }
        let before = if follows {
            EntryId(first)
        } else {
            self.said.remove(&id);
            thread.conversation = Conversation::after(&thread.conversation);
            if thread.known == Known::Whole {
                thread.known = Known::Unread;
            }
            thread.view = chat::View::default();
            EntryId(end.from)
        };
        let length = end.from + end.entries.len() as u32;
        let entries = self.entries(id, thread, (end.from..).zip(end.entries).collect());
        thread.conversation.take_in(before, length, entries);
        self.lengths.insert(id, length);
    }
}

fn queued(waits: Waits) -> Queued {
    Queued {
        id: waits.number,
        draft: Draft {
            text: waits.text,
            files: waits.files.into_iter().map(Into::into).collect(),
            ..Draft::default()
        },
    }
}

fn offers(told: told::Models) -> Offers {
    let models = told.models.into_iter().map(|of| Offered {
        selector: of.selector.into(),
        name: of.name.into(),
        provider: of.provider.into(),
        context: of.context,
        efforts: of.efforts,
    });
    Offers {
        catalog: Catalog {
            models: models.collect(),
            default: told.default.map(|(model, effort)| (model.into(), effort)),
            ..Catalog::default()
        },
        asked: match (told.told, told.why) {
            (true, _) => Asked::Told,
            (false, Some(why)) => Asked::Failed(why.into()),
            (false, None) => Asked::Waiting,
        },
    }
}

fn usage(of: told::Provider, epoch: Millis) -> Usage {
    let windows = of.windows.into_iter().map(|of| UsageWindow {
        label: of.label.into(),
        lasts: of.lasts.into(),
        models: of.models.into_iter().map(Into::into).collect(),
        used: of.used,
        resets_at: of.resets_at.map(|at| at - epoch),
        length: of.length,
    });
    Usage {
        provider: of.name.into(),
        windows: windows.collect(),
    }
}
