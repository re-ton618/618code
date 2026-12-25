//! How OMP is started in a folder: what that brings runs only where the user
//! said so, for just what is there now ([`super::brought`]).
//!
//! Elsewhere OMP finds none of it, nor what an agent puts there while it works:
//! OMP loads an extension at once as the settings beside it change. What the
//! user has for all folders goes on. `--no-extensions` leaves that out as well,
//! so it is named again; OMP has no way to name a command of the user's that is
//! code, nor a plugin. Where there are such, only a folder that brings something
//! is without them, and the question says so.
//!
//! All of this was seen in runs of OMP 19.8.14.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::brought::{self, EXTENSIONS, NAMING, holds_code, names, read, says};
use super::process::Programs;
use super::{home, own};
use crate::agent::{Brought, Permission, Trust};

/// How a process is to start in a folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) enum Way {
    /// In this folder, with these arguments.
    Goes { within: String, args: Vec<String> },
    /// Not before the user said whether what is there may run.
    Asks {
        files: String,
        mark: String,
        without_own: bool,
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
}

/// What the user is asked of a folder that brings the `files`.
pub(super) fn question(files: String, mark: String, without_own: bool) -> Brought {
    let mut why = "OMP runs this by itself as it starts here, whatever the permission. \
        Let it run only if you trust where the folder comes from."
        .to_owned();
    if without_own {
        why.push_str(" Without it, your own OMP plugins and command files are off here too.");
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
    let own = Own::of(home::folder(""));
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
    let Some(brought) = brought else {
        // Whatever it lacks here would be missed for nothing.
        let mut args = settings(&[], permission == Permission::Full)?;
        if !own.is_lost {
            args.extend(own.named(&own.settings(omp)));
        }
        return Ok(Way::Goes {
            within: folder.to_owned(),
            args,
        });
    };
    match trust.filter(|trust| trust.mark == brought.mark.as_str()) {
        None => Ok(Way::Asks {
            files: brought.files,
            mark: brought.mark,
            without_own: own.is_lost,
        }),
        Some(trust) if trust.runs => Ok(Way::plain(folder)),
        Some(_) => {
            let theirs = own.settings(omp);
            let own_or_none = |key: &str| {
                let value = theirs.get(key).cloned().unwrap_or_default();
                (key.to_owned(), value)
            };
            let mut args = settings(&NAMING.map(own_or_none), false)?;
            args.extend(own.named(&theirs));
            args.extend(["--cwd".to_owned(), folder.to_owned()]);
            // OMP takes the variables of a `.env` where it is started.
            Ok(Way::Goes {
                within: own::nowhere()?.to_string_lossy().into_owned(),
                args,
            })
        }
    }
}

/// What the user has of OMP for all folders.
struct Own {
    folder: PathBuf,
    /// Some of that cannot be named to OMP.
    is_lost: bool,
}

impl Own {
    fn of(folder: PathBuf) -> Self {
        let commands = folder.join("commands");
        let has_command = |name: &String| holds_code(&commands.join(name), 0);
        let plugins = folder.parent().map(|root| root.join("plugins"));
        let is_lost = names(&commands).iter().any(has_command)
            || plugins.is_some_and(|plugins| holds_code(&plugins, 1));
        Self { folder, is_lost }
    }

    /// Those settings of the user's that count here, by their names. OMP is
    /// asked only where the file may have one.
    fn settings(&self, omp: &dyn Programs) -> Map<String, Value> {
        let words = NAMING.iter().filter_map(|key| key.rsplit('.').next());
        let words: Vec<_> = words.chain([EXTENSIONS]).collect();
        let files = ["config.yml", "settings.json"];
        let files = files.map(|file| read(&self.folder.join(file)));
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

    /// The arguments that name them, and nothing else that is code.
    fn named(&self, settings: &Map<String, Value>) -> Vec<String> {
        let mut args = vec!["--no-extensions".to_owned()];
        let mut name = |at: &Path| {
            args.extend(["-e".to_owned(), at.to_string_lossy().into_owned()]);
        };
        let extensions = self.folder.join(EXTENSIONS);
        // The hooks and tools of a folder that is named come with it.
        if ["hooks", "tools"].map(|of| holds_code(&self.folder.join(of), 2)) != [false; 2] {
            name(&self.folder);
        }
        if holds_code(&extensions, 2) {
            name(&extensions);
        }
        let more = settings.get(EXTENSIONS).and_then(Value::as_array);
        for at in more.into_iter().flatten().filter_map(Value::as_str) {
            // Any other would be one of the folder's.
            let at = Path::new(at);
            if at.is_absolute() || at.starts_with("~") {
                name(at);
            }
        }
        args
    }
}

/// The arguments that give OMP the app's file over all settings of the folder:
/// no server that it names, and what is `named` in place of its own.
/// `checks` lets a model have the project's own checks run without a question.
fn settings(named: &[(String, Value)], checks: bool) -> Result<Vec<String>, String> {
    let mut all = json!({
        "mcp": { "enableProjectConfig": false },
        "lsp": { "projectConfig": false, "localBinaries": false },
    });
    if !checks {
        all["lsp"]["workspaceDiagnostics"] = false.into();
    }
    for (key, value) in named {
        let place = key.split('.').fold(&mut all, |all, part| &mut all[part]);
        *place = value.clone();
    }
    let text = all.to_string();
    // OMP follows the file: another one is not to change under it.
    let name = format!("folder-{}.yml", &brought::mark(&text)[..12]);
    Ok(vec!["--config".to_owned(), own::settings(&name, &text)?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Fake, Folder};

    const LIST: &str = "config list --scope global --json";

    fn args(own: &Folder, folder: &Folder, omp: &Fake) -> String {
        let folder = folder.to_str().unwrap();
        let own = Own::of(own.join("agent"));
        let way =
            |trust: Option<&Trust>| way_with(&own, omp, folder, trust, Permission::Ask).unwrap();
        let trust = match way(None) {
            Way::Goes { args, .. } => return args.join(" "),
            Way::Asks { mark, .. } => Trust { runs: false, mark },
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
        assert!(!args(&bare, &nothing, &omp).contains(" -e "));
        assert!(omp.ran.lock().unwrap().is_empty());

        let own = Folder::new(
            "guard-own",
            &[
                (
                    "agent/config.yml",
                    "extensions: [~/x.ts]\nshellPath: /bin/fish",
                ),
                ("agent/extensions/a.ts", ""),
                ("agent/tools/b/index.ts", ""),
            ],
        );
        let list = json!({
            "extensions": { "value": ["~/x.ts", "/y", "./.omp/z.ts"] },
            "shellPath": { "value": "/bin/fish" },
        });
        let mut prints = omp.prints.lock().unwrap();
        prints.insert(LIST.to_owned(), list.to_string());
        drop(prints);
        let agent = own.join("agent").to_string_lossy().into_owned();
        for folder in [&brings, &nothing] {
            let args = args(&own, folder, &omp);
            let named =
                format!(" --no-extensions -e {agent} -e {agent}/extensions -e ~/x.ts -e /y");
            assert!(args.contains(&named), "{args}");
            assert!(!args.contains("z.ts"));
        }
        // What names a program is the user's, or none.
        let settings = settings_in(&args(&own, &brings, &omp));
        assert_eq!(settings["shellPath"], "/bin/fish");
        assert_eq!(settings["images"]["urls"]["command"], Value::Null);
        assert!(
            settings["images"]["urls"]
                .as_object()
                .unwrap()
                .contains_key("command")
        );
        let settings = settings_in(&args(&own, &nothing, &omp));
        assert_eq!(settings.get("shellPath"), None);
    }

    #[test]
    fn what_cannot_be_named_is_missed_only_where_the_folder_brings_something() {
        let own = Folder::new("guard-lost", &[("agent/commands/a/index.ts", "")]);
        let brings = Folder::new("guard-lost-brings", &[(".omp/tools/a.ts", "")]);
        let nothing = Folder::new("guard-lost-nothing", &[("a", "")]);
        let omp = Fake::default();
        assert!(!args(&own, &nothing, &omp).contains("--no-extensions"));
        assert!(args(&own, &brings, &omp).contains("--no-extensions"));
        let own = Own::of(own.join("agent"));
        let folder = brings.to_str().unwrap();
        let way = way_with(&own, &omp, folder, None, Permission::Ask);
        assert!(matches!(
            way,
            Ok(Way::Asks {
                without_own: true,
                ..
            })
        ));
    }
}
