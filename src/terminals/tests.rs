//! Real shells. They are `sh`, which reads no file of the user's.

use std::time::{Duration, Instant};

use super::*;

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

/// Whether one of the shell's session sleeps for `seconds`.
fn sleeping(shell: &Started, seconds: &str) -> bool {
    let all = sessions::all(shell.process.unwrap());
    let line = Some(format!("sleep {seconds}"));
    all.into_iter()
        .any(|process| sessions::command_line(process) == line)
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
fn a_shell_that_exits_leaves_nothing_behind() {
    let (shell, output) = start();
    types(&shell, "(trap '' HUP; sleep 311) &");
    until("it sleeps", || sleeping(&shell, "311"));
    types(&shell, "exit");
    until("it is gone", || output.take(READ).gone);
    assert!(sessions::all(shell.process.unwrap()).is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn what_runs_in_front_is_told_until_it_ends() {
    let (shell, _output) = start();
    assert_eq!(shell.foreground(), Foreground::Shell);
    types(&shell, "sleep 321");
    let runs = Foreground::Program(Some("sleep 321".to_owned()));
    until("it runs", || shell.foreground() == runs);
    shell.write(vec![3]);
    until("it was interrupted", || {
        shell.foreground() == Foreground::Shell
    });
    shell.end();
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
    until("it is gone", || output.take(READ).gone);
}
