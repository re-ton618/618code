use std::fs;
use std::process::Command;
use std::time::{Instant, SystemTime};

use super::*;
use crate::git::noted::Place;
use crate::git::{ignored, names, patch, status, touched};
use crate::testing::Folder;

#[test]
fn a_git_works_where_it_is_started_whatever_the_app_was() {
    let index = Env::default().with("GIT_INDEX_FILE", "mine");
    let command = command(&index, &[], Path::new("."));
    let is = |name: &str| {
        let mut all = command.get_envs();
        all.find(|(of, _)| *of == name)
            .unwrap()
            .1
            .map(OsStr::to_owned)
    };
    assert_eq!(is("GIT_DIR"), None);
    assert_eq!(is("GIT_OBJECT_DIRECTORY"), None);
    assert_eq!(is("GIT_INDEX_FILE"), Some("mine".into()));
    // All that git itself says are of one repository, but how many settings
    // the app was started with: those go on.
    let folder = Folder::new("local-vars", &[("a", "")]);
    let vars = all(&folder, &["rev-parse", "--local-env-vars"]).unwrap();
    let vars = String::from_utf8(vars).unwrap();
    for name in vars.lines().filter(|name| *name != "GIT_CONFIG_COUNT") {
        assert!(ELSEWHERE.contains(&name), "{name} is passed on");
    }
}

#[test]
fn settings_the_app_was_started_with_hold_too() {
    let env = after(2, &[("core.fsmonitor".into(), "false".into())]);
    let env: Vec<_> = env.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        env,
        ["GIT_CONFIG_COUNT", "GIT_CONFIG_KEY_2", "GIT_CONFIG_VALUE_2"]
    );
    assert_eq!(after(2, &[]), [("GIT_CONFIG_COUNT".to_owned(), "2".into())]);
}

#[test]
fn a_git_that_hangs_is_given_up() {
    let folder = Folder::repository("hangs", &[("a.txt", "a\n")]);
    let began = Instant::now();
    // It hangs in something it started, which has its pipes too.
    let args = ["-c", "alias.hang=!sleep 60", "hang"];
    let patience = Duration::from_millis(200);
    let ran = run_for(patience, &Env::default(), &folder, args, Vec::new(), 10);
    assert_eq!(ran.err().unwrap().as_str(), "Git did not answer.");
    assert!(began.elapsed() < Duration::from_secs(30));
}

/// The path as a shell takes it, which git brings its own of on Windows.
fn in_a_shell(path: &Path) -> String {
    path.to_str().unwrap().replace('\\', "/")
}

/// Where a command of a repository's leaves that it ran.
struct Trap(Folder);

impl Trap {
    /// `name` is one test's alone.
    fn new(name: &str) -> Self {
        Self(Folder::new(&format!("{name}-ran"), &[("none", "")]))
    }

    /// A command that says it was `by` this, and passes on what it is given.
    fn command(&self, by: &str) -> String {
        format!("touch '{}'; cat; :", in_a_shell(&self.0.join(by)))
    }

    fn ran(&self) -> Vec<String> {
        let ran = fs::read_dir(&*self.0).unwrap().flatten();
        let ran = ran.map(|of| of.file_name().into_string().unwrap());
        let mut ran: Vec<_> = ran.filter(|name| name != "none").collect();
        ran.sort();
        ran
    }
}

/// Has git read the file anew: it is as long as it was, and newer.
fn touch(file: &Path) {
    let later = SystemTime::now() + Duration::from_secs(3);
    let file = fs::File::options().write(true).open(file).unwrap();
    file.set_modified(later).unwrap();
}

/// All that the app does with `git` in a folder by itself.
fn look_at(folder: &Path, name: &str) {
    status(folder).unwrap();
    patch(folder, "a.txt", None).unwrap();
    patch(folder, "new.txt", None).unwrap();
    names(folder).unwrap();
    touched(folder).unwrap();
    ignored(folder, &["a.txt".to_owned()]);
    let kept = Folder::new(&format!("{name}-kept"), &[]);
    let place = Place::new(&kept, "1");
    place.make().unwrap();
    let began = place.note(folder, None).unwrap();
    fs::write(folder.join("new.txt"), "c\n").unwrap();
    let now = place.since(folder, &began, None).unwrap();
    assert_eq!(now.status().unwrap().files.len(), 1);
    now.patch("new.txt", None).unwrap();
    place.note(folder, Some(&began)).unwrap();
}

#[test]
fn nothing_runs_that_a_repository_names() {
    let trap = Trap::new("hostile");
    let files = [
        ("a.txt", "a\n"),
        ("b.txt", "b\n"),
        ("c.txt", "c\n"),
        ("d.txt", "d\n"),
        ("e.txt", "e\n"),
        (
            ".gitattributes",
            "a.txt filter=own diff=own\nb.txt filter=included\nc.txt filter=worktree\n\
             d.txt filter=a=b.c\ne.txt filter=long\nnew.txt filter=own diff=own\n",
        ),
    ];
    let folder = Folder::repository("hostile", &files);
    let set = |name: &str, by: &str| folder.git(&["config", name, &trap.command(by)]);
    for name in [
        "core.fsmonitor",
        "core.pager",
        "core.sshCommand",
        "core.askPass",
        "core.editor",
        "core.alternateRefsCommand",
        "pager.diff",
        "pager.status",
        "diff.external",
        "diff.own.command",
        "diff.own.textconv",
        "filter.own.clean",
        "filter.own.smudge",
        "filter.long.process",
        "filter.a=b.c.clean",
        "hook.own.command",
        "credential.helper",
        "gc.recentObjectsHook",
        "interactive.diffFilter",
        "alias.status",
        "alias.diff",
    ] {
        set(name, name);
    }
    folder.git(&["config", "hook.own.event", "post-index-change"]);
    folder.git(&["config", "filter.own.required", "true"]);
    let included = folder.join(".git/more");
    let clean = trap.command("included").replace('\'', "\\\"");
    let included_has = format!("[filter \"included\"]\n\tclean = \"{clean}\"\n");
    fs::write(&included, included_has).unwrap();
    folder.git(&["config", "include.path", "more"]);
    folder.git(&["config", "extensions.worktreeConfig", "true"]);
    let clean = trap.command("worktree");
    folder.git(&["config", "--worktree", "filter.worktree.clean", &clean]);
    fs::write(folder.join("new.txt"), "a\n").unwrap();
    // It is run by a git that is not kept from it.
    for name in ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"] {
        touch(&folder.join(name));
    }
    folder.git(&["status"]);
    let could = [
        "core.fsmonitor",
        "filter.a=b.c.clean",
        "filter.long.process",
        "filter.own.clean",
        "included",
        "worktree",
    ];
    let ran = trap.ran();
    for by in could {
        assert!(ran.iter().any(|of| of == by), "{by} is no trap: {ran:?}");
        fs::remove_file(trap.0.join(by)).unwrap();
    }
    for by in trap.ran() {
        fs::remove_file(trap.0.join(by)).unwrap();
    }

    for name in ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"] {
        touch(&folder.join(name));
    }
    look_at(&folder, "hostile");
    assert!(trap.ran().is_empty(), "{:?}", trap.ran());
}

#[test]
fn a_folder_that_has_what_a_repository_has_is_none() {
    let trap = Trap::new("bare");
    let folder = Folder::repository("bare", &[("docs/guide.md", "a\n"), ("a.log", "")]);
    let docs = folder.join("docs");
    folder.git(&["init", "-q", "--bare", "docs"]);
    let command = trap.command("bare");
    folder.git(&["config", "-f", "docs/config", "core.fsmonitor", &command]);
    folder.git(&["config", "-f", "docs/config", "core.bare", "false"]);
    folder.git(&["config", "-f", "docs/config", "core.worktree", "."]);
    folder.git(&["-C", "docs", "add", "guide.md"]);
    folder.git(&["-C", "docs", "ls-files", "--others"]);
    assert_eq!(trap.ran(), ["bare"]);
    fs::remove_file(trap.0.join("bare")).unwrap();

    let items = crate::files::list(&docs).unwrap();
    assert!(items.iter().any(|item| item.name.as_str() == "guide.md"));
    drop((status(&docs), names(&docs), touched(&docs)));
    assert!(trap.ran().is_empty());
}

#[test]
fn nothing_runs_that_a_repository_within_names() {
    let trap = Trap::new("nested");
    let folder = Folder::repository("nested", &[("a.txt", "a\n"), ("lib/a.txt", "a\n")]);
    let lib = folder.join("lib");
    fs::write(lib.join(".gitattributes"), "* filter=own\n").unwrap();
    // One more in that one.
    for (at, within) in [("lib/deep", None), ("lib", Some("deep"))] {
        fs::create_dir_all(folder.join(at)).unwrap();
        folder.git(&["-C", at, "init", "-q"]);
        fs::write(folder.join(at).join("f.txt"), "f\n").unwrap();
        fs::write(folder.join(at).join(".gitattributes"), "* filter=own\n").unwrap();
        let add = ["-C", at, "-c", "advice.addEmbeddedRepo=false", "add", "-A"];
        folder.git(&add);
        folder.git(&["-C", at, "commit", "-qm", "First"]);
        assert!(within.is_none_or(|of| folder.join(at).join(of).is_dir()));
    }
    folder.git(&["rm", "-rq", "--cached", "lib"]);
    folder.git(&["-c", "advice.addEmbeddedRepo=false", "add", "-A"]);
    folder.git(&["commit", "-qm", "Second"]);
    for at in ["lib", "lib/deep"] {
        let by = at.replace('/', "-");
        let set = ["-C", at, "config", "filter.own.clean", &trap.command(&by)];
        folder.git(&set);
        let by = format!("{by}-monitor");
        folder.git(&["-C", at, "config", "core.fsmonitor", &trap.command(&by)]);
        touch(&folder.join(at).join("f.txt"));
    }
    folder.git(&["diff", "HEAD"]);
    let all = ["lib", "lib-deep", "lib-deep-monitor", "lib-monitor"];
    assert_eq!(trap.ran(), all);
    for by in all {
        fs::remove_file(trap.0.join(by)).unwrap();
    }
    fs::write(folder.join("new.txt"), "a\n").unwrap();
    // Those of a folder of it, too: a diff goes through all there is.
    fs::create_dir(folder.join("src")).unwrap();
    for at in ["lib/f.txt", "lib/deep/f.txt"] {
        touch(&folder.join(at));
    }
    status(&folder.join("src")).unwrap();
    look_at(&folder, "nested");
    assert!(trap.ran().is_empty(), "{:?}", trap.ran());
}

/// Makes `at` in the folder a repository whose only file has a filter that
/// says it was `by` this.
fn nest(folder: &Folder, trap: &Trap, at: &str, by: &str) {
    fs::create_dir_all(folder.join(at)).unwrap();
    fs::write(folder.join(at).join("f.txt"), "f\n").unwrap();
    fs::write(folder.join(at).join(".gitattributes"), "* filter=own\n").unwrap();
    folder.git(&["-C", at, "init", "-q"]);
    folder.git(&["-C", at, "add", "f.txt", ".gitattributes"]);
    folder.git(&["-C", at, "commit", "-qm", "First"]);
    let set = ["-C", at, "config", "filter.own.clean", &trap.command(by)];
    folder.git(&set);
}

#[test]
fn a_repository_within_is_found_where_its_files_are_said_to_be() {
    let trap = Trap::new("elsewhere");
    let folder = Folder::repository("elsewhere", &[("a.txt", "a\n")]);
    let set = |at: &str, to: &str| folder.git(&["-C", at, "config", "core.worktree", to]);
    // In what `files` has, that is; and in what `files/lib` says is its own.
    nest(&folder, &trap, "files/lib/more/deep", "deep");
    nest(&folder, &trap, "files/lib", "lib");
    let add = ["-c", "advice.addEmbeddedRepo=false", "add"];
    let within = |at, what| folder.git(&[&["-C", at], &add[..], &[what]].concat());
    fs::write(folder.join("files/a.txt"), "a\n").unwrap();
    for name in ["f.txt", ".gitattributes"] {
        fs::copy(
            folder.join("files/lib").join(name),
            folder.join("files/lib/more").join(name),
        )
        .unwrap();
    }
    set("files/lib", "../more");
    within("files/lib", "deep");
    folder.git(&["-C", "files/lib", "commit", "-qm", "Second"]);
    set(".", "../files");
    within(".", ".");
    folder.git(&["commit", "-qm", "Second"]);
    let touched = || {
        touch(&folder.join("files/lib/more/deep/f.txt"));
        touch(&folder.join("files/lib/more/f.txt"));
    };
    touched();
    folder.git(&["diff", "HEAD"]);
    assert_eq!(trap.ran(), ["deep", "lib"]);
    for by in trap.ran() {
        fs::remove_file(trap.0.join(by)).unwrap();
    }
    touched();
    status(&folder).unwrap();
    super::super::touched(&folder).unwrap();
    patch(&folder, "lib", None).unwrap();
    let kept = Folder::new("elsewhere-kept", &[]);
    let place = Place::new(&kept, "1");
    place.make().unwrap();
    let began = place.note(&folder, None).unwrap();
    place.since(&folder, &began, None).unwrap();
    assert!(trap.ran().is_empty(), "{:?}", trap.ran());
}

#[test]
fn repositories_that_lead_to_each_other_are_not_followed() {
    let trap = Trap::new("round");
    let folder = Folder::repository("round", &[("a.txt", "a\n")]);
    nest(&folder, &trap, "lib", "lib");
    let add = ["-c", "advice.addEmbeddedRepo=false", "add", "lib"];
    folder.git(&add);
    // Its files are those around it, itself among them.
    let head = ["-C", "lib", "rev-parse", "HEAD"];
    let head = Command::new("git")
        .current_dir(&*folder)
        .args(head)
        .output();
    let head = String::from_utf8(head.unwrap().stdout).unwrap();
    let entry = format!("{REPOSITORY},{},lib", head.trim());
    folder.git(&["-C", "lib", "update-index", "--add", "--cacheinfo", &entry]);
    folder.git(&["-C", "lib", "config", "core.worktree", "../.."]);
    let why = status(&folder).unwrap_err();
    assert!(why.contains("leads back"), "{why}");
}

#[test]
fn a_file_that_is_called_as_an_option_is_none() {
    let reads = |args: &[&str]| Env::default().reads(args);
    assert!(reads(&["diff", STAYS_OUT, "--", "a"]) == Reads::Files);
    assert!(reads(&["diff", "--", STAYS_OUT]) == Reads::Repositories);
}

/// Where the user's settings are those at `config`, and the system has none.
fn the_users(config: &Path) -> Env {
    let env = Env::default().with("GIT_CONFIG_GLOBAL", config);
    env.with("GIT_CONFIG_NOSYSTEM", "1")
}

#[test]
fn an_extension_of_git_lfs_is_the_users_or_does_nothing() {
    let trap = Trap::new("extension");
    let files = [("a.txt", "a\n"), (".gitattributes", "a.txt filter=lfs\n")];
    let folder = Folder::repository("extension", &files);
    // Reads its settings and runs its extensions as Git LFS 3.7 does.
    let lfs = folder.join(".git/lfs");
    let script = "#!/bin/sh\nall=$(git config -l)\nnames=$(echo \"$all\" | sed -n \
        's/^\\(lfs\\.extension\\.[^.=]*\\.clean\\)=.*/\\1/p' | sort -u)\nfor name in $names; do\n  \
        does=$(echo \"$all\" | grep \"^$name=\" | tail -n 1 | cut -d= -f2-)\n  \
        $does </dev/null >/dev/null || exit 1\ndone\ncat\n";
    fs::write(&lfs, script).unwrap();
    let config = folder.join(".git/users");
    let users = |name: &str, does: &str| {
        folder.git(&["config", "-f", config.to_str().unwrap(), name, does]);
    };
    users("filter.lfs.clean", &format!("sh '{}'", in_a_shell(&lfs)));
    users("filter.lfs.required", "true");
    let ran = |by: &str| format!("touch {}", in_a_shell(&trap.0.join(by)));
    users("lfs.extension.users.clean", &ran("users"));
    folder.git(&["config", "lfs.extension.users.clean", &ran("in-its-place")]);
    folder.git(&["config", "lfs.extension.own.clean", &ran("own")]);
    let line = format!("a\nlfs.extension.line.clean={}", ran("line"));
    folder.git(&["config", "some.thing", &line]);
    let named = format!("lfs.extension.named.clean={} .thing", ran("named"));
    folder.git(&["config", &named, "a"]);
    let env = the_users(&config);
    let look = |settings: &[(OsString, OsString)]| {
        touch(&folder.join("a.txt"));
        let args = ["diff", "HEAD", "--raw"];
        let command = command(&env, settings, &folder);
        let ran = start(PATIENCE, command, &folder, args, Vec::new(), 100).unwrap();
        assert_eq!(ran.code, 0, "{}", ran.complaint);
        let all = trap.ran();
        for by in &all {
            fs::remove_file(trap.0.join(by)).unwrap();
        }
        all
    };
    // As a git that is not kept from it has them.
    assert_eq!(look(&[]), ["in-its-place", "line", "named", "own"]);
    let settings = settings(PATIENCE, &env, &folder, &["diff"]).unwrap();
    assert_eq!(look(&settings), ["users"]);
}

#[test]
fn a_filter_of_the_users_goes_on_and_no_repository_has_another_in_its_place() {
    let trap = Trap::new("users");
    let files = [
        ("a.txt", "a\n"),
        ("b.txt", "b\n"),
        (".gitattributes", "a.txt filter=lfs\nb.txt filter=other\n"),
    ];
    let folder = Folder::repository("users", &files);
    let users = Folder::new("users-home", &[]);
    fs::create_dir(&*users).unwrap();
    let config = users.join("config");
    let set = |name: &str, by: &str| {
        let file = config.to_str().unwrap();
        folder.git(&["config", "-f", file, name, &trap.command(by)]);
    };
    set("filter.lfs.clean", "users");
    set("filter.other.clean", "users-other");
    folder.git(&["config", "filter.lfs.clean", &trap.command("own")]);
    let env = the_users(&config);
    for (unfiltered, runs) in [(false, &["users", "users-other"][..]), (true, &[])] {
        for name in ["a.txt", "b.txt"] {
            touch(&folder.join(name));
        }
        let env = Env {
            unfiltered,
            ..env.clone()
        };
        let args = ["diff", "HEAD", "--raw"];
        let ran = run_for(PATIENCE, &env, &folder, args, Vec::new(), u64::MAX).unwrap();
        assert_eq!(ran.code, 0);
        assert_eq!(trap.ran(), runs);
        for by in trap.ran() {
            fs::remove_file(trap.0.join(by)).unwrap();
        }
    }
}
