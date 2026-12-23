//! What the app reads of the folders the agents work in: what is in them,
//! how they differ from their last commit, and the files that are open.
//! All of it is looked up off the UI's thread. What needs no `git` that may
//! take long ([`find`]) does not wait for what does ([`compare`]).

pub(crate) mod names;

use std::borrow::Cow;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use nsh_core::prelude::SharedString;

use crate::git::{self, PatchLine, Status};
use crate::model::folders::{FileId, View};

/// The most of a file, or of its changes, that is shown.
pub(crate) const MOST_BYTES: u64 = 2 * 1024 * 1024;
/// The most letters of a line that are shown: one that goes on for ever, as
/// in a file no person wrote, is more than can be drawn.
const MOST_LETTERS: usize = 2_000;
/// How far into a file a zero is looked for, as git does to tell that it is
/// no text.
const PROBE: usize = 8_000;

/// Something in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Item {
    pub(crate) name: SharedString,
    pub(crate) is_folder: bool,
}

/// What is in a file that is open, or how it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Contents {
    Text {
        text: SharedString,
        lines: u32,
        /// It is longer, and this is its beginning.
        cut: bool,
    },
    Changes {
        lines: Vec<PatchLine>,
        added: u32,
        removed: u32,
        cut: bool,
    },
    /// There is nothing to show, and why.
    Nothing(SharedString),
}

/// What is to be looked up of a project's folder.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Request {
    pub(crate) folder: SharedString,
    /// The folders in it to be listed; the empty path is itself.
    pub(crate) list: Vec<SharedString>,
    /// How it differs from its last commit, too.
    pub(crate) status: bool,
    pub(crate) open: Vec<Wanted>,
}

/// A file that is open.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Wanted {
    pub(crate) id: FileId,
    pub(crate) path: SharedString,
    /// Where it was, if it was renamed.
    pub(crate) was: Option<SharedString>,
    pub(crate) view: View,
}

/// What came of it, all or a part.
#[derive(Debug, Clone, Default)]
pub(crate) struct Found {
    /// The project's folder it is of.
    pub(crate) folder: SharedString,
    pub(crate) listings: Vec<(SharedString, Listing)>,
    pub(crate) status: Option<Result<Status, SharedString>>,
    pub(crate) open: Vec<(FileId, Contents)>,
}

/// What is in a folder, the folders first, or why there is no telling.
pub(crate) type Listing = Result<Vec<Item>, SharedString>;

/// What is in the folders, and in the files that show their text.
pub(crate) fn find(request: &Request) -> Found {
    let folder = Path::new(request.folder.as_str());
    let listed = |path: &SharedString| (path.clone(), list(&folder.join(path.as_str())));
    let texts = request.open.iter().filter(|of| of.view == View::Text);
    Found {
        folder: request.folder.clone(),
        listings: request.list.iter().map(listed).collect(),
        status: None,
        open: texts
            .map(|of| (of.id, read(&folder.join(of.path.as_str()))))
            .collect(),
    }
}

/// How the folder differs from its last commit, and the files that show
/// their changes.
pub(crate) fn compare(request: &Request) -> Found {
    let folder = Path::new(request.folder.as_str());
    let changed = request.open.iter().filter(|of| of.view == View::Changes);
    Found {
        folder: request.folder.clone(),
        listings: Vec::new(),
        status: request.status.then(|| git::status(folder)),
        open: changed.map(|of| (of.id, changes(folder, of))).collect(),
    }
}

/// What is in `folder` that git is not told to leave alone.
pub(crate) fn list(folder: &Path) -> Listing {
    let entries = fs::read_dir(folder).map_err(|error| told(&error, "folder", folder))?;
    let mut items: Vec<(String, bool)> = entries
        .flatten()
        .map(|entry| {
            // Of what a link leads to.
            let is_folder = match entry.file_type() {
                Ok(kind) if !kind.is_symlink() => kind.is_dir(),
                _ => entry.path().is_dir(),
            };
            (entry.file_name().to_string_lossy().into_owned(), is_folder)
        })
        .filter(|(name, _)| name != ".git")
        .collect();
    let names: Vec<String> = items.iter().map(|(name, _)| name.clone()).collect();
    let mut ignored = git::ignored(folder, &names);
    ignored.sort_unstable();
    items.retain(|(name, _)| ignored.binary_search(name).is_err());
    items.sort_by_cached_key(|(name, is_folder)| (!is_folder, name.to_lowercase(), name.clone()));
    let item = |(name, is_folder): (String, bool)| Item {
        name: name.into(),
        is_folder,
    };
    Ok(items.into_iter().map(item).collect())
}

/// How many lines the file has; none where it is no text, or too long to
/// show.
pub(crate) fn count_lines(path: &Path) -> Option<u32> {
    let (bytes, whole) = beginning(path).ok()?;
    (whole && is_text(&bytes)).then(|| lines_in(&bytes))
}

fn read(path: &Path) -> Contents {
    let (mut bytes, whole) = match beginning(path) {
        Ok(read) => read,
        Err(error) => return Contents::Nothing(told(&error, "file", path)),
    };
    if !is_text(&bytes) {
        let size = fs::metadata(path).map_or(bytes.len() as u64, |of| of.len());
        return Contents::Nothing(no_text(path, size));
    }
    if bytes.is_empty() {
        return Contents::Nothing("This file is empty.".into());
    }
    if !whole {
        // Up to its last whole line.
        let end = bytes.iter().rposition(|&byte| byte == b'\n');
        bytes.truncate(end.map_or(bytes.len(), |end| end + 1));
    }
    let lines = lines_in(&bytes);
    // Its last line has an end, not another one after it.
    for end in b"\n\r" {
        if bytes.last() == Some(end) {
            bytes.pop();
        }
    }
    Contents::Text {
        lines,
        text: in_lines(String::from_utf8_lossy(&bytes).into_owned()).into(),
        cut: !whole,
    }
}

fn changes(folder: &Path, of: &Wanted) -> Contents {
    if is_misread(&folder.join(of.path.as_str())) {
        return Contents::Nothing(misread("file"));
    }
    let patch = match git::patch(folder, &of.path, of.was.as_deref()) {
        Ok(patch) => patch,
        Err(why) => return Contents::Nothing(why),
    };
    let nothing = |why: &'static str| Contents::Nothing(why.into());
    match patch.count {
        _ if !patch.differs => nothing("Nothing changed since the last commit."),
        None => nothing("This file is not text, so it has no lines to compare."),
        Some(_) if patch.lines.is_empty() => Contents::Nothing(match &of.was {
            Some(was) => format!("Renamed from {was}. No line changed.").into(),
            None => "No line changed.".into(),
        }),
        Some((added, removed)) => Contents::Changes {
            lines: patch.lines,
            added,
            removed,
            cut: patch.cut,
        },
    }
}

/// The text, its lines no longer than can be drawn.
fn in_lines(text: String) -> String {
    if text.lines().all(|line| line.len() <= MOST_LETTERS) {
        return text;
    }
    let lines: Vec<_> = text.split('\n').map(clipped).collect();
    lines.join("\n")
}

/// The line, up to the most letters that are shown.
pub(crate) fn clipped(line: &str) -> Cow<'_, str> {
    match line.char_indices().nth(MOST_LETTERS) {
        Some((end, _)) => format!("{}\u{2026}", &line[..end]).into(),
        None => line.into(),
    }
}

/// The beginning of a file, and whether that is all of it.
fn beginning(path: &Path) -> io::Result<(Vec<u8>, bool)> {
    // To open a pipe is to wait for who writes in it.
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("it is no file"));
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MOST_BYTES + 1)
        .read_to_end(&mut bytes)?;
    let whole = bytes.len() as u64 <= MOST_BYTES;
    if !whole {
        bytes.pop();
    }
    Ok((bytes, whole))
}

fn is_text(bytes: &[u8]) -> bool {
    !bytes[..bytes.len().min(PROBE)].contains(&0)
}

fn lines_in(bytes: &[u8]) -> u32 {
    let ends = bytes.iter().filter(|&&byte| byte == b'\n').count();
    let open_end = bytes.last().is_some_and(|&byte| byte != b'\n');
    ends as u32 + u32::from(open_end)
}

/// What a file is that is no text: "A PNG file of 34.2 KB, not text."
fn no_text(path: &Path, size: u64) -> SharedString {
    let kind = path.extension().and_then(|end| end.to_str());
    let kind = kind.map_or("binary".to_owned(), str::to_uppercase);
    let size = match size {
        0..1_000 => format!("{size} bytes"),
        1_000..1_000_000 => format!("{:.1} KB", size as f64 / 1e3),
        _ => format!("{:.1} MB", size as f64 / 1e6),
    };
    format!("{kind} file of {size}, not text.").into()
}

/// Why a file or a folder cannot be read.
fn told(error: &io::Error, what: &str, path: &Path) -> SharedString {
    match error.kind() {
        io::ErrorKind::NotFound if is_misread(path) => return misread(what),
        io::ErrorKind::NotFound => format!("This {what} is not there any more."),
        io::ErrorKind::PermissionDenied => format!("You may not read this {what}."),
        _ => format!("This {what} cannot be read: {error}."),
    }
    .into()
}

/// Whether a name in the path is of letters that are none, so that nothing
/// is found by what is shown of it.
fn is_misread(path: &Path) -> bool {
    let shown = path.to_string_lossy();
    shown.contains(char::REPLACEMENT_CHARACTER) && path.symlink_metadata().is_err()
}

fn misread(what: &str) -> SharedString {
    format!("The name of this {what} cannot be read.").into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn a_file_is_read_as_far_as_it_can_be_shown() {
        let long = "a line of it\n".repeat(200_000);
        let wide = format!("one\n{}\ntwo", "\u{fc}".repeat(5_000));
        let files = [
            ("long", &*long),
            ("wide", &wide),
            ("logo.png", "a\0b"),
            ("none", ""),
        ];
        let folder = Folder::new("read", &files);
        let read = |name: &str| read(&folder.join(name));

        let Contents::Text { text, lines, cut } = read("long") else {
            panic!("it is text");
        };
        assert!(cut && text.len() as u64 <= MOST_BYTES && long.starts_with(&*text));
        assert_eq!(lines as usize, text.lines().count());

        let Contents::Text { text, lines, cut } = read("wide") else {
            panic!("it is text");
        };
        assert_eq!((lines, cut), (3, false));
        let shown: Vec<usize> = text.lines().map(|line| line.chars().count()).collect();
        assert_eq!(shown, [3, MOST_LETTERS + 1, 3]);

        for (name, why) in [
            ("logo.png", "PNG file of 3 bytes, not text."),
            ("none", "This file is empty."),
            ("gone", "This file is not there any more."),
        ] {
            assert_eq!(read(name), Contents::Nothing(why.into()));
        }
    }

    #[test]
    fn a_folder_is_listed_without_what_git_leaves_alone() {
        let files = [
            ("b.txt", ""),
            ("A.txt", ""),
            ("z/a", ""),
            (":odd.txt", ""),
            ("out/a.log", ""),
            ("out/kept/a.log", ""),
            (".gitignore", "*.log\nout\n"),
        ];
        let folder = Folder::new("list", &files);
        let names = |path: &str| -> Vec<String> {
            let items = list(&folder.join(path)).unwrap();
            items.iter().map(|item| item.name.to_string()).collect()
        };
        let all = ["out", "z", ".gitignore", ":odd.txt", "A.txt", "b.txt"];
        assert_eq!(names(""), all);
        folder.git(&["init", "-q"]);
        assert_eq!(names(""), all[1..]);
        // Unless that is the folder the user chose.
        assert_eq!(names("out"), ["kept", "a.log"]);
        assert!(list(&folder.join("none")).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_name_that_is_no_text_is_said_to_be() {
        use std::os::unix::ffi::OsStrExt;
        let folder = Folder::repository("misread", &[("a.txt", "a\n")]);
        let name = std::ffi::OsStr::from_bytes(b"caf\xe9.txt");
        fs::write(folder.join(name), "a\n").unwrap();
        let shown = &list(&folder).unwrap()[1].name;
        let open = [View::Text, View::Changes].map(|view| Wanted {
            id: FileId(0),
            path: shown.clone(),
            was: None,
            view,
        });
        let request = Request {
            folder: folder.to_str().unwrap().to_owned().into(),
            open: open.into(),
            ..Request::default()
        };
        let why = Contents::Nothing("The name of this file cannot be read.".into());
        for found in [find(&request), compare(&request)] {
            assert_eq!(found.open, [(FileId(0), why.clone())]);
        }
    }
}
