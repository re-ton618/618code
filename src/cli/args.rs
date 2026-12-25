//! What is typed after `618code`.

use std::ffi::OsString;
use std::time::Duration;

use super::Trouble;
use crate::model::settings::Sending;

pub(super) const JSON: &str = "--json";
const ALL: &str = "--all";
const STEER: &str = "--steer";
const QUEUE: &str = "--queue";
const TIMEOUT: &str = "--timeout";

pub(super) const HELP: &str = "\
Asks the 618code that runs about its threads, and writes to them.

Usage: 618code                          Start the app, or show it if it runs
       618code list [--all]             List the threads; --all: the archived too
       618code status [THREAD]          How the app is, or a thread
       618code send THREAD [TEXT]       Send a message; without TEXT, or with -,
                                        what is piped in
       618code wait THREAD              Wait until it and its subagents are done,
                                        or it needs you
       618code open [THREAD]            Show the app, or a thread in it
       618code pair                     Print a code that pairs a phone, once
                                        and within ten minutes

THREAD is a number from the list, or how a title begins.

Options:
  --json               Print JSON, errors too
  --steer, --queue     send: into the turn that runs, or after it. Without
                       either, as Settings has it
  --timeout SECONDS    wait: this long at the most
  -h, --help           Print this
  --                   What follows is no option

Only you allow, deny and answer, in the app: a message to a thread that waits
for that is refused. So is one that begins with a / command, but for skills.
An agent that uses this cannot write to its own thread, nor to one that may do
more without asking, nor bring the app in front, nor pair a phone. What it
writes says that it is an agent's.

Exit codes:
  0  Done. wait: the thread finished, or is at rest
  1  Refused, or something went wrong
  2  Not understood
  3  618code is not running, or closed
  4  618code does not answer
  5  No thread is called so, or several are
  6  The thread needs you
  7  Its turn failed
  8  Its turn was stopped
  9  wait: the time is up
";

/// The command, and how it is to be answered.
#[derive(Debug, PartialEq)]
pub(super) struct Asks {
    pub(super) command: Command,
    pub(super) json: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Command {
    Help,
    List {
        all: bool,
    },
    Status {
        thread: Option<String>,
    },
    Send {
        thread: String,
        /// None for what is piped in.
        text: Option<String>,
        way: Option<Sending>,
    },
    Wait {
        thread: String,
        limit: Option<Duration>,
    },
    Open {
        thread: Option<String>,
    },
    Pair,
}

/// Whether the process was started for a command, and not to be the app. A
/// word is one, though it be a slip: no window is to open for that. So is an
/// option of a command's. A path, an address or another option is what a
/// desktop, NSH or a Mac passes.
pub(super) fn is_command(args: &[OsString]) -> bool {
    let Some(first) = args.first().and_then(|first| first.to_str()) else {
        return false;
    };
    let is_word = !first.is_empty() && first.bytes().all(|byte| byte.is_ascii_alphabetic());
    is_word || [JSON, ALL, STEER, QUEUE, TIMEOUT, "-h", "--help"].contains(&first)
}

pub(super) fn read(args: Vec<OsString>) -> Result<Asks, Trouble> {
    let mut words = Vec::new();
    let (mut json, mut help, mut all) = (false, false, false);
    let (mut way, mut limit) = (None, None);
    let mut args = args.into_iter().map(|arg| {
        let unread = |_| Trouble::usage("What is typed is not all text.");
        arg.into_string().map_err(unread)
    });
    while let Some(arg) = args.next().transpose()? {
        match arg.as_str() {
            "--" => {
                words.extend(args.by_ref().collect::<Result<Vec<_>, _>>()?);
            }
            JSON => json = true,
            "-h" | "--help" => help = true,
            ALL => all = true,
            STEER | QUEUE => {
                let chosen = if arg == STEER {
                    Sending::Steer
                } else {
                    Sending::Queue
                };
                if way.replace(chosen).is_some_and(|before| before != chosen) {
                    return Err(Trouble::usage("It is --steer or --queue, not both."));
                }
            }
            TIMEOUT => limit = Some(seconds(args.next().transpose()?)?),
            // That alone is what is piped in.
            option if option.starts_with('-') && option != "-" => {
                return Err(Trouble::usage(format!("There is no option {option}.")));
            }
            _ => words.push(arg),
        }
    }
    let mut words = words.into_iter();
    let name = words.next().unwrap_or_default();
    let thread = words.next();
    let text = words.next();
    if help || name == "help" {
        let command = Command::Help;
        return Ok(Asks { command, json });
    }
    let named = |thread: Option<String>| {
        let error = format!("Which thread? 618code {name} THREAD");
        thread.ok_or_else(|| Trouble::usage(error))
    };
    // What was typed for another command is told, not passed over.
    let no_option = |given: bool, option: &str| {
        let error = format!("618code {name} takes no {option}.");
        if given {
            Err(Trouble::usage(error))
        } else {
            Ok(())
        }
    };
    no_option(all && name != "list", ALL)?;
    no_option(way.is_some() && name != "send", "--steer or --queue")?;
    no_option(limit.is_some() && name != "wait", TIMEOUT)?;
    let more = match name.as_str() {
        "list" | "pair" => thread.is_some(),
        "send" => words.next().is_some(),
        _ => text.is_some(),
    };
    let command = match name.as_str() {
        "list" => Command::List { all },
        "status" => Command::Status { thread },
        "send" => Command::Send {
            thread: named(thread)?,
            text: text.filter(|text| text != "-"),
            way,
        },
        "wait" => Command::Wait {
            thread: named(thread)?,
            limit,
        },
        "open" => Command::Open { thread },
        "pair" => Command::Pair,
        "" => return Err(Trouble::usage("There is no command.")),
        _ => return Err(Trouble::usage(format!("There is no command {name}."))),
    };
    if more {
        let error =
            format!("That is too much for 618code {name}. Put quotes around a title or a text.");
        return Err(Trouble::usage(error));
    }
    Ok(Asks { command, json })
}

fn seconds(typed: Option<String>) -> Result<Duration, Trouble> {
    let seconds = typed.and_then(|typed| typed.parse().ok());
    let limit = seconds.and_then(|seconds| Duration::try_from_secs_f64(seconds).ok());
    limit.ok_or_else(|| Trouble::usage("--timeout takes a number of seconds."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    fn command(args: &[&str]) -> Command {
        read(typed(args)).unwrap().command
    }

    #[test]
    fn what_a_desktop_or_nsh_passes_starts_the_app_and_a_word_does_not() {
        for app in [
            &[][..],
            &["/home/me/harbor"],
            &["file:///home/me/harbor"],
            &["618code://thread/5"],
            &["./list"],
            &["--dev-server", "ws://127.0.0.1:8790/ws"],
            &["--split", "0"],
            &["--fps"],
            &["-psn_0_12345"],
            &["{\"protocol\":1}"],
            &[""],
        ] {
            assert!(!is_command(&typed(app)), "{app:?}");
        }
        for asked in [
            &["list"][..],
            &["lsit"],
            &["--json", "list"],
            &["--all", "list"],
            &["--timeout", "5", "wait", "1"],
            &["--steer", "send", "5", "Go"],
            &["--queue", "send", "5", "Go"],
            &["--help"],
        ] {
            assert!(is_command(&typed(asked)), "{asked:?}");
        }
    }

    #[test]
    fn options_stand_anywhere_and_a_text_may_begin_like_one() {
        let send = |text: Option<&str>, way| Command::Send {
            thread: "Fix login".to_owned(),
            text: text.map(str::to_owned),
            way,
        };
        let steer = Some(Sending::Steer);
        let asks = read(typed(&["--json", "send", "--steer", "Fix login", "Go"])).unwrap();
        assert!(asks.json);
        assert_eq!(asks.command, send(Some("Go"), steer));
        assert_eq!(command(&["send", "Fix login"]), send(None, None));
        assert_eq!(command(&["send", "Fix login", "-"]), send(None, None));
        let dashed = command(&["send", "--steer", "Fix login", "--", "--json"]);
        assert_eq!(dashed, send(Some("--json"), steer));
        let wait = Command::Wait {
            thread: "5".to_owned(),
            limit: Some(Duration::from_millis(1_500)),
        };
        assert_eq!(command(&["wait", "5", "--timeout", "1.5"]), wait);
        assert_eq!(command(&["send", "--help"]), Command::Help);
    }

    #[test]
    fn what_is_not_understood_is_refused_and_not_passed_over() {
        for wrong in [
            &["lsit"][..],
            &["list", "harbor"],
            &["pair", "5"],
            &["send"],
            &["send", "5", "Fix", "it"],
            &["send", "5", "Go", "--steer", "--queue"],
            &["wait", "5", "--timeout", "-1"],
            &["wait", "5", "--timeout"],
            &["wait"],
            &["status", "5", "--queue"],
            &["open", "--all"],
            &["--json"],
            &["list", "--jsno"],
        ] {
            assert!(read(typed(wrong)).is_err(), "{wrong:?}");
        }
    }
}
