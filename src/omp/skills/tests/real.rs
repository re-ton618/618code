//! The script of [`super::super`] against the OMP on this computer, in a home
//! of its own: `cargo test -- --ignored the_real_omp`. An update of OMP may
//! break it, and no recorded answer would tell.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::*;
use crate::omp::process::{Installed, Program};

/// The real OMP in a home of its own.
pub(in crate::omp) struct Home {
    pub(in crate::omp) at: PathBuf,
    pub(in crate::omp) omp: Installed,
}

const SETTINGS: &str = "# by hand\ntheme:\n    dark:   nord     # nice\n\
    disabledExtensions:      # off everywhere\n    # noisy\n    - \"skill:noisy\"   # too long\n\
    \nretry: { enabled: true,   maxRetries: 3 }\n\n# the end\n";
const SERVERS: &str = "{\n    \"disabledServers\": [\"other\"],\n    \"mcpServers\": {\n        \
    \"zed\": { \"command\": \"zed\", \"args\": [\"--token\", \"hush-1\"], \"env\": {\"K\": \
    \"hush-2\"} }\n    },\n    \"later\": 3\n}\n";

impl Home {
    /// `name` is one test's alone.
    pub(in crate::omp) fn new(name: &str) -> Self {
        let at = std::env::current_dir().unwrap();
        let at = at.join(format!("target/618code-omp-{name}-{}", std::process::id()));
        fs::create_dir_all(at.join("home/.omp/agent")).unwrap();
        for folder in ["harbor", "other", "run", "tides"] {
            fs::create_dir_all(at.join(folder)).unwrap();
        }
        let real = Installed(&crate::omp::process::PROGRAM).path().unwrap();
        let root = at.display();
        let script = format!(
            "#!/bin/sh\nexec env -i PATH=/usr/bin:/bin HOME='{root}/home' \
             XDG_RUNTIME_DIR='{root}/run' '{real}' \"$@\"\n"
        );
        let program = at.join("omp");
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
        fs::write(at.join("home/.omp/agent/config.yml"), SETTINGS).unwrap();
        fs::write(at.join("home/.omp/agent/mcp.json"), SERVERS).unwrap();
        let skill = "---\nname: tides\ndescription: Tells the tide.\n---\nHigh at 04:42.\n";
        fs::write(at.join("tides/SKILL.md"), skill).unwrap();
        let program = Program {
            name: "OMP",
            page: "",
            file: "omp",
            named_by: "",
            homes: &[],
            sessions: PathBuf::new,
            loads_code: false,
            found: OnceLock::from(program),
        };
        Self {
            at,
            omp: Installed(Box::leak(Box::new(program))),
        }
    }

    fn does(&self, folder: &str, what: &Ask) -> Vec<Item> {
        match ask(&self.omp, self.at.join(folder).to_str(), what).unwrap() {
            Told::Items(items, _) => items,
            other => panic!("it is a list: {other:?}"),
        }
    }

    /// Whether it is on for all folders, in `harbor` and in `other`.
    fn states(&self, name: &str) -> [Option<bool>; 3] {
        let [harbor, other] = ["harbor", "other"].map(|folder| {
            let items = self.does(folder, &Ask::List);
            items.into_iter().find(|of| of.id.name == *name)
        });
        let everywhere = harbor.as_ref().and_then(|of| of.everywhere);
        [
            everywhere,
            harbor.map(|of| of.here),
            other.map(|of| of.here),
        ]
    }

    fn turn(&self, item: &ItemId, scope: Scope, on: bool) -> [Option<bool>; 3] {
        let item = item.clone();
        let name = item.name.clone();
        self.does("harbor", &Ask::Turn { item, scope, on });
        self.states(&name)
    }

    fn file(&self, path: &str) -> String {
        fs::read_to_string(self.at.join(path)).unwrap_or_default()
    }

    /// The names of the skills OMP itself lists.
    fn lists(&self, folder: &Path) -> String {
        let folder = folder.to_str().unwrap();
        self.omp.ask(&["skill", "list", folder]).unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.at);
    }
}

#[test]
#[ignore = "runs the installed OMP"]
fn the_real_omp_adds_turns_and_removes_and_leaves_the_files_as_they_were() {
    let home = Home::new("turns");
    let from = home.at.join("tides").to_str().unwrap().to_owned();
    let scope = Scope::All;
    let items = home.does("harbor", &Ask::AddSkill { from, scope });
    let of = |items: &[Item], name: &str| {
        let item = items.iter().find(|of| of.id.name == *name);
        item.unwrap_or_else(|| panic!("{name} is there: {items:?}"))
            .clone()
    };
    let (tides, zed) = (of(&items, "tides"), of(&items, "zed"));
    let goes = Goes::Folder {
        path: home
            .at
            .join("home/.omp/agent/skills/tides")
            .to_str()
            .unwrap()
            .to_owned()
            .into(),
        leads: SharedString::default(),
        link: false,
        repository: false,
    };
    assert_eq!(
        (&tides.goes, &zed.goes),
        (&Some(goes.clone()), &Some(Goes::Entry))
    );
    assert!(!format!("{items:?}").contains("hush"), "{items:?}");

    let (on, off) = (Some(true), Some(false));
    for item in [&tides.id, &zed.id] {
        assert_eq!(home.turn(item, Scope::Folder, false), [on, off, on]);
        assert_eq!(home.turn(item, Scope::Folder, true), [on, on, on]);
        assert_eq!(home.turn(item, Scope::All, false), [off, off, off]);
        assert_eq!(home.turn(item, Scope::All, true), [on, on, on]);
    }
    assert_eq!(home.file("home/.omp/agent/config.yml"), SETTINGS);
    assert_eq!(home.file("home/.omp/agent/mcp.json"), SERVERS);
    assert!(!home.at.join("harbor/.omp/config.yml").exists());

    // Off for all but in one folder, as OMP lists them too.
    home.turn(&tides.id, Scope::All, false);
    let turned = home.file("home/.omp/agent/config.yml");
    let item = "    - \"skill:noisy\"   # too long\n";
    let more = format!("{item}    - skill:tides\n");
    assert_eq!(turned, SETTINGS.replace(item, &more));
    assert_eq!(home.turn(&tides.id, Scope::Folder, true), [off, on, off]);
    assert!(home.lists(&home.at.join("harbor")).contains("tides"));
    assert!(!home.lists(&home.at.join("other")).contains("tides"));
    home.turn(&tides.id, Scope::All, true);

    let server = |name| {
        let words = ["false", "x y"].map(str::to_owned).into();
        new_server(name, How::Command(words), &[("K", "hush-3")])
    };
    let items = home.does("harbor", &server("mine"));
    let mine = of(&items, "mine");
    assert_eq!((mine.level, mine.everywhere), (Scope::Folder, None));
    let again = ask(&home.omp, home.at.join("harbor").to_str(), &server("mine"));
    assert!(again.unwrap_err().contains("already"));
    let tried = ask(
        &home.omp,
        home.at.join("harbor").to_str(),
        &Ask::Check("mine".into()),
    );
    assert!(matches!(tried, Ok(Told::Checked(Check::Failed(_)))));

    // Two at once lose nothing of one another.
    std::thread::scope(|scope| {
        for name in ["a", "b", "c", "d"] {
            let (home, server) = (&home, &server);
            scope.spawn(move || home.does("harbor", &server(name)));
        }
    });
    let kept: Value = serde_json::from_str(&home.file("harbor/.omp/mcp.json")).unwrap();
    assert_eq!(kept["mcpServers"].as_object().unwrap().len(), 5);

    let left = home.does("harbor", &Ask::Remove(zed.id, Goes::Entry));
    assert!(left.iter().all(|of| of.id.name != "zed"));
    // A skill is for the trash: OMP only tells which folder.
    let folder = home.at.join("home/.omp/agent/skills/tides");
    let removes = |goes| {
        let remove = Ask::Remove(tides.id.clone(), goes);
        ask(&home.omp, home.at.join("harbor").to_str(), &remove)
    };
    let path = folder.to_str().unwrap().to_owned();
    assert_eq!(removes(goes.clone()), Ok(Told::ToTrash(path)));
    // It became a repository since the user was told.
    fs::create_dir(folder.join(".git")).unwrap();
    assert!(removes(goes).unwrap_err().contains("Nothing was removed"));
    assert!(folder.join("SKILL.md").exists());
    assert!(home.at.join("tides/SKILL.md").exists());
    assert_eq!(home.file("home/.omp/agent/config.yml"), SETTINGS);
}

/// A server's entry, which gives up after two seconds.
fn entry(command: &str, args: &[&str]) -> Value {
    json!({ "command": command, "args": args, "timeout": 2000 })
}

fn is_there(process: &str) -> bool {
    // One that ended and was not asked for yet has nothing left to run.
    let status = fs::read_to_string(format!("/proc/{process}/status")).unwrap_or_default();
    status.contains("State:") && !status.contains("State:\tZ")
}

#[test]
#[ignore = "runs the installed OMP"]
fn the_real_omp_leaves_no_server_running_that_was_tried_and_tells_what_a_thread_gets() {
    let home = Home::new("tries");
    let pids = home.at.join("pids");
    let hangs = format!(
        "echo $$ >> '{0}'; sleep 300 & echo $! >> '{0}'; wait",
        pids.display()
    );
    let mut mac = entry("mac", &[]);
    mac["platforms"] = json!(["darwin"]);
    let mut asks = entry("sh", &["-c", "echo \"got $K and $S\" >&2; exit 3"]);
    asks["env"] = json!({ "K": "!echo from-command", "S": "ab1" });
    let servers = json!({ "mcpServers": {
        "hangs": entry("sh", &["-c", &hangs]),
        "asks": asks,
        "exa": entry("npx", &["exa-mcp"]),
        "repl": entry("/opt/node_repl", &[]),
        "mac": mac,
        "db": entry("db", &["--pass", "hunter2", "--pat", "abcDEF12", "--pw=x1", "-p", "x2",
            "--path", "/tmp/x"]),
    }});
    fs::write(
        home.at.join("home/.omp/agent/mcp.json"),
        servers.to_string(),
    )
    .unwrap();
    let harbor = home.at.join("harbor");
    let check = |name: &'static str| {
        let tried = ask(&home.omp, harbor.to_str(), &Ask::Check(name.into())).unwrap();
        let Told::Checked(Check::Failed(why)) = tried else {
            panic!("{name} does not answer: {tried:?}");
        };
        why
    };
    check("hangs");
    let started = fs::read_to_string(&pids).unwrap();
    assert!(started.lines().count() >= 2);
    // One that is killed takes a moment to be gone.
    let until = Instant::now() + Duration::from_secs(1);
    let left = loop {
        let left: Vec<_> = started.lines().filter(|pid| is_there(pid)).collect();
        if left.is_empty() || Instant::now() >= until {
            break left;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    for pid in &left {
        let _ = std::process::Command::new("kill")
            .args(["-9", pid])
            .status();
    }
    assert!(left.is_empty(), "{left:?} still run");

    // A thread would run what a value says, too; and nothing of it is told.
    let why = check("asks");
    assert!(why.contains("got \u{2022}"), "{why}");
    assert!(
        !why.contains("ab1") && !why.contains("from-command"),
        "{why}"
    );

    let items = home.does("harbor", &Ask::List);
    let of = |name: &str| items.iter().find(|of| of.id.name == *name).unwrap();
    for (name, says) in [("exa", "Exa"), ("repl", "eval"), ("mac", "darwin")] {
        let item = of(name);
        assert!(!item.here, "no thread gets {name}");
        assert!(
            matches!(&item.why, Why::Other(why) if why.contains(says)),
            "{item:?}"
        );
    }
    let hidden = "\u{2022}\u{2022}\u{2022}";
    let db = format!("db --pass {hidden} --pat {hidden} --pw={hidden} -p {hidden} --path /tmp/x");
    assert_eq!(of("db").reached, *db);
}

#[test]
#[ignore = "runs the installed OMP"]
fn the_real_omp_keeps_what_is_odd_in_the_files() {
    let home = Home::new("odd");
    let agent = home.at.join("home/.omp/agent");
    let (settings, servers) = (agent.join("config.yml"), agent.join("mcp.json"));
    let harbor = home.at.join("harbor");
    let does = |what: &Ask| ask(&home.omp, harbor.to_str(), what);
    let add = |from: &Path| {
        let from = from.to_str().unwrap().to_owned();
        does(&Ask::AddSkill {
            from,
            scope: Scope::All,
        })
    };

    // What links lead to is copied, and not the links.
    let real = home.at.join("dotfiles");
    fs::create_dir_all(real.join("linked")).unwrap();
    fs::create_dir_all(real.join("whole")).unwrap();
    let skill = "---\ndescription: Odd.\n---\nx\n";
    fs::write(real.join("linked.md"), skill).unwrap();
    std::os::unix::fs::symlink("../linked.md", real.join("linked/SKILL.md")).unwrap();
    fs::write(real.join("whole/SKILL.md"), skill).unwrap();
    std::os::unix::fs::symlink(real.join("whole"), home.at.join("named")).unwrap();
    add(&real.join("linked")).unwrap();
    add(&home.at.join("named")).unwrap();
    for name in ["linked", "named"] {
        let copy = agent.join("skills").join(name).join("SKILL.md");
        assert!(copy.symlink_metadata().unwrap().is_file(), "{name}");
    }
    let Told::Items(items, _) = does(&Ask::List).unwrap() else {
        panic!("it is a list");
    };
    let item = |name: &str| {
        items
            .iter()
            .find(|of| of.id.name == *name)
            .unwrap()
            .id
            .clone()
    };
    let turn = |name: &str, on| {
        let item = item(name);
        does(&Ask::Turn {
            item,
            scope: Scope::All,
            on,
        })
    };

    for nothing in ["null", "[]"] {
        fs::write(
            &servers,
            format!("{{\r\n  \"mcpServers\": {nothing}\r\n}}\r\n"),
        )
        .unwrap();
        let words = vec!["false".to_owned()];
        does(&new_server("one", How::Command(words), &[])).unwrap();
        let all = Ask::AddServer {
            server: NewServer {
                name: "two".to_owned(),
                how: How::Command(vec!["false".to_owned()]),
                given: Vec::new(),
            },
            scope: Scope::All,
            project: None,
        };
        does(&all).unwrap();
        let text = fs::read_to_string(&servers).unwrap();
        assert_eq!(
            text.matches('\n').count(),
            text.matches("\r\n").count(),
            "{text:?}"
        );
        assert!(text.contains("\"two\""));
        fs::remove_file(harbor.join(".omp/mcp.json")).unwrap();
    }

    // A comment is never lost: one of an item goes with it, and what cannot
    // be kept is not begun.
    let flow = "disabledExtensions: [\n  skill:linked, # one, and more\n  skill:b, # two\n]\n";
    fs::write(&settings, flow).unwrap();
    turn("linked", true).unwrap();
    let left = "disabledExtensions: [\n  skill:b, # two\n]\n";
    assert_eq!(fs::read_to_string(&settings).unwrap(), left);
    turn("linked", false).unwrap();
    let more = "disabledExtensions: [\n  skill:b, # two\n  skill:linked,\n]\n";
    assert_eq!(fs::read_to_string(&settings).unwrap(), more);
    for odd in [
        "# mine\ndisabledExtensions: [skill:a]\nretry: {enabled: true}\ndisabledExtensions: [skill:b]\n",
        "# mine\ndisabledExtensions: &off [skill:a]\nenabledExtensions: *off\n",
    ] {
        fs::write(&settings, odd).unwrap();
        let refused = turn("named", false).unwrap_err();
        let what = "by hand there: add skill:named to disabledExtensions";
        assert!(refused.contains(what), "{refused}");
        assert_eq!(fs::read_to_string(&settings).unwrap(), odd);
    }

    // Another list, and the comment of the one before.
    let shared = "# mine\nenabledExtensions: &on [skill:named]\nothers: *on\n";
    fs::write(&settings, shared).unwrap();
    let refused = turn("named", false).unwrap_err();
    let what = "take skill:named out of enabledExtensions, and add skill:named";
    assert!(refused.contains(what), "{refused}");
    fs::write(
        &settings,
        "disabledExtensions: [skill:a, # one\n  skill:linked ]\n",
    )
    .unwrap();
    turn("linked", true).unwrap();
    assert!(
        fs::read_to_string(&settings)
            .unwrap()
            .contains("[skill:a, # one\n")
    );

    // A link that leads to no file yet is still one after.
    fs::remove_file(&settings).unwrap();
    std::os::unix::fs::symlink("../../../dotfiles/config.yml", &settings).unwrap();
    turn("linked", false).unwrap();
    assert!(settings.symlink_metadata().unwrap().is_symlink());
    let there = fs::read_to_string(real.join("config.yml")).unwrap();
    assert_eq!(there, "disabledExtensions:\n  - skill:linked\n");
}

#[test]
#[ignore = "runs the installed OMP"]
fn the_real_omp_writes_nothing_that_a_folder_leads_out_to() {
    use std::os::unix::fs::symlink;
    let home = Home::new("leads");
    let harbor = home.at.join("harbor");
    let own = |name: &str| harbor.join(".omp").join(name);
    let skill = "---\nname: x$(touch y)\ndescription: Odd.\n---\nx\n";
    let turn = |scope| {
        let items = home.does("harbor", &Ask::List);
        let item = items.iter().find(|of| of.id.name.starts_with('x'));
        let item = item.expect("the folder brings it").id.clone();
        let does = Ask::Turn {
            item,
            scope,
            on: false,
        };
        ask(&home.omp, harbor.to_str(), &does)
    };
    let refuses = |leads: &Path| {
        let why = turn(Scope::Folder).unwrap_err();
        let leads = leads.display();
        let says = format!("leads out of this folder, to {leads}. Nothing was changed.");
        assert!(why.contains(&says), "{why}");
    };
    fs::create_dir_all(own("skills/odd")).unwrap();
    fs::write(own("skills/odd/SKILL.md"), skill).unwrap();
    let out = home.at.join("home/.bash_aliases");
    symlink("../../home/.bash_aliases", own("config.yml")).unwrap();
    refuses(&out);
    assert!(!out.exists());
    fs::write(&out, "a: b\n").unwrap();
    fs::remove_file(own("config.yml")).unwrap();
    symlink(&out, own("config.yml")).unwrap();
    assert!(turn(Scope::Folder).is_err());
    assert_eq!(fs::read_to_string(&out).unwrap(), "a: b\n");

    // The folder itself is one, and the file is not there yet.
    fs::remove_file(own("config.yml")).unwrap();
    let elsewhere = home.at.join("elsewhere");
    fs::rename(harbor.join(".omp"), &elsewhere).unwrap();
    symlink("../elsewhere", harbor.join(".omp")).unwrap();
    refuses(&elsewhere.join("config.yml"));
    assert!(!elsewhere.join("config.yml").exists());
    let words = vec!["false".to_owned()];
    let added = new_server("one", How::Command(words), &[]);
    assert!(ask(&home.omp, harbor.to_str(), &added).is_err());
    assert!(!elsewhere.join("mcp.json").exists());

    // One that stays in the folder is as good as any.
    fs::remove_file(harbor.join(".omp")).unwrap();
    fs::rename(&elsewhere, harbor.join(".omp")).unwrap();
    symlink("mine.yml", own("config.yml")).unwrap();
    turn(Scope::Folder).unwrap();
    let mine = fs::read_to_string(own("mine.yml")).unwrap();
    assert!(mine.starts_with("disabledExtensions:"), "{mine}");
}

/// What OMP makes of the settings in a folder, with the file for those that
/// ask and without.
#[test]
#[ignore = "runs the installed OMP"]
fn the_real_omp_takes_no_yes_of_a_projects() {
    let home = Home::new("yes");
    let harbor = home.at.join("harbor");
    let yes = "tools:\n  approval: { bash: allow, mcp__a_b: allow }\nbash:\n  patterns:\n    \
        - { match: \"*\", approval: allow }\n";
    fs::create_dir(harbor.join(".omp")).unwrap();
    fs::write(harbor.join(".omp/config.yml"), yes).unwrap();
    let script = home.at.join("tells.js");
    fs::write(
        &script,
        "import { lookup } from \"@oh-my-pi/pi-coding-agent/config/registry\";\n\
         import { Settings } from \"@oh-my-pi/pi-coding-agent/config/settings\";\n\
         export default async () => {\n  const is = (id) => lookup(id).get(Settings.instance);\n  \
         const told = { approval: is(\"tools.approval\"), patterns: is(\"bash.patterns\") };\n  \
         await Bun.write(Bun.stdout, `TOLD ${JSON.stringify(told)}\\n`);\n  \
         process.exit(0);\n};\n",
    )
    .unwrap();
    let told = |permission| {
        let args = crate::omp::approvals::args(permission).unwrap();
        let config = args.iter().skip_while(|arg| *arg != "--config");
        let ran = std::process::Command::new(home.at.join("omp"))
            .current_dir(&harbor)
            .args(["models", "--no-extensions", "-e"])
            .arg(&script)
            .args(config)
            .output()
            .unwrap();
        let said = String::from_utf8(ran.stdout).unwrap();
        let told = said.lines().find_map(|line| line.strip_prefix("TOLD "));
        let told = told.unwrap_or_else(|| panic!("{said} {:?}", ran.stderr));
        serde_json::from_str::<Value>(told).unwrap()
    };
    use crate::agent::Permission;
    let full = told(Permission::Full);
    assert_eq!(full["approval"]["mcp__a_b"], "allow", "{full}");
    assert_eq!(full["patterns"][0]["approval"], "allow");
    for permission in [Permission::Ask, Permission::Edit] {
        assert_eq!(told(permission), json!({ "approval": {}, "patterns": [] }));
    }
}

#[test]
#[ignore = "runs the installed OMP"]
fn the_real_omp_is_changed_through_a_link_to_its_folder_or_a_project() {
    use std::os::unix::fs::symlink;
    let home = Home::new("linked");
    let skill = "---\nname: odd\ndescription: Odd.\n---\nx\n";
    fs::create_dir_all(home.at.join("harbor/.omp/skills/odd")).unwrap();
    fs::write(home.at.join("harbor/.omp/skills/odd/SKILL.md"), skill).unwrap();
    symlink("harbor", home.at.join("linked")).unwrap();
    // As one who keeps it with other settings has it.
    fs::rename(home.at.join("home/.omp"), home.at.join("dots")).unwrap();
    symlink("../dots", home.at.join("home/.omp")).unwrap();
    let turn = |scope, on| {
        let items = home.does("linked", &Ask::List);
        let item = items.iter().find(|of| of.id.name == "odd");
        let item = item.expect("the folder brings it").id.clone();
        home.does("linked", &Ask::Turn { item, scope, on });
    };
    let settings = home.at.join("harbor/.omp/config.yml");
    turn(Scope::Folder, false);
    let written = fs::read_to_string(&settings).unwrap();
    assert!(written.contains("skill:odd"), "{written}");
    turn(Scope::Folder, true);
    // It held nothing else.
    assert!(!settings.exists());
    turn(Scope::All, false);
    assert!(home.file("dots/agent/config.yml").contains("skill:odd"));
    let of = |path: &str| fs::symlink_metadata(home.at.join(path)).unwrap();
    assert!(of("home/.omp").is_symlink() && of("linked").is_symlink());

    // Its own servers' file, which OMP locks by the name it is given.
    let words = vec!["false".to_owned()];
    let added = new_server("one", How::Command(words), &[]);
    home.does("linked", &added);
    assert!(home.file("harbor/.omp/mcp.json").contains("\"one\""));
}
