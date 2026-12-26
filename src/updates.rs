//! What the newest release of the app says of itself. NSH's updater, which the
//! store works ([`crate::store`]), then puts it in the app's place: on a
//! computer over the folder the app is in, on a phone through the system's
//! installer.
//!
//! Only an app that `nsh package` made has a release: `cargo run` and `nsh dev`
//! carry no word of where one would be (`updater` in `nsh.json`). What a release
//! says is signed with the key of all 618 apps. NSH looks at that signature
//! again, and at the SHA-256 of what it downloads.

use std::path::Path;

use nsh_core::platform::{HttpCache, HttpRequest};
use nsh_core::prelude::*;
use nsh_updater::{CONFIG_ASSET, Config};

/// Where the user gets a release that the app cannot put in its own place: over
/// one that a package of the system's installed.
pub(crate) const PAGE: &str = "https://github.com/re-ton618/618code/releases/latest";

/// The most a release may say of itself.
const MOST_BYTES: usize = 1 << 20;
/// What NSH calls the folder that it unpacks a release into, beside the app's,
/// before the number of the process and a dot (`nsh_updater::install`).
const UNPACKED: &str = ".nsh-updater-staged-";

/// What there is.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Newest {
    /// This app was built and not packaged: it is of no release.
    OfNoRelease,
    /// None is newer than this app.
    This,
    /// This version is, and what is new in it, as Markdown.
    Newer(SharedString, SharedString),
}

/// Asks the newest release what it is, by the rules of NSH's updater.
pub(crate) async fn look() -> Result<Newest, String> {
    let config = match fetch(format!("asset:/{CONFIG_ASSET}")).await {
        Ok(response) if response.ok() => response.body,
        _ => return Ok(Newest::OfNoRelease),
    };
    let config = Config::parse(&config).map_err(|error| error.to_string())?;
    let says = read(config.manifest_url()).await?;
    let signature = match config.signature_url() {
        Some(url) => Some(read(url).await?),
        None => None,
    };
    let newer = config
        .check(&says, signature.as_deref(), &nsh_updater::platform())
        .map_err(|error| error.to_string())?;
    Ok(newer.map_or(Newest::This, |newer| {
        let news = newer.notes.unwrap_or_default();
        Newest::Newer(newer.version.into(), news.into())
    }))
}

/// The small file at `url` as it is now.
async fn read(url: String) -> Result<Vec<u8>, String> {
    let request = HttpRequest::get(url.as_str()).cache(HttpCache::NoStore);
    let response = fetch(request).await.map_err(|error| error.to_string())?;
    if !response.ok() {
        return Err(format!("GitHub answered {}", response.status()));
    }
    if response.body.len() > MOST_BYTES {
        return Err("The release says too much of itself".to_owned());
    }
    Ok(response.body)
}

/// Whether the user told NSH's dialog on a phone to skip this version. It only
/// notes that for itself, beside the app's own files in `folder`.
pub(crate) fn is_skipped(folder: &Path, version: &str) -> bool {
    let noted = std::fs::read(folder.join("updates/prompt.json")).unwrap_or_default();
    let noted = serde_json::from_slice::<serde_json::Value>(&noted);
    noted.is_ok_and(|noted| noted["skipped"] == version)
}

/// Removes what was unpacked to take the app's place as it quits. NSH has no way
/// to call that off: without its files it fails, which leaves the app as it was.
pub(crate) fn throw_away() {
    if let Ok(executable) = std::env::current_exe() {
        throw_away_of(&executable);
    }
}

fn throw_away_of(executable: &Path) {
    let own = format!("{UNPACKED}{}.", std::process::id());
    // Beside the app's folder, or on macOS its `.app`.
    for beside in executable.ancestors().skip(2).take(3) {
        for entry in std::fs::read_dir(beside).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().starts_with(&own)
                && let Err(error) = std::fs::remove_dir_all(entry.path())
            {
                log::warn!("618code: an update that is not wanted stays: {error}");
            }
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    use nsh_updater::install::Installation;

    use super::*;
    use crate::testing::Folder;

    /// Holds [`UNPACKED`], and where it is looked for, against NSH's updater.
    #[test]
    fn a_release_that_is_not_wanted_any_more_leaves_the_app_as_it_was() {
        let folder = Folder::new(
            "throws-away",
            &[("opt/app/app", "old"), ("new/app/app", "new")],
        );
        for app in ["opt/app/app", "new/app/app"] {
            let runs = fs::Permissions::from_mode(0o755);
            fs::set_permissions(folder.join(app), runs).unwrap();
        }
        let archive = folder.join("new.tar.gz");
        let mut pack = Command::new("tar");
        pack.arg("-czf").arg(&archive).arg("-C");
        assert!(
            pack.arg(folder.join("new"))
                .arg("app")
                .status()
                .unwrap()
                .success()
        );

        let (app, executable) = (folder.join("opt/app"), folder.join("opt/app/app"));
        let installation = Installation::directory(&app, &executable).unwrap();
        let unpacked = installation.stage(&archive).unwrap();
        throw_away_of(&executable);
        assert!(unpacked.finish().is_err());
        assert_eq!(fs::read_to_string(&executable).unwrap(), "old");
        assert_eq!(fs::read_dir(folder.join("opt")).unwrap().count(), 1);

        installation.stage(&archive).unwrap().finish().unwrap();
        assert_eq!(fs::read_to_string(&executable).unwrap(), "new");
    }
}
