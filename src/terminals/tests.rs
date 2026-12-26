//! Real shells. They are `sh`, which reads no file of the user's.

use std::time::{Duration, Instant};

use super::*;
#[cfg(target_os = "linux")]
use crate::testing::Folder;

const SIZE: (u16, u16) = (80, 24);

fn start() -> (Started, Arc<Output>) {
    let output = Output::new(|| {});
    let mut command = CommandBuilder::new("/bin/sh");
    command.cwd(std::env::temp_dir());
    let size = TerminalSize::new(SIZE.0, SIZE.1);
    let shell = (command, "sh".to_owned());
    let started = Started::new(shell, size, output.clone()).unwrap();
    (started, output)
}

fn until(what: &str, mut is: impl FnMut() -> bool) {
    let began = Instant::now();
    while !is() {
        assert!(began.elapsed() < Duration::from_secs(20), "{what}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn types(shell: &Started, line: &str) {
    shell.write(format!("{line}\n").into_bytes());
}

/// The one of the shell's session that sleeps for `seconds`.
fn sleeper(shell: &Started, seconds: &str) -> Option<u32> {
    let all = sessions::all(shell.process.unwrap());
    let line = Some(format!("sleep {seconds}"));
    all.into_iter()
        .find(|&process| sessions::command_line(process) == line)
}

fn sleeping(shell: &Started, seconds: &str) -> bool {
    sleeper(shell, seconds).is_some()
}

/// How often this thread reads something while `run` does.
#[cfg(target_os = "linux")]
fn reads(run: impl FnOnce()) -> u64 {
    let count = || -> u64 {
        let all = std::fs::read_to_string("/proc/thread-self/io").unwrap();
        let line = all.lines().find_map(|line| line.strip_prefix("syscr: "));
        line.unwrap().parse().unwrap()
    };
    let before = count();
    run();
    count() - before
}

#[cfg(target_os = "linux")]
#[test]
fn all_that_was_started_in_it_ends_with_it() {
    let (shell, _output) = start();
    types(&shell, "sleep 301 & sleep 302 | sleep 303 &");
    // It does not care that its terminal is gone.
    types(&shell, "(trap '' HUP; sleep 304; sleep 305) &");
    types(&shell, "sleep 306");
    for seconds in ["301", "302", "303", "304", "306"] {
        until(seconds, || sleeping(&shell, seconds));
    }
    shell.end();
    assert!(sessions::all(shell.process.unwrap()).is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn a_shell_that_exits_leaves_what_outlives_it() {
    let (shell, output) = start();
    types(&shell, "nohup sleep 311 >/dev/null 2>&1 &");
    until("it sleeps", || sleeping(&shell, "311"));
    // Told once that something still runs, some shells want it twice.
    types(&shell, "exit 3");
    until("it is gone", || output.take(READ).gone == Some(3));
    thread::sleep(Duration::from_millis(1_200));
    assert!(sleeping(&shell, "311"));
    shell.end();
    assert!(!sleeping(&shell, "311"));
}

#[cfg(target_os = "linux")]
#[test]
fn the_last_words_of_a_shell_are_there_as_it_is_gone() {
    let (shell, output) = start();
    types(&shell, "sleep 312 & printf 'no such\\n'; exit 1");
    let mut all = Vec::new();
    until("it is gone", || {
        let taken = output.take(READ);
        all.extend(taken.bytes);
        taken.gone.is_some()
    });
    // Some shells still ask for more on that line.
    assert!(String::from_utf8_lossy(&all).contains("no such\r\n"));
    shell.end();
}

#[cfg(target_os = "linux")]
#[test]
fn what_runs_in_front_is_told_until_it_ends() {
    let (shell, _output) = start();
    assert_eq!(shell.foreground(true), Some(Foreground::Shell));
    assert_eq!(shell.foreground(false), None);
    types(&shell, "sleep 321");
    let runs = Foreground::Program(Some("sleep 321".to_owned()));
    until("it runs", || shell.foreground(true).as_ref() == Some(&runs));
    shell.write(vec![3]);
    until("it was interrupted", || {
        shell.foreground(true).as_ref() == Some(&Foreground::Shell)
    });
    // Behind the shell it is told too, on one line that is no longer than
    // can be read.
    types(&shell, "sleep 322 &");
    let behind = Foreground::Behind(Some("sleep 322".to_owned()));
    until("it runs behind", || {
        shell.foreground(true).as_ref() == Some(&behind)
    });
    assert_eq!(shell.jobs(true).len(), 1);
    types(&shell, "sh -c 'sleep 323\nsleep 324'");
    let runs = Foreground::Program(Some("sh -c sleep 323\u{2026}".to_owned()));
    until("it runs over two lines", || {
        shell.foreground(true).as_ref() == Some(&runs)
    });
    assert_eq!((shell.jobs(true).len(), shell.jobs(false).len()), (2, 1));
    shell.end();
}

#[cfg(target_os = "linux")]
#[test]
fn what_runs_behind_is_told_as_jobs_come_and_go() {
    let (shell, _output) = start();
    let until_told = |what: &str, is: Foreground| {
        until(what, || shell.foreground(true).as_ref() == Some(&is));
    };
    let behind = |line: &str| Foreground::Behind(Some(line.to_owned()));
    types(&shell, "sleep 331 &");
    until_told("the first", behind("sleep 331"));
    types(&shell, "sleep 332 &");
    until("the second is there", || sleeping(&shell, "332"));
    assert_eq!(shell.foreground(true), Some(behind("sleep 331")));
    types(&shell, "kill %1");
    until_told("the second, as the first is gone", behind("sleep 332"));
    types(&shell, "fg");
    let in_front = Foreground::Program(Some("sleep 332".to_owned()));
    until_told("in front again", in_front);
    shell.write(vec![0x1a]);
    until_told("stopped", behind("sleep 332"));
    types(&shell, "kill -9 %2");
    until_told("nothing", Foreground::Shell);

    // It goes on, but not in this terminal: as when its number is another's.
    let leaves = "trap \"exec setsid sleep 333\" USR1; while sleep 0.01; do :; done";
    types(&shell, &format!("true | sh -c '{leaves}' &"));
    until("it waits", || sleeping(&shell, "0.01"));
    let line_of = |process| sessions::command_line(process).unwrap_or_default();
    let is_it = |&process: &u32| line_of(process).starts_with("sh -c trap");
    let mut all = sessions::all(shell.process.unwrap()).into_iter();
    let leaving = all.find(is_it).unwrap();
    until("it is remembered", || {
        let told = shell.foreground(true);
        matches!(told, Some(Foreground::Behind(Some(line))) if line.starts_with("sh -c trap"))
    });
    types(&shell, "kill -USR1 $!");
    until_told("nothing of this terminal's", Foreground::Shell);
    until("it goes on", || line_of(leaving) == "sleep 333");
    types(&shell, &format!("kill {leaving}"));
    until("it is gone", || line_of(leaving).is_empty());
    shell.end();
}

/// A run leaves such a one: a script that starts servers and ends.
#[cfg(target_os = "linux")]
#[test]
fn a_job_is_there_until_the_last_of_it_ends() {
    let (shell, _output) = start();
    types(&shell, "sh -c 'sleep 341 & sleep 342 &'");
    until("both sleep", || {
        sleeping(&shell, "341") && sleeping(&shell, "342")
    });
    until("the script ended", || shell.foreground(false).is_none());
    let left = shell.jobs(false);
    assert_eq!(left.len(), 1);
    types(&shell, "sleep 343 &");
    until("another is there", || shell.jobs(true).len() == 2);
    let both = shell.jobs(true);
    for seconds in ["341", "342"] {
        assert_eq!(shell.left_of(&left), left);
        let ends = sleeper(&shell, seconds).unwrap().to_string();
        types(&shell, &format!("kill {ends}"));
        until("it ended", || !sleeping(&shell, seconds));
    }
    until("nothing is left of it", || shell.left_of(&left).is_empty());
    let other = shell.left_of(&both);
    assert!(other.len() == 1 && other != left, "{other:?}");
    shell.end();
}

/// To look for jobs is to read of every process of the computer. Who started
/// these is gone, as with those that a run leaves.
#[cfg(target_os = "linux")]
#[test]
fn a_job_that_is_known_is_looked_at_alone() {
    let (shell, _output) = start();
    let many = "for of in 1 2 3 4 5 6 7 8 9 10; do sh -c 'sleep 351 &'; done";
    types(&shell, many);
    until("all are there", || {
        shell.jobs(false).len() == 10 && shell.foreground(false).is_none()
    });
    let all = shell.jobs(true);
    let runs = Some(Foreground::Behind(Some("sleep 351".to_owned())));
    let walk = reads(|| drop(shell.jobs(true)));
    let look = reads(|| assert_eq!(shell.foreground(true), runs));
    let left = reads(|| assert_eq!(shell.left_of(&all[..1]), all[..1]));
    assert!(2 * look < walk && 2 * left < walk, "{look} {left} {walk}");
    shell.end();
}

/// Bash with a command of the user's own at each prompt.
#[cfg(target_os = "linux")]
#[test]
fn the_users_own_command_at_the_prompt_is_told_how_the_last_one_ended() {
    let output = Output::new(|| {});
    let mut command = CommandBuilder::new("bash");
    command.args(["--norc", "--noprofile", "-i"]);
    for (of, says) in BASH_TELLS {
        command.env(of, says);
    }
    let shell = (command, "bash".to_owned());
    let started = Started::new(shell, TerminalSize::new(80, 24), output.clone()).unwrap();
    types(
        &started,
        "PS1='> '; trap 'echo trapped' ERR; PROMPT_COMMAND=\"$PROMPT_COMMAND; echo own=\\$?\"",
    );
    types(&started, "(exit 7)");
    types(&started, "set -x; (exit 8)");
    types(&started, "exit 0");
    let mut all = Vec::new();
    until("it is gone", || {
        let taken = output.take(READ);
        all.extend(taken.bytes);
        taken.gone.is_some()
    });
    let said = String::from_utf8_lossy(&all);
    for code in [7, 8] {
        assert!(said.contains(&format!("133;D;{code}\u{7}")), "{said:?}");
    }
    assert!(said.contains("\u{7}own=7\r\n"), "{said:?}");
    assert!(said.contains("\r\nown=8\r\n"), "{said:?}");
    // Once for each, and once more as `set -x` prints it.
    assert_eq!(said.matches("trapped\r\n").count(), 3, "{said:?}");
    assert!(!said.contains("_ended"), "{said:?}");
}

/// One that asks something in the user's file, which has the prompt's command
/// anew too.
#[cfg(target_os = "linux")]
#[test]
fn a_bash_for_a_run_tells_that_it_is_ready_only_after_its_files() {
    let asks = "echo \"env ${OF_ENV-none}\"\nPROMPT_COMMAND=true\nread -e -p 'Install? ' answer\necho \"got $answer\"\n";
    let files = [(".bashrc", asks), ("env", "export OF_ENV=read\n")];
    let home = Folder::new("bash-ready", &files);
    let output = Output::new(|| {});
    let mut command = CommandBuilder::new("bash");
    command.args(tells_when_ready("bash", "bash").unwrap());
    command.env("HOME", &*home);
    // It is for scripts, and no terminal reads it.
    command.env("BASH_ENV", home.join("env"));
    for (of, says) in BASH_TELLS {
        command.env(of, says);
    }
    let shell = (command, "bash".to_owned());
    let started = Started::new(shell, TerminalSize::new(80, 24), output.clone()).unwrap();
    let mut said = String::new();
    let mut says = |what: &str| {
        until(what, || {
            said += &String::from_utf8_lossy(&output.take(READ).bytes);
            said.contains(what)
        });
        std::mem::take(&mut said)
    };
    let asked = says("Install? ");
    assert!(!asked.contains("133;"), "{asked:?}");
    assert!(asked.contains("env none"), "{asked:?}");
    types(&started, "no");
    let ready = says("133;D;0\u{7}");
    assert!(ready.contains("got no\r\n"), "{ready:?}");
    assert!(ready.contains("133;A\u{7}"), "{ready:?}");
    types(&started, "(exit 7)");
    assert!(says("133;D;7\u{7}").contains("133;C\u{7}"));
    // The pipe its file came through is closed again.
    types(&started, "readlink /proc/$$/fd/* | grep -c pipe; echo fds");
    let pipes = says("\nfds");
    assert!(pipes.contains("\u{7}0\r\n"), "{pipes:?}");
    started.end();
}

#[test]
fn a_program_nobody_listens_to_waits_and_goes_on_from_there() {
    let (shell, output) = start();
    types(&shell, "seq 1 1000000");
    let waits = || locked(&output.waiting).bytes.len();
    until("it is full", || waits() >= MOST_WAITING);
    thread::sleep(Duration::from_millis(50));
    assert!(waits() < MOST_WAITING + READ);

    // Nothing of it is lost.
    let mut all = Vec::new();
    until("it wrote the last line", || {
        all.extend(output.take(MOST_WAITING).bytes);
        all.windows(10).any(|bytes| bytes == b"\n1000000\r\n")
    });
    let written = String::from_utf8(all).unwrap();
    let numbers = written.lines().filter_map(|line| line.parse::<u32>().ok());
    // The first is on the line of the prompt.
    assert!(numbers.skip_while(|&of| of != 2).eq(2..=1_000_000));

    // Closed, it holds nobody up.
    types(&shell, "seq 1 1000000; exit");
    output.close();
    until("it is gone", || output.take(READ).gone.is_some());
}
