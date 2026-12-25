//! All that was used, added up for a period: by day, by model, by project,
//! by thread and by kind of work. Costs are estimates: what the tokens cost
//! at the models' list prices, whatever the user pays for a subscription.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveDateTime, Timelike};
use nsh_core::prelude::SharedString;

use super::pages::{Page, Tokens};
use super::prices::Prices;
use super::work::{Marks, Work};
use super::{Agent, Names};
use crate::format;

/// How long ago something may be to count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Period {
    Day,
    #[default]
    Week,
    Month,
    All,
}

impl Period {
    pub(crate) const ALL: [Self; 4] = [Self::Day, Self::Week, Self::Month, Self::All];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Day => "Today",
            Self::Week => "7 days",
            Self::Month => "30 days",
            Self::All => "All time",
        }
    }

    const fn days(self) -> Option<u64> {
        match self {
            Self::Day => Some(1),
            Self::Week => Some(7),
            Self::Month => Some(30),
            Self::All => None,
        }
    }
}

/// The most days, and then weeks, that have a bar each.
const MOST_BARS: u64 = 62;

/// What some calls used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Sum {
    pub(crate) calls: u32,
    pub(crate) tokens: Tokens,
    /// In billionths of a dollar.
    pub(crate) cost: u64,
    /// The tokens whose cost nobody tells: they are not in `cost`.
    pub(crate) unpriced: u64,
    /// What was paid for reading, and what that would be without a cache, of
    /// the calls where both are known.
    pub(crate) read: u64,
    pub(crate) uncached: u64,
    /// The tokens that were read by calls where one is not.
    pub(crate) unlisted: u64,
}

impl Sum {
    fn add(&mut self, item: &Item) {
        self.calls += 1;
        self.tokens = self.tokens.with(item.tokens, |a, b| a + b);
        match item.cost {
            Some(cost) => self.cost += cost,
            None => self.unpriced += item.tokens.all(),
        }
        match item.reading {
            Some((read, uncached)) => {
                self.read += read;
                self.uncached += uncached;
            }
            None => self.unlisted += item.tokens.read(),
        }
    }
}

/// A line of a list: what `sum` was used for.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Entry {
    pub(crate) name: SharedString,
    pub(crate) detail: SharedString,
    pub(crate) sum: Sum,
    /// What the agent knows the conversation by, of a thread.
    pub(crate) sessions: Vec<SharedString>,
}

/// An hour, a day or more of the chart.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Bar {
    pub(crate) label: SharedString,
    pub(crate) detail: SharedString,
    pub(crate) sum: Sum,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Report {
    pub(crate) period: Period,
    pub(crate) sum: Sum,
    /// The days of the period, those on which something was used, and how
    /// many of these there are in a row up to now and at the most.
    pub(crate) days: u32,
    pub(crate) active: u32,
    pub(crate) streak: u32,
    pub(crate) longest: u32,
    pub(crate) bars: Vec<Bar>,
    /// Every day something was used on, whatever the period, and today.
    pub(crate) calendar: Arc<BTreeMap<NaiveDate, Sum>>,
    pub(crate) today: NaiveDate,
    pub(crate) models: Vec<Entry>,
    pub(crate) projects: Vec<Entry>,
    pub(crate) threads: Vec<Entry>,
    pub(crate) work: Vec<Entry>,
    /// Who used it: agents, their subagents, or neither.
    pub(crate) parts: Vec<Entry>,
    pub(crate) agents: Vec<Entry>,
    /// How often each tool was used.
    pub(crate) tools: Vec<(SharedString, u32)>,
    /// Tokens written a second, and milliseconds until the first, of a call
    /// of the average.
    pub(crate) speed: Option<u32>,
    pub(crate) first: Option<u32>,
}

/// Who made a call.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Part {
    Main,
    Subagent,
    Aside,
}

/// A conversation, in all of its files.
struct Talk {
    agent: Agent,
    title: String,
    /// The project's: a worktree is a part of its repository's.
    folder: String,
    sessions: Vec<String>,
}

/// A call that counts.
struct Item<'a> {
    at: NaiveDateTime,
    agent: Agent,
    model: u16,
    talk: usize,
    part: Part,
    work: Work,
    tokens: Tokens,
    cost: Option<u64>,
    /// What was paid for reading, and what that would be without a cache.
    reading: Option<(u64, u64)>,
    took: u32,
    first: u32,
    tools: &'a [u16],
}

/// What a line of a conversation told of a call.
struct Told {
    at: i64,
    tokens: Tokens,
    cost: Option<u64>,
}

type Pages = BTreeMap<(Agent, String), Page>;

/// The report of each period, in the order of [`Period::ALL`].
pub(super) fn reports(pages: &Pages, names: &Names, prices: &Prices, now: i64) -> Vec<Report> {
    let (talks, items) = items(pages, names, prices);
    let Some(now) = local(now) else {
        return Vec::new();
    };
    let mut calendar: BTreeMap<NaiveDate, Sum> = BTreeMap::new();
    for item in &items {
        calendar.entry(item.at.date()).or_default().add(item);
    }
    let book = Book {
        names,
        prices,
        talks: &talks,
        items: &items,
        calendar: Arc::new(calendar),
        now,
    };
    Period::ALL.map(|period| book.report(period)).into()
}

fn local(at: i64) -> Option<NaiveDateTime> {
    let at = DateTime::from_timestamp_millis(at)?;
    Some(at.with_timezone(&Local).naive_local())
}

/// Every call once, and the conversations they are of.
fn items<'a>(pages: &'a Pages, names: &Names, prices: &Prices) -> (Vec<Talk>, Vec<Item<'a>>) {
    let (talks, talk_of) = talks(pages);
    let mut ordered: Vec<&Page> = pages.values().collect();
    // The first of several copies is the one that counts: of the
    // conversation that began first or, where a copy has the times of its
    // past, ended first. One whose file is gone comes last: what is still
    // there tells more.
    ordered.sort_by_cached_key(|page| {
        let of = pages.get(&page.whole()).unwrap_or(page);
        (page.gone, of.began, of.latest, page.path.clone())
    });

    let mut items = Vec::new();
    let mut counted: HashSet<u64> = HashSet::new();
    // What a conversation used of each model by its own lines, and when, and
    // whether some of these are another's.
    let mut told: HashMap<(usize, u16), Vec<Told>> = HashMap::new();
    let mut shares: HashSet<usize> = HashSet::new();
    for page in &ordered {
        let (agent, is_part) = (page.agent, page.is_part());
        let talk = talk_of[&page.place()];
        let mut marks: HashMap<u32, Marks> = HashMap::new();
        for call in page.calls.iter().filter(|call| !call.aside) {
            *marks.entry(call.turn).or_default() |= call.marks;
        }
        for call in &page.calls {
            if !counted.insert(call.key) {
                shares.insert(talk);
                continue;
            }
            let (Some(at), Some((provider, id))) =
                (local(call.at), names.models.get(usize::from(call.model)))
            else {
                continue;
            };
            let listed = prices.of(provider, id, call.tokens);
            let used = call.tokens.all() > 0;
            let cost = call.cost.or(listed.map(|(cost, _)| cost));
            let cost = cost.or((!used).then(Default::default));
            if agent == Agent::ClaudeCode {
                told.entry((talk, call.model)).or_default().push(Told {
                    at: call.at,
                    tokens: call.tokens,
                    cost: cost.map(|cost| cost.all),
                });
            }
            items.push(Item {
                at,
                agent,
                model: call.model,
                talk,
                part: match (call.aside, is_part) {
                    (true, _) => Part::Aside,
                    (false, true) => Part::Subagent,
                    (false, false) => Part::Main,
                },
                work: if call.aside {
                    Work::Aside
                } else {
                    Work::of(marks[&call.turn])
                },
                tokens: call.tokens,
                cost: cost.map(|cost| cost.all),
                reading: cost.zip(listed).map(|(cost, (_, all))| (cost.read, all)),
                took: call.took,
                first: call.first,
                tools: &call.tools,
            });
        }
    }

    // What a total of a conversation has more than its lines until then was
    // used outside of it, and is of that time as far as no total before had
    // it. It is not told apart where some of the lines are another's, whose
    // totals they may be in.
    for page in &ordered {
        let talk = talk_of[&page.place()];
        if shares.contains(&talk) {
            continue;
        }
        let mut counted: HashMap<u16, (Tokens, u64)> = HashMap::new();
        for total in &page.totals {
            let Some(at) = local(total.at) else {
                continue;
            };
            let known = told.get(&(talk, total.model)).into_iter().flatten();
            let known = known.filter(|call| call.at <= total.at);
            let nothing = (Tokens::default(), Some(0));
            let (tokens, cost) = known.fold(nothing, |(tokens, cost), call| {
                let cost = cost.zip(call.cost).map(|(sum, cost)| sum + cost);
                (tokens.with(call.tokens, |a, b| a + b), cost)
            });
            let tokens = total.tokens.with(tokens, u64::saturating_sub);
            let cost = cost.map(|cost| total.cost.saturating_sub(cost));
            let (tokens_before, cost_before) = counted.entry(total.model).or_default();
            let more = tokens.with(*tokens_before, u64::saturating_sub);
            if more.all() == 0 {
                continue;
            }
            let more_cost = cost.map(|cost| cost.saturating_sub(*cost_before));
            *tokens_before = tokens_before.with(tokens, u64::max);
            *cost_before = (*cost_before).max(cost.unwrap_or_default());
            let (provider, id) = &names.models[usize::from(total.model)];
            let listed = prices.of(provider, id, more);
            items.push(Item {
                at,
                agent: page.agent,
                model: total.model,
                talk,
                part: Part::Aside,
                work: Work::Aside,
                tokens: more,
                cost: more_cost,
                reading: listed.map(|(cost, all)| (cost.read, all)),
                took: 0,
                first: 0,
                tools: &[],
            });
        }
    }
    (talks, items)
}

/// The conversations, and which one each file is of: one that goes on in
/// another file is still the same, and a subagent is of its thread's.
fn talks(pages: &Pages) -> (Vec<Talk>, HashMap<(Agent, String), usize>) {
    let mut whole: Vec<&Page> = pages.values().filter(|page| !page.is_part()).collect();
    whole.sort_by_key(|page| page.began);
    let by_session: HashMap<&str, &Page> = whole
        .iter()
        .map(|page| (page.session.as_str(), *page))
        .collect();

    let mut talks: Vec<Talk> = Vec::new();
    let mut of: HashMap<(Agent, String), usize> = HashMap::new();
    let mut begin = |page: &Page| {
        talks.push(Talk::of(page));
        talks.len() - 1
    };
    let mut firsts: HashMap<(Agent, String), usize> = HashMap::new();
    for page in &whole {
        let mut first = *page;
        for _ in 0..whole.len() {
            let before = first.goes_on_with.as_deref();
            match before.and_then(|before| by_session.get(before)) {
                Some(before) => first = before,
                None => break,
            }
        }
        let at = *firsts.entry(first.place()).or_insert_with(|| begin(page));
        of.insert(page.place(), at);
    }
    for page in pages.values().filter(|page| page.is_part()) {
        // The thread of some has no file any more.
        let at = of.get(&page.whole()).copied();
        let at = at.unwrap_or_else(|| begin(page));
        of.insert(page.place(), at);
    }
    for page in whole {
        talks[of[&page.place()]].goes_on(page);
    }
    (talks, of)
}

impl Talk {
    fn of(page: &Page) -> Self {
        let folder = match page.repository.as_str() {
            "" => &page.folder,
            repository => repository,
        };
        Self {
            agent: page.agent,
            title: page.asked.clone(),
            folder: folder.to_owned(),
            sessions: Vec::new(),
        }
    }

    /// Takes in a file of it: the last of them has the name it has now.
    fn goes_on(&mut self, page: &Page) {
        if !page.title.is_empty() {
            self.title.clone_from(&page.title);
        }
        self.sessions.push(page.session.clone());
    }
}

/// All there is to report on.
struct Book<'a> {
    names: &'a Names,
    prices: &'a Prices,
    talks: &'a [Talk],
    items: &'a [Item<'a>],
    calendar: Arc<BTreeMap<NaiveDate, Sum>>,
    now: NaiveDateTime,
}

impl Book<'_> {
    fn report(&self, period: Period) -> Report {
        let today = self.now.date();
        let first = self.calendar.keys().next().copied().unwrap_or(today);
        let since = |days: u64| today.checked_sub_days(Days::new(days - 1)).unwrap_or(first);
        let from = period.days().map_or(first, since);
        let items = || self.items.iter().filter(|item| item.at.date() >= from);

        let mut sum = Sum::default();
        let mut models: HashMap<&str, (Sum, Vec<&str>)> = HashMap::new();
        let mut projects: HashMap<&str, Sum> = HashMap::new();
        let mut threads: HashMap<usize, Sum> = HashMap::new();
        let mut work: HashMap<Work, Sum> = HashMap::new();
        let mut parts: HashMap<Part, Sum> = HashMap::new();
        let mut agents: HashMap<Agent, Sum> = HashMap::new();
        let mut tools: HashMap<String, u32> = HashMap::new();
        let (mut speeds, mut firsts) = ((0.0, 0), (0.0, 0));
        for item in items() {
            sum.add(item);
            let (provider, id) = &self.names.models[usize::from(item.model)];
            let (of_model, providers) = models.entry(id).or_default();
            of_model.add(item);
            if !providers.contains(&provider.as_str()) {
                providers.push(provider);
            }
            let talk = &self.talks[item.talk];
            projects.entry(&talk.folder).or_default().add(item);
            threads.entry(item.talk).or_default().add(item);
            work.entry(item.work).or_default().add(item);
            parts.entry(item.part).or_default().add(item);
            agents.entry(item.agent).or_default().add(item);
            for &tool in item.tools {
                // The agents write the same names with other capitals.
                let name = self.names.tools.get(usize::from(tool));
                let name = name.map(|name| name.to_lowercase()).unwrap_or_default();
                *tools.entry(name).or_default() += 1;
            }
            if item.took > 0 {
                let speed = item.tokens.output as f64 * 1e3 / f64::from(item.took);
                speeds = (speeds.0 + speed, speeds.1 + 1);
            }
            if item.first > 0 {
                firsts = (firsts.0 + f64::from(item.first), firsts.1 + 1);
            }
        }
        let average =
            |(sum, count): (f64, u32)| (count > 0).then(|| (sum / f64::from(count)) as u32);

        let days = today.signed_duration_since(from).num_days() + 1;
        let active = self.calendar.range(from..=today).map(|(day, _)| *day);
        let (streak, longest) = streaks(active.clone(), today);
        let mut tools: Vec<_> = tools
            .into_iter()
            .map(|(name, count)| (name.into(), count))
            .collect();
        tools.sort_by(|a: &(SharedString, u32), b| (b.1, a.0.as_str()).cmp(&(a.1, b.0.as_str())));
        Report {
            period,
            sum,
            days: days as u32,
            active: active.count() as u32,
            streak,
            longest,
            bars: self.bars(period, from),
            calendar: self.calendar.clone(),
            today,
            models: listed(models.into_iter().map(|(id, (sum, providers))| {
                let providers: Vec<_> = providers.into_iter().map(written).collect();
                entry(self.prices.name(id), providers.join(", "), sum)
            })),
            projects: listed(projects.into_iter().map(|(folder, sum)| {
                let name = format::file_name(folder);
                let name = if name.is_empty() { "No folder" } else { &name };
                entry(name, format::path(folder), sum)
            })),
            threads: listed(threads.into_iter().map(|(at, sum)| {
                let talk = &self.talks[at];
                let title = match talk.title.as_str() {
                    "" => "Untitled",
                    title => title,
                };
                let project = format::file_name(&talk.folder);
                let sessions = talk.sessions.iter().cloned().map(Into::into);
                Entry {
                    sessions: sessions.collect(),
                    ..entry(
                        title,
                        format!("{project} \u{b7} {}", talk.agent.label()),
                        sum,
                    )
                }
            })),
            work: listed(
                work.into_iter()
                    .map(|(work, sum)| entry(work.label(), work.explained(), sum)),
            ),
            parts: listed(parts.into_iter().map(|(part, sum)| {
                let (name, detail) = match part {
                    Part::Main => ("Threads", "What you talk with"),
                    Part::Subagent => ("Subagents", "What your threads handed work to"),
                    Part::Aside => (Work::Aside.label(), Work::Aside.explained()),
                };
                entry(name, detail, sum)
            })),
            agents: listed(
                agents
                    .into_iter()
                    .map(|(agent, sum)| entry(agent.label(), "", sum)),
            ),
            tools,
            speed: average(speeds),
            first: average(firsts),
        }
    }

    /// The hours of a day, else the days since `from`, or the weeks or months
    /// where there are too many of them.
    fn bars(&self, period: Period, from: NaiveDate) -> Vec<Bar> {
        let today = self.now.date();
        if period == Period::Day {
            let mut hours = [Sum::default(); 24];
            for item in self.items.iter().filter(|item| item.at.date() == today) {
                hours[item.at.hour() as usize].add(item);
            }
            let bar = |(hour, sum)| Bar {
                label: format!("{hour:02}").into(),
                detail: format!("{hour:02}:00 to {:02}:00", (hour + 1) % 24).into(),
                sum,
            };
            return (0..24).zip(hours).map(bar).collect();
        }
        let days = today.signed_duration_since(from).num_days().unsigned_abs() + 1;
        let (from, step): (NaiveDate, fn(NaiveDate) -> Option<NaiveDate>) = if days <= MOST_BARS {
            (from, |day| day.succ_opt())
        } else if days.div_ceil(7) <= MOST_BARS {
            let monday = from.weekday().num_days_from_monday();
            let monday = from.checked_sub_days(Days::new(monday.into()));
            (monday.unwrap_or(from), |day| {
                day.checked_add_days(Days::new(7))
            })
        } else {
            (from.with_day(1).unwrap_or(from), |day| {
                day.checked_add_months(chrono::Months::new(1))
            })
        };
        let mut bars = Vec::new();
        let mut day = from;
        while day <= today
            && let Some(next) = step(day)
        {
            let mut sum = Sum::default();
            for (_, of) in self.calendar.range(day..next) {
                sum = sum.and(of);
            }
            let long = next.signed_duration_since(day).num_days();
            let (label, detail) = match long {
                1 => (day.format("%-d %b"), day.format("%A, %-d %B %Y")),
                7 => (day.format("%-d %b"), day.format("Week of %-d %B %Y")),
                _ => (day.format("%b %y"), day.format("%B %Y")),
            };
            bars.push(Bar {
                label: label.to_string().into(),
                detail: detail.to_string().into(),
                sum,
            });
            day = next;
        }
        bars
    }
}

impl Sum {
    fn and(self, other: &Self) -> Self {
        Self {
            calls: self.calls + other.calls,
            tokens: self.tokens.with(other.tokens, |a, b| a + b),
            cost: self.cost + other.cost,
            unpriced: self.unpriced + other.unpriced,
            read: self.read + other.read,
            uncached: self.uncached + other.uncached,
            unlisted: self.unlisted + other.unlisted,
        }
    }
}

fn entry(name: &str, detail: impl Into<SharedString>, sum: Sum) -> Entry {
    Entry {
        name: name.to_owned().into(),
        detail: detail.into(),
        sum,
        sessions: Vec::new(),
    }
}

/// What costs the most first.
fn listed(entries: impl Iterator<Item = Entry>) -> Vec<Entry> {
    let mut entries: Vec<Entry> = entries.collect();
    entries.sort_by(|a, b| {
        let by = |of: &Entry| (of.sum.cost, of.sum.tokens.all());
        by(b).cmp(&by(a)).then_with(|| a.name.cmp(&b.name))
    });
    entries
}

/// How many of the days are in a row up to `today` or the day before it,
/// which may still go on, and at the most.
fn streaks(days: impl Iterator<Item = NaiveDate>, today: NaiveDate) -> (u32, u32) {
    let (mut run, mut longest) = (0, 0);
    let mut last: Option<NaiveDate> = None;
    for day in days {
        let follows = last.and_then(|last| last.succ_opt()) == Some(day);
        run = if follows { run + 1 } else { 1 };
        longest = longest.max(run);
        last = Some(day);
    }
    let goes_on = last.is_some_and(|last| last == today || last.succ_opt() == Some(today));
    (if goes_on { run } else { 0 }, longest)
}

/// The name of a provider as it is written.
fn written(provider: &str) -> SharedString {
    crate::omp::offers::written(provider)
}
