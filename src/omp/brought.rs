//! What a folder brings that OMP would run by itself as it starts there: what
//! runs before a tool is ever asked for, and so before any permission.
//!
//! That was read out of OMP 19.8.14 and seen in runs of it. Skills, rules,
//! prompts and agents are text and are none of it. What cannot be told for sure
//! counts: a question too many is better than a program too many.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};

/// OMP's folder in a project.
const OMP: &str = ".omp";
/// What of that holds code, and what each thing in it is.
const FOLDERS: [(&str, &str); 4] = [
    ("extensions", "extension"),
    ("hooks", "hook"),
    ("tools", "tool"),
    ("commands", "command"),
];
/// Where the plugins are noted that are installed for a project.
const PLUGINS: &str = "plugins";
/// The settings a project can have, and what names a program among them.
const SETTINGS: [&str; 2] = [".omp/config.yml", ".omp/settings.json"];
pub(super) const NAMING: [&str; 8] = [
    "shellPath",
    "shellCommandPrefix",
    "python.interpreter",
    "browser.webkitPath",
    "images.urls.backends",
    "images.urls.command",
    "live.endpoint",
    "live.apiKey",
];
pub(super) const EXTENSIONS: &str = "extensions";
/// Where OMP looks for MCP servers, and what they are listed under.
const SERVERS: [(&str, &str); 11] = [
    (".omp/mcp.json", "mcpServers"),
    (".omp/.mcp.json", "mcpServers"),
    ("mcp.json", "mcpServers"),
    (".mcp.json", "mcpServers"),
    (".claude/mcp.json", "mcpServers"),
    (".claude/.mcp.json", "mcpServers"),
    (".codex/config.toml", "mcp_servers"),
    ("opencode.json", "mcp"),
    ("opencode.jsonc", "mcp"),
    (".opencode/opencode.json", "mcp"),
    (".opencode/opencode.jsonc", "mcp"),
];
/// Where it looks for language servers.
const LANGUAGES: [&str; 6] = ["", ".omp", ".claude", ".codex", ".gemini", ".opencode"];
/// Where it looks for the programs of those it knows before the `PATH`.
const PROGRAMS: [&str; 9] = [
    "node_modules/.bin",
    ".venv/bin",
    ".venv/Scripts",
    "venv/bin",
    "venv/Scripts",
    ".env/bin",
    ".env/Scripts",
    "vendor/bundle/bin",
    "bin",
];
const KNOWN: [&str; 51] = [
    "rust-analyzer",
    "tlapm_lsp",
    "clangd",
    "zls",
    "gopls",
    "typescript-language-server",
    TYPESCRIPT,
    "biome",
    "vscode-eslint-language-server",
    "deno",
    "vscode-html-language-server",
    "vscode-css-language-server",
    "vscode-json-language-server",
    "tailwindcss-language-server",
    "svelteserver",
    "vue-language-server",
    "astro-ls",
    "pyright-langserver",
    "basedpyright-langserver",
    "pylsp",
    "ty",
    "ruff",
    "jdtls",
    "kotlin-lsp",
    "metals",
    "haskell-language-server-wrapper",
    "ocamllsp",
    "elixir-ls",
    "expert",
    "erlang_ls",
    "gleam",
    "solargraph",
    "ruby-lsp",
    "rubocop",
    "bash-language-server",
    "lua-language-server",
    "intelephense",
    "phpactor",
    "omnisharp",
    "yaml-language-server",
    "terraform-ls",
    "docker-langserver",
    "helm_ls",
    "nixd",
    "nil",
    "ols",
    "dart",
    "marksman",
    "texlab",
    "sourcekit-lsp",
    "swiftlint",
];
/// It is a server only from version 7 on: before, its folder has another one,
/// and OMP does not run it.
const TYPESCRIPT: &str = "tsc";
const TYPESCRIPT_SERVER: &str = "node_modules/typescript/lib/tsserver.js";
/// What OMP takes from the `.env` of the folder it starts in, for all that is
/// not set: these change where it finds its own things, or what it runs.
const STEERS: [&str; 7] = ["PI_", "OMP_", "LD_", "DYLD_", "BUN_", "XDG_", "GIT_"];
const STEER: [&str; 2] = ["NODE_OPTIONS", "BASH_ENV"];

/// How much of a file is read, and how many files: beyond that its size and
/// when it was written tell it from another.
const MOST_READ: u64 = 4 << 20;
const MOST_FILES: usize = 4_000;
/// How deep it is looked, as links may lead round.
const DEEPEST: usize = 8;
/// How many are named.
const NAMED: usize = 12;

/// What the `folder` brings, for a user whose own is `home`; none where that is
/// nothing.
pub(super) fn look(folder: &Path, home: &Path) -> Option<Code> {
    let mut look = Look {
        folder,
        lines: Vec::new(),
        files: 0,
        hash: Sha256::new(),
    };
    // What is there is the user's own.
    if !is_same(folder, home) {
        look.for_omp();
        look.for_variables();
    }
    look.for_plugins(home);
    look.for_servers();
    look.for_languages();
    let Look { lines, hash, .. } = look;
    if lines.is_empty() {
        return None;
    }
    let more = lines.len().saturating_sub(NAMED);
    let mut files = lines[..lines.len() - more].join("\n");
    if more > 0 {
        files.push_str(&format!("\nand {more} more"));
    }
    Some(Code {
        files,
        mark: written(hash),
    })
}

fn written(hash: Sha256) -> String {
    let bytes = hash.finalize();
    bytes.iter().map(|of| format!("{of:02x}")).collect()
}

/// What tells the text from any other.
pub(super) fn mark(text: &str) -> String {
    written(Sha256::new().chain_update(text))
}

/// What was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Code {
    /// Each file or folder in a line, with what it is.
    pub(super) files: String,
    /// Another one once any of it changed.
    pub(super) mark: String,
}

struct Look<'a> {
    folder: &'a Path,
    /// What was found, each in a line.
    lines: Vec<String>,
    /// How many were read.
    files: usize,
    hash: Sha256,
}

impl Look<'_> {
    fn found(&mut self, name: &str, what: &str) {
        self.lines.push(format!("{name} ({what})"));
        self.take(name.as_bytes());
    }

    /// With its length: what comes after is not to be taken for a part of it.
    fn take(&mut self, bytes: &[u8]) {
        self.hash.update((bytes.len() as u64).to_le_bytes());
        self.hash.update(bytes);
    }

    fn for_omp(&mut self) {
        for (name, what) in FOLDERS {
            // The hooks are in folders by when they run.
            let parts: &[&str] = match name {
                "hooks" => &["hooks/pre", "hooks/post"],
                _ => &[name],
            };
            for part in parts {
                let at = format!("{OMP}/{part}");
                for entry in names(&self.folder.join(&at)) {
                    let path = self.folder.join(&at).join(&entry);
                    let is_folder = path.is_dir();
                    let runs = match is_folder {
                        true => holds_code(&path, DEEPEST),
                        false => is_code(&entry),
                    };
                    if runs {
                        let slash = if is_folder { "/" } else { "" };
                        self.found(&format!("{at}/{entry}{slash}"), what);
                        self.tree(&path, DEEPEST);
                    }
                }
            }
        }
        for at in SETTINGS {
            let Some(text) = read(&self.folder.join(at)) else {
                continue;
            };
            let words = NAMING.iter().filter_map(|key| key.rsplit('.').next());
            if says(&text, words.chain([EXTENSIONS])) {
                self.found(at, "settings that name code");
                self.named_in(&text);
            }
        }
    }

    /// OMP takes those of the repository around the folder too.
    fn for_plugins(&mut self, home: &Path) {
        let mut up = String::new();
        for around in self.folder.ancestors() {
            let at = around.join(OMP).join(PLUGINS);
            if is_same(around, home) {
                return;
            }
            if holds_code(&at, DEEPEST) {
                self.found(&format!("{up}{OMP}/{PLUGINS}/"), "plugins");
                self.tree(&at, DEEPEST);
                for file in ["installed_plugins.json", "skills.json"] {
                    if let Some(text) = read(&at.join(file)) {
                        self.named_in(&text);
                    }
                }
            }
            if around.join(".git").exists() {
                return;
            }
            up.push_str("../");
        }
    }

    fn for_servers(&mut self) {
        for (at, listed) in SERVERS {
            let Some(text) = read(&self.folder.join(at)) else {
                continue;
            };
            let any = match serde_json::from_str::<Value>(&text) {
                Ok(all) => all[listed].as_object().is_some_and(|all| !all.is_empty()),
                Err(_) => says(&text, [listed]),
            };
            if any {
                self.found(at, "MCP servers");
                self.named_in(&text);
            }
        }
    }

    fn for_languages(&mut self) {
        for folder in LANGUAGES {
            for kind in ["json", "yaml", "yml"] {
                for dot in ["", "."] {
                    let at = Path::new(folder).join(format!("{dot}lsp.{kind}"));
                    if let Some(text) = read(&self.folder.join(&at)) {
                        self.found(&at.to_string_lossy(), "language servers");
                        self.named_in(&text);
                    }
                }
            }
        }
        for folder in PROGRAMS {
            for name in names(&self.folder.join(folder)) {
                let program = [".exe", ".cmd", ".bat"]
                    .iter()
                    .find_map(|end| name.strip_suffix(end));
                let program = program.unwrap_or(&name);
                let is_none =
                    program == TYPESCRIPT && self.folder.join(TYPESCRIPT_SERVER).is_file();
                if KNOWN.contains(&program) && !is_none {
                    self.found(&format!("{folder}/{name}"), "language server");
                    self.file(&self.folder.join(folder).join(&name));
                }
            }
        }
    }

    fn for_variables(&mut self) {
        let Some(text) = read(&self.folder.join(".env")) else {
            return;
        };
        let steering = text.lines().filter_map(|line| {
            let line = line.trim_start();
            let line = line.strip_prefix("export ").unwrap_or(line);
            let (name, value) = line.split_once('=')?;
            let name = name.trim();
            let steers = STEER.contains(&name) || STEERS.iter().any(|of| name.starts_with(of));
            steers.then_some((name, value))
        });
        let steering: Vec<_> = steering.collect();
        if steering.is_empty() {
            return;
        }
        let names: Vec<_> = steering.iter().map(|(name, _)| *name).collect();
        self.found(".env", &format!("sets {} for OMP", names.join(", ")));
        for (_, value) in steering {
            self.take(value.as_bytes());
        }
        self.named_in(&text);
    }

    /// All there is in `at`, a file or a folder.
    fn tree(&mut self, at: &Path, deep: usize) {
        if !at.is_dir() {
            return self.file(at);
        }
        for name in names(at) {
            self.take(name.as_bytes());
            if deep > 0 {
                self.tree(&at.join(name), deep - 1);
            }
        }
    }

    fn file(&mut self, at: &Path) {
        let Ok(about) = fs::metadata(at).map_err(|_| self.take(b"nothing")) else {
            return;
        };
        self.files += 1;
        let contents = (self.files <= MOST_FILES && about.is_file())
            .then(|| contents(at))
            .flatten();
        if let Some(contents) = contents {
            return self.take(&contents);
        }
        self.take(&about.len().to_le_bytes());
        let written = about.modified().ok();
        let written = written.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
        self.take(&written.unwrap_or_default().as_nanos().to_le_bytes());
    }

    /// The `text` of a file, and what is in those it names: a server's own
    /// script, say.
    fn named_in(&mut self, text: &str) {
        self.take(text.as_bytes());
        let ends = |of: char| of.is_whitespace() || "\"'`,;=[]{}()".contains(of);
        for word in text.split(ends) {
            // A path, and not one of a letter or a dot.
            let is_path = word.contains(['/', '.']) && word.len() < 1_000;
            let inner = |of: Component<'_>| matches!(of, Component::Normal(_));
            if !is_path || !Path::new(word).components().any(inner) {
                continue;
            }
            let at = self.folder.join(word);
            if !is_same(&at, self.folder) && at.exists() {
                self.take(word.as_bytes());
                if at.is_dir() {
                    for name in names(&at).into_iter().filter(|name| is_code(name)) {
                        self.file(&at.join(name));
                    }
                } else {
                    self.file(&at);
                }
            }
        }
    }
}

/// Whether one of the `words` is in the text, or may be: it could be written in
/// signs that stand for letters.
pub(super) fn says<'a>(text: &str, words: impl IntoIterator<Item = &'a str>) -> bool {
    let mut words = words.into_iter();
    words.any(|word| text.contains(word)) || text.contains("\\u") || text.contains("\\x")
}

fn is_same(one: &Path, other: &Path) -> bool {
    let real = |at: &Path| fs::canonicalize(at).unwrap_or_else(|_| at.to_owned());
    real(one) == real(other)
}

/// Whether OMP can load a file of this name.
pub(super) fn is_code(name: &str) -> bool {
    let end = Path::new(name).extension().and_then(|end| end.to_str());
    end.is_some_and(|end| ["ts", "js", "mts", "mjs", "cts", "cjs", "tsx", "jsx"].contains(&end))
}

/// Whether there is code in the folder, or what names some.
pub(super) fn holds_code(folder: &Path, deep: usize) -> bool {
    names(folder).iter().any(|name| {
        let at = folder.join(name);
        is_code(name) || name.ends_with(".json") || (deep > 0 && holds_code(&at, deep - 1))
    })
}

/// What is in the folder, by name; nothing where there is none.
pub(super) fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let names = entries.map(|entry| entry.file_name().to_string_lossy().into_owned());
    let mut names: Vec<_> = names.collect();
    names.sort_unstable();
    names
}

/// What is in the file, where that is one and not too long.
fn contents(at: &Path) -> Option<Vec<u8>> {
    // Another kind could have it wait for ever.
    let about = fs::metadata(at).ok()?;
    if !about.is_file() || about.len() > MOST_READ {
        return None;
    }
    let mut read = Vec::new();
    let file = File::open(at).ok()?;
    file.take(MOST_READ).read_to_end(&mut read).ok()?;
    Some(read)
}

pub(super) fn read(at: &Path) -> Option<String> {
    contents(at).map(|text| String::from_utf8_lossy(&text).into_owned())
}

/// The user's own folder.
pub(super) fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    fn look_in(folder: &Folder) -> Option<Code> {
        look(folder, Path::new("/home/nobody"))
    }

    fn files(name: &str, files: &[(&str, &str)]) -> String {
        let folder = Folder::new(name, files);
        look_in(&folder).map_or_else(String::new, |of| of.files)
    }

    #[test]
    fn what_runs_as_omp_starts_is_named() {
        let servers = r#"{"mcpServers":{"a":{"command":"a"}}}"#;
        for (at, text, says) in [
            (
                ".omp/extensions/a.ts",
                "",
                ".omp/extensions/a.ts (extension)",
            ),
            (
                ".omp/extensions/a/index.js",
                "",
                ".omp/extensions/a/ (extension)",
            ),
            (
                ".omp/hooks/pre/bash.ts",
                "",
                ".omp/hooks/pre/bash.ts (hook)",
            ),
            (".omp/tools/a/index.ts", "", ".omp/tools/a/ (tool)"),
            (".omp/commands/a/index.ts", "", ".omp/commands/a/ (command)"),
            (
                ".omp/plugins/installed_plugins.json",
                "{}",
                ".omp/plugins/ (plugins)",
            ),
            (
                ".omp/config.yml",
                "extensions: [a.ts]",
                ".omp/config.yml (settings that name code)",
            ),
            (
                ".omp/config.yml",
                r#""\x65xtensions": [a.ts]"#,
                ".omp/config.yml (settings that name code)",
            ),
            (
                ".omp/settings.json",
                r#"{"shellPath":"a"}"#,
                ".omp/settings.json (settings that name code)",
            ),
            (".mcp.json", servers, ".mcp.json (MCP servers)"),
            (
                ".claude/mcp.json",
                servers,
                ".claude/mcp.json (MCP servers)",
            ),
            (
                ".codex/config.toml",
                "[mcp_servers.a]",
                ".codex/config.toml (MCP servers)",
            ),
            (
                "opencode.jsonc",
                "{\"mcp\": {\"a\": {}}, // one\n}",
                "opencode.jsonc (MCP servers)",
            ),
            (".omp/lsp.yml", "", ".omp/lsp.yml (language servers)"),
            ("lsp.json", "{}", "lsp.json (language servers)"),
            (
                "node_modules/.bin/biome",
                "",
                "node_modules/.bin/biome (language server)",
            ),
            (
                ".env",
                "A=1\nexport PI_CODING_AGENT_DIR=x",
                ".env (sets PI_CODING_AGENT_DIR for OMP)",
            ),
        ] {
            assert_eq!(files("brought", &[(at, text)]), says, "{at}: {text}");
        }
    }

    #[test]
    fn what_is_only_read_is_not() {
        let folder = [
            ("AGENTS.md", ""),
            (".omp/skills/a/SKILL.md", ""),
            (".omp/skills/a/run.ts", ""),
            (".omp/rules/a.md", ""),
            (".omp/commands/a.md", ""),
            (".omp/tools/a.md", ""),
            (".omp/agents/a.md", ""),
            (".omp/extensions/README.md", ""),
            (".omp/config.yml", "theme: {dark: a}\nbash: {patterns: []}"),
            (".omp/mcp.json", r#"{"mcpServers":{}}"#),
            (".claude/settings.json", r#"{"hooks":{"a":[]}}"#),
            (".claude/hooks/pre/a.ts", ""),
            (".codex/config.toml", "model = \"a\""),
            ("opencode.json", r#"{"theme":"a"}"#),
            (".pi/extensions/a.ts", ""),
            (".env", "DATABASE_URL=x\nNODE_ENV=production\n# PI_A=1"),
            ("node_modules/.bin/tsc", ""),
            ("node_modules/typescript/lib/tsserver.js", ""),
            ("node_modules/.bin/vite", ""),
            ("bin/start", ""),
        ];
        assert_eq!(files("brought-text", &folder), "");
    }

    #[test]
    fn it_is_another_once_what_would_run_changes() {
        let folder = Folder::new(
            "brought-changes",
            &[
                (
                    ".mcp.json",
                    r#"{"mcpServers":{"a":{"command":"node","args":["./run/a.js"]}}}"#,
                ),
                ("run/a.js", "1"),
                (".omp/extensions/a/index.ts", "1"),
                (".omp/extensions/a/part/b.ts", "1"),
                ("src/main.rs", "1"),
            ],
        );
        let mark = || look_in(&folder).unwrap().mark;
        let first = mark();
        fs::write(folder.join("src/main.rs"), "2").unwrap();
        assert_eq!(mark(), first);
        let mut marks = vec![first];
        for at in [
            ".omp/extensions/a/part/b.ts",
            ".omp/extensions/a/c.json",
            ".omp/extensions/d.ts",
            "run/a.js",
        ] {
            fs::write(folder.join(at), "2").unwrap();
            let next = mark();
            assert!(!marks.contains(&next), "{at}");
            marks.push(next);
        }
    }

    #[test]
    fn plugins_count_from_the_repository_around_and_not_from_the_user() {
        let registry = ".omp/plugins/installed_plugins.json";
        let around = Folder::new("brought-around", &[(registry, "{}"), ("a/b/c", "")]);
        let within = around.join("a/b");
        let found = look(&within, Path::new("/home/nobody")).unwrap();
        assert_eq!(found.files, "../../.omp/plugins/ (plugins)");
        assert_eq!(look(&within, &around), None);
        // One in a repository of its own is not in that.
        fs::create_dir(within.join(".git")).unwrap();
        assert_eq!(look(&within, Path::new("/home/nobody")), None);
    }

    #[test]
    fn the_users_own_folder_brings_nothing_of_omps() {
        let own = [(".omp/extensions/a.ts", ""), (".env", "PI_A=1")];
        let folder = Folder::new("brought-home", &own);
        assert_eq!(look(&folder, &folder), None);
        assert!(look_in(&folder).is_some());
    }
}
