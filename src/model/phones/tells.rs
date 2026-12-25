//! What a phone is told of the model: the documents of [`told`], of which only
//! what is others by now goes out, and what was said in the thread that is open
//! on it.
//!
//! It is looked at anew each time: nothing in the model has to say that it
//! changed. So that this costs next to nothing, a document is compared as it is
//! made, and only one that differs becomes JSON; lists of models and commands,
//! which are long and seldom others, are compared before that. When it is time,
//! and that a phone is there at all, is the store's to say
//! (`store/phones.rs`).

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display, Formatter};
use std::rc::Rc;

use nsh_core::prelude::SharedString;
use serde::Serialize;

use super::super::catalog::{Asked, Offers};
use super::super::conversation::{Conversation, EntryKind};
use super::super::steering::Steered;
use super::super::thread::{Known, Queued, Setup};
use super::super::{Millis, Model, Thread, ThreadId, commands, select};
use crate::agent::{Agent, Slashes};
use crate::format;
use crate::remote::docs::{Change, Docs, fields};
use crate::remote::pairing::Key;
use crate::remote::told;
use crate::remote::wire::said::Asked as AskedThere;
use crate::remote::wire::{self, Entry, Grew, Has, Said, ToPhone};

/// How many of the archived threads are told of, those archived last.
const MOST_ARCHIVED: usize = 40;
/// The most letters of the last line an agent said.
const MOST_SAYS: usize = 200;
/// How many entries a thread begins with on a phone, and how many are told at
/// once at the most: a turn may have hundreds.
const FIRST: u32 = 60;
const MOST: u32 = 200;
/// How many more come as the user scrolls up.
const EARLIER: u32 = 100;

/// The name of a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Name {
    App,
    Usage,
    Project(u32),
    Thread(u32),
    Models(Agent),
    Slashes(u32, Agent),
}

impl Display for Name {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::App => f.write_str(told::APP),
            Self::Usage => f.write_str(told::USAGE),
            Self::Project(id) => write!(f, "{}{id}", told::PROJECT),
            Self::Thread(id) => write!(f, "{}{id}", told::THREAD),
            Self::Models(agent) => write!(f, "{}{}", told::MODELS, told::agent(*agent)),
            Self::Slashes(project, agent) => {
                write!(f, "{}{project}/{}", told::SLASHES, told::agent(*agent))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
enum Doc {
    App(told::App),
    Usage(told::Usage),
    Project(told::Project),
    Thread(Box<told::Thread>),
    Models(told::Models),
    Slashes(told::Slashes),
}

type Documents = BTreeMap<Name, Rc<Doc>>;

/// What the phones were told, and what it was made of.
pub(crate) struct Telling {
    /// The run of the app: another each time it starts.
    run: u64,
    /// The documents as they were last. One that is the same is the same `Rc`.
    made: Documents,
    offers: BTreeMap<Agent, (Offers, Rc<Doc>)>,
    slashes: BTreeMap<Name, (Slashes, Rc<Doc>)>,
    phones: BTreeMap<Key, Told>,
}

/// What a phone was told since it came.
#[derive(Default)]
struct Told {
    /// Each document as it was then, and its fields.
    made: Documents,
    docs: Docs,
    open: Option<Open>,
}

/// The thread that is open on a phone.
struct Open {
    thread: ThreadId,
    /// The first entry the phone has, and up to which change it knows them;
    /// none before it has any.
    has: Option<(u32, u64)>,
    /// All that was said in the thread is known here, or why it is not.
    is_read: bool,
    /// The last entry that text streams into, and how that was told.
    grows: Option<(u32, String)>,
}

impl Telling {
    pub(crate) fn new(run: u64) -> Self {
        Self {
            run,
            made: Documents::new(),
            offers: BTreeMap::new(),
            slashes: BTreeMap::new(),
            phones: BTreeMap::new(),
        }
    }

    pub(crate) fn run(&self) -> u64 {
        self.run
    }

    /// Whether no phone is there.
    pub(crate) fn is_idle(&self) -> bool {
        self.phones.is_empty()
    }

    /// The phone is there, and knows nothing: what it is told first, by an app
    /// on a computer that is called `name`, as the system's `clock` is so.
    pub(crate) fn came(
        &mut self,
        phone: Key,
        name: String,
        model: &Model,
        epoch: Millis,
        clock: Millis,
    ) -> Vec<ToPhone> {
        let documents = self.documents(model, epoch);
        let mut told = Told::default();
        let all = told.changes(&documents, false);
        self.phones.insert(phone, told);
        let hello = ToPhone::Hello {
            app: env!("CARGO_PKG_VERSION").to_owned(),
            name,
            speaks: wire::SPEAKS,
            run: self.run,
            clock: Some(clock),
        };
        vec![hello, ToPhone::Is(all), ToPhone::Whole]
    }

    /// The system's clock was set anew, by which all times were told: all of it is
    /// told once more, and the thread that is open from nothing.
    pub(crate) fn clock_set(
        &mut self,
        phone: Key,
        name: String,
        model: &Model,
        epoch: Millis,
        clock: Millis,
    ) -> Vec<ToPhone> {
        let open = self.phones.get_mut(&phone);
        let open = open.and_then(|told| told.open.take());
        let all = self.came(phone, name, model, epoch, clock);
        if let Some(told) = self.phones.get_mut(&phone) {
            told.open = open.map(|open| Open { has: None, ..open });
        }
        all
    }

    /// It is not any more: nothing is told.
    pub(crate) fn left(&mut self, phone: Key) {
        self.phones.remove(&phone);
    }

    pub(crate) fn all_left(&mut self) {
        self.phones.clear();
    }

    /// The user opened the thread on the phone, which `has` some of it.
    pub(crate) fn open(&mut self, phone: Key, model: &Model, thread: ThreadId, has: Option<Has>) {
        let Some(told) = self.phones.get_mut(&phone) else {
            return;
        };
        let has = has.filter(|has| has.run == self.run);
        let is_own = |of: &&Thread| of.parent.is_none();
        let of = model.threads.get(&thread).filter(is_own);
        told.open = of.map(|of| Open {
            thread,
            has: has.map(|has| (has.from, has.changes)),
            is_read: is_read(of),
            grows: None,
        });
    }

    /// What is new for the phone. While the user does not look at it, only what
    /// they may be notified of, or `after_act` what may have come of what they did
    /// too.
    pub(crate) fn tell(
        &mut self,
        phone: Key,
        model: &Model,
        epoch: Millis,
        after_act: bool,
    ) -> Vec<ToPhone> {
        if !self.phones.contains_key(&phone) {
            return Vec::new();
        }
        let documents = self.documents(model, epoch);
        let Some(told) = self.phones.get_mut(&phone) else {
            return Vec::new();
        };
        let there = model.phones.there.get(&phone);
        let in_front = there.is_some_and(|there| there.in_front);
        let changes = told.changes(&documents, !in_front && !after_act);
        let is = (!changes.is_empty()).then_some(ToPhone::Is(changes));
        let open = told.open.as_mut().filter(|_| in_front);
        let said = open.and_then(|open| open.said(model, epoch));
        is.into_iter().chain(said.map(ToPhone::Said)).collect()
    }

    /// The user scrolled up to the first entry of the thread the phone has open.
    pub(crate) fn earlier(
        &mut self,
        phone: Key,
        model: &Model,
        thread: ThreadId,
        epoch: Millis,
    ) -> Vec<ToPhone> {
        let open = self.phones.get_mut(&phone);
        let open = open.and_then(|told| told.open.as_mut());
        let Some(open) = open.filter(|open| open.thread == thread) else {
            return Vec::new();
        };
        // What is new goes first: the phone is to know how many there are.
        let said = open.said(model, epoch);
        let earlier = open.earlier(model, epoch);
        let all = said.into_iter().chain(earlier);
        all.map(ToPhone::Said).collect()
    }

    /// All documents, as they are now.
    fn documents(&mut self, model: &Model, epoch: Millis) -> Documents {
        let mut documents = Documents::new();
        let before = &self.made;
        let mut put = |name: Name, doc: Doc| {
            let same = before.get(&name).filter(|before| ***before == doc);
            let doc = same.cloned().unwrap_or_else(|| Rc::new(doc));
            documents.insert(name, doc);
        };
        put(Name::App, Doc::App(app(model)));
        put(Name::Usage, Doc::Usage(usage(model, epoch)));
        for (project, place) in model.projects.iter().zip(0..) {
            let doc = told::Project {
                place,
                folder: project.folder.to_string(),
                branch: project.branch.as_ref().map(ToString::to_string),
            };
            put(Name::Project(project.id.0), Doc::Project(doc));
        }
        for thread in threads(model) {
            let doc = Box::new(self::thread(thread, epoch));
            put(Name::Thread(thread.id.0), Doc::Thread(doc));
        }
        for agent in Agent::ALL {
            let offers = model.offers.of(agent);
            let known = self.offers.get(&agent).filter(|(of, _)| of == offers);
            let doc = known.map(|(_, doc)| doc.clone());
            let doc = doc.unwrap_or_else(|| {
                let doc = Rc::new(Doc::Models(models(offers)));
                self.offers.insert(agent, (offers.clone(), doc.clone()));
                doc
            });
            documents.insert(Name::Models(agent), doc);
        }
        for (project, agent, slashes) in commands::known(model) {
            let name = Name::Slashes(project.0, agent);
            let known = self.slashes.get(&name).filter(|(of, _)| of == slashes);
            let doc = known.map(|(_, doc)| doc.clone());
            let doc = doc.unwrap_or_else(|| {
                let doc = Rc::new(Doc::Slashes(self::slashes(slashes)));
                self.slashes.insert(name, (slashes.clone(), doc.clone()));
                doc
            });
            documents.insert(name, doc);
        }
        self.made.clone_from(&documents);
        documents
    }
}

impl Told {
    /// What the phone is to be told of the documents: `quietly`, only what the
    /// user may be notified of.
    fn changes(&mut self, now: &Documents, quietly: bool) -> Vec<Change> {
        let mut changes = Vec::new();
        for (&name, doc) in now {
            let known = self.made.get(&name);
            if known.is_some_and(|known| Rc::ptr_eq(known, doc)) {
                continue;
            }
            let doc = match (&**doc, known.map(|known| &**known)) {
                _ if !quietly => doc.clone(),
                (Doc::Thread(thread), None) if thread.parent.is_none() => doc.clone(),
                (Doc::Thread(thread), Some(Doc::Thread(known))) => {
                    let thread = notified_of(known, thread);
                    if thread == **known {
                        continue;
                    }
                    Rc::new(Doc::Thread(Box::new(thread)))
                }
                _ => continue,
            };
            changes.extend(self.docs.is(&name.to_string(), fields(&*doc)));
            self.made.insert(name, doc);
        }
        let is_gone =
            |name: &Name| !now.contains_key(name) && (!quietly || matches!(name, Name::Thread(_)));
        let known = self.made.len();
        self.made.retain(|name, _| !is_gone(name));
        if self.made.len() < known {
            let left: BTreeSet<_> = self.made.keys().map(ToString::to_string).collect();
            changes.extend(self.docs.are_only(&left));
        }
        changes
    }
}

/// The thread as the phone knows it, but for what the user may be notified of.
fn notified_of(known: &told::Thread, now: &told::Thread) -> told::Thread {
    told::Thread {
        title: now.title.clone(),
        status: now.status,
        archived: now.archived,
        muted: now.muted,
        aside: now.aside,
        limit: now.limit,
        end: now.end.clone(),
        ..known.clone()
    }
}

impl Open {
    /// What is new of what was said in the thread; none where nothing is, and
    /// before it was read.
    fn said(&mut self, model: &Model, epoch: Millis) -> Option<Said> {
        let thread = model.threads.get(&self.thread)?;
        let conversation = &thread.conversation;
        if self.is_read != is_read(thread) {
            self.is_read = !self.is_read;
            // What there was before is no part of it.
            if self.is_read {
                self.has = None;
            }
        }
        // What the user has to answer before it is read is there already.
        if !self.is_read && conversation.is_empty() {
            return None;
        }
        let (length, changes) = (conversation.len() as u32, conversation.changes());
        let has = self
            .has
            .filter(|(from, known)| *from <= length && *known <= changes);
        if has.is_some_and(|(_, known)| known == changes) {
            return None;
        }
        let new = |(from, known): (u32, u64)| {
            let changed = conversation.changed_since(known);
            changed.filter(move |(id, _)| id.0 >= from)
        };
        // It has little of it by now.
        let has = has.filter(|has| new(*has).count() <= MOST as usize);
        let anew = has.is_none();
        let (from, known) = has.unwrap_or_else(|| (begins(conversation, length, FIRST), 0));
        if anew {
            self.grows = None;
        }
        let (mut entries, mut grew) = (Vec::new(), Vec::new());
        for (id, entry) in new((from, known)) {
            let text = match &entry.kind {
                EntryKind::Assistant { text, .. } | EntryKind::Thinking { text, .. } => {
                    entry.kind.grows().then_some(text)
                }
                _ => None,
            };
            if let (Some(text), Some((of, told))) = (text, &mut self.grows)
                && *of == id.0
                && let Some(more) = text.strip_prefix(&**told)
            {
                if !more.is_empty() {
                    grew.push(Grew {
                        entry: id.0,
                        at: told.len() as u32,
                        more: more.to_owned(),
                    });
                    told.push_str(more);
                }
                continue;
            }
            entries.push((id.0, Entry::of(entry, epoch).light()));
            if let Some(text) = text {
                self.grows = Some((id.0, text.clone()));
            }
        }
        self.has = Some((from, changes));
        Some(Said {
            thread: self.thread.0,
            from,
            length,
            changes,
            anew,
            entries,
            grew,
        })
    }

    /// More before the first entry the phone has, which is told all else.
    fn earlier(&mut self, model: &Model, epoch: Millis) -> Option<Said> {
        let conversation = &model.threads.get(&self.thread)?.conversation;
        let (end, changes) = self.has?;
        if changes != conversation.changes() {
            return None;
        }
        let from = begins(conversation, end, EARLIER);
        self.has = Some((from, changes));
        let entries = conversation.iter().skip(from as usize);
        let entries = entries.take((end - from) as usize);
        Some(Said {
            thread: self.thread.0,
            from,
            length: conversation.len() as u32,
            changes,
            entries: entries
                .map(|(id, entry)| (id.0, Entry::of(entry, epoch).light()))
                .collect(),
            ..Said::default()
        })
    }
}

/// From where on at least `least` entries before `end` are, beginning with a
/// turn where that is not too long.
fn begins(of: &Conversation, end: u32, least: u32) -> u32 {
    let most = end.saturating_sub(least);
    let turns = of.turns().iter().rev().map(|turn| turn.end.0 + 1);
    let turn = turns.into_iter().find(|begins| *begins <= most);
    turn.unwrap_or(0).max(end.saturating_sub(MOST))
}

fn is_read(thread: &Thread) -> bool {
    matches!(thread.known, Known::Whole | Known::Lost(_))
}

/// The threads a phone knows of: the user's own, of the archived ones the last,
/// and those that work for one of them.
fn threads(model: &Model) -> impl Iterator<Item = &Thread> {
    let own = model.threads.values().filter(|of| of.parent.is_none());
    let mut archived: Vec<_> = own.filter(|of| of.archived).collect();
    archived.sort_by_key(|of| Reverse(of.aside_at));
    let archived: BTreeSet<_> = archived
        .iter()
        .take(MOST_ARCHIVED)
        .map(|of| of.id)
        .collect();
    model.threads.values().filter(move |of| {
        let own = match of.works_for() {
            _ if of.is_side_questions() => None,
            Some(parent) => model.threads.get(&parent),
            None => Some(*of),
        };
        own.is_some_and(|of| !of.archived || archived.contains(&of.id))
    })
}

fn app(model: &Model) -> told::App {
    let settings = &model.settings;
    let profiles = settings.profiles.iter().map(|of| told::Profile {
        name: of.name.to_string(),
        setup: setup(&Setup::of(of)),
    });
    told::App {
        profiles: profiles.collect(),
        default_profile: settings.default_profile.0,
        sending: settings.sending,
        figures: settings.figures,
    }
}

fn setup(of: &Setup) -> wire::Setup {
    wire::Setup {
        profile: of.profile.0,
        agent: of.agent,
        model: of.model.to_string(),
        effort: of.effort,
        permission: of.permission,
        limits: of.limits,
    }
}

fn usage(model: &Model, epoch: Millis) -> told::Usage {
    let providers = model.offers.usage.iter().map(|of| {
        let windows = of.windows.iter().map(|of| told::Window {
            label: of.label.to_string(),
            lasts: of.lasts.to_string(),
            models: strings(&of.models),
            used: of.used,
            resets_at: of.resets_at.map(|at| at + epoch),
            length: of.length,
        });
        told::Provider {
            name: of.provider.to_string(),
            windows: windows.collect(),
        }
    });
    told::Usage {
        providers: providers.collect(),
    }
}

fn models(of: &Offers) -> told::Models {
    let models = of.catalog.models.iter().map(|of| told::Model {
        selector: of.selector.to_string(),
        name: of.name.to_string(),
        provider: of.provider.to_string(),
        context: of.context,
        efforts: of.efforts.clone(),
    });
    let default = of.catalog.default.as_ref();
    told::Models {
        told: of.asked == Asked::Told,
        why: match &of.asked {
            Asked::Failed(why) => Some(why.to_string()),
            Asked::Waiting | Asked::Told => None,
        },
        models: models.collect(),
        default: default.map(|(selector, effort)| (selector.to_string(), *effort)),
    }
}

fn slashes(of: &Slashes) -> told::Slashes {
    let offered = of.offered.iter().map(|of| told::Slash {
        name: of.name.to_string(),
        about: of.about.to_string(),
        takes: of.takes.to_string(),
        skill: of.skill,
    });
    told::Slashes {
        offered: offered.collect(),
    }
}

fn strings(texts: &[SharedString]) -> Vec<String> {
    texts.iter().map(ToString::to_string).collect()
}

fn thread(of: &Thread, epoch: Millis) -> told::Thread {
    let parent = of.parent.as_ref().map(|parent| told::Parent {
        thread: parent.thread.0,
        about: parent.task.about.to_string(),
        whole: parent.task.whole.to_string(),
    });
    told::Thread {
        project: of.desk.project.0,
        title: of.title.to_string(),
        setup: setup(&of.desk.setup),
        status: of.status,
        doing: of.doing.to_string(),
        turn_began: of.turn_began.map(|at| at + epoch),
        changed_at: of.changed_at + epoch,
        begun: of.begun(),
        context_used: of.context_used,
        archived: of.archived,
        muted: of.muted,
        aside: of.aside,
        aside_at: of.aside_at + epoch,
        queue: of.queue.iter().map(|of| waits(of, false)).collect(),
        steered: of.steered.iter().map(on_its_way).collect(),
        returned: of.returned.iter().map(|of| waits(of, false)).collect(),
        stopping: of.stopping,
        limit: of.limit,
        cost: of.cost,
        of_folder: of.of_folder.as_ref().map(AskedThere::of),
        lost: match &of.known {
            Known::Lost(why) => Some(why.to_string()),
            _ => None,
        },
        says: format::one_line(&select::last_line_of(of), MOST_SAYS),
        end: end(of, epoch),
        parent,
    }
}

fn waits(of: &Queued, taken_back: bool) -> told::Waits {
    told::Waits {
        number: of.id,
        text: of.draft.message().to_string(),
        files: strings(&of.draft.files),
        taken_back,
    }
}

fn on_its_way(of: &Steered) -> told::Waits {
    waits(&of.message, of.taken_back)
}

/// What the thread asks, with what was said since, or how its last turn ended.
fn end(of: &Thread, epoch: Millis) -> Option<told::End> {
    let conversation = &of.conversation;
    let from = if of.status.awaits_user() {
        let this_turn = conversation.iter().rev();
        let this_turn =
            this_turn.take_while(|(_, of)| !matches!(of.kind, EntryKind::TurnEnd { .. }));
        let asked = this_turn.filter(|(_, of)| of.kind.awaits_user());
        asked.last()?.0
    } else if of.status.in_turn() {
        return None;
    } else {
        conversation.turns().last()?.end
    };
    let entries = conversation.iter().skip(from.0 as usize);
    let entries = entries.map(|(_, entry)| Entry::of(entry, epoch).light());
    Some(told::End {
        from: from.0,
        entries: entries.collect(),
    })
}
