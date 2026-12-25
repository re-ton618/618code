//! OMP's skills and MCP servers. OMP has no command that tells of all of
//! them or changes them for one folder, so a script of the app's own
//! (`skills/bridge.js`) runs inside it, as an extension, and does it with
//! OMP's own parts: `omp models` loads one without beginning a session.
//!
//! # Where OMP keeps what
//!
//! - A skill is a folder with a `SKILL.md`: for all folders in
//!   `~/.omp/agent/skills`, for one in its `.omp/skills`. It is off where
//!   `disabledExtensions` of `config.yml` has `skill:NAME`: in
//!   `~/.omp/agent` for all, in the folder's `.omp` for that one. What is off
//!   for all is on in a folder whose `enabledExtensions` has it.
//! - A server is in `mcp.json`, in the same two places. `enabled` there turns
//!   it off, as OMP's `/mcp disable` does; another tool's, whose file is not
//!   OMP's to write, is off where `disabledServers` in the file for all has
//!   its name. In one folder it is off as a skill is, as `mcp:NAME`. One that
//!   is off for all cannot be on in one folder.
//!
//! What a server is given goes over the input of the process, and never comes
//! back: OMP tells only the names.

use std::path::Path;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use nsh_core::prelude::SharedString;
use serde_json::{Map, Value, json};

use super::process::{Ends, Frame, Line, Programs};
use super::voice_engines;
use crate::model::skills::typed::typed;
use crate::model::skills::{
    Ask, Check, Goes, How, Item, ItemId, Kind, NewServer, Scope, Told, Why,
};

const BRIDGE: &str = include_str!("skills/bridge.js");
/// What that one brings along, under the name it asks for.
const SPLICES: &str = include_str!("skills/splices.js");
/// How long it is given. It takes a second, and waits up to five for another
/// that writes to the same file.
const PATIENCE: Duration = Duration::from_secs(30);
/// The same for a server that is tried, which may have to be downloaded: the
/// script gives up a little earlier.
const TRIES: Duration = Duration::from_secs(60);

/// How OMP begins to say that the script does not work in it: a part of its
/// own that the script uses is not where it was.
const NOT_LOADED: &str = "Failed to load extension";

/// Has OMP do what is asked, in `folder` or, without one, for all. It waits
/// for the answer.
pub(crate) fn ask(omp: &dyn Programs, folder: Option<&str>, ask: &Ask) -> Result<Told, String> {
    voice_engines::keep("splices.js", SPLICES)?;
    let script = voice_engines::keep("skills.js", BRIDGE)?;
    let args = ["models", "--no-extensions", "-e", &script].map(str::to_owned);
    // Not in the folder itself: a process of OMP's moves settings it cannot
    // read out of the way as it starts, and this is only to look.
    let at = Path::new(&script).parent().unwrap_or(Path::new("/"));
    let (says, heard) = channel();
    let process = omp.start(
        &at.to_string_lossy(),
        &args,
        &[],
        Ends::Soon,
        Box::new(move |frame| {
            // It may say more as it ends, to nobody.
            let _ = says.send(frame);
        }),
    )?;
    process.send(Line::Json(request(folder, ask)));
    let patience = match ask {
        Ask::Check(_) => TRIES,
        _ => PATIENCE,
    };
    let until = Instant::now() + patience;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        match heard.recv_timeout(left) {
            Ok(Frame::Said(said)) if said["type"] == "skills" => return read(&said),
            Ok(Frame::Said(_)) => {}
            Ok(Frame::Gone(why)) => {
                return Err(if why.starts_with(NOT_LOADED) {
                    log::warn!("618code: OMP does not tell of its skills: {why}");
                    "This version of OMP does not let the app at its skills and servers.".to_owned()
                } else {
                    format!("OMP stopped before it answered: {why}")
                });
            }
            Err(_) => return Err("OMP did not answer.".to_owned()),
        }
    }
}

fn request(folder: Option<&str>, ask: &Ask) -> Value {
    let of = |item: &ItemId, act: &str| {
        let kind = match item.kind {
            Kind::Skill => "skill",
            Kind::Server => "server",
        };
        json!({ "do": act, "kind": kind, "name": item.name.as_str(), "path": item.path.as_str() })
    };
    let written = |scope: Scope| match scope {
        Scope::All => "all",
        Scope::Folder => "folder",
    };
    let mut request = match ask {
        Ask::List => json!({ "do": "list" }),
        Ask::Turn { item, scope, on } => {
            let mut turn = of(item, "turn");
            turn["scope"] = written(*scope).into();
            turn["on"] = (*on).into();
            turn
        }
        Ask::Remove(item, goes) => {
            let mut remove = of(item, "remove");
            if let Goes::Folder {
                path,
                leads,
                link,
                repository,
            } = goes
            {
                remove["goes"] = json!({
                    "path": path.as_str(), "leads": leads.as_str(), "link": link,
                    "repository": repository,
                });
            }
            remove
        }
        Ask::AddSkill { from, scope } => {
            json!({ "do": "addSkill", "from": from, "scope": written(*scope) })
        }
        Ask::AddServer {
            server: new, scope, ..
        } => json!({
            "do": "addServer", "name": new.name, "server": server(new), "scope": written(*scope),
        }),
        Ask::Check(name) => json!({ "do": "check", "name": name.as_str() }),
    };
    request["folder"] = folder.into();
    request
}

/// The server as OMP writes it down.
fn server(new: &NewServer) -> Value {
    let given: Map<_, _> = new
        .given
        .iter()
        .map(|(name, value)| (name.clone(), value.tell().into()))
        .collect();
    let (mut server, given_as) = match &new.how {
        How::Command(words) => {
            let (program, arguments) = words
                .split_first()
                .map_or(("", &[][..]), |(of, rest)| (of, rest));
            let mut server = json!({ "type": "stdio", "command": program });
            if !arguments.is_empty() {
                server["args"] = arguments.into();
            }
            (server, "env")
        }
        How::Address(address) => (json!({ "type": "http", "url": address }), "headers"),
    };
    if !given.is_empty() {
        server[given_as] = given.into();
    }
    server
}

fn read(said: &Value) -> Result<Told, String> {
    if let Some(why) = said["error"].as_str() {
        return Err(why.to_owned());
    }
    let checked = &said["checked"];
    if !checked.is_null() {
        return Ok(Told::Checked(match checked["failed"].as_str() {
            Some(why) => Check::Failed(why.to_owned().into()),
            None => Check::Tools(checked["tools"].as_u64().unwrap_or_default() as u32),
        }));
    }
    if let Some(path) = said["trash"].as_str() {
        return Ok(Told::ToTrash(path.to_owned()));
    }
    let items = said["items"].as_array().ok_or("OMP told nothing.")?;
    Ok(Told::Items(
        items.iter().filter_map(item).collect(),
        words(&said["problems"]),
    ))
}

fn item(said: &Value) -> Option<Item> {
    let text =
        |key: &str| -> SharedString { said[key].as_str().unwrap_or_default().to_owned().into() };
    let kind = match said["kind"].as_str()? {
        "skill" => Kind::Skill,
        "server" => Kind::Server,
        _ => return None,
    };
    let why = text("why");
    let runs = words(&said["runs"]);
    let mut given = words(&said["env"]);
    given.extend(words(&said["headers"]));
    Some(Item {
        id: ItemId {
            kind,
            name: said["name"].as_str()?.to_owned().into(),
            path: text("path"),
        },
        about: text("about"),
        level: match said["level"].as_str()? {
            "folder" => Scope::Folder,
            _ => Scope::All,
        },
        by: text("by"),
        everywhere: said["all"].as_bool(),
        here: said["here"].as_bool()?,
        why: match why.as_str() {
            "" => Why::Plain,
            "all" => Why::OffForAll,
            _ => Why::Other(why),
        },
        goes: goes(&said["removable"]),
        reached: if runs.is_empty() {
            text("address")
        } else {
            typed(&runs).into()
        },
        given,
    })
}

/// What goes as it is removed: none where it is not the app's to remove.
fn goes(said: &Value) -> Option<Goes> {
    let text = |key: &str| said[key].as_str().unwrap_or_default().to_owned().into();
    let is = |key: &str| said[key] == true;
    match said {
        Value::Bool(true) => Some(Goes::Entry),
        Value::Object(_) => Some(Goes::Folder {
            path: text("path"),
            leads: text("leads"),
            link: is("link"),
            repository: is("repository"),
        }),
        _ => None,
    }
}

fn words(said: &Value) -> Vec<SharedString> {
    let words = said.as_array().into_iter().flatten();
    let words = words.filter_map(Value::as_str);
    words.map(|of| of.to_owned().into()).collect()
}

#[cfg(test)]
mod tests;
