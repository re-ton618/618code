//! What a thread's agent is told by the app, beside all that OMP and the user
//! tell it.
//!
//! OMP takes that with `--append-system-prompt`, and passes over the user's own
//! `APPEND_SYSTEM.md` then (19.8.14). So what it is given is a file that has OMP
//! take that one in too: it does so where a line names a file after an `@`.

use std::path::Path;

use super::{brought, home, own};
use crate::pictures;

const THEIRS: &str = "APPEND_SYSTEM.md";

/// What a process that works in `folder` is started with for it.
pub(super) fn args(folder: &Path) -> Vec<String> {
    match own::settings("told.md", &says(&home::folder(""), folder)) {
        Ok(at) => vec!["--append-system-prompt".to_owned(), at],
        // It can do without.
        Err(error) => {
            log::warn!("618code: {error}");
            Vec::new()
        }
    }
}

/// The same where the user's OMP is in `home`: a project's file goes before
/// theirs, as OMP has it.
fn says(home: &Path, folder: &Path) -> String {
    let theirs = [folder.join(brought::OMP), home.to_owned()].map(|at| at.join(THEIRS));
    match theirs.iter().find(|at| at.exists()) {
        Some(at) => {
            let at = at.to_string_lossy();
            // A backslash is before what would end the path.
            let at = if cfg!(windows) {
                at.replace('\\', "/")
            } else {
                at.into()
            };
            let at = at.replace(' ', "\\ ");
            format!("{}\n\n@{at}\n", pictures::TOLD)
        }
        None => pictures::TOLD.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn what_the_user_tells_every_agent_stays() {
        let home = Folder::new("told-home", &[("a", "")]);
        let folder = Folder::new("told folder", &[("a", "")]);
        assert_eq!(says(&home, &folder), pictures::TOLD);
        let puts = |at: &Path| {
            std::fs::create_dir_all(at).unwrap();
            std::fs::write(at.join(THEIRS), "Be brief.").unwrap();
        };
        puts(&home);
        let at = home.to_str().unwrap();
        let at = if cfg!(windows) {
            at.replace('\\', "/")
        } else {
            at.into()
        };
        let own = format!("\n\n@{at}/{THEIRS}\n");
        assert_eq!(says(&home, &folder), format!("{}{own}", pictures::TOLD));
        // Of two OMP takes the project's.
        puts(&folder.join(".omp"));
        let named = says(&home, &folder);
        assert!(named.contains("told\\ folder"), "{named}");
        assert!(!named.contains(&own));
    }
}
