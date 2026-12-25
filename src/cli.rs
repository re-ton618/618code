//! The `618code` command: `618code list` and the like, typed in a shell or a
//! script. It is the app's own binary, which asks the app that runs on the
//! same data folder over its socket ([`crate::instance`]), prints what that
//! tells and ends. It draws nothing, starts no app and needs no display.
//!
//! What may be done is for the app to decide ([`crate::model::outside`]): here
//! is only how it is asked for and told. [`args::HELP`] has all of it, and the
//! exit codes, on which scripts hang as they do on the names of `--json`.
//!
//! # Where the binary starts
//!
//! `cargo run` starts it in `main`. `nsh dev` and `nsh package` write a `main`
//! of their own, which first of all asks this crate for its components: that is
//! the one place where it can be told from a start of the app before a window,
//! a logger or GTK is there ([`run_if_asked`]). What a desktop passes to the
//! app is a path, an address or an option, and goes on to it
//! ([`args::is_command`]).

mod args;
mod print;

use std::ffi::OsString;
use std::io::{self, IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;

use self::args::{Asks, Command};
use self::print::Told;
use crate::app::APP_ID;
use crate::instance::client::{self, Failed};
use crate::instance::said::{List, One, Outcome, Pairing, Request, Sent, State, Whole, Why};

/// The longest text that is read to be sent, in bytes. The app takes a line of
/// a megabyte, in which some letters are longer.
const LONGEST: u64 = 1024 * 1024;

/// How long a code may take to be there.
const CODE_TAKES: Duration = Duration::from_secs(30);

/// What the command ends with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Code {
    Done = 0,
    /// The app refused, or something else went wrong.
    Refused = 1,
    /// It was not understood.
    Usage = 2,
    /// No app runs, or it closed.
    NotRunning = 3,
    /// The app does not answer.
    NoAnswer = 4,
    /// No thread is called so, or several are.
    NoThread = 5,
    NeedsUser = 6,
    Failed = 7,
    Stopped = 8,
    TimeLimit = 9,
}

/// Why nothing came of a command.
#[derive(Debug, Serialize)]
pub(crate) struct Trouble {
    #[serde(skip)]
    code: Code,
    /// In a word, for scripts.
    why: Box<str>,
    error: String,
}

impl Trouble {
    fn new(code: Code, why: &str, error: impl Into<String>) -> Self {
        Self {
            code,
            why: why.into(),
            error: error.into(),
        }
    }

    fn usage(error: impl Into<String>) -> Self {
        Self::new(Code::Usage, "usage", error)
    }
}

impl From<Failed> for Trouble {
    fn from(failed: Failed) -> Self {
        match failed {
            Failed::NotRunning => {
                Self::new(Code::NotRunning, "not-running", "618code is not running.")
            }
            Failed::Ended => Self::new(Code::NotRunning, "closed", "618code closed."),
            Failed::Hangs => Self::new(
                Code::NoAnswer,
                "no-answer",
                "618code runs, but does not answer.",
            ),
            Failed::Refused(refusal) => {
                let code = match refusal.why {
                    Why::NoThread | Why::SeveralThreads => Code::NoThread,
                    Why::NeedsUser => Code::NeedsUser,
                    _ => Code::Refused,
                };
                let why = serde_json::to_value(refusal.why).unwrap_or_default();
                Self::new(code, why.as_str().unwrap_or_default(), refusal.error)
            }
            Failed::Other(error) => {
                let error = format!("618code cannot be asked: {error}");
                Self::new(Code::Refused, "failed", error)
            }
        }
    }
}

/// How a wait ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Ended {
    Finished,
    Failed,
    Stopped,
    /// It is at rest, and the app does not know how its last turn ended.
    AtRest,
    NeedsUser,
    TimeLimit,
}

impl Ended {
    /// How the thread is, for who waits for it.
    fn of(one: &One) -> Self {
        match (one.thread.state, one.thread.outcome) {
            (State::Idle, Some(Outcome::Finished)) => Self::Finished,
            (State::Idle, Some(Outcome::Failed)) => Self::Failed,
            (State::Idle, Some(Outcome::Stopped)) => Self::Stopped,
            (State::Idle, None) => Self::AtRest,
            (State::NeedsApproval | State::NeedsAnswer, _) => Self::NeedsUser,
            (State::Running | State::Waiting | State::Subagents, _) => Self::TimeLimit,
        }
    }

    const fn code(self) -> Code {
        match self {
            Self::Finished | Self::AtRest => Code::Done,
            Self::Failed => Code::Failed,
            Self::Stopped => Code::Stopped,
            Self::NeedsUser => Code::NeedsUser,
            Self::TimeLimit => Code::TimeLimit,
        }
    }
}

/// Carries out the command this process was started with and ends it; does
/// nothing where it was started to be the app.
pub(crate) fn run_if_asked() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args::is_command(&args) {
        std::process::exit(run(args) as i32);
    }
}

fn run(args: Vec<OsString>) -> Code {
    // An error too is told as it is asked for.
    let mut options = args.iter().take_while(|arg| *arg != "--");
    let json = options.any(|arg| arg == args::JSON);
    let done = args::read(args).and_then(|Asks { command, json }| {
        let told = carry_out(command)?;
        Ok((told, json))
    });
    match done {
        Ok((told, json)) => {
            print::told(&told, json);
            told.code()
        }
        Err(trouble) => {
            print::trouble(&trouble, json);
            trouble.code
        }
    }
}

fn carry_out(command: Command) -> Result<Told, Trouble> {
    if matches!(command, Command::Help) {
        return Ok(Told::Help);
    }
    let nowhere = || Failed::Other(io::Error::other("there is no folder for its data"));
    let data = &data_folder().ok_or_else(nowhere)?;
    Ok(match command {
        Command::Help => Told::Help,
        Command::List { all } => Told::List(client::ask::<List>(data, &Request::List { all })?),
        Command::Status { thread: None } => Told::App(client::ask::<Whole>(
            data,
            &Request::Status { thread: None },
        )?),
        Command::Status { thread } => Told::One(client::ask(data, &Request::Status { thread })?),
        Command::Open { thread } => {
            let opened = client::ask::<Option<One>>(data, &Request::Open { thread })?;
            Told::Opened(opened.map(|one| one.thread))
        }
        Command::Send { thread, text, way } => {
            let text = text.map_or_else(read_input, Ok)?;
            if text.trim().is_empty() {
                return Err(Trouble::usage("There is nothing to send."));
            }
            let request = Request::Send { thread, text, way };
            let sent = client::ask::<Sent>(data, &request).map_err(|failed| match failed {
                Failed::Hangs => {
                    let error = "618code does not answer. Look in the thread before you send it \
                                 again: it may have gone.";
                    Trouble::new(Code::NoAnswer, "no-answer", error)
                }
                failed => failed.into(),
            });
            Told::Sent(sent?)
        }
        Command::Wait { thread, limit } => wait(data, thread, limit)?,
        Command::Pair => {
            // The way out of the network is looked for first. The app gives up
            // before this does.
            let until = Instant::now() + CODE_TAKES;
            let hangs = || Trouble::from(Failed::Hangs);
            let paired = client::wait::<Pairing>(data, &Request::Pair, Some(until))?;
            Told::Pairing(paired.ok_or_else(hangs)?)
        }
    })
}

/// Waits for the thread, `limit` at the most.
fn wait(data: &Path, thread: String, limit: Option<Duration>) -> Result<Told, Trouble> {
    // One that is longer than the clock goes is none.
    let until = limit.and_then(|limit| Instant::now().checked_add(limit));
    let status = |thread| {
        let thread = Some(thread);
        client::ask::<One>(data, &Request::Status { thread })
    };
    let mut one = status(thread)?;
    // Its title may be another by the end.
    let id = one.thread.id;
    if Ended::of(&one) == Ended::TimeLimit {
        let closed = |failed| match failed {
            Failed::Ended | Failed::NotRunning => {
                let error = format!("618code closed before thread {id} was done.");
                Trouble::new(Code::NotRunning, "closed", error)
            }
            failed => failed.into(),
        };
        let waited = client::wait(data, &Request::Wait { thread: id }, until);
        one = match waited.map_err(closed)? {
            Some(one) => one,
            None => status(id.to_string()).map_err(closed)?,
        };
    }
    Ok(Told::Waited(Ended::of(&one), one))
}

/// What is to be sent, from what another program prints.
fn read_input() -> Result<String, Trouble> {
    let input = io::stdin();
    if input.is_terminal() {
        let error = "There is nothing to send: give the text, or pipe it in.";
        return Err(Trouble::usage(error));
    }
    let mut text = String::new();
    let read = input.lock().take(LONGEST).read_to_string(&mut text);
    let read = read.map_err(|error| Trouble::usage(format!("The text cannot be read: {error}")))?;
    if read as u64 == LONGEST {
        return Err(Trouble::usage("That is longer than a message can be."));
    }
    text.truncate(text.trim_end().len());
    Ok(text)
}

/// Where the app keeps its data, as NSH has it: nothing of that runs here.
fn data_folder() -> Option<PathBuf> {
    let set = |name| std::env::var_os(name).filter(|of| !of.is_empty());
    let in_home = |folder| Some(PathBuf::from(set("HOME")?).join(folder));
    let all = if cfg!(target_os = "macos") {
        in_home("Library/Application Support")
    } else if cfg!(windows) {
        set("APPDATA").map(PathBuf::from)
    } else {
        let set = set("XDG_DATA_HOME").map(PathBuf::from);
        set.or_else(|| in_home(".local/share"))
    };
    Some(all?.join(APP_ID))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_asks_in_the_folder_nsh_gives_the_app() {
        let of_nsh = nsh_engine::support_dir().map(|all| all.join(APP_ID));
        assert_eq!(data_folder(), of_nsh);
    }
}
