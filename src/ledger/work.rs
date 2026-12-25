//! Which kind of work a turn was. The files do not say, so it is told from
//! the tools that were used: what an edit tool does is certain, what a
//! command of the shell does is told from the names in it. A turn is the
//! first of the kinds, in their order here, that any of its calls was: one
//! that reads, tests and changes a file is a change.

/// What the calls of a turn did, a bit each.
pub(super) type Marks = u8;

/// A kind of work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Work {
    Changes,
    Checks,
    Commits,
    Web,
    HandsOut,
    Commands,
    Reads,
    Talks,
    /// Outside the conversations: questions on the side, titles, recaps,
    /// summaries, what a web search asks a model.
    Aside,
}

/// The kinds that a call of a tool can be, in the order of their bits.
const MARKED: [Work; 7] = [
    Work::Changes,
    Work::Checks,
    Work::Commits,
    Work::Web,
    Work::HandsOut,
    Work::Commands,
    Work::Reads,
];

impl Work {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Changes => "Changing files",
            Self::Checks => "Building and testing",
            Self::Commits => "Committing and pushing",
            Self::Web => "Looking things up on the web",
            Self::HandsOut => "Handing out work",
            Self::Commands => "Running other commands",
            Self::Reads => "Reading files",
            Self::Talks => "Talking",
            Self::Aside => "Side calls",
        }
    }

    /// How it is told.
    pub(crate) const fn explained(self) -> &'static str {
        match self {
            Self::Changes => "Turns that edited or wrote a file",
            Self::Checks => "Turns that built, tested or linted, and changed no file",
            Self::Commits => {
                "Turns that committed, pushed or changed a pull request, and none of the above"
            }
            Self::Web => "Turns that searched or opened pages, and none of the above",
            Self::HandsOut => "Turns that started other agents, and none of the above",
            Self::Commands => "Turns with commands of any other kind",
            Self::Reads => "Turns that only read and searched files",
            Self::Talks => "Turns that did none of these",
            Self::Aside => {
                "Questions on the side, titles, recaps, suggestions, summaries, web searches"
            }
        }
    }

    fn mark(self) -> Marks {
        let bit = MARKED.iter().position(|&of| of == self);
        bit.map_or(0, |bit| 1 << bit)
    }

    /// The kind of a turn whose calls left these marks.
    pub(super) fn of(marks: Marks) -> Self {
        let first = MARKED.into_iter().find(|of| marks & of.mark() != 0);
        first.unwrap_or(Self::Talks)
    }
}

/// What a tool is given that tells what it does; empty where it has none.
#[derive(Debug, Default)]
pub(super) struct Given {
    /// What it runs.
    pub(super) command: String,
    /// The file it is for.
    pub(super) path: String,
}

/// What a call of `tool` marks its turn as.
pub(super) fn marks(tool: &str, given: &Given) -> Marks {
    match tool.to_ascii_lowercase().as_str() {
        // OMP writes to other agents and to its own notes with it too.
        "write" if given.path.contains("://") => 0,
        "edit" | "write" | "multiedit" | "notebookedit" | "ast_edit" | "apply_patch" => {
            Work::Changes.mark()
        }
        "bash" | "eval" | "repl" | "debug" | "monitor" | "powershell" => {
            Work::Commands.mark() | of_command(&given.command)
        }
        "web_search" | "websearch" | "web_fetch" | "webfetch" | "browser" | "computer" => {
            Work::Web.mark()
        }
        "task" | "agent" => Work::HandsOut.mark(),
        "read" | "grep" | "glob" | "find" | "ls" | "lsp" | "ast_grep" | "notebookread" => {
            Work::Reads.mark()
        }
        _ => 0,
    }
}

/// What a command of the shell does, by the programs named in it.
fn of_command(command: &str) -> Marks {
    let mut marks = 0;
    if ["write_text(", "'w')", "\"w\")", "writeFileSync("]
        .iter()
        .any(|writes| command.contains(writes))
    {
        marks |= Work::Changes.mark();
    }
    // What is between these is a command of its own.
    for part in command.split(['\n', ';', '|', '&', '(', ')']) {
        let mut words = part.split_whitespace();
        let program = words.by_ref().find(|word| !word.contains('='));
        let Some(program) = program.map(name) else {
            continue;
        };
        marks |= match program {
            "pytest" | "make" | "ninja" | "cmake" | "ctest" | "tsc" | "eslint" | "vitest"
            | "jest" | "mypy" | "ruff" | "gradlew" | "mvn" => Work::Checks.mark(),
            "tee" | "patch" => Work::Changes.mark(),
            "sed" | "perl" if part.contains(" -i") => Work::Changes.mark(),
            // What other programs print is kept to be read, not a change.
            "echo" | "printf" | "cat" if writes_a_file(part) => Work::Changes.mark(),
            _ => 0,
        };
        // These may come after others that only run them, as `timeout`.
        let mut before = program;
        let mut before_that = "";
        while let Some(word) = words.next() {
            // `git -C folder commit`.
            if before == "git" && word.starts_with('-') {
                if matches!(word, "-C" | "-c") {
                    words.next();
                }
                continue;
            }
            let word = name(word);
            marks |= match (before, word) {
                (
                    "cargo",
                    "test" | "build" | "check" | "clippy" | "run" | "bench" | "fmt" | "nextest",
                )
                | ("npm" | "pnpm" | "yarn" | "bun", "test" | "run" | "build")
                | ("go", "test" | "build" | "vet") => Work::Checks.mark(),
                ("git", "apply") => Work::Changes.mark(),
                ("git", "commit" | "push" | "merge" | "rebase" | "cherry-pick" | "tag") => {
                    Work::Commits.mark()
                }
                (
                    "pr",
                    "create" | "merge" | "close" | "reopen" | "edit" | "comment" | "review"
                    | "ready",
                )
                | ("release", "create" | "upload" | "edit" | "delete")
                    if before_that == "gh" =>
                {
                    Work::Commits.mark()
                }
                _ => 0,
            };
            (before_that, before) = (before, word);
        }
    }
    marks
}

/// The program that a word of a command names, without its folder.
fn name(word: &str) -> &str {
    let word = word.trim_matches(['"', '\'', '`']);
    match word.rsplit_once('/') {
        Some((_, name)) if !name.is_empty() => name,
        _ => word,
    }
}

/// Whether what `part` prints goes to a file that is there to stay.
fn writes_a_file(part: &str) -> bool {
    part.split('>').skip(1).any(|after| {
        let to = after.trim_start();
        !to.is_empty() && !["/dev/", "/tmp/"].iter().any(|not| to.starts_with(not))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_is_the_first_kind_that_any_of_its_calls_was() {
        let turn = |calls: &[(&str, Option<&str>)]| {
            let marks = calls.iter().map(|&(tool, command)| {
                let command = command.unwrap_or_default().to_owned();
                let path = String::new();
                marks(tool, &Given { command, path })
            });
            Work::of(marks.fold(0, |all, of| all | of))
        };
        let shell = |command| turn(&[("Bash", Some(command))]);
        assert_eq!(turn(&[]), Work::Talks);
        assert_eq!(turn(&[("todo", None)]), Work::Talks);
        assert_eq!(turn(&[("Read", None), ("Grep", None)]), Work::Reads);
        assert_eq!(turn(&[("read", None), ("task", None)]), Work::HandsOut);
        assert_eq!(
            turn(&[("bash", Some("cargo test")), ("edit", None)]),
            Work::Changes
        );
        for command in [
            "cd a && cargo test -q 2>&1 | tail -5",
            "/w/bin/lim cargo clippy --all-targets",
            "RUST_LOG=debug timeout 60 cargo run",
            "npm run build",
            "make -j4",
        ] {
            assert_eq!(shell(command), Work::Checks, "{command}");
        }
        for command in [
            "git add a && git commit -qm 'make it so'",
            "git -C /w/harbor push",
            "gh pr create --fill",
        ] {
            assert_eq!(shell(command), Work::Commits, "{command}");
        }
        for command in [
            "sed -i 's/a/b/' src/main.rs",
            "cat > notes.txt <<'END'\nmake\nEND",
            "git apply fix.patch",
            "printf 'two\\n' >> notes.txt",
        ] {
            assert_eq!(shell(command), Work::Changes, "{command}");
        }
        for command in [
            "git log | head",
            "gh pr view 3",
            "gh release list",
            "rg make src",
            "sed -n 1,9p a.rs",
            "cat a >/dev/null",
            "echo a > /tmp/b",
        ] {
            assert_eq!(shell(command), Work::Commands, "{command}");
        }
    }
}
