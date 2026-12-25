//! What the command prints: for people, or as JSON of the names in
//! [`crate::instance::said`].
//!
//! Titles and what an agent says may have anything in them: what would work
//! the terminal is taken out ([`shown`]).

use std::io::{self, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use unicode_width::UnicodeWidthStr;

use super::args::HELP;
use super::{Code, Ended, Trouble};
use crate::format;
use crate::instance::said::{Line, List, One, Outcome, Pairing, Sent, State, Went, Whole};

/// What came of a command.
pub(super) enum Told {
    Help,
    List(List),
    App(Whole),
    One(One),
    Sent(Sent),
    Waited(Ended, One),
    Opened(Option<Line>),
    Pairing(Pairing),
}

impl Told {
    pub(super) fn code(&self) -> Code {
        match self {
            // The turn that it began is over already: no agent took it.
            Self::Sent(sent) if has_failed(sent) => Code::Failed,
            Self::Waited(ended, _) => ended.code(),
            _ => Code::Done,
        }
    }
}

fn has_failed(sent: &Sent) -> bool {
    sent.went == Went::Now && sent.thread.outcome == Some(Outcome::Failed)
}

pub(super) fn told(told: &Told, json: bool) {
    let text = if json { as_json(told) } else { as_text(told) };
    // Who reads it may have had enough.
    let _ = writeln!(io::stdout(), "{}", text.trim_end());
}

pub(super) fn trouble(trouble: &Trouble, json: bool) {
    if json {
        let _ = writeln!(io::stdout(), "{}", line(trouble));
        return;
    }
    let hint = match trouble.code {
        Code::Usage => "\n618code --help tells more.",
        _ => "",
    };
    let error = lines(&trouble.error);
    let _ = writeln!(io::stderr(), "{error}{hint}");
}

/// As JSON, in one line.
fn line(what: &impl Serialize) -> String {
    serde_json::to_string(what).unwrap_or_default()
}

fn as_json(told: &Told) -> String {
    #[derive(Serialize)]
    struct Waited<'a> {
        ended: Ended,
        #[serde(flatten)]
        one: &'a One,
    }
    #[derive(Serialize)]
    struct Opened<'a> {
        thread: Option<&'a Line>,
    }
    match told {
        Told::Help => HELP.to_owned(),
        Told::List(list) => line(list),
        Told::App(app) => line(app),
        Told::One(one) => line(one),
        Told::Sent(sent) => line(sent),
        Told::Waited(ended, one) => line(&Waited { ended: *ended, one }),
        Told::Opened(thread) => line(&Opened {
            thread: thread.as_ref(),
        }),
        Told::Pairing(pairing) => line(pairing),
    }
}

fn as_text(told: &Told) -> String {
    match told {
        Told::Help => HELP.to_owned(),
        Told::List(list) => table(&list.threads),
        Told::App(app) => whole(app),
        Told::One(one) => details(one),
        Told::Sent(sent) => receipt(sent),
        Told::Waited(ended, one) => waited(*ended, &one.thread),
        Told::Opened(None) => "618code is in front.".to_owned(),
        Told::Opened(Some(thread)) => format!("{} is in front.", name(thread)),
        // Alone, so that a script has it as it is.
        Told::Pairing(pairing) => shown(&pairing.code),
    }
}

/// `text` in one line, without what a terminal would take for itself.
fn shown(text: &str) -> String {
    let words = text.split(|letter: char| letter.is_control() || letter == ' ');
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// The same with its lines.
fn lines(text: &str) -> String {
    let is_safe = |letter: &char| !letter.is_control() || matches!(letter, '\n' | '\t');
    text.chars().filter(is_safe).collect()
}

fn name(thread: &Line) -> String {
    format!("{}, \u{201c}{}\u{201d},", thread.id, shown(&thread.title))
}

fn state(thread: &Line) -> &'static str {
    match (thread.state, thread.outcome) {
        (State::Running, _) => "Running",
        (State::Waiting, _) => "Waiting",
        (State::Subagents, _) => "Subagents work",
        (State::NeedsApproval, _) => "Needs approval",
        (State::NeedsAnswer, _) => "Needs an answer",
        (State::Idle, Some(Outcome::Finished)) => "Finished",
        (State::Idle, Some(Outcome::Failed)) => "Failed",
        (State::Idle, Some(Outcome::Stopped)) => "Stopped",
        (State::Idle, None) => "Idle",
    }
}

/// Where the user put it, if it is out of the way.
fn kept(thread: &Line) -> String {
    let until = |until: i64| format::moment(until * 1_000, now() * 1_000);
    match thread.snoozed_until {
        _ if thread.archived => ", archived".to_owned(),
        _ if thread.settled => ", settled".to_owned(),
        Some(time) => format!(", snoozed until {}", until(time)),
        None => String::new(),
    }
}

/// The system's clock, in seconds.
fn now() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| now.as_secs() as i64)
}

/// How long it works, or roughly how long ago it last changed.
fn time(thread: &Line) -> String {
    let time = (now() - thread.since) * 1_000;
    match thread.state {
        State::Running | State::Subagents => format::elapsed(time),
        _ => format::ago(time),
    }
    .to_string()
}

/// What it does, where its state does not say that already.
fn doing(thread: &Line) -> String {
    match (thread.state, thread.outcome) {
        (State::Idle, Some(Outcome::Failed)) => shown(&thread.doing),
        (State::Idle | State::Subagents, _) => String::new(),
        _ => shown(&thread.doing),
    }
}

fn table(threads: &[Line]) -> String {
    if threads.is_empty() {
        return "No threads.".to_owned();
    }
    let rows: Vec<[String; 6]> = threads
        .iter()
        .map(|thread| {
            [
                thread.id.to_string(),
                format!("{}{}", state(thread), kept(thread)),
                shown(&thread.title),
                shown(&thread.project),
                time(thread),
                doing(thread),
            ]
        })
        .collect();
    let mut table = String::new();
    for row in &rows {
        for (at, cell) in row.iter().enumerate() {
            let widest = rows.iter().map(|row| row[at].width()).max();
            let left = widest.unwrap_or_default() - cell.width();
            // Numbers stand at the right.
            if at == 0 {
                table.push_str(&" ".repeat(left));
            }
            table.push_str(cell);
            if at > 0 && at < row.len() - 1 {
                table.push_str(&" ".repeat(left));
            }
            table.push_str("  ");
        }
        table.truncate(table.trim_end().len());
        table.push('\n');
    }
    table
}

fn whole(app: &Whole) -> String {
    let threads = match app.threads {
        1 => "1 thread".to_owned(),
        count => format!("{count} threads"),
    };
    let window = if app.window { "" } else { ", without a window" };
    format!(
        "618code runs{window}: {threads}, {} at work, {} waiting for you.",
        app.running, app.needs_user
    )
}

fn details(One { thread, said }: &One) -> String {
    let mut told = format!("{}  {}\n", thread.id, shown(&thread.title));
    let mut row = |name: &str, says: String| {
        if !says.is_empty() {
            told.push_str(&format!("{name:<10} {says}\n"));
        }
    };
    let doing = match doing(thread) {
        doing if doing.is_empty() => doing,
        doing => format!(": {doing}"),
    };
    let unread = if thread.unread { ", not looked at" } else { "" };
    let kept = kept(thread);
    let muted = if thread.muted { ", muted" } else { "" };
    let since = match thread.state {
        State::Running | State::Subagents => format!(" for {}", time(thread)),
        _ => match time(thread) {
            now if now == "now" => " just now".to_owned(),
            ago => format!(" {ago} ago"),
        },
    };
    let state = state(thread);
    row(
        "State",
        format!("{state}{since}{unread}{kept}{muted}{doing}"),
    );
    if thread.queued > 0 {
        row("Queued", messages(thread.queued));
    }
    if thread.subagents > 0 {
        row("Subagents", format!("{} at work", thread.subagents));
    }
    row(
        "Agent",
        format!(
            "{}, {}, {}, {}",
            shown(thread.profile.as_deref().unwrap_or(thread.agent.name())),
            shown(&thread.model),
            thread.effort.label(),
            thread.permission.label()
        ),
    );
    row("Folder", shown(&thread.folder));
    if let Some(said) = said {
        told.push_str(&format!("\n{}\n", lines(said)));
    }
    told
}

fn messages(count: usize) -> String {
    match count {
        1 => "1 message".to_owned(),
        count => format!("{count} messages"),
    }
}

fn receipt(sent: &Sent) -> String {
    let Sent { went, thread } = sent;
    let name = name(thread);
    if has_failed(sent) {
        return format!("Sent to {name} which failed: {}", shown(&thread.doing));
    }
    match went {
        Went::Now => format!("Sent to {name} which works on it."),
        Went::Steer => format!("Sent to {name} into the turn that runs."),
        Went::Queue if thread.state == State::Running => {
            format!("Queued for {name} after the turn that runs.")
        }
        Went::Queue => format!("Queued for {name} and goes out once the thread is ready."),
        Went::AtLimit => format!(
            "Queued for {name} which is at its spending limit. It waits until that is raised."
        ),
    }
}

fn waited(ended: Ended, thread: &Line) -> String {
    let name = name(thread);
    let doing = shown(&thread.doing);
    let mut told = match ended {
        Ended::Finished => format!("{name} finished."),
        Ended::Failed => format!("{name} failed: {doing}"),
        Ended::Stopped => format!("{name} was stopped."),
        Ended::AtRest => format!("{name} is at rest."),
        Ended::NeedsUser => format!("{name} needs you: {doing}"),
        Ended::TimeLimit => format!("{name} is not done yet: {doing}"),
    };
    // They may have the agent begin again.
    if thread.subagents > 0 && thread.state == State::Idle {
        let count = thread.subagents;
        told.push_str(&format!(" Subagents still at work: {count}."));
    }
    told
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::outside::{self, Time};
    use crate::testing::world;

    #[test]
    fn a_list_has_what_a_thread_says_in_one_line_and_nothing_that_works_the_terminal() {
        let mut model = world();
        let thread = model.threads.values_mut().next().unwrap();
        thread.title = "\u{1b}[2JFix\nlogin".into();
        let list = outside::list(&model, Time { epoch: 0, now: 0 }, false);
        let text = table(&list);
        assert_eq!(text.lines().count(), list.len());
        assert!(text.contains("  [2JFix login  "), "{text}");
        assert!(!text.contains('\u{1b}'));
    }
}
