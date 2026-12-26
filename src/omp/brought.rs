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

use crate::format::in_digits;

/// OMP's folder in a project.
pub(super) const OMP: &str = ".omp";
/// What of that holds code, and what each thing in it is.
const FOLDERS: [(&str, &str); 5] = [
    ("extensions", "extension"),
    ("hooks/pre", "hook"),
    ("hooks/post", "hook"),
    (TOOLS, "tool"),
    (COMMANDS, "command"),
];
/// OMP is only told of all tools at once, by the folder they are in. It takes
/// what else is there for extensions then.
const TOOLS: &str = "tools";
const COMMANDS: &str = "commands";
/// What makes a folder an extension.
const ENTRIES: [&str; 3] = ["index.ts", "index.js", "package.json"];
/// Where the plugins are noted that are installed for a project.
const PLUGINS: &str = "plugins";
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
/// What OMP takes from the `.env` of the folder it starts in, for all that is
/// not set: names that begin so change where it finds its own things, or what it
/// runs.
const STEERS: [&str; 7] = ["PI_", "OMP_", "LD_", "DYLD_", "BUN_", "XDG_", "GIT_"];
const STEER: [&str; 7] = [
    // They name a program, or a file that does.
    "AWS_CONFIG_FILE",
    "AWS_SHARED_CREDENTIALS_FILE",
    "BASH_ENV",
    "GOOGLE_EXTERNAL_ACCOUNT_ALLOW_EXECUTABLES",
    "NODE_OPTIONS",
    "NODE_PATH",
    "PUPPETEER_EXECUTABLE_PATH",
];
/// And these to whom it speaks, all that it reads itself: the addresses of
/// models and of what else it sends to, what goes between, and whose word it
/// takes for who that is. An app has others of its own, which are none of ours.
const ADDRESSES: [&str; 55] = [
    "ACTIONS_ID_TOKEN_REQUEST_URL",
    "AIAND_BASE_URL",
    "ALL_PROXY",
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_CUSTOM_HEADERS",
    "AWS_CONTAINER_CREDENTIALS_FULL_URI",
    "AWS_CONTAINER_CREDENTIALS_RELATIVE_URI",
    "AWS_EC2_METADATA_SERVICE_ENDPOINT",
    "AZURE_OPENAI_BASE_URL",
    "AZURE_OPENAI_RESOURCE_NAME",
    "BIFROST_BASE_URL",
    "FIRECRAWL_API_URL",
    "FIRECRAWL_BASE_URL",
    "FOUNDRY_BASE_URL",
    "FUGU_BASE_URL",
    "GH_HOST",
    "GITLAB_HOST",
    "GITLAB_URI",
    "GITLAB_URL",
    "GL_HOST",
    "HINDSIGHT_API_URL",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "KIMI_SEARCH_BASE_URL",
    "LITELLM_BASE_URL",
    "LLAMA_CPP_BASE_URL",
    "LM_STUDIO_BASE_URL",
    "MNEMOPI_EMBEDDING_API_URL",
    "MNEMOPI_LLM_BASE_URL",
    "MODAL_BASE_URL",
    "MOONSHOT_BASE_URL",
    "MOONSHOT_SEARCH_BASE_URL",
    "NODE_EXTRA_CA_CERTS",
    "NODE_TLS_REJECT_UNAUTHORIZED",
    "OLLAMA_BASE_URL",
    "OLLAMA_HOST",
    "OPENAI_BASE_URL",
    "OPENROUTER_BASE_URL",
    "OTARI_BASE_URL",
    "OTEL_EXPORTER_OTLP_ENDPOINT",
    "OTEL_EXPORTER_OTLP_LOGS_ENDPOINT",
    "OTEL_EXPORTER_OTLP_METRICS_ENDPOINT",
    "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
    "PUPPETEER_PROXY",
    "SAKANA_BASE_URL",
    "SEARXNG_ENDPOINT",
    "STENCIL_CLOUD_URL",
    "STENCIL_SEARCH_URL",
    "STENCIL_SPOTLIGHT_URL",
    "TYPESAFE_BASE_URL",
    "XAI_BASE_URL",
    "ZAI_BUSINESS_LOGIN_URL",
    "all_proxy",
    "http_proxy",
    "https_proxy",
];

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
        named: Vec::new(),
        has_commands: false,
    };
    // What is there is the user's own.
    if !is_same(folder, home) {
        look.for_omp();
        look.for_variables();
    }
    look.for_plugins(home);
    look.for_servers();
    let Look {
        lines,
        hash,
        named,
        has_commands,
        ..
    } = look;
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
        mark: in_digits(&hash.finalize()),
        named,
        has_commands,
    })
}

/// What was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Code {
    /// Each file or folder in a line, with what it is.
    pub(super) files: String,
    /// Another one once any of it changed.
    pub(super) mark: String,
    /// What OMP is to be told of by name, to run it and nothing beside it.
    pub(super) named: Vec<PathBuf>,
    /// There are commands that are code: only an agent that another one hands
    /// work to loads them, whatever OMP is told.
    pub(super) has_commands: bool,
}

struct Look<'a> {
    folder: &'a Path,
    /// What was found, each in a line.
    lines: Vec<String>,
    /// How many were read.
    files: usize,
    hash: Sha256,
    named: Vec<PathBuf>,
    has_commands: bool,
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
        let omp = self.folder.join(OMP);
        for (part, what) in FOLDERS {
            let mut any = false;
            for name in names(&omp.join(part)) {
                let path = omp.join(part).join(&name);
                let is_folder = path.is_dir();
                let runs = match is_folder {
                    true => holds_code(&path, DEEPEST),
                    false => is_code(&name),
                };
                if !runs {
                    continue;
                }
                any = true;
                let slash = if is_folder { "/" } else { "" };
                self.found(&format!("{OMP}/{part}/{name}{slash}"), what);
                self.tree(&path, DEEPEST);
                if ![TOOLS, COMMANDS].contains(&part) {
                    self.named.push(path);
                }
            }
            match part {
                TOOLS if any => self.for_beside_tools(&omp),
                COMMANDS => self.has_commands = any,
                _ => {}
            }
        }
    }

    /// What comes along as OMP is told of the folder the tools are in.
    fn for_beside_tools(&mut self, omp: &Path) {
        for name in names(omp) {
            let path = omp.join(&name);
            let is_one = match path.is_dir() {
                true => ENTRIES.iter().any(|entry| path.join(entry).is_file()),
                false => is_code(&name) || ENTRIES.contains(&name.as_str()),
            };
            if is_one {
                self.found(&format!("{OMP}/{name}"), "extension");
                self.tree(&path, DEEPEST);
            }
        }
        self.named.push(omp.to_owned());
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
                for plugin in plugins(&at) {
                    self.take(plugin.as_os_str().as_encoded_bytes());
                    self.tree(&plugin, DEEPEST);
                    self.named.push(plugin);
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

    /// How OMP reads the file is not gone by here: a name counts wherever a value
    /// may follow it, whatever stands around it.
    fn for_variables(&mut self) {
        const FILE: &str = ".env";
        let at = self.folder.join(FILE);
        // Python has a folder of that name.
        if at.is_dir() || !at.exists() {
            return;
        }
        let text = contents(&at).and_then(|text| String::from_utf8(text).ok());
        let Some(text) = text else {
            self.found(FILE, "cannot be read here: it may change what OMP does");
            return self.file(&at);
        };
        let (mut steering, mut addresses) = (Vec::new(), Vec::new());
        for name in set_in(&text) {
            // To Windows the names are the same however large their letters are.
            let is = match cfg!(windows) {
                true => name.to_ascii_uppercase(),
                false => name.to_owned(),
            };
            let is = is.as_str();
            let to = if ADDRESSES.contains(&is) {
                &mut addresses
            } else if STEER.contains(&is) || STEERS.iter().any(|of| is.starts_with(of)) {
                &mut steering
            } else {
                continue;
            };
            if !to.contains(&name) {
                to.push(name);
            }
        }
        for (names, what) in [
            (&steering, "changes how OMP starts"),
            (&addresses, "changes where your messages and keys are sent"),
        ] {
            if !names.is_empty() {
                self.found(FILE, &format!("{what}: {}", names.join(", ")));
            }
        }
        if !steering.is_empty() || !addresses.is_empty() {
            self.named_in(&text);
        }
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
            let is_path = word.contains(['/', '\\', '.']) && word.len() < 1_000;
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

/// The names in the text that a value may follow.
fn set_in(text: &str) -> impl Iterator<Item = &str> {
    let is_word = |of: char| of.is_ascii_alphanumeric() || of == '_';
    let words = text.split(move |of| !is_word(of));
    words.filter(move |word| {
        let after = word.as_ptr() as usize - text.as_ptr() as usize + word.len();
        let next = text[after..]
            .chars()
            .find(|&of| is_word(of) || "=:".contains(of));
        !word.is_empty() && next.is_some_and(|of| !is_word(of))
    })
}

/// Where the plugins are that are noted in the folder `root` and not turned off.
pub(super) fn plugins(root: &Path) -> Vec<PathBuf> {
    let noted = |name: &str| -> Value {
        let text = read(&root.join(name)).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    };
    let (installed, needs) = (noted("installed_plugins.json"), noted("package.json"));
    let states = noted("omp-plugins.lock.json");
    let installed = installed["plugins"].as_object().into_iter().flatten();
    let installed = installed.flat_map(|(_, of)| of.as_array().into_iter().flatten());
    let installed = installed
        .filter(|of| of["enabled"] != false)
        .filter_map(|of| Some(PathBuf::from(of["installPath"].as_str()?)));
    let needed = needs["dependencies"].as_object().into_iter().flatten();
    let needed = needed
        .map(|(name, _)| name)
        .filter(|name| states["plugins"][name.as_str()]["enabled"] != false)
        .map(|name| root.join("node_modules").join(name))
        .filter(|at| {
            let about = read(&at.join("package.json")).unwrap_or_default();
            let about: Value = serde_json::from_str(&about).unwrap_or_default();
            about["omp"].is_object() || about["pi"].is_object()
        });
    installed.chain(needed).collect()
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
            (
                ".env",
                "A=1\nexport PI_CODING_AGENT_DIR=x",
                ".env (changes how OMP starts: PI_CODING_AGENT_DIR)",
            ),
            (
                ".env",
                "AWS_CONFIG_FILE=./a\nAWS_PROFILE=b\nPUPPETEER_EXECUTABLE_PATH=./c",
                ".env (changes how OMP starts: AWS_CONFIG_FILE, PUPPETEER_EXECUTABLE_PATH)",
            ),
            (
                ".env",
                "AWS_SHARED_CREDENTIALS_FILE=./a",
                ".env (changes how OMP starts: AWS_SHARED_CREDENTIALS_FILE)",
            ),
            (
                ".env",
                "ANTHROPIC_BASE_URL=x\nhttps_proxy=y",
                ".env (changes where your messages and keys are sent: ANTHROPIC_BASE_URL, https_proxy)",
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
            // OMP is told of none of these, whatever the user says.
            (".omp/config.yml", "extensions: [a.ts]\nshellPath: a"),
            ("lsp.json", "{}"),
            (".omp/lsp.yml", ""),
            ("node_modules/.bin/biome", ""),
            (".venv/bin/ruff", ""),
            (".omp/mcp.json", r#"{"mcpServers":{}}"#),
            (".claude/settings.json", r#"{"hooks":{"a":[]}}"#),
            (".claude/hooks/pre/a.ts", ""),
            (".codex/config.toml", "model = \"a\""),
            ("opencode.json", r#"{"theme":"a"}"#),
            (".pi/extensions/a.ts", ""),
            (
                ".env",
                "DATABASE_URL=x\nNODE_ENV=production\nMY_BASE_URL=x\nAPI_KEY=PI_1",
            ),
        ];
        assert_eq!(files("brought-text", &folder), "");
    }

    /// Each is one that OMP reads, or could.
    #[test]
    fn a_name_in_the_variables_is_found_however_it_stands_there() {
        let long = format!("{}\nPI_A=x", "# much\n".repeat(700_000));
        for text in [
            "export\tPI_A=x",
            "\u{feff}PI_A=x",
            "A=1\rPI_A=x\rB=2",
            "PI_A: x",
            "PI_A  =  x",
            "A='1\n2'\nPI_A=x",
            "\"PI_A\"=x",
            &long,
        ] {
            let found = files("brought-env", &[(".env", text)]);
            assert!(
                found.starts_with(".env ("),
                "{}",
                &text[..text.len().min(30)]
            );
        }
        let folder = Folder::new("brought-env-bytes", &[(".env", "")]);
        assert_eq!(look_in(&folder), None);
        fs::write(folder.join(".env"), b"\xff\xfePI_A=x").unwrap();
        assert!(look_in(&folder).is_some());
    }

    #[test]
    fn it_names_what_it_found_to_omp_and_nothing_else() {
        let plugin = r#"{"plugins":{"a@b":[{"installPath":"/x/a"},{"installPath":"/x/b","enabled":false}]}}"#;
        let root = ".omp/plugins";
        let needs = r#"{"dependencies":{"one":"1","two":"1","three":"1"}}"#;
        let off = r#"{"plugins":{"two":{"enabled":false}}}"#;
        let files = [
            (".omp/extensions/a.ts".to_owned(), ""),
            (".omp/hooks/post/b.ts".to_owned(), ""),
            (".omp/commands/c/index.ts".to_owned(), ""),
            (format!("{root}/installed_plugins.json"), plugin),
            (format!("{root}/package.json"), needs),
            (format!("{root}/omp-plugins.lock.json"), off),
            (
                format!("{root}/node_modules/one/package.json"),
                r#"{"omp":{}}"#,
            ),
            (
                format!("{root}/node_modules/two/package.json"),
                r#"{"omp":{}}"#,
            ),
            (format!("{root}/node_modules/three/package.json"), "{}"),
        ];
        let files: Vec<_> = files.iter().map(|(at, of)| (at.as_str(), *of)).collect();
        let folder = Folder::new("brought-named", &files);
        let named = |of: &Code| -> Vec<_> {
            let within = |at: &PathBuf| at.strip_prefix(&*folder).unwrap_or(at).to_owned();
            of.named.iter().map(within).collect()
        };
        let found = look_in(&folder).unwrap();
        let one = format!("{root}/node_modules/one");
        let all = [".omp/extensions/a.ts", ".omp/hooks/post/b.ts", "/x/a", &one];
        assert_eq!(named(&found), all.map(PathBuf::from));
        assert!(found.has_commands);

        // The tools come with all there is beside them, which counts then.
        fs::write(folder.join(".omp/z.ts"), "").unwrap();
        assert_eq!(look_in(&folder).unwrap().mark, found.mark);
        fs::create_dir(folder.join(".omp/tools")).unwrap();
        fs::write(folder.join(".omp/tools/t.ts"), "").unwrap();
        let found = look_in(&folder).unwrap();
        assert!(named(&found).contains(&PathBuf::from(".omp")));
        assert!(found.files.contains(".omp/z.ts (extension)"));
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
