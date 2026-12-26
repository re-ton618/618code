//! How OMP is started in a folder: what that brings runs only where the user
//! said so, for just what is there now ([`super::brought`]).
//!
//! OMP finds nothing by itself (`--no-extensions`): it would load an extension at
//! once as the settings beside it change, so also what an agent puts there while
//! it works. What may run is named to it: what the user has for all folders and,
//! where they said so, what the folder brought as they were asked. MCP servers
//! have no names there, but OMP looks for them only as it starts.
//!
//! What it has no way to be told of by name stays off in every folder: extensions
//! and programs that a project's settings name, language servers of a project,
//! which it looks for as it needs one, and commands that are code. Those it still
//! loads in an agent that another one hands work to: where the user said no to
//! some, no agent hands on any.
//!
//! All of this was seen in runs of OMP 19.8.14.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::brought::{self, holds_code, plugins, read, says};
use super::process::Programs;
use super::{home, own};
use crate::agent::{Brought, Permission, Trust};

/// The settings that name a program or whom to speak to: a project has no say in
/// them.
const NAMING: [&str; 8] = [
    "shellPath",
    "shellCommandPrefix",
    "python.interpreter",
    "browser.webkitPath",
    "images.urls.backends",
    "images.urls.command",
    "live.endpoint",
    "live.apiKey",
];
const EXTENSIONS: &str = "extensions";

/// How a process is to start in a folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) enum Way {
    /// In this folder, with these arguments.
    Goes { within: String, args: Vec<String> },
    /// Not before the user said whether what is there may run.
    Asks {
        files: String,
        mark: String,
        has_commands: bool,
    },
}

impl Way {
    /// As if there were nothing to know of any folder.
    pub(super) fn plain(folder: &str) -> Self {
        Self::Goes {
            within: folder.to_owned(),
            args: Vec::new(),
        }
    }

    /// With these arguments too, once it goes.
    pub(super) fn with(mut self, more: Vec<String>) -> Self {
        if let Self::Goes { args, .. } = &mut self {
            args.extend(more);
        }
        self
    }
}

/// What the user is asked of a folder that brings the `files`.
pub(super) fn question(files: String, mark: String, has_commands: bool) -> Brought {
    let mut why = "OMP takes this up by itself as it starts here, whatever the permission. \
        Let it run only if you trust where the folder comes from."
        .to_owned();
    if has_commands {
        why.push_str(" Without it, an agent here cannot hand work to others.");
    }
    Brought {
        files: files.into(),
        mark: mark.into(),
        why: why.into(),
    }
}

/// How OMP starts in `folder` for an agent with that permission, by what the
/// user said of the folder. It looks at files, and may run OMP to know the
/// user's settings.
pub(super) fn way(
    omp: &dyn Programs,
    folder: &str,
    trust: Option<&Trust>,
    permission: Permission,
) -> Result<Way, String> {
    let own = Own(home::folder(""));
    way_with(&own, omp, folder, trust, permission)
}

fn way_with(
    own: &Own,
    omp: &dyn Programs,
    folder: &str,
    trust: Option<&Trust>,
    permission: Permission,
) -> Result<Way, String> {
    let brought = brought::look(Path::new(folder), &brought::home());
    let said = brought.as_ref().map(|brought| {
        let trust = trust.filter(|trust| trust.mark == brought.mark);
        (brought, trust.map(|trust| trust.runs))
    });
    let (allowed, refused) = match said {
        Some((brought, None)) => {
            return Ok(Way::Asks {
                files: brought.files.clone(),
                mark: brought.mark.clone(),
                has_commands: brought.has_commands,
            });
        }
        Some((brought, Some(true))) => (Some(brought), None),
        Some((brought, Some(false))) => (None, Some(brought)),
        None => (None, None),
    };
    let theirs = own.settings(omp);
    let mut all = json!({
        "mcp": { "enableProjectConfig": allowed.is_some() },
        "lsp": {
            "projectConfig": false,
            "localBinaries": false,
            // The project's own checks, which run its code without a question.
            "workspaceDiagnostics": refused.is_none() && permission == Permission::Full,
        },
    });
    for key in NAMING {
        let place = key.split('.').fold(&mut all, |all, part| &mut all[part]);
        *place = theirs.get(key).cloned().unwrap_or_default();
    }
    if refused.is_some_and(|brought| brought.has_commands) {
        all["task"] = json!({ "maxRecursionDepth": 0 });
    }
    let settings = own::settings("folder.yml", &all.to_string())?;
    let mut args = vec![
        "--config".to_owned(),
        settings,
        "--no-extensions".to_owned(),
    ];
    let named = allowed.map_or(&[][..], |brought| &brought.named);
    for at in own.named(&theirs).iter().chain(named) {
        args.extend(["-e".to_owned(), at.to_string_lossy().into_owned()]);
    }
    let mut within = folder.to_owned();
    if refused.is_some() {
        args.extend(["--cwd".to_owned(), within]);
        // OMP takes the variables of a `.env` where it is started.
        within = own::nowhere()?.to_string_lossy().into_owned();
    }
    Ok(Way::Goes { within, args })
}

/// What the user has of OMP for all folders, by where that is.
struct Own(PathBuf);

impl Own {
    /// Those settings of the user's that count here, by their names. OMP is
    /// asked only where the file may have one.
    fn settings(&self, omp: &dyn Programs) -> Map<String, Value> {
        let words = NAMING.iter().filter_map(|key| key.rsplit('.').next());
        let words: Vec<_> = words.chain([EXTENSIONS]).collect();
        let files = ["config.yml", "settings.json"];
        let files = files.map(|file| read(&self.0.join(file)));
        if !files
            .iter()
            .flatten()
            .any(|text| says(text, words.iter().copied()))
        {
            return Map::new();
        }
        let list = omp.ask(&["config", "list", "--scope", "global", "--json"]);
        let list = list.and_then(|list| {
            serde_json::from_str::<Map<String, Value>>(&list).map_err(|error| error.to_string())
        });
        let mut list = list.unwrap_or_else(|why| {
            log::warn!("618code: OMP did not tell the user's settings: {why}");
            Map::new()
        });
        list.values_mut().for_each(|of| *of = of["value"].take());
        list
    }

    /// What is to be named to OMP of that.
    fn named(&self, settings: &Map<String, Value>) -> Vec<PathBuf> {
        let mut named = Vec::new();
        // The hooks and tools of a folder that is named come with it.
        if ["hooks", "tools"].map(|of| holds_code(&self.0.join(of), 2)) != [false; 2] {
            named.push(self.0.clone());
        }
        let extensions = self.0.join(EXTENSIONS);
        if holds_code(&extensions, 2) {
            named.push(extensions);
        }
        let more = settings.get(EXTENSIONS).and_then(Value::as_array);
        let more = more.into_iter().flatten().filter_map(Value::as_str);
        // Any other would be one of the folder's.
        let more = more.map(PathBuf::from);
        named.extend(more.filter(|at| at.is_absolute() || at.starts_with("~")));
        if let Some(root) = self.0.parent() {
            named.extend(plugins(&root.join("plugins")));
        }
        named
    }
}

#[cfg(all(test, unix))]
mod real;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Fake, Folder};

    const LIST: &str = "config list --scope global --json";

    fn args(own: &Folder, folder: &Folder, omp: &Fake, runs: bool) -> String {
        let folder = folder.to_str().unwrap();
        let own = Own(own.join("agent"));
        let way =
            |trust: Option<&Trust>| way_with(&own, omp, folder, trust, Permission::Ask).unwrap();
        let trust = match way(None) {
            Way::Goes { args, .. } => return args.join(" "),
            Way::Asks { mark, .. } => Trust { runs, mark },
        };
        match way(Some(&trust)) {
            Way::Goes { args, .. } => args.join(" "),
            asks => panic!("{asks:?}"),
        }
    }

    fn settings_in(args: &str) -> Value {
        let file = args.split(' ').nth(1).unwrap();
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
    }

    #[test]
    fn what_the_user_has_for_all_folders_goes_on() {
        let brings = Folder::new("guard-brings", &[(".omp/hooks/pre/a.ts", "")]);
        let nothing = Folder::new("guard-nothing", &[("a", "")]);
        let omp = Fake::default();
        let bare = Folder::new("guard-bare", &[("agent/config.yml", "theme: {}")]);
        assert!(!args(&bare, &nothing, &omp, false).contains(" -e "));
        assert!(omp.ran.lock().unwrap().is_empty());

        let settings = "extensions: [~/x.ts]\nshellPath: /bin/fish";
        let plugin = r#"{"plugins":{"a@b":[{"installPath":"/p"}]}}"#;
        let own = [
            ("agent/config.yml", settings),
            ("agent/extensions/a.ts", ""),
            ("agent/tools/b/index.ts", ""),
            ("plugins/installed_plugins.json", plugin),
        ];
        let own = Folder::new("guard-own", &own);
        let whole = if cfg!(windows) { "C:/y" } else { "/y" };
        let list = json!({
            "extensions": { "value": ["~/x.ts", whole, "./.omp/z.ts"] },
            "shellPath": { "value": "/bin/fish" },
        });
        let list = (LIST.to_owned(), list.to_string());
        omp.prints.lock().unwrap().extend([list]);
        let agent = own.join("agent");
        let beside = agent.join("extensions");
        let (agent, beside) = (agent.display(), beside.display());
        let theirs = format!("-e {agent} -e {beside} -e ~/x.ts -e {whole} -e /p");
        for (folder, runs) in [(&brings, false), (&brings, true), (&nothing, false)] {
            let args = args(&own, folder, &omp, runs);
            let named = format!(" --no-extensions {theirs}");
            assert!(args.contains(&named), "{args}");
            assert!(!args.contains("z.ts"));
            let hook = brings.join(".omp").join("hooks/pre").join("a.ts");
            let hook = format!("-e {}", hook.display());
            assert_eq!(args.contains(&hook), runs);
            // What names a program is the user's, or none.
            let settings = settings_in(&args);
            assert_eq!(settings["shellPath"], "/bin/fish");
            let urls = settings["images"]["urls"].as_object().unwrap();
            assert_eq!(urls["command"], Value::Null);
            assert_eq!(settings["mcp"]["enableProjectConfig"], runs);
            assert_eq!(settings["lsp"]["localBinaries"], false);
        }
    }

    #[test]
    fn no_work_is_handed_on_where_commands_were_refused() {
        let own = Folder::new("guard-commands-own", &[("agent/a", "")]);
        let brings = Folder::new("guard-commands", &[(".omp/commands/a/index.ts", "")]);
        let omp = Fake::default();
        for (runs, depth) in [(true, Value::Null), (false, 0.into())] {
            let settings = settings_in(&args(&own, &brings, &omp, runs));
            assert_eq!(settings["task"]["maxRecursionDepth"], depth);
        }
    }
}
