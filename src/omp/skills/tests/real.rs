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
struct Home {
    at: PathBuf,
    omp: Installed,
}

const SETTINGS: &str = "# by hand\ntheme:\n    dark:   nord     # nice\n\
    disabledExtensions:      # off everywhere\n    # noisy\n    - \"skill:noisy\"   # too long\n\
    \nretry: { enabled: true,   maxRetries: 3 }\n\n# the end\n";
const SERVERS: &str = "{\n    \"disabledServers\": [\"other\"],\n    \"mcpServers\": {\n        \
    \"zed\": { \"command\": \"zed\", \"args\": [\"--token\", \"hush-1\"], \"env\": {\"K\": \
    \"hush-2\"} }\n    },\n    \"later\": 3\n}\n";

impl Home {
    fn new() -> Self {
        let at = std::env::current_dir().unwrap();
        let at = at.join(format!("target/618code-omp-home-{}", std::process::id()));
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
            file: "omp",
            named_by: "",
            homes: &[],
            sessions: PathBuf::new,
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
            Told::Checked(came) => panic!("it is a list: {came:?}"),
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
    let home = Home::new();
    let from = home.at.join("tides").to_str().unwrap().to_owned();
    let scope = Scope::All;
    let items = home.does("harbor", &Ask::AddSkill { from, scope });
    let of = |items: &[Item], name: &str| {
        let item = items.iter().find(|of| of.id.name == *name);
        item.unwrap_or_else(|| panic!("{name} is there: {items:?}"))
            .clone()
    };
    let (tides, zed) = (of(&items, "tides"), of(&items, "zed"));
    assert!(tides.removable && zed.removable);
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

    for item in [tides.id, zed.id] {
        let name = item.name.clone();
        let left = home.does("harbor", &Ask::Remove(item));
        assert!(left.iter().all(|of| of.id.name != name));
    }
    assert!(!home.at.join("home/.omp/agent/skills/tides").exists());
    assert!(home.at.join("tides/SKILL.md").exists());
    assert_eq!(home.file("home/.omp/agent/config.yml"), SETTINGS);
}
