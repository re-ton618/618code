//! What the newest release of the app says of itself. NSH's updater, which the
//! store works ([`crate::store`]), then puts it in the app's place: on a
//! computer over the folder the app is in, on a phone through the system's
//! installer.
//!
//! Only an app that `nsh package` made has a release: `cargo run` and `nsh dev`
//! carry no word of where one would be (`updater` in `nsh.json`). What a release
//! says is signed with the key of all 618 apps. NSH looks at that signature
//! again, and at the SHA-256 of what it downloads.

use std::io::{Error, ErrorKind, Result as Done};
use std::path::Path;
use std::time::Duration;

use nsh_core::platform::{HttpCache, HttpRequest};
use nsh_core::prelude::*;
use nsh_updater::{CONFIG_ASSET, Config};

use crate::app::APP_ID;

/// Where the user gets a release that the app cannot put in its own place: over
/// one that a package of the system's installed.
pub(crate) const PAGE: &str = "https://github.com/re-ton618/618code/releases/latest";

/// The most a release may say of itself.
const MOST_BYTES: usize = 1 << 20;
/// How long it may take to say it.
const PATIENCE: Duration = Duration::from_secs(120);
/// What NSH calls the folder that it unpacks a release into, beside the app's,
/// before the number of the process and a dot (`nsh_updater::install`).
const UNPACKED: &str = ".nsh-updater-staged-";
/// What the app in such a folder is called on its way out.
const GONE: &str = "gone";
/// Where NSH keeps what it downloads, and what the user told its dialog, in the
/// app's own data folder.
const KEPT: &str = "updates";
const TOLD: &str = "prompt.json";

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

/// Asks the newest release what it is, by the rules of NSH's updater. A page
/// that stops in the middle of its answer would be waited for without end.
pub(crate) async fn look() -> Result<Newest, String> {
    tokio::select! {
        newest = ask() => newest,
        () = timer(PATIENCE) => Err("GitHub does not answer".to_owned()),
    }
}

async fn ask() -> Result<Newest, String> {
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
    // The other 618 apps sign with the same key, and NSH takes theirs too.
    let of = serde_json::from_slice::<serde_json::Value>(&says);
    if !of.is_ok_and(|of| of["id"] == config.id.as_str()) {
        return Err("The release is of another app".to_owned());
    }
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

/// Whether the user told NSH's dialog on a phone to skip the version it asked
/// about, since [`forget_skipped`]. It only notes that for itself, in the app's
/// data `folder`.
pub(crate) fn is_skipped(folder: &Path) -> bool {
    let noted = std::fs::read(folder.join(KEPT).join(TOLD)).unwrap_or_default();
    let noted = serde_json::from_slice::<serde_json::Value>(&noted);
    noted.is_ok_and(|noted| noted["skipped"].is_string())
}

/// What the user told it another time says nothing of what they tell it now.
pub(crate) fn forget_skipped(folder: &Path) {
    let _ = std::fs::remove_file(folder.join(KEPT).join(TOLD));
}

/// Gives back what a download took of a disk that had no room for all of it, as
/// `why` it failed tells. NSH keeps it to go on from there, and until then
/// neither the app nor any other could save a thing.
pub(crate) fn give_room_back(folder: &Path, why: &str) {
    let code = why.strip_suffix(')').and_then(|why| {
        let (_, code) = why.rsplit_once("(os error ")?;
        code.parse().ok()
    });
    let kind = code.map(|code| Error::from_raw_os_error(code).kind());
    if !matches!(
        kind,
        Some(ErrorKind::StorageFull | ErrorKind::QuotaExceeded)
    ) {
        return;
    }
    let kept = std::fs::read_dir(folder.join(KEPT));
    for file in kept.into_iter().flatten().flatten() {
        let file = file.path();
        if file.extension().is_some_and(|of| of == "part") {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Whether the app has its folder for itself. A release takes the place of all
/// that is in there, also of what the user has beside an app that they unpacked
/// among their own programs.
pub(crate) fn is_alone() -> bool {
    std::env::current_exe().is_ok_and(|executable| is_alone_beside(&executable))
}

fn is_alone_beside(executable: &Path) -> bool {
    let own = executable.file_name().unwrap_or_default();
    let Some(Ok(mut entries)) = executable.parent().map(std::fs::read_dir) else {
        return false;
    };
    entries.all(|entry| {
        let Ok(name) = entry.map(|entry| entry.file_name()) else {
            return false;
        };
        let text = name.to_string_lossy();
        // What `nsh package` puts there, the installer's way to remove the app
        // on Windows, which stays, and what file managers leave.
        name.eq_ignore_ascii_case(own)
            || text == "nsh"
            || text.starts_with(APP_ID)
            || text.starts_with("unins")
            || text.starts_with('.')
            || text == "desktop.ini"
    })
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
                && let Err(error) = throw_out(&entry.path())
            {
                log::warn!("618code: an update that is not wanted stays: {error}");
            }
        }
    }
}

/// The app that was unpacked in `folder` gets another name first, which is done
/// whole or not at all. If this app quits meanwhile, or a file does not go, what
/// is left would else take its place.
fn throw_out(folder: &Path) -> Done<()> {
    for app in std::fs::read_dir(folder)? {
        let app = app?.path();
        if app.extension().is_none_or(|of| of != GONE) {
            std::fs::rename(&app, app.with_extension(GONE))?;
        }
    }
    std::fs::remove_dir_all(folder)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::process::Command;

    use nsh_updater::install::Installation;

    use super::*;
    use crate::testing::Folder;

    /// The app as "old" in a folder of its own, and an archive of it as "new".
    fn installed(name: &str) -> (Folder, PathBuf) {
        let folder = Folder::new(
            name,
            &[
                ("opt/app/app", "old"),
                ("new/app/app", "new"),
                ("new/app/nsh/app.json", "{}"),
            ],
        );
        for app in ["opt/app/app", "new/app/app"] {
            may(&folder.join(app), 0o755);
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
        (folder, archive)
    }

    fn may(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    /// Holds [`UNPACKED`], and where it is looked for, against NSH's updater.
    #[test]
    fn a_release_that_is_not_wanted_any_more_leaves_the_app_as_it_was() {
        let (folder, archive) = installed("throws-away");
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

    /// A file that does not go is as good as a quit in the middle of it.
    #[test]
    fn half_of_a_release_never_takes_the_place_of_the_app() {
        let (folder, archive) = installed("throws-half-away");
        let (app, executable) = (folder.join("opt/app"), folder.join("opt/app/app"));
        let installation = Installation::directory(&app, &executable).unwrap();
        let unpacked = installation.stage(&archive).unwrap();
        let beside = || {
            let beside = fs::read_dir(folder.join("opt")).unwrap();
            let mut beside = beside.map(|entry| entry.unwrap().path());
            beside.find(|path| *path != app).unwrap()
        };
        may(&beside().join("app/nsh"), 0o555);
        throw_away_of(&executable);
        let left = beside().join("app.gone/nsh");
        let finished = unpacked.finish();
        // So that the test's folder goes, also where half an app came of it.
        for left in [left, app.join("nsh")] {
            let _ = fs::set_permissions(left, fs::Permissions::from_mode(0o755));
        }
        assert!(finished.is_err());
        assert_eq!(fs::read_to_string(&executable).unwrap(), "old");
    }

    #[test]
    fn an_app_among_the_user_s_own_files_is_not_alone() {
        let folder = Folder::new(
            "is-alone",
            &[
                ("618code", ""),
                ("nsh/app.json", ""),
                ("com.code618.app.png", ""),
                ("unins000.exe", ""),
                (".directory", ""),
            ],
        );
        let executable = folder.join("618code");
        assert!(is_alone_beside(&executable));
        fs::write(folder.join("backup.sh"), "").unwrap();
        assert!(!is_alone_beside(&executable));
    }

    #[test]
    fn a_download_that_filled_the_disk_gives_the_room_back() {
        let part = "updates/download-00.part";
        let folder = Folder::new("gives-room-back", &[(part, "half"), ("storage.log", "")]);
        give_room_back(&folder, "download stalled (no data for 60s)");
        assert!(folder.join(part).exists());
        let full = Error::from_raw_os_error(rustix::io::Errno::NOSPC.raw_os_error());
        give_room_back(&folder, &full.to_string());
        assert!(!folder.join(part).exists());
        assert!(folder.join("storage.log").exists());
    }
}
