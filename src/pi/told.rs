//! What a thread's agent is told by the app, beside all that Pi and the user
//! tell it.
//!
//! Pi takes that with `--append-system-prompt`, as often as it is given, and
//! passes over the user's own `APPEND_SYSTEM.md` then (1.10.0): so that is given
//! too. A project may have another in its place, but only where the user trusts
//! the project in Pi itself. Whether they do is Pi's to know, so there the agent
//! is told nothing.

use std::path::Path;

use super::sessions;
use crate::pictures;

const THEIRS: &str = "APPEND_SYSTEM.md";
const FLAG: &str = "--append-system-prompt";

/// What a process that works in `folder` is started with for it.
pub(super) fn args(folder: &Path) -> Vec<String> {
    args_in(&sessions::home(), folder)
}

/// The same where the user's Pi is in `home`.
fn args_in(home: &Path, folder: &Path) -> Vec<String> {
    if folder.join(".pi").join(THEIRS).exists() {
        return Vec::new();
    }
    let own = home.join(THEIRS);
    let theirs = own.exists().then(|| own.to_string_lossy().into_owned());
    let all = theirs.into_iter().chain([pictures::TOLD.to_owned()]);
    all.flat_map(|says| [FLAG.to_owned(), says]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn what_the_user_tells_every_agent_stays() {
        let home = Folder::new("told-pi-home", &[("a", "")]);
        let folder = Folder::new("told-pi", &[("a", "")]);
        assert_eq!(args_in(&home, &folder), [FLAG, pictures::TOLD]);
        std::fs::write(home.join(THEIRS), "Be brief.").unwrap();
        let own = home.join(THEIRS).to_string_lossy().into_owned();
        let expected = [FLAG, &own, FLAG, pictures::TOLD];
        assert_eq!(args_in(&home, &folder), expected);
        std::fs::create_dir(folder.join(".pi")).unwrap();
        std::fs::write(folder.join(".pi").join(THEIRS), "Be long.").unwrap();
        assert!(args_in(&home, &folder).is_empty());
    }
}
