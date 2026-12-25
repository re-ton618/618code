use std::collections::BTreeMap;
use std::process::Command;
use std::time::SystemTime;

use super::super::What;
use super::*;
use crate::testing::Folder;

type Told = (String, What, Option<(u32, u32)>);

/// A folder of a test's, the place its notes go to, and what was noted first.
struct Turn<'a> {
    folder: &'a Path,
    kept: Folder,
    began: String,
}

impl<'a> Turn<'a> {
    /// `name` is one test's alone.
    fn begin(name: &str, folder: &'a Path) -> Self {
        let kept = Folder::new(&format!("{name}-kept"), &[]);
        let place = Place::new(&kept, "1");
        place.make().unwrap();
        let began = place.note(folder, None).unwrap();
        Self {
            folder,
            kept,
            began,
        }
    }

    fn place(&self) -> Place {
        Place::new(&self.kept, "1")
    }

    fn now(&self) -> Between {
        self.place().since(self.folder, &self.began, None).unwrap()
    }

    /// Notes it for good, after which nothing more is of it.
    fn end(&self) -> Result<String, SharedString> {
        self.place().note(self.folder, Some(&self.began))
    }

    /// The next one, which the agent begins by itself.
    fn next(self) -> Self {
        let began = self.end().unwrap();
        Self { began, ..self }
    }

    /// What changed until now, and the same if it ended now.
    fn changed(&self) -> Vec<Told> {
        let copy = Place::new(&self.kept, "2");
        copy_all(&self.place().0, &copy.0);
        let ended = copy.note(self.folder, Some(&self.began)).unwrap();
        let ended = told(&copy.since(self.folder, &self.began, Some(&ended)).unwrap());
        copy.forget();
        assert_eq!(told(&self.now()), ended);
        ended
    }
}

fn copy_all(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let to = to.join(entry.file_name());
        let of = entry.metadata().unwrap();
        if of.is_dir() {
            copy_all(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), &to).unwrap();
            let copy = File::options().append(true).open(&to);
            // Objects are only to be read, and their time tells nothing.
            if let Ok(copy) = copy {
                copy.set_modified(of.modified().unwrap()).unwrap();
            }
        }
    }
}

fn told(between: &Between) -> Vec<Told> {
    let files = between.status().unwrap().files;
    let told = files.into_iter();
    told.map(|of| (of.path.to_string(), of.what, of.lines))
        .collect()
}

fn one(path: &str, what: What, lines: (u32, u32)) -> Told {
    (path.to_owned(), what, Some(lines))
}

/// Every file under `folder`: what is in it and when it was written.
fn all_in(folder: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
    let mut all = BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap().flatten() {
        let (path, of) = (entry.path(), entry.metadata().unwrap());
        if of.is_dir() {
            all.insert(path.clone(), (Vec::new(), of.modified().unwrap()));
            all.extend(all_in(&path));
        } else {
            let is = (fs::read(&path).unwrap(), of.modified().unwrap());
            all.insert(path, is);
        }
    }
    all
}

#[test]
fn a_turn_has_what_changed_in_it_and_nothing_from_before() {
    let folder = Folder::repository(
        "turn",
        &[
            ("dirty.txt", "a\nb\n"),
            ("tool.txt", "one\ntwo\n"),
            ("shell.txt", "one\ntwo\n"),
            ("same.txt", "a\n"),
            (".gitignore", "target\n"),
        ],
    );
    fs::write(folder.join("dirty.txt"), "a\nb\nc\n").unwrap();
    fs::write(folder.join("staged.txt"), "a\n").unwrap();
    folder.git(&["add", "staged.txt"]);
    fs::write(folder.join("new.txt"), "a\n").unwrap();
    fs::write(folder.join("shell.txt"), "one\n2\n").unwrap();
    let turn = Turn::begin("turn", &folder);
    assert_eq!(turn.changed(), []);

    fs::write(folder.join("tool.txt"), "one\n2\n").unwrap();
    fs::write(folder.join("shell.txt"), "1\n2\n").unwrap();
    fs::create_dir(folder.join("target")).unwrap();
    fs::write(folder.join("target/out"), "a").unwrap();
    let tool = || one("tool.txt", What::Modified, (1, 1));
    let shell = || one("shell.txt", What::Modified, (1, 1));
    assert_eq!(turn.changed(), [shell(), tool()]);
    let patch = turn.now().patch("shell.txt", None).unwrap();
    let removed = patch.lines.iter().find_map(|line| match line {
        PatchLine::Code(line) if line.change == crate::agent::Change::Removed => Some(&line.text),
        _ => None,
    });
    assert_eq!(
        removed.unwrap(),
        "one",
        "it was `2` before the turn already"
    );

    // What was new before it can change, go and move in it.
    fs::write(folder.join("new.txt"), "a\nb\n").unwrap();
    fs::remove_file(folder.join("staged.txt")).unwrap();
    fs::rename(folder.join("same.txt"), folder.join("moved.txt")).unwrap();
    let rest = [
        one("moved.txt", What::Renamed, (0, 0)),
        one("new.txt", What::Modified, (1, 0)),
        shell(),
        one("staged.txt", What::Deleted, (0, 1)),
        tool(),
    ];
    assert_eq!(turn.changed(), rest);

    // A commit in the middle changes nothing of that, nor does `add`.
    folder.git(&["add", "-A"]);
    assert_eq!(turn.changed(), rest);
    folder.git(&["commit", "-qm", "Second"]);
    assert_eq!(turn.changed(), rest);
    folder.git(&["checkout", "-q", "--detach", "HEAD~"]);
    let back = turn.changed();
    assert!(back.contains(&one("dirty.txt", What::Modified, (0, 1))));
}

#[test]
fn the_repository_is_as_it_was_and_nothing_of_the_users_runs() {
    let folder = Folder::repository(
        "untouched",
        &[("a.txt", "a\n"), ("b.dat", "b\n"), ("c.txt", "c\n")],
    );
    let ran = folder.join(".git/ran");
    let run = format!("touch '{}'; cat", ran.display());
    for (name, value) in [
        ("filter.trap.clean", &*run),
        ("filter.trap.required", "true"),
        ("hook.trap.command", &*run),
        ("hook.trap.event", "post-index-change"),
        ("core.fsmonitor", &*run),
        ("core.splitIndex", "true"),
        ("core.safecrlf", "true"),
        ("core.autocrlf", "input"),
    ] {
        folder.git(&["config", name, value]);
    }
    fs::write(folder.join(".git/info/attributes"), "*.dat filter=trap\n").unwrap();
    let hook = folder.join(".git/hooks/post-index-change");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", ran.display())).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(folder.join("a.txt"), "a\r\nb\r\n").unwrap();
    fs::write(folder.join("b.dat"), "b\nc\n").unwrap();
    fs::write(folder.join("new.dat"), "a\n").unwrap();
    // One another `git` holds.
    fs::write(folder.join(".git/index.lock"), "").unwrap();
    fs::remove_file(&ran).ok();
    let before = all_in(&folder);

    let turn = Turn::begin("untouched", &folder);
    fs::write(folder.join("c.txt"), "d\n").unwrap();
    assert_eq!(turn.changed(), [one("c.txt", What::Modified, (1, 1))]);
    fs::write(folder.join("c.txt"), "c\n").unwrap();
    let mut after = all_in(&folder);
    after.insert(folder.join("c.txt"), before[&folder.join("c.txt")].clone());
    let changed: Vec<_> = after
        .iter()
        .filter(|(at, of)| before.get(*at) != Some(of))
        .collect();
    assert!(changed.is_empty(), "{changed:?}");
    assert_eq!(after.len(), before.len());

    // To look at how it is now leaves nothing either.
    let noted = all_in(&turn.kept).len();
    fs::write(folder.join("more.txt"), "a\n").unwrap();
    turn.now().patch("more.txt", None).unwrap();
    assert_eq!(all_in(&turn.kept).len(), noted);
    turn.place().forget();
    assert!(all_in(&turn.kept).is_empty());
    assert!(turn.end().is_err(), "it is not back");
    assert!(all_in(&turn.kept).is_empty());
}

#[test]
fn a_repository_without_a_commit_and_a_folder_without_one() {
    let folder = Folder::new("noted-first", &[("a.txt", "one\n")]);
    let kept = Folder::new("noted-first-kept", &[]);
    let place = Place::new(&kept, "1");
    place.make().unwrap();
    let why = place.note(&folder, None).unwrap_err();
    assert_eq!(why, "This folder is in no git repository.");
    assert_eq!(fs::read_dir(kept.join("1")).unwrap().count(), 0);
    folder.git(&["init", "-q"]);
    let turn = Turn::begin("noted-first-turn", &folder);
    fs::write(folder.join("a.txt"), "two\n").unwrap();
    fs::write(folder.join("b.txt"), "one\n").unwrap();
    let both = [
        one("a.txt", What::Modified, (1, 1)),
        one("b.txt", What::Added, (1, 0)),
    ];
    assert_eq!(turn.changed(), both);
    folder.git(&["add", "-A"]);
    folder.git(&["commit", "-qm", "First"]);
    assert_eq!(turn.changed(), both);
}

#[test]
fn a_large_file_is_told_of_without_its_lines_and_not_copied() {
    let folder = Folder::repository("large", &[("a.txt", "a\n"), ("known", "a\n")]);
    let size = |name: &str, size| {
        let file = File::create(folder.join(name)).unwrap();
        file.set_len(size).unwrap();
    };
    for name in ["grows", "stays"] {
        size(name, LARGE + 1);
    }
    let turn = Turn::begin("large", &folder);
    assert_eq!(turn.changed(), []);
    size("grows", LARGE + 2);
    size("known", LARGE + 1);
    size("new", LARGE + 1);
    let large = |name: &str, what| (name.to_owned(), what, None);
    let changed = [
        large("grows", What::Modified),
        large("known", What::Modified),
        large("new", What::Added),
    ];
    assert_eq!(turn.changed(), changed);
    let kept = all_in(&turn.kept);
    let bytes: usize = kept.values().map(|(is, _)| is.len()).sum();
    assert!(bytes < 10_000, "{bytes}");

    // Many that are not large are too much as well, and that is said.
    for number in 0..=MOST_COPIED / LARGE {
        size(&format!("part {number}"), LARGE);
    }
    let why = turn.end().unwrap_err();
    assert!(why.starts_with("33 files with 277 MB are neither"), "{why}");
}

#[test]
fn a_repository_within_is_one_thing_that_changed_or_not() {
    let folder = Folder::repository("within", &[("a.txt", "a\n")]);
    for name in ["known", "found", "empty", "still"] {
        fs::create_dir(folder.join(name)).unwrap();
        folder.git(&["-C", name, "init", "-q"]);
        if name != "empty" {
            fs::write(folder.join(name).join("a.txt"), "a\n").unwrap();
            folder.git(&["-C", name, "add", "-A"]);
            folder.git(&["-C", name, "commit", "-qm", "First"]);
        }
    }
    folder.git(&["-c", "advice.addEmbeddedRepo=false", "add", "known"]);
    folder.git(&["commit", "-qm", "Second"]);
    fs::write(folder.join("still/b.txt"), "b\n").unwrap();
    let turn = Turn::begin("within", &folder);
    assert_eq!(turn.changed(), []);

    let as_one = |name: &str| one(name, What::Modified, (1, 1));
    fs::write(folder.join("known/a.txt"), "b\n").unwrap();
    fs::write(folder.join("found/b.txt"), "b\n").unwrap();
    assert_eq!(turn.changed(), [as_one("found"), as_one("known")]);
    let patch = turn.now().patch("known", None).unwrap();
    assert!(patch.is_of_repository());
    // Once more is one more change, and to undo it is none.
    let again = Turn::begin("within-again", &folder);
    fs::write(folder.join("known/a.txt"), "ccc\n").unwrap();
    fs::write(folder.join("empty/a.txt"), "a\n").unwrap();
    assert_eq!(again.changed(), [as_one("empty"), as_one("known")]);
    folder.git(&["-C", "known", "checkout", "-q", "a.txt"]);
    fs::remove_file(folder.join("found/b.txt")).unwrap();
    assert_eq!(turn.changed(), [as_one("empty")]);
    folder.git(&["-C", "known", "commit", "-q", "--allow-empty", "-m", "More"]);
    assert_eq!(turn.changed(), [as_one("empty"), as_one("known")]);
}

#[test]
fn a_turn_in_a_folder_of_a_repository_is_of_that_folder() {
    let files = [("app/src/a.txt", "a\n"), ("b.txt", "b\n")];
    let folder = Folder::repository("part", &files);
    let app = folder.join("app");
    let turn = Turn::begin("part", &app);
    fs::write(folder.join("app/src/a.txt"), "b\n").unwrap();
    fs::write(folder.join("app/new.txt"), "b\n").unwrap();
    fs::write(folder.join("b.txt"), "c\n").unwrap();
    // Though git is told of that.
    folder.git(&["add", "-A"]);
    let changed = [
        one("new.txt", What::Added, (1, 0)),
        one("src/a.txt", What::Modified, (1, 1)),
    ];
    assert_eq!(turn.changed(), changed);
    let patch = turn.now().patch("src/a.txt", None).unwrap();
    assert_eq!(patch.count, Some((1, 1)));
}

#[test]
fn a_worktree_and_a_sparse_repository_are_noted_as_any() {
    let files = [("a/a.txt", "a\n"), ("b/b.txt", "b\n"), ("c.txt", "c\n")];
    let folder = Folder::repository("sparse", &files);
    folder.git(&["worktree", "add", "-q", "a/tree"]);
    let tree = folder.join("a/tree");
    folder.git(&["sparse-checkout", "set", "--sparse-index", "a"]);
    assert!(!folder.join("b").exists());
    for (name, at) in [("in-worktree", &*tree), ("in-sparse", &*folder)] {
        fs::write(at.join("c.txt"), "before\n").unwrap();
        let turn = Turn::begin(name, at);
        fs::write(at.join("a/a.txt"), "b\n").unwrap();
        fs::write(at.join("a/new.txt"), "b\n").unwrap();
        let changed = [
            one("a/a.txt", What::Modified, (1, 1)),
            one("a/new.txt", What::Added, (1, 0)),
        ];
        assert_eq!(turn.changed(), changed);
    }
}

#[cfg(unix)]
#[test]
fn whatever_a_folder_has_in_it_is_noted() {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{PermissionsExt, symlink};

    let files = [
        ("both", "one\n"),
        ("link", "a\n"),
        ("folder", "f\n"),
        ("run.sh", "a\n"),
        ("secret", "a\n"),
    ];
    let folder = Folder::repository("odd", &files);
    // A merge that stopped.
    folder.git(&["checkout", "-qb", "other"]);
    for (branch, says) in [("other", "two\n"), ("main", "three\n")] {
        folder.git(&["checkout", "-q", branch]);
        fs::write(folder.join("both"), says).unwrap();
        folder.git(&["commit", "-qam", branch]);
    }
    let merge = Command::new("git")
        .current_dir(&*folder)
        .args(["merge", "-q", "other"])
        .output();
    assert!(!merge.unwrap().status.success());
    let mode = |name: &str, mode| {
        fs::set_permissions(folder.join(name), fs::Permissions::from_mode(mode)).unwrap();
    };
    // One that nobody may read, with what it had.
    mode("secret", 0);
    fs::write(folder.join("hidden"), "a\n").unwrap();
    mode("hidden", 0);
    let turn = Turn::begin("odd", &folder);
    assert_eq!(turn.changed(), []);

    fs::write(folder.join("both"), "solved\n").unwrap();
    for name in ["link", "folder"] {
        fs::remove_file(folder.join(name)).unwrap();
    }
    symlink("nowhere", folder.join("link")).unwrap();
    fs::create_dir(folder.join("folder")).unwrap();
    fs::write(folder.join("folder/a"), "b\n").unwrap();
    mode("run.sh", 0o755);
    fs::write(folder.join(" a\nname "), "a\n").unwrap();
    fs::write(folder.join(":(top)*"), "a\n").unwrap();
    let no_text = std::ffi::OsStr::from_bytes(b"caf\xe9");
    fs::write(folder.join(no_text), "a\n").unwrap();
    let changed = turn.changed();
    let names: Vec<_> = changed.iter().map(|(name, ..)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            " a\nname ",
            ":(top)*",
            "both",
            "caf\u{fffd}",
            "folder",
            "folder/a",
            "link",
            "run.sh"
        ]
    );
    assert_eq!(
        turn.now().patch(":(top)*", None).unwrap().count,
        Some((1, 0))
    );
    // Solved for good, it is what it was.
    folder.git(&["add", "both"]);
    assert_eq!(turn.changed().len(), changed.len());
    mode("secret", 0o644);
    mode("hidden", 0o644);
}

#[test]
fn a_change_as_long_and_as_old_as_the_index_is_found() {
    let folder = Folder::repository("racy", &[("a.txt", "one\n")]);
    // Written at the very time of the index, as an agent that is quick does.
    let index = File::open(folder.join(".git/index")).unwrap();
    let at = index.metadata().unwrap().modified().unwrap();
    let file = File::create(folder.join("a.txt")).unwrap();
    io::Write::write_all(&mut &file, b"one\n").unwrap();
    file.set_modified(at).unwrap();
    folder.git(&["update-index", "--refresh"]);
    let index = File::options().write(true).open(folder.join(".git/index"));
    index.unwrap().set_modified(at).unwrap();
    let turn = Turn::begin("racy", &folder);
    io::Write::write_all(&mut &File::create(folder.join("a.txt")).unwrap(), b"two\n").unwrap();
    File::options()
        .write(true)
        .open(folder.join("a.txt"))
        .unwrap()
        .set_modified(at)
        .unwrap();
    assert_eq!(turn.changed(), [one("a.txt", What::Modified, (1, 1))]);
}

#[test]
fn what_was_left_behind_goes_and_what_is_used_stays() {
    let files = [("used/a", ""), ("left/a", ""), ("young/a", "")];
    let kept = Folder::new("tidy", &files);
    let day = Duration::from_hours(24);
    for name in ["used", "left"] {
        let of = File::open(kept.join(name)).unwrap();
        of.set_modified(SystemTime::now() - 2 * day).unwrap();
    }
    tidy(&kept, &["used".into()], day);
    let left = ["used", "left", "young"].map(|name| kept.join(name).exists());
    assert_eq!(left, [true, false, true]);
    tidy(&kept.join("none"), &[], day);
}

#[test]
fn what_is_ignored_from_now_on_did_not_go() {
    let folder = Folder::repository("ignores", &[("a.txt", "a\n")]);
    fs::write(folder.join(".env"), "key\n").unwrap();
    fs::write(folder.join("gone"), "a\n").unwrap();
    fs::create_dir(folder.join("target")).unwrap();
    for name in ["target/0", "target/1"] {
        fs::write(folder.join(name), "one\ntwo\n").unwrap();
    }
    File::create(folder.join("target/large"))
        .and_then(|file| file.set_len(LARGE + 1))
        .unwrap();
    let turn = Turn::begin("ignores", &folder);
    fs::write(folder.join(".gitignore"), "target\n.env\ngone\n").unwrap();
    let ignore = || one(".gitignore", What::Added, (3, 0));
    assert_eq!(turn.changed(), [ignore()]);
    // They are followed on, and what is new among them is left alone.
    fs::write(folder.join(".env"), "other\n").unwrap();
    fs::write(folder.join("target/2"), "a\n").unwrap();
    fs::remove_file(folder.join("gone")).unwrap();
    let env = || one(".env", What::Modified, (1, 1));
    let gone = one("gone", What::Deleted, (0, 1));
    assert_eq!(turn.changed(), [env(), ignore(), gone]);

    // So they are in the turn after it.
    let turn = turn.next();
    assert_eq!(turn.changed(), []);
    fs::write(folder.join("target/1"), "one\n").unwrap();
    assert_eq!(turn.changed(), [one("target/1", What::Modified, (0, 1))]);
}

#[test]
fn what_is_ignored_no_more_is_not_new() {
    let folder = Folder::repository(
        "unignores",
        &[("a.txt", "a\n"), (".gitignore", "target\n*.log\n")],
    );
    fs::create_dir_all(folder.join("target/deep")).unwrap();
    for name in ["target/0", "target/deep/1", "a.log", "b.log"] {
        fs::write(folder.join(name), "one\n").unwrap();
    }
    std::thread::sleep(Duration::from_millis(20));
    let turn = Turn::begin("unignores", &folder);
    std::thread::sleep(Duration::from_millis(20));
    fs::write(folder.join(".gitignore"), "").unwrap();
    assert_eq!(turn.changed(), [one(".gitignore", What::Modified, (0, 2))]);
    // Nor as it is added.
    folder.git(&["add", "-A"]);
    assert_eq!(turn.changed(), [one(".gitignore", What::Modified, (0, 2))]);
    // What was written in the turn is.
    fs::write(folder.join("target/0"), "two\n").unwrap();
    fs::write(folder.join("target/2"), "two\n").unwrap();
    let added = |path| one(path, What::Added, (1, 0));
    let ignore = one(".gitignore", What::Modified, (0, 2));
    let changed = [ignore, added("target/0"), added("target/2")];
    assert_eq!(turn.changed(), changed);

    let turn = turn.next();
    assert_eq!(turn.changed(), []);
    std::thread::sleep(Duration::from_millis(20));
    fs::write(folder.join("a.log"), "two\n").unwrap();
    assert_eq!(turn.changed(), [added("a.log")]);
}

#[test]
fn an_ignored_file_that_is_added_all_the_same_is_new() {
    let files = [("a.txt", "a\n"), (".gitignore", "*.log\n")];
    let folder = Folder::repository("forced", &files);
    let turn = Turn::begin("forced", &folder);
    std::thread::sleep(Duration::from_millis(20));
    for name in ["a.log", "b.log"] {
        fs::write(folder.join(name), "one\n").unwrap();
    }
    assert_eq!(turn.changed(), []);
    folder.git(&["add", "-f", "a.log"]);
    assert_eq!(turn.changed(), [one("a.log", What::Added, (1, 0))]);
}

#[test]
fn a_look_writes_only_what_the_turn_changed_and_only_once() {
    let folder = Folder::repository("writes", &[("a.txt", "a\n")]);
    // No two are the same, nor shorter as they are packed.
    let noise = |seed: u64| {
        let mut state = seed;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_le_bytes()
        };
        (0..1 << 16).flat_map(|_| next()).collect::<Vec<u8>>()
    };
    let size = |kept: &Path| -> usize { all_in(kept).values().map(|(is, _)| is.len()).sum() };
    for number in 1..=4 {
        fs::write(folder.join(format!("{number}")), noise(number)).unwrap();
    }
    let turn = Turn::begin("writes", &folder);
    let before = size(&turn.kept);
    assert!(before > 4 << 19, "{before}");
    fs::write(folder.join("a.txt"), "b\n").unwrap();
    let now = turn.now();
    let more = size(&turn.kept) - before;
    assert!(more < 20_000, "{more}");
    drop(now);

    fs::write(folder.join("5"), noise(5)).unwrap();
    drop(turn.now());
    let before = size(&turn.kept);
    let now = turn.now();
    assert_eq!(now.status().unwrap().files.len(), 2);
    let more = size(&turn.kept) - before;
    assert!(more < 20_000, "{more}");
}

#[test]
fn to_add_a_file_does_not_change_it() {
    let folder = Folder::repository(
        "adds",
        &[
            ("a.txt", "a\n"),
            ("b.dat", "b\n"),
            (".gitattributes", "*.dat filter=up\n"),
        ],
    );
    for (name, value) in [("clean", "tr b B"), ("smudge", "tr B b")] {
        folder.git(&["config", &format!("filter.up.{name}"), value]);
    }
    folder.git(&["add", "--renormalize", "-A"]);
    folder.git(&["commit", "-qm", "Second"]);
    // As in a fresh checkout, git has yet to see that nothing changed.
    fs::write(folder.join("b.dat"), "b\n").unwrap();
    let file = File::create(folder.join("large")).unwrap();
    file.set_len(LARGE + 1).unwrap();
    let turn = Turn::begin("adds", &folder);
    folder.git(&["status"]);
    assert_eq!(turn.changed(), []);
    folder.git(&["add", "-A"]);
    assert_eq!(turn.changed(), []);
    folder.git(&["commit", "-qm", "Third"]);
    assert_eq!(turn.changed(), []);
    fs::write(folder.join("b.dat"), "b\nc\n").unwrap();
    file.set_len(LARGE + 2).unwrap();
    let changed = [
        one("b.dat", What::Modified, (1, 0)),
        ("large".to_owned(), What::Modified, None),
    ];
    assert_eq!(turn.changed(), changed);
}

#[test]
fn a_conflict_elsewhere_does_not_keep_a_folder_from_being_noted() {
    let files = [("app/a.txt", "a\n"), ("both", "one\n")];
    let folder = Folder::repository("conflict", &files);
    folder.git(&["checkout", "-qb", "other"]);
    for (branch, says) in [("other", "two\n"), ("main", "three\n")] {
        folder.git(&["checkout", "-q", branch]);
        fs::write(folder.join("both"), says).unwrap();
        folder.git(&["commit", "-qam", branch]);
    }
    let merge = Command::new("git")
        .current_dir(&*folder)
        .args(["merge", "-q", "other"])
        .output();
    assert!(!merge.unwrap().status.success());
    let app = folder.join("app");
    let turn = Turn::begin("conflict", &app);
    fs::write(app.join("a.txt"), "b\n").unwrap();
    folder.git(&["add", "-A"]);
    assert_eq!(turn.changed(), [one("a.txt", What::Modified, (1, 1))]);
}

#[test]
fn a_turn_is_told_of_after_the_repository_was_pruned() {
    let folder = Folder::repository("prunes", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    fs::write(folder.join("a.txt"), "staged\n").unwrap();
    folder.git(&["add", "a.txt"]);
    let turn = Turn::begin("prunes", &folder);
    fs::write(folder.join("a.txt"), "again\n").unwrap();
    fs::write(folder.join("b.txt"), "again\n").unwrap();
    let ended = turn.end().unwrap();
    folder.git(&["add", "-A"]);
    folder.git(&["prune", "--expire=now"]);
    let place = turn.place();
    let turn = place.since(&folder, &turn.began, Some(&ended)).unwrap();
    let both = ["a.txt", "b.txt"].map(|path| one(path, What::Modified, (1, 1)));
    assert_eq!(told(&turn), both);
}

#[test]
fn a_look_that_was_cut_off_leaves_nothing_after_the_next_start() {
    let files = [
        ("used/now-0-1/files/a", "a"),
        ("used/scratch-0-2/index", "a"),
        ("used/files/a", "a"),
    ];
    let kept = Folder::new("cut-look", &files);
    tidy(&kept, &["used".into()], Duration::from_hours(24));
    let left: Vec<_> = fs::read_dir(kept.join("used")).unwrap().flatten().collect();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].file_name(), "files");
}

#[test]
fn a_checkout_of_many_files_is_told_of_and_copies_none() {
    let folder = Folder::repository("checkout", &[("a.txt", "a\n"), ("x", "a\n")]);
    folder.git(&["checkout", "-qb", "other"]);
    folder.git(&["rm", "-q", "x"]);
    fs::create_dir(folder.join("x")).unwrap();
    for file in 0..500 {
        fs::write(folder.join(format!("x/{file}")), format!("{file}\n")).unwrap();
    }
    // What a filter changes is noted as it is on the disk.
    fs::write(folder.join("up.dat"), "b\n").unwrap();
    fs::write(folder.join(".gitattributes"), "*.dat filter=up\n").unwrap();
    for (name, value) in [("clean", "tr b B"), ("smudge", "tr B b")] {
        folder.git(&["config", &format!("filter.up.{name}"), value]);
    }
    folder.git(&["add", "-A"]);
    folder.git(&["commit", "-qm", "Many"]);
    folder.git(&["checkout", "-q", "main"]);
    let turn = Turn::begin("checkout", &folder);
    folder.git(&["checkout", "-q", "other"]);
    fs::write(folder.join("x/0"), "mine\n").unwrap();
    let store = turn.place().files();
    let before = all_in(&store).len();
    let now = turn.now();
    let changed = told(&now);
    assert_eq!(changed.len(), 500 + 3);
    assert!(changed.contains(&one("x/0", What::Added, (1, 0))));
    let patch = now.patch("up.dat", None).unwrap();
    assert!(matches!(&patch.lines[1], PatchLine::Code(line) if line.text == "b"));
    assert!(all_in(&store).len() - before < 10);
    drop(now);

    // The turn after it goes on from there.
    let turn = turn.next();
    assert_eq!(turn.changed(), []);
    fs::write(folder.join("x/1"), "mine\n").unwrap();
    assert_eq!(turn.changed(), [one("x/1", What::Modified, (1, 1))]);
    folder.git(&["checkout", "-qf", "main"]);
    let back = turn.now().status().unwrap().files;
    assert_eq!(back.len(), changed.len());
}

#[test]
fn a_repository_that_is_ignored_no_more_is_not_new() {
    let files = [(".gitignore", "vendor\nother\n")];
    let folder = Folder::repository("vendor", &files);
    for name in ["vendor", "other"] {
        fs::create_dir(folder.join(name)).unwrap();
        folder.git(&["-C", name, "init", "-q"]);
        fs::write(folder.join(name).join("a.txt"), "a\n").unwrap();
        folder.git(&["-C", name, "add", "-A"]);
        folder.git(&["-C", name, "commit", "-qm", "First"]);
    }
    std::thread::sleep(Duration::from_millis(20));
    let turn = Turn::begin("vendor", &folder);
    std::thread::sleep(Duration::from_millis(20));
    fs::write(folder.join(".gitignore"), "").unwrap();
    let ignore = || one(".gitignore", What::Modified, (0, 2));
    assert_eq!(turn.changed(), [ignore()]);
    // One that something was written in is told of.
    fs::write(folder.join("other/a.txt"), "b\n").unwrap();
    let other = one("other", What::Added, (1, 0));
    assert_eq!(turn.changed(), [ignore(), other]);
}

#[test]
fn settings_the_app_was_started_with_hold_too() {
    let ours = vec![("core.fsmonitor".to_owned(), "false".into())];
    let env = after(2, ours);
    let env: Vec<_> = env.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        env,
        ["GIT_CONFIG_COUNT", "GIT_CONFIG_KEY_2", "GIT_CONFIG_VALUE_2"]
    );
    let count = after(2, Vec::new());
    assert_eq!(count, [("GIT_CONFIG_COUNT".to_owned(), "2".into())]);
}
