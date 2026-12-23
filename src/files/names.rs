//! The names of all that is in a folder, for `@` in a message: listed once
//! and searched in memory, both off the UI's thread.

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeSet, HashSet, VecDeque};
use std::fs;
use std::ops::Range;
use std::path::Path;

use nsh_core::prelude::SharedString;

use crate::git::{self, Touched};
use crate::model::folders::parted;
use crate::model::hints::can_be_named;
use crate::model::hints::ranking::{How, fit, fold, marks};

/// The most that are shown.
const MOST_FOUND: usize = 50;
/// The most that are read of a folder without git, those near its top first:
/// it may be all of a disk.
const MOST_WALKED: usize = 50_000;
/// What others wrote, by the thousands.
const PASSED_OVER: &str = "node_modules";

/// A file or a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Name {
    pub(crate) path: SharedString,
    pub(crate) is_folder: bool,
    /// It differs from the last commit.
    changed: bool,
    folded: SharedString,
    /// Where its own name begins in the path.
    own: usize,
    /// How many folders it is in.
    depth: usize,
    /// Which letters it has ([`letters_of`]): most names lack one of those
    /// typed.
    letters: u64,
}

/// One that fits what is typed, and what of its path was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hit {
    pub(crate) name: Name,
    pub(crate) marks: Vec<Range<usize>>,
    /// It is most likely what is meant: its name or its path begins with
    /// what is typed, or a word of its name does.
    pub(crate) likely: bool,
}

impl Hit {
    /// The folder it is in and its own name, each with its marks.
    pub(crate) fn parts(&self) -> [(SharedString, Vec<Range<usize>>); 2] {
        let (folder, own) = parted(&self.name.path);
        let from = self.name.own;
        let part = |text: &str, start: usize| {
            let end = start + text.len();
            let marks = self.marks.iter().filter_map(|mark| {
                let (first, last) = (mark.start.max(start), mark.end.min(end));
                (first < last).then(|| first - start..last - start)
            });
            (text.to_owned().into(), marks.collect())
        };
        [part(folder, 0), part(own, from)]
    }
}

/// All of a folder's.
#[derive(Debug, Default)]
pub(crate) struct Names {
    /// By their paths.
    all: Vec<Name>,
    /// Those shown before anything is typed.
    first: Vec<usize>,
}

impl Name {
    fn new(path: String, is_folder: bool) -> Self {
        let folded = fold(&path);
        let path = SharedString::from(path);
        Self {
            is_folder,
            changed: false,
            own: path.rfind('/').map_or(0, |slash| slash + 1),
            depth: path.matches('/').count(),
            letters: letters_of(&folded),
            folded: if *folded == *path {
                path.clone()
            } else {
                folded.into()
            },
            path,
        }
    }

    /// How well it fits, if it does: by its own name, then by its path, and
    /// last by letters with others between them.
    fn fit(&self, query: &str) -> Option<Fit> {
        let of = |in_path: bool| {
            let start = if in_path { 0 } else { self.own };
            let (how, at) = fit(query, &self.path[start..], &self.folded[start..])?;
            let length = self.path.len() - start;
            let folder = usize::from(self.is_folder);
            let loose = matches!(how, How::Letters(_));
            Some(Fit {
                group: u8::from(in_path) + 2 * u8::from(loose),
                how,
                unchanged: !self.changed,
                near: if in_path {
                    [self.depth, folder, length]
                } else {
                    [folder, length, self.depth]
                },
                at: start + at,
            })
        };
        let own = (!query.contains('/')).then(|| of(false)).flatten();
        if own.as_ref().is_some_and(|own| own.group == 0) {
            return own;
        }
        own.into_iter().chain(of(true)).min()
    }
}

/// How a name fits, the best first. Of those that fit as well, what changed
/// comes first, then a file, what is short and what is near the top.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Fit {
    group: u8,
    how: How,
    unchanged: bool,
    near: [usize; 3],
    /// From which byte of the path on.
    at: usize,
}

impl Fit {
    fn is_likely(&self) -> bool {
        match self.how {
            How::Exact | How::Prefix => true,
            How::Word => self.group == 0,
            How::Within | How::Letters(_) => false,
        }
    }
}

impl Names {
    /// What is in the folder: what git tracks and what is new and not
    /// ignored or, without git, all there is near the top.
    pub(crate) fn list(folder: &Path) -> Self {
        let known = git::names(folder).unwrap_or_default();
        // None too where git leaves alone the folder the user chose.
        Self::new(if known.is_empty() {
            walked(folder)
        } else {
            known
        })
    }

    /// Of these paths; those of folders may end with a slash, and those
    /// files are in are added.
    pub(crate) fn new(paths: Vec<String>) -> Self {
        let mut folders = BTreeSet::new();
        let mut files = BTreeSet::new();
        for path in paths.into_iter().filter(|path| can_be_named(path)) {
            let mut within = parted(&path).0;
            while !within.is_empty() && !folders.contains(within) {
                folders.insert(within.to_owned());
                within = parted(within).0;
            }
            if !path.ends_with('/') {
                files.insert(path);
            }
        }
        let files = files.into_iter().map(|path| Name::new(path, false));
        let folders = folders.into_iter().map(|path| Name::new(path, true));
        Self::of(files.chain(folders).collect(), &[])
    }

    /// The same, after what git tells of the changes since the last commit.
    pub(crate) fn with(&self, touched: &Touched, folder: &Path) -> Self {
        let gone: HashSet<&str> = touched.gone.iter().map(String::as_str).collect();
        let changed: HashSet<&str> = touched.changed.iter().map(String::as_str).collect();
        let there = self.all.iter().filter(|name| !gone.contains(&*name.path));
        let mut all: Vec<Name> = there.cloned().collect();
        for name in &mut all {
            name.changed = !name.is_folder && changed.contains(&*name.path);
        }
        let mut latest: Vec<_> = touched
            .changed
            .iter()
            .map(|path| {
                let changed = fs::metadata(folder.join(path)).and_then(|of| of.modified());
                (Reverse(changed.ok()), path.as_str())
            })
            .collect();
        latest.sort_unstable();
        latest.dedup();
        let latest: Vec<&str> = latest.into_iter().map(|(_, path)| path).collect();
        Self::of(all, &latest)
    }

    /// With those changed `latest` before all others.
    fn of(mut all: Vec<Name>, latest: &[&str]) -> Self {
        all.sort_unstable_by(|one, other| one.path.as_str().cmp(&other.path));
        let find = |path: &&str| {
            let at = all.binary_search_by(|name| name.path.as_str().cmp(path));
            at.ok().filter(|&at| all[at].changed)
        };
        let mut first: Vec<usize> = latest.iter().filter_map(find).take(MOST_FOUND).collect();
        let mut others: Vec<usize> = (0..all.len()).filter(|&at| !all[at].changed).collect();
        let near = |&at: &usize| (all[at].depth, !all[at].is_folder, at);
        best(&mut others, MOST_FOUND - first.len(), |one, other| {
            near(one).cmp(&near(other))
        });
        first.append(&mut others);
        Self { all, first }
    }

    /// Those that fit what is typed, the best first.
    pub(crate) fn find(&self, query: &str) -> Vec<Hit> {
        if !query.is_empty() {
            return find(self.all.iter(), query);
        }
        let hit = |&at: &usize| Hit {
            name: self.all[at].clone(),
            marks: Vec::new(),
            likely: true,
        };
        self.first.iter().map(hit).collect()
    }
}

/// Those of `names` that fit the query, the best first.
pub(crate) fn find<'a>(names: impl Iterator<Item = &'a Name>, query: &str) -> Vec<Hit> {
    let query = fold(query);
    let letters = letters_of(&query);
    let mut fitting: Vec<_> = names
        .filter(|name| letters & !name.letters == 0)
        .filter_map(|name| Some((name.fit(&query)?, name)))
        .collect();
    best(&mut fitting, MOST_FOUND, |(one, a), (other, b)| {
        one.cmp(other).then_with(|| a.path.as_str().cmp(&b.path))
    });
    let hit = |(fit, name): (Fit, &Name)| Hit {
        marks: marks(&query, &name.folded, (fit.how, fit.at)),
        likely: fit.is_likely(),
        name: name.clone(),
    };
    fitting.into_iter().map(hit).collect()
}

/// Leaves the first `most` of the list, in their order.
fn best<T>(list: &mut Vec<T>, most: usize, order: impl Fn(&T, &T) -> Ordering) {
    if list.len() > most {
        list.select_nth_unstable_by(most, &order);
        list.truncate(most);
    }
    list.sort_unstable_by(order);
}

/// Which letters are in a folded text, a bit each; those that are neither
/// a to z nor a digit share the rest.
fn letters_of(folded: &str) -> u64 {
    folded.chars().fold(0, |letters, letter| {
        let bit = match letter {
            'a'..='z' => letter as u32 - 'a' as u32,
            '0'..='9' => 26 + letter as u32 - '0' as u32,
            _ => 36 + letter as u32 % 28,
        };
        letters | 1 << bit
    })
}

/// The paths in a folder no git knows, those of folders with a slash at
/// their ends. What is hidden is listed and not looked into.
fn walked(folder: &Path) -> Vec<String> {
    let mut paths = Vec::new();
    let mut folders = VecDeque::from([String::new()]);
    while let Some(within) = folders.pop_front() {
        let Ok(entries) = fs::read_dir(folder.join(&within)) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let is_folder = entry.file_type().is_ok_and(|of| of.is_dir());
            let path = format!("{within}{name}{}", if is_folder { "/" } else { "" });
            if is_folder && !name.starts_with('.') && name != PASSED_OVER {
                folders.push_back(path.clone());
            }
            paths.push(path);
            if paths.len() == MOST_WALKED {
                return paths;
            }
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    fn names(paths: &[&str]) -> Names {
        Names::new(paths.iter().map(|&path| path.to_owned()).collect())
    }

    /// The paths of what is found, those of folders with a slash.
    fn found(names: &Names, query: &str) -> Vec<String> {
        let hits = names.find(query).into_iter();
        hits.map(|Hit { name, .. }| {
            format!("{}{}", name.path, if name.is_folder { "/" } else { "" })
        })
        .collect()
    }

    #[test]
    fn the_name_of_a_file_counts_before_its_path() {
        let names = names(&[
            "bar/composer/list.rs",
            "a/composer.rs",
            "a/theComposer.rs",
            "a/recomposer.rs",
            "a/com_poser.rs",
            "composers/z.rs",
        ]);
        assert_eq!(
            found(&names, "composer"),
            [
                "bar/composer/",
                "a/composer.rs",
                "composers/",
                "a/theComposer.rs",
                "a/recomposer.rs",
                "composers/z.rs",
                "bar/composer/list.rs",
                "a/com_poser.rs",
            ]
        );
        assert_eq!(
            found(&names, "a/"),
            [
                "a/composer.rs",
                "a/com_poser.rs",
                "a/recomposer.rs",
                "a/theComposer.rs"
            ]
        );
        assert_eq!(
            found(&names, "BAR/COMP"),
            ["bar/composer/", "bar/composer/list.rs"]
        );
        assert!(found(&names, "zzz").is_empty());
    }

    #[test]
    fn what_changed_comes_first_and_what_is_gone_does_not() {
        let files = [
            ("a.txt", "a\n"),
            ("deep/down/b.txt", "b\n"),
            ("deep/c.txt", "c\n"),
            (".gitignore", "*.log\n"),
        ];
        let folder = Folder::repository("names", &files);
        fs::write(folder.join("deep/down/b.txt"), "other\n").unwrap();
        fs::write(folder.join("new one.txt"), "new\n").unwrap();
        fs::write(folder.join("some.log"), "log\n").unwrap();
        fs::remove_file(folder.join("a.txt")).unwrap();
        let listed = |folder: &Path| {
            let touched = git::touched(folder).unwrap_or_default();
            Names::list(folder).with(&touched, folder)
        };
        let mut all = found(&listed(&folder), "");
        // Which of the two is the later one, the disk may not tell.
        all[..2].sort_unstable();
        let expected = ["deep/down/b.txt", "new one.txt", "deep/", ".gitignore"];
        assert_eq!(all[..4], expected);
        assert_eq!(all[4..], ["deep/down/", "deep/c.txt"]);
        // From a folder within the repository its own paths are told.
        assert_eq!(
            found(&listed(&folder.join("deep")), ""),
            ["down/b.txt", "down/", "c.txt"]
        );
    }

    #[test]
    fn a_folder_without_git_is_walked() {
        let files = [("a/b.txt", ""), (".cache/c", ""), ("node_modules/d", "")];
        let folder = Folder::new("walked", &files);
        let all = [".cache/", "a/", "node_modules/", "a/b.txt"];
        assert_eq!(found(&Names::list(&folder), ""), all);
    }
}
