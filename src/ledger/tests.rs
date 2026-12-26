//! What is counted of the agents' files, and that none of it is twice. The
//! files are of the real programs: OMP's and Pi's were made for this. Claude
//! Code's has other words, ids, times and numbers in it than it had.

use std::cell::Cell;
use std::fs::{self, OpenOptions};
use std::io::Write;

use super::*;
use crate::testing::Folder;

const OMP: &str = include_str!("tests/omp.jsonl");
const OMP_FORKED: &str = include_str!("tests/omp-forked.jsonl");
const OMP_FROM_CLAUDE: &str = include_str!("tests/omp-from-claude.jsonl");
const WITH_SUBAGENT: &str = include_str!("tests/omp-with-subagent.jsonl");
const SUBAGENT: &str = include_str!("tests/omp-subagent.jsonl");
const PI: &str = include_str!("tests/pi.jsonl");
const PI_FORKED: &str = include_str!("tests/pi-forked.jsonl");
const TITLE_FOR_PI: &str = include_str!("tests/omp-title-for-pi.jsonl");
const CLAUDE: &str = include_str!("tests/claude.jsonl");

/// Where the files go, in the user's folder.
const FIRST: &str = ".omp/agent/sessions/-tmp-harbor/a.jsonl";
const SECOND: &str = ".omp/agent/sessions/-tmp-harbor/b.jsonl";
const IN_FIRST: &str = ".omp/agent/sessions/-tmp-harbor/a/Panther.jsonl";
const PI_FIRST: &str = ".pi/agent/sessions/--tmp-harbor--/a.jsonl";
const PI_SECOND: &str = ".pi/agent/sessions/--tmp-harbor--/b.jsonl";
const CLAUDE_FIRST: &str = ".claude/projects/-tmp-harbor/a.jsonl";

/// What `omp models --json` prints of the models in the files.
const PRICES: &str = r#"{"models":[
    {"provider":"anthropic","id":"claude-opus-5-5","name":"Claude Opus 5.5",
     "cost":{"input":4,"output":20,"cacheRead":0.2,"cacheWrite":5}},
    {"provider":"anthropic","id":"claude-haiku-5-5","name":"Claude Haiku 5.5",
     "cost":{"input":0.1,"output":0.5,"cacheRead":0.01,"cacheWrite":0.125,
      "longContext":{"inputThreshold":100000,"input":0.5,"output":2.5,"cacheRead":0.05,"cacheWrite":0.625}}},
    {"provider":"fireworks-ultra","id":"accounts/fireworks/routers/deepseek-v4p1-flash-1214-ultrafast",
     "name":"DeepSeek","cost":{"input":0.375,"output":1.5,"cacheRead":0.0075,"cacheWrite":0}}]}"#;

/// The evening that OMP's and Pi's files are of.
const THEN: i64 = 1_798_155_800_000;
const DAY: i64 = 24 * 60 * 60 * 1_000;

fn ledger(home: &Folder) -> Ledger {
    Ledger::new(Places {
        home: Some(home.to_path_buf()),
        data: Some(home.join("data")),
    })
}

/// All that was used up to `now`.
fn all(ledger: &Ledger, now: i64) -> Report {
    let mut reports = ledger.reports(now);
    let all = reports.pop().unwrap();
    assert_eq!(all.period, Period::All);
    all
}

/// The same of the files in `home`, read for the first time.
fn read(home: &Folder) -> Report {
    let mut ledger = ledger(home);
    ledger.read();
    all(&ledger, THEN)
}

fn lines(entries: &[Entry]) -> Vec<(&str, u32)> {
    entries
        .iter()
        .map(|entry| (entry.name.as_str(), entry.sum.calls))
        .collect()
}

#[test]
fn what_a_fork_repeats_counts_once() {
    let home = Folder::new("ledger-fork", &[(FIRST, OMP), (SECOND, OMP_FORKED)]);
    let report = read(&home);
    // Four calls, all of which the fork has too, and one of its own.
    assert_eq!(report.sum.calls, 5);
    assert_eq!(report.sum.cost, 9_187_875);
    assert_eq!(report.sum.tokens.output, 105 + 19 + 73 + 3 + 25);
    let of: Vec<u32> = report.threads.iter().map(|of| of.sum.calls).collect();
    assert_eq!(of, [4, 1]);

    let home = Folder::new("ledger-fork-pi", &[(PI_FIRST, PI), (PI_SECOND, PI_FORKED)]);
    let report = read(&home);
    assert_eq!(report.sum.calls, 4);
    assert_eq!(report.sum.cost, 1_586_250 + 1_626_000 + 179_985 + 154_455);
}

#[test]
fn a_title_that_omp_wrote_for_another_agents_thread_is_of_that() {
    let title = "data/titles/title-7-1798155743300.jsonl";
    let alone = read(&Folder::new("ledger-untitled", &[(PI_FIRST, PI)]));
    let home = Folder::new("ledger-title", &[(PI_FIRST, PI), (title, TITLE_FOR_PI)]);
    let report = read(&home);
    assert_eq!(report.sum.calls, alone.sum.calls + 1);
    assert_eq!(report.sum.cost, alone.sum.cost + 301_125);
    let [thread] = &report.threads[..] else {
        panic!("it is one");
    };
    assert_eq!(thread.name.as_str(), "Find commit that broke build");
    assert_eq!(thread.sum, report.sum);
    assert_eq!(report.projects.len(), 1);
    let asides = ("Side calls", 1);
    assert!(lines(&report.work).contains(&asides), "{:?}", report.work);

    // It is counted, so the note goes, and it stays counted.
    assert!(!home.join(title).exists());
    let mut again = ledger(&home);
    for _ in 0..2 {
        again.read();
        assert_eq!(all(&again, THEN).sum, report.sum);
    }
}

#[test]
fn a_call_of_the_average_is_as_fast_as_under_an_answer() {
    let speed = |path, contents| {
        let speed = read(&Folder::new("ledger-speed", &[(path, contents)])).speed;
        (speed.a_second(), speed.to_first())
    };
    // Four calls: 136, 26, 90 and 5 tokens a second.
    assert_eq!(speed(FIRST, OMP), (Some(64), Some("0.7s".into())));
    assert_eq!(speed(PI_FIRST, PI), (Some(86), None));
}

#[test]
fn a_conversation_that_goes_on_in_another_file_is_one_thread() {
    // As OMP writes it where another process has the first one's file.
    let goes_on = OMP_FORKED
        .replacen("\"forkTrigger\"", "\"continuationOf\"", 1)
        .replacen(
            "\"continuationOf\":\"fork\"",
            "\"continuationOf\":\"01a2aa6e-fc11-712c-b04f-d94212de344c\"",
            1,
        );
    let home = Folder::new("ledger-goes-on", &[(FIRST, OMP), (SECOND, &goes_on)]);
    let report = read(&home);
    assert_eq!(report.sum.calls, 5);
    let [thread] = &report.threads[..] else {
        panic!("it is one");
    };
    assert_eq!(thread.sessions.len(), 2);
    // It has no title, so what was asked first stands for one.
    let asked = "Read notes.txt with the read tool";
    assert!(thread.name.starts_with(asked), "{}", thread.name);
}

#[test]
fn a_conversation_that_is_resumed_goes_on_from_where_it_was_read() {
    let turn = OMP.match_indices('\n').nth(7).unwrap().0 + 1;
    let home = Folder::new("ledger-resume", &[(FIRST, &OMP[..turn])]);
    let mut ledger = ledger(&home);
    ledger.read();
    assert_eq!(all(&ledger, THEN).sum.calls, 2);

    // Half of a line is there, and then the rest.
    let half = turn + OMP[turn..].find("\"responseId\"").unwrap();
    let add = |text: &str| {
        let file = OpenOptions::new().append(true).open(home.join(FIRST));
        file.unwrap().write_all(text.as_bytes()).unwrap();
    };
    add(&OMP[turn..half]);
    ledger.read();
    assert_eq!(all(&ledger, THEN).sum.calls, 2);
    add(&OMP[half..]);
    ledger.read();
    let report = all(&ledger, THEN);
    assert_eq!((report.sum.calls, report.sum.cost), (4, 9_011_955));
    assert_eq!(report.projects[0].name.as_str(), "harbor");
}

#[test]
fn a_file_that_shrank_or_went_away_still_counts_once() {
    let home = Folder::new("ledger-shrank", &[(FIRST, OMP)]);
    let mut first = ledger(&home);
    first.read();
    let before = all(&first, THEN).sum;

    let turn = OMP.match_indices('\n').nth(7).unwrap().0 + 1;
    fs::write(home.join(FIRST), &OMP[..turn]).unwrap();
    first.read();
    assert_eq!(all(&first, THEN).sum, before);

    // Another conversation is in its place, as long as it was read.
    fs::write(home.join(FIRST), "").unwrap();
    first.read();
    fs::write(home.join(FIRST), OMP_FORKED).unwrap();
    first.read();
    assert_eq!(all(&first, THEN).sum.calls, 5);

    fs::remove_file(home.join(FIRST)).unwrap();
    first.read();
    assert_eq!(all(&first, THEN).sum.calls, 5);
}

#[test]
fn what_was_read_is_there_in_the_next_run() {
    let home = Folder::new("ledger-kept", &[(FIRST, OMP), (CLAUDE_FIRST, CLAUDE)]);
    let mut first = ledger(&home);
    first.read();
    first.told_prices(PRICES);
    let before = all(&first, THEN);
    assert!(before.sum.cost > 0);
    fs::remove_dir_all(home.join(".omp")).unwrap();

    let mut next = ledger(&home);
    next.read();
    assert_eq!(all(&next, THEN), before);

    // Of another version, only what the files still have is read again.
    let at = home.join("data").join(KEPT_IN);
    let kept = fs::read_to_string(&at).unwrap();
    let version = format!("{{\"version\":{VERSION},");
    assert!(kept.starts_with(&version));
    fs::write(&at, kept.replacen(&version, "{\"version\":0,", 1)).unwrap();
    let mut other = ledger(&home);
    other.read();
    assert_eq!(all(&other, THEN), before);
    assert!(fs::read_to_string(&at).unwrap().starts_with(&version));

    // One that cannot be read is made anew.
    fs::write(home.join("data").join(KEPT_IN), "{\"version\":").unwrap();
    let mut last = ledger(&home);
    last.read();
    assert_eq!(all(&last, THEN).agents.len(), 1);
}

#[test]
fn an_answer_in_several_lines_is_one_and_the_total_tells_of_the_rest() {
    let home = Folder::new("ledger-claude", &[(CLAUDE_FIRST, CLAUDE)]);
    let mut ledger = ledger(&home);
    ledger.read();

    // Without prices the tokens are known, and that the cost is not: only
    // of the model that nothing but the total speaks of.
    let report = all(&ledger, THEN);
    assert_eq!(report.sum.cost, 155_000);
    assert_eq!(report.sum.unpriced, report.sum.tokens.all() - (1_400 + 30));

    // With them it is what Claude Code itself says: 0.388195 dollars.
    ledger.told_prices(PRICES);
    let report = all(&ledger, THEN);
    assert_eq!((report.sum.cost, report.sum.unpriced), (388_195_000, 0));
    assert_eq!(report.sum.tokens.output, 1_000 + 30);
    assert_eq!(lines(&report.parts), [("Threads", 4), ("Side calls", 2)]);
    assert_eq!(report.threads[0].name.as_str(), "Look at the notes");
    let tools: Vec<_> = report
        .tools
        .iter()
        .map(|(name, count)| (name.as_str(), *count))
        .collect();
    assert_eq!(tools, [("bash", 3), ("skill", 1)]);
    // Nearly all that was read came from the cache.
    assert!(report.sum.read * 2 < report.sum.uncached);
}

#[test]
fn a_conversation_another_agent_took_over_counts_once() {
    let files = [(CLAUDE_FIRST, CLAUDE), (SECOND, OMP_FROM_CLAUDE)];
    let home = Folder::new("ledger-taken-over", &files);
    let mut ledger = ledger(&home);
    ledger.read();
    ledger.told_prices(PRICES);
    let report = all(&ledger, THEN);
    assert_eq!(report.sum.cost, 388_195_000);
    assert_eq!(lines(&report.agents), [("Claude Code", 6)]);
}

#[test]
fn a_subagent_is_a_part_of_its_thread() {
    let files = [(FIRST, WITH_SUBAGENT), (IN_FIRST, SUBAGENT)];
    let home = Folder::new("ledger-subagent", &files);
    let report = read(&home);
    assert_eq!(report.threads.len(), 1);
    assert_eq!(report.threads[0].sum.calls, 7);
    let parts = [("Threads", 3), ("Subagents", 2), ("Side calls", 2)];
    assert_eq!(lines(&report.parts), parts);
    let work: Vec<_> = report.work.iter().map(|of| of.name.as_str()).collect();
    assert_eq!(work, ["Handing out work", "Reading files", "Side calls"]);
}

#[test]
fn a_period_has_its_days() {
    let home = Folder::new("ledger-days", &[(FIRST, OMP), (CLAUDE_FIRST, CLAUDE)]);
    let mut ledger = ledger(&home);
    ledger.read();
    ledger.told_prices(PRICES);
    let of = |now: i64, period: Period| {
        let mut reports = ledger.reports(now).into_iter();
        reports.find(|report| report.period == period).unwrap()
    };
    let today = of(THEN, Period::Day);
    assert_eq!((today.sum.calls, today.days, today.active), (4, 1, 1));
    assert_eq!(today.bars.len(), 24);

    // Claude Code was used fourteen days before.
    let ever = of(THEN, Period::All);
    assert_eq!((ever.sum.calls, ever.days, ever.active), (10, 15, 2));
    assert_eq!((ever.streak, ever.longest, ever.bars.len()), (1, 1, 15));

    assert_eq!(of(THEN + DAY, Period::Day).sum.calls, 0);
    let later = of(THEN + 6 * DAY, Period::Week);
    assert_eq!((later.sum.calls, later.bars.len()), (4, 7));
    assert_eq!(of(THEN + 7 * DAY, Period::Week).sum.calls, 0);
}

#[test]
fn a_model_that_no_list_has_costs_nobody_knows_what() {
    let mut prices = Prices::default();
    let tokens = pages::Tokens {
        input: 100_001,
        ..pages::Tokens::default()
    };
    assert!(prices.read_omp(PRICES));
    assert!(!prices.read_omp(PRICES), "nothing is new");
    assert_eq!(prices.of("anthropic", "claude-9", tokens), None);
    // One that is said to cost nothing has no price that is known.
    let free = r#"{"models":[{"provider":"a","id":"b","cost":{"input":0,"output":0}}]}"#;
    assert!(!prices.read_omp(free));
    // A long call costs more, all of it.
    let (cost, _) = prices.of("anthropic", "claude-haiku-5-5", tokens).unwrap();
    assert_eq!(cost.all, 50_000_500);
}

#[test]
fn work_in_a_worktree_is_of_its_repository() {
    let app = Folder::repository("ledger-worktree", &[("a.txt", "a\n")]);
    app.git(&["worktree", "add", "-q", "tree"]);
    let tree = app.join("tree");
    // As it stands in JSON.
    let at = tree.to_str().unwrap().replace('\\', "\\\\");
    let omp = OMP.replace("/tmp/618-usage/harbor", &at);
    let home = Folder::new("ledger-worktree-home", &[(FIRST, &omp)]);
    let mut ledger = ledger(&home);
    ledger.read();
    // It counts for the repository after the worktree is gone, too.
    app.git(&["worktree", "remove", "--force", "tree"]);
    ledger.read();
    let report = all(&ledger, THEN);
    assert_eq!(
        report.projects[0].name,
        crate::format::file_name(app.to_str().unwrap())
    );
}

#[test]
fn little_that_was_read_is_kept_as_its_file_goes_and_as_the_app_closes() {
    let home = Folder::new("ledger-little", &[(CLAUDE_FIRST, CLAUDE)]);
    let mut first = ledger(&home);
    first.read();
    // Too little to be worth it, as long as it can be read again.
    fs::create_dir_all(home.join(FIRST).parent().unwrap()).unwrap();
    fs::write(home.join(FIRST), OMP).unwrap();
    first.read();
    fs::remove_file(home.join(FIRST)).unwrap();
    first.read();
    let mut next = ledger(&home);
    next.read();
    assert_eq!(
        lines(&all(&next, THEN).agents),
        [("OMP", 4), ("Claude Code", 6)]
    );

    fs::write(home.join(SECOND), OMP_FORKED).unwrap();
    next.read();
    next.close();
    fs::remove_file(home.join(SECOND)).unwrap();
    let mut last = ledger(&home);
    last.read();
    assert_eq!(all(&last, THEN).sum.calls, 11);
}

#[test]
fn a_save_that_was_cut_leaves_nothing_behind() {
    let home = Folder::new("ledger-cut", &[(FIRST, OMP), ("data/usage.1.tmp", "{")]);
    let cut = home.join("data/usage.1.tmp");
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3_600);
    let file = OpenOptions::new().write(true).open(&cut).unwrap();
    file.set_modified(long_ago).unwrap();
    drop(file);
    read(&home);
    assert!(home.join("data").join(KEPT_IN).exists());
    assert!(!cut.exists());
}

/// OMP's files, until the app closes: as it reads the last of so many lines.
struct Until {
    lines: Cell<usize>,
    closing: Closing,
}

impl Reader for Until {
    fn agent(&self) -> Agent {
        OF_TITLES.agent()
    }

    fn folder(&self, home: &Path) -> PathBuf {
        OF_TITLES.folder(home)
    }

    fn rewrites_first_line(&self) -> bool {
        OF_TITLES.rewrites_first_line()
    }

    fn passes_over(&self, line: &[u8]) -> bool {
        self.lines.set(self.lines.get() - 1);
        if self.lines.get() == 0 {
            self.closing.begin();
        }
        OF_TITLES.passes_over(line)
    }

    fn read(&self, line: &[u8], page: &mut pages::Page, names: &mut Names) {
        OF_TITLES.read(line, page, names);
    }
}

/// A run that ends after so many lines of the files in `folder`, or of all of
/// OMP's. It tells how much it read.
fn runs_until(home: &Folder, folder: Option<&str>, lines: usize) -> u64 {
    let mut ledger = ledger(home);
    let until = Until {
        lines: Cell::new(lines),
        closing: ledger.closing(),
    };
    ledger.opened = true;
    ledger.open();
    let folder = folder.map_or_else(|| until.folder(home), |folder| home.join(folder));
    ledger.read_in(&until, &folder);
    assert_eq!(until.lines.get(), 0);
    assert!(!ledger.read(), "it does not go on");
    let read = ledger.unkept;
    ledger.close();
    read
}

#[test]
fn a_read_that_ends_as_the_app_closes_goes_on_from_there() {
    let files = [(FIRST, OMP), (SECOND, OMP_FORKED), (PI_FIRST, PI)];
    let whole = read(&Folder::new("ledger-closes", &files));
    let length: usize = files.iter().map(|(_, contents)| contents.len()).sum();
    for lines in 1..=OMP.lines().count() + OMP_FORKED.lines().count() {
        let home = Folder::new("ledger-closes", &files);
        let read = runs_until(&home, None, lines);
        let mut next = ledger(&home);
        next.read();
        assert_eq!(all(&next, THEN), whole, "after {lines} lines");
        assert_eq!(read + next.unkept, length as u64, "after {lines} lines");
    }
}

#[test]
fn a_file_that_was_written_anew_is_whole_again_after_the_app_closed_on_it() {
    let files = [(FIRST, OMP), (SECOND, "")];
    let begin = |name| {
        let home = Folder::new(name, &files);
        ledger(&home).read();
        fs::write(home.join(FIRST), OMP_FORKED).unwrap();
        home
    };
    let whole = read(&begin("ledger-closes-anew"));
    assert_eq!(whole.sum.calls, 5);
    for lines in 1..=OMP_FORKED.lines().count() {
        let home = begin("ledger-closes-anew");
        runs_until(&home, None, lines);
        assert_eq!(read(&home), whole, "after {lines} lines");
    }
}

#[test]
fn what_another_version_read_is_read_anew_after_the_app_closed_on_that() {
    let files = [(FIRST, OMP), (SECOND, OMP_FORKED), (CLAUDE_FIRST, CLAUDE)];
    let home = Folder::new("ledger-closes-other", &files);
    let whole = read(&home);
    // It made something else of the files, one of which is gone.
    let at = home.join("data").join(KEPT_IN);
    let kept = fs::read_to_string(&at).unwrap();
    let other = kept.replacen(&format!("\"version\":{VERSION}"), "\"version\":0", 1);
    let other = other.replace("Read notes.txt", "Something else");
    assert_eq!(other.matches("Something else").count(), 2);
    fs::remove_dir_all(home.join(".claude")).unwrap();
    for lines in 1..=OMP.lines().count() + OMP_FORKED.lines().count() {
        fs::write(&at, &other).unwrap();
        runs_until(&home, None, lines);
        assert_eq!(read(&home), whole, "after {lines} lines");
    }
}

#[test]
fn the_note_of_a_title_stays_until_all_of_it_is_kept() {
    let title = "data/titles/title-7-1798155743300.jsonl";
    let files = [(PI_FIRST, PI), (title, TITLE_FOR_PI)];
    let whole = read(&Folder::new("ledger-closes-title", &files));
    for lines in 1..=TITLE_FOR_PI.lines().count() {
        let home = Folder::new("ledger-closes-title", &files);
        runs_until(&home, Some("data/titles"), lines);
        assert!(home.join(title).exists(), "after {lines} lines");
        assert_eq!(read(&home), whole, "after {lines} lines");
        assert!(!home.join(title).exists());
    }
}

/// The lines of Claude Code's conversation, as it would go on a day later
/// with nothing but calls outside of it: another half dollar.
fn a_day_later() -> String {
    let total = CLAUDE.lines().last().unwrap();
    let more = total.replace("\"costUSD\":0.38804", "\"costUSD\":0.88804");
    let more = more.replace("\"outputTokens\":1000", "\"outputTokens\":26000");
    assert_ne!(more, total);
    let title = r#"{"type":"ai-title","aiTitle":"Later","timestamp":"2026-12-11T15:00:00.000Z"}"#;
    format!("{CLAUDE}{title}\n{more}\n")
}

#[test]
fn what_a_total_adds_is_of_the_day_it_was_told() {
    let home = Folder::new("ledger-totals", &[(CLAUDE_FIRST, &a_day_later())]);
    let mut ledger = ledger(&home);
    ledger.read();
    ledger.told_prices(PRICES);
    let report = all(&ledger, THEN);
    let days: Vec<_> = report
        .calendar
        .values()
        .map(|day| (day.calls, day.cost))
        .collect();
    assert_eq!(days, [(6, 388_195_000), (1, 500_000_000)]);

    // The file is cut, and what it told before still counts.
    fs::write(home.join(CLAUDE_FIRST), CLAUDE).unwrap();
    ledger.read();
    assert_eq!(all(&ledger, THEN).sum.cost, 888_195_000);
}
