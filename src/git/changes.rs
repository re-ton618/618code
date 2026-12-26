//! How a folder differs from its last commit: which files, and what in one
//! of them. A file git was not told of counts as added.

use std::panic::resume_unwind;
use std::path::Path;
use std::thread;

use nsh_core::prelude::SharedString;

use super::branch;
use super::run::{Output, STAYS_OUT, all, run};
use crate::agent::{Change, DiffLine};
use crate::files::{self, MOST_BYTES, clipped};

/// The most that is read, in bytes, to count the lines of files git does not
/// know: a folder of what someone else wrote may have any number of them.
const MOST_COUNTED: u64 = 32 * 1024 * 1024;
/// The most lines of a patch that are shown.
const MOST_LINES: usize = 20_000;
/// What a tab in a line is shown as.
const TAB: &str = "    ";
/// How every diff is asked for, whatever the user's own settings say: by
/// git's own differ, of this folder alone and with paths from it on.
pub(super) const PLAIN: [&str; 8] = [
    "--no-color",
    "--submodule=short",
    "--no-ext-diff",
    "--no-textconv",
    "--find-renames",
    "--relative",
    "--src-prefix=a/",
    "--dst-prefix=b/",
];

/// What happened to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum What {
    Added,
    Modified,
    Deleted,
    Renamed,
}

impl What {
    pub(crate) const fn letter(self) -> &'static str {
        match self {
            Self::Added => "A",
            Self::Modified => "M",
            Self::Deleted => "D",
            Self::Renamed => "R",
        }
    }

    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Modified => "modified",
            Self::Deleted => "deleted",
            Self::Renamed => "renamed",
        }
    }
}

/// A file that differs from the last commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Changed {
    /// From the folder on, as all paths here.
    pub(crate) path: SharedString,
    /// Where it was, if it was renamed.
    pub(crate) was: Option<SharedString>,
    pub(crate) what: What,
    /// How many lines were added and removed; none of what is no text.
    pub(crate) lines: Option<(u32, u32)>,
}

/// How a folder stands, or how it changed between two moments: no branch is
/// told of then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Status {
    pub(crate) branch: SharedString,
    /// By their paths.
    pub(crate) files: Vec<Changed>,
}

impl Status {
    pub(crate) fn file(&self, path: &str) -> Option<&Changed> {
        let at = self
            .files
            .binary_search_by(|file| file.path.as_str().cmp(path));
        Some(&self.files[at.ok()?])
    }

    /// How many lines were added and removed in all of them whose lines are
    /// counted.
    pub(crate) fn lines(&self) -> (u32, u32) {
        let lines = self.files.iter().filter_map(|file| file.lines);
        lines.fold((0, 0), plus)
    }
}

/// How a file changed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Patch {
    /// None where nothing changed that is to be seen in lines.
    pub(crate) lines: Vec<PatchLine>,
    /// How many were added and removed; none of what is no text.
    pub(crate) count: Option<(u32, u32)>,
    /// There are more of them.
    pub(crate) cut: bool,
    /// Git tells of a change, though no line may have.
    pub(crate) differs: bool,
}

/// A line of a patch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PatchLine {
    /// Another place in the file begins: which lines it is of, and what they
    /// are in.
    Place {
        lines: (u32, u32),
        within: SharedString,
    },
    Code(DiffLine),
}

/// How `folder` stands against its last commit, or why there is no telling.
pub(crate) fn status(folder: &Path) -> Result<Status, SharedString> {
    let base = base(folder)?;
    let mut args = vec!["diff", &base, "--raw", "--numstat", "-z"];
    args.extend(PLAIN);
    // At once: each takes a while in a large folder.
    let (known, unknown) = thread::scope(|scope| {
        let unknown = scope.spawn(|| unknown(folder, None));
        (all(folder, &args), unknown.join())
    });
    let unknown = unknown.unwrap_or_else(|panic| resume_unwind(panic))?;
    let mut files = changed(&known?);
    let mut left = MOST_COUNTED;
    for path in unknown {
        let file = folder.join(&path);
        let lines = match file.symlink_metadata() {
            // As git has it, where it leads to.
            Ok(of) if of.is_symlink() => Some(1),
            Ok(of) if of.len() <= MOST_BYTES.min(left) => {
                left -= of.len();
                files::count_lines(&file)
            }
            _ => None,
        };
        files.push(Changed {
            path: path.into(),
            was: None,
            what: What::Added,
            lines: lines.map(|lines| (lines, 0)),
        });
    }
    files.sort_unstable_by(|one, other| one.path.as_str().cmp(&other.path));
    Ok(Status {
        branch: branch(folder).into(),
        files,
    })
}

/// How the file at `path`, which was at `was`, differs from the last commit.
pub(crate) fn patch(folder: &Path, path: &str, was: Option<&str>) -> Result<Patch, SharedString> {
    let base = base(folder)?;
    // Only one that is a repository has anything to go into.
    let is_file = !folder.join(path).is_dir();
    let ask = |start: &[&str], paths: &[&str]| {
        let args = start
            .iter()
            .chain(&["--numstat", "--patch"])
            .chain(is_file.then_some(&STAYS_OUT))
            .chain(&PLAIN)
            .chain(&["--"])
            .chain(paths);
        run(folder, args, Vec::new(), MOST_BYTES)
    };
    let known: Vec<&str> = was.into_iter().chain([path]).collect();
    let mut output = ask(&["--literal-pathspecs", "diff", &base], &known)?;
    if output.written.is_empty() && !unknown(folder, Some(path))?.is_empty() {
        // Git would follow it, and not every link leads to a file.
        if let Ok(to) = folder.join(path).read_link() {
            return Ok(new_link(&to));
        }
        output = ask(&["diff", "--no-index"], &["/dev/null", path])?;
    }
    read_patch(&output)
}

/// The patch that `git diff --numstat --patch` wrote of one file.
pub(super) fn read_patch(output: &Output) -> Result<Patch, SharedString> {
    if output.code != 0 && output.written.is_empty() {
        return Err(output.why());
    }
    let written = String::from_utf8_lossy(&output.written);
    // The counts are over the patch, an empty line between.
    let (counts, patch) = written.split_once("\n\n").unwrap_or_default();
    let counts = counts.lines().map(|line| count(line).0);
    let mut patch = patch.split_inclusive('\n').collect::<Vec<_>>();
    // It was cut in the middle of one.
    if output.cut {
        patch.pop();
    }
    let mut lines = lines_of(&patch);
    let cut = output.cut || lines.len() > MOST_LINES;
    lines.truncate(MOST_LINES);
    Ok(Patch {
        lines,
        count: counts
            .into_iter()
            .try_fold((0, 0), |sum, of| Some(plus(sum, of?))),
        cut,
        differs: !patch.is_empty(),
    })
}

/// The change that a link to `to` is, which git was not told of.
fn new_link(to: &Path) -> Patch {
    let line = DiffLine {
        change: Change::Added,
        number: 1,
        text: to.to_string_lossy().into_owned().into(),
    };
    let place = PatchLine::Place {
        lines: (1, 1),
        within: SharedString::default(),
    };
    Patch {
        lines: vec![place, PatchLine::Code(line)],
        count: Some((1, 0)),
        cut: false,
        differs: true,
    }
}

/// The lines of a patch, without what names its files.
fn lines_of(patch: &[&str]) -> Vec<PatchLine> {
    let mut lines = Vec::new();
    // The numbers of the next line, while it is one of a file.
    let mut at: Option<(u32, u32)> = None;
    for line in patch {
        let line = line.trim_end_matches(['\n', '\r']);
        if line.starts_with("@@ ") {
            let (old, new, within) = place(line);
            at = Some((old.0, new.0));
            // Of the file as it is, or was where nothing is left of it.
            let (first, count) = if new.1 > 0 { new } else { old };
            lines.push(PatchLine::Place {
                lines: (first, first + count.saturating_sub(1)),
                within: within.to_owned().into(),
            });
            continue;
        }
        let Some((old, new)) = &mut at else {
            continue;
        };
        let (change, number) = match line.as_bytes().first() {
            Some(b'+') => (Change::Added, *new),
            Some(b'-') => (Change::Removed, *old),
            Some(b' ') | None => (Change::Same, *new),
            // The last line of the file has no end.
            Some(b'\\') => (Change::Same, 0),
            // Another file begins.
            _ => {
                at = None;
                continue;
            }
        };
        if number > 0 {
            *old += u32::from(change != Change::Added);
            *new += u32::from(change != Change::Removed);
        }
        lines.push(PatchLine::Code(DiffLine {
            change,
            number,
            text: clipped(line.get(1..).unwrap_or_default())
                .replace('\t', TAB)
                .into(),
        }));
    }
    lines
}

/// The first line and the count of each side, and what they are in, of
/// `@@ -12,7 +12,9 @@ fn main() {`.
fn place(header: &str) -> ((u32, u32), (u32, u32), &str) {
    let mut parts = header.splitn(5, ' ').skip(1);
    let mut range = || {
        let range = parts
            .next()
            .unwrap_or_default()
            .get(1..)
            .unwrap_or_default();
        // A count of one is not written.
        let (first, count) = range.split_once(',').unwrap_or((range, "1"));
        let number = |of: &str| of.parse().unwrap_or_default();
        (number(first), number(count))
    };
    let (old, new) = (range(), range());
    (old, new, parts.nth(1).unwrap_or_default())
}

/// Which of `names` in `folder` git is told to leave alone. None of them
/// where it leaves the folder itself alone: the user chose it all the same.
pub(crate) fn ignored(folder: &Path, names: &[String]) -> Vec<String> {
    // Not taken for a pattern that way.
    const HERE: &str = "./";
    let mut asked = Vec::new();
    for name in names.iter().map(String::as_str).chain(["."]) {
        asked.extend_from_slice(HERE.as_bytes());
        asked.extend_from_slice(name.as_bytes());
        asked.push(0);
    }
    let args = ["check-ignore", "-z", "--stdin"];
    let Ok(output) = run(folder, args, asked, u64::MAX) else {
        return Vec::new();
    };
    let named: Vec<String> = pieces(&output.written)
        .filter_map(|path| path.strip_prefix(HERE).map(str::to_owned))
        .collect();
    if named.last().is_some_and(|name| name == ".") {
        return Vec::new();
    }
    named
}

/// What to compare with: the last commit or, before the first one, nothing.
fn base(folder: &Path) -> Result<String, SharedString> {
    let head = run(
        folder,
        ["rev-parse", "--verify", "--quiet", "HEAD"],
        Vec::new(),
        64,
    )?;
    match head.code {
        0 => Ok("HEAD".to_owned()),
        // A tree of no files, which every repository has.
        1 => {
            let empty = all(folder, &["hash-object", "-t", "tree", "--stdin"])?;
            Ok(String::from_utf8_lossy(&empty).trim().to_owned())
        }
        _ => Err(head.why()),
    }
}

/// The files git was not told of, all of them or the one at `path`. A
/// repository within this one is no file.
fn unknown(folder: &Path, path: Option<&str>) -> Result<Vec<String>, SharedString> {
    let mut args = vec!["--literal-pathspecs", "ls-files", "--others"];
    args.extend(["--exclude-standard", "-z", "--"]);
    args.extend(path);
    let listed = all(folder, &args)?;
    let files = pieces(&listed).filter(|path| !path.ends_with('/'));
    Ok(files.collect())
}

/// The files `git diff --raw --numstat -z` tells of: first what happened to
/// each, then how many lines of each it was, in the same order.
pub(super) fn changed(written: &[u8]) -> Vec<Changed> {
    let mut files: Vec<Changed> = Vec::new();
    let mut pieces = pieces(written);
    let mut next = move || pieces.next().map(SharedString::from);
    let mut counted = 0;
    while let Some(piece) = next() {
        if piece.starts_with(':') {
            let letter = piece.rsplit(' ').next().and_then(|of| of.chars().next());
            let what = match letter {
                Some('A') => What::Added,
                Some('D') => What::Deleted,
                Some('R') => What::Renamed,
                _ => What::Modified,
            };
            let was = if what == What::Renamed { next() } else { None };
            let path = next().unwrap_or_default();
            files.push(Changed {
                path,
                was,
                what,
                lines: None,
            });
        } else {
            let (lines, path) = count(&piece);
            // A renamed one is told of by both its paths, after it.
            if path.is_empty() {
                next();
                next();
            }
            if let Some(file) = files.get_mut(counted) {
                file.lines = lines;
            }
            counted += 1;
        }
    }
    files
}

/// `3\t1\tsrc/a.rs`: the lines added and removed, and the path.
fn count(line: &str) -> (Option<(u32, u32)>, &str) {
    let mut parts = line.splitn(3, '\t');
    let mut number = || parts.next().and_then(|number| number.parse().ok());
    let (added, removed) = (number(), number());
    (added.zip(removed), parts.next().unwrap_or_default())
}

fn plus(sum: (u32, u32), of: (u32, u32)) -> (u32, u32) {
    (sum.0 + of.0, sum.1 + of.1)
}

/// What is between the zeros git ends each path with.
fn pieces(written: &[u8]) -> impl Iterator<Item = String> {
    let pieces = written.split(|&byte| byte == 0);
    pieces
        .filter(|piece| !piece.is_empty())
        .map(|piece| String::from_utf8_lossy(piece).into_owned())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::testing::Folder;

    type Told<'a> = (&'a str, What, Option<(u32, u32)>);

    fn told(status: &Status) -> Vec<Told<'_>> {
        let files = status.files.iter();
        files
            .map(|of| (of.path.as_str(), of.what, of.lines))
            .collect()
    }

    #[test]
    fn a_status_tells_what_happened_to_every_file() {
        // More than a name to git, where a file may be called so.
        const ODD: &str = if cfg!(windows) {
            "^not told.txt"
        } else {
            ":not told.txt"
        };
        let long = "one\ntwo\nthree\nfour\n";
        let folder = Folder::repository(
            "status",
            &[
                ("gone.txt", "a\nb\n"),
                ("old name.txt", long),
                ("src/main.rs", long),
                ("src/gr\u{fc}n.txt", "a\n"),
                ("logo", "a\0b"),
                (".gitignore", "target\n"),
            ],
        );
        assert_eq!(status(&folder).unwrap().files, []);

        fs::remove_file(folder.join("gone.txt")).unwrap();
        folder.git(&["mv", "old name.txt", "src/new name.txt"]);
        fs::write(folder.join("src/main.rs"), "one\n2\nthree\nfour\nfive\n").unwrap();
        fs::write(folder.join("src/gr\u{fc}n.txt"), "a\nb\n").unwrap();
        fs::write(folder.join("logo"), "a\0c").unwrap();
        fs::write(folder.join("staged.txt"), "new\n").unwrap();
        folder.git(&["add", "staged.txt"]);
        fs::write(folder.join(ODD), "a\nb").unwrap();
        fs::create_dir(folder.join("target")).unwrap();
        fs::write(folder.join("target/out"), "a").unwrap();

        let whole = status(&folder).unwrap();
        assert_eq!(whole.branch.as_str(), "main");
        assert_eq!(
            told(&whole),
            [
                (ODD, What::Added, Some((2, 0))),
                ("gone.txt", What::Deleted, Some((0, 2))),
                ("logo", What::Modified, None),
                ("src/gr\u{fc}n.txt", What::Modified, Some((1, 0))),
                ("src/main.rs", What::Modified, Some((2, 1))),
                ("src/new name.txt", What::Renamed, Some((0, 0))),
                ("staged.txt", What::Added, Some((1, 0))),
            ]
        );
        assert_eq!(whole.lines(), (6, 3));
        let renamed = whole.file("src/new name.txt").unwrap();
        assert_eq!(renamed.was.as_deref(), Some("old name.txt"));

        // A folder within it has paths of its own.
        let within = status(&folder.join("src")).unwrap();
        assert!(within.file("main.rs").is_some() && within.files.len() == 3);
    }

    /// The lines of a patch, as a person would write them down.
    fn written(patch: &Patch) -> Vec<String> {
        let lines = patch.lines.iter().map(|line| match line {
            PatchLine::Place { lines, within } => format!("{}-{} {within}", lines.0, lines.1),
            PatchLine::Code(DiffLine {
                change,
                number,
                text,
            }) => {
                let sign = match change {
                    Change::Same => ' ',
                    Change::Added => '+',
                    Change::Removed => '-',
                };
                format!("{sign}{number}|{text}")
            }
        });
        lines.collect()
    }

    #[test]
    fn a_patch_is_of_one_file_known_or_not() {
        let code = "fn a() {\n    1;\n    2;\n    3;\n    4;\n    5;\n}\n";
        let folder = Folder::repository(
            "patch",
            &[("a b.rs", code), ("same.txt", "a\n"), ("gone", "a")],
        );
        let patch = |path: &str| patch(&folder, path, None).unwrap();
        // What looks like the head of a file is a line all the same.
        let changed = code.replace("    4;\n", "\t4;\n++ b\n");
        fs::write(folder.join("a b.rs"), changed).unwrap();
        let changed = patch("a b.rs");
        assert_eq!(
            written(&changed),
            [
                "2-8 fn a() {",
                " 2|    1;",
                " 3|    2;",
                " 4|    3;",
                "-5|    4;",
                "+5|    4;",
                "+6|++ b",
                " 7|    5;",
                " 8|}",
            ]
        );
        assert_eq!((changed.count, changed.cut), (Some((2, 1)), false));

        // A name that is a pattern as well, where a file may have it.
        let name = if cfg!(windows) { "[a].txt" } else { "*.txt" };
        fs::write(folder.join(name), "new\n").unwrap();
        let new = patch(name);
        assert_eq!(
            (written(&new).as_slice(), new.count),
            (&["1-1 ", "+1|new"].map(String::from)[..], Some((1, 0)))
        );
        fs::remove_file(folder.join("gone")).unwrap();
        assert_eq!(
            written(&patch("gone")),
            ["1-1 ", "-1|a", " 0| No newline at end of file"]
        );
        fs::write(folder.join("logo"), "a\0b").unwrap();
        assert_eq!(patch("logo").count, None);
        assert!(!patch("same.txt").differs);
    }

    #[test]
    fn a_long_patch_is_cut() {
        let folder = Folder::repository("long", &[("a.txt", "one\n")]);
        for line in ["a\n", "a line that is not as short as that\n"] {
            fs::write(folder.join("a.txt"), line.repeat(100_000)).unwrap();
            let patch = patch(&folder, "a.txt", None).unwrap();
            assert!(patch.cut);
            assert_eq!(patch.count, Some((100_000, 1)));
            assert_eq!(patch.lines.len(), MOST_LINES);
        }
    }

    #[test]
    fn a_repository_without_a_commit_and_a_folder_without_one() {
        let folder = Folder::new("first", &[("a.txt", "one\n"), ("b.txt", "one\n")]);
        let why = status(&folder).unwrap_err();
        assert_eq!(why.as_str(), "This folder is in no git repository.");
        folder.git(&["init", "-q"]);
        folder.git(&["add", "a.txt"]);
        let status = status(&folder).unwrap();
        let added = |path| (path, What::Added, Some((1, 0)));
        assert_eq!(told(&status), [added("a.txt"), added("b.txt")]);
        assert_eq!(patch(&folder, "a.txt", None).unwrap().count, Some((1, 0)));
    }

    #[test]
    fn a_patch_is_read_whatever_the_users_settings_say() {
        let folder = Folder::repository("settings", &[("a.txt", "one\n"), ("lib/b.txt", "")]);
        folder.git(&["-C", "lib", "init", "-q"]);
        let commit = ["commit", "-q", "--allow-empty", "-m", "Lib"];
        folder.git(&[&["-C", "lib"], &commit[..]].concat());
        folder.git(&["rm", "-rq", "--cached", "lib"]);
        folder.git(&["-c", "advice.addEmbeddedRepo=false", "add", "lib"]);
        folder.git(&["commit", "-qm", "Second"]);
        folder.git(&["-C", "lib", "commit", "-q", "--allow-empty", "-m", "More"]);
        fs::write(folder.join("a.txt"), "two\n").unwrap();
        for setting in ["color.diff=always", "color.ui=always", "diff.submodule=log"] {
            let (name, value) = setting.split_once('=').unwrap();
            folder.git(&["config", name, value]);
        }
        let patch = |path: &str| written(&patch(&folder, path, None).unwrap());
        assert_eq!(patch("a.txt"), ["1-1 ", "-1|one", "+1|two"]);
        let lib = patch("lib");
        assert_eq!(lib.len(), 3, "{lib:?}");
        assert!(lib[2].starts_with("+1|Subproject commit "));
    }

    #[cfg(unix)]
    #[test]
    fn a_new_link_is_the_line_where_it_leads_to() {
        let folder = Folder::repository("link", &[("src/a.txt", "one\ntwo\n")]);
        for (to, link) in [
            ("src", "folder"),
            ("src/a.txt", "file"),
            ("gone", "nowhere"),
        ] {
            std::os::unix::fs::symlink(to, folder.join(link)).unwrap();
            let patch = patch(&folder, link, None).unwrap();
            assert_eq!(written(&patch), ["1-1 ".to_owned(), format!("+1|{to}")]);
        }
        let added = |path| (path, What::Added, Some((1, 0)));
        let links = ["file", "folder", "nowhere"].map(added);
        assert_eq!(told(&status(&folder).unwrap()), links);
    }

    #[test]
    fn a_long_file_does_not_keep_the_others_from_being_counted() {
        let folder = Folder::repository("count", &[("a.txt", "a\n")]);
        for name in ["b", "c"] {
            let file = fs::File::create(folder.join(name)).unwrap();
            file.set_len(MOST_COUNTED).unwrap();
        }
        fs::write(folder.join("d"), "a\n").unwrap();
        let status = status(&folder).unwrap();
        assert_eq!(status.file("b").unwrap().lines, None);
        assert_eq!(status.file("d").unwrap().lines, Some((1, 0)));
    }
}
