//! The pictures of this computer in what an agent answers: what an address
//! in a text means, and what is read there.
//!
//! An address is a path, `file://…`, `~/…`, or one from the folder on that the
//! thread works in. The bytes themselves count too, as `data:image/…;base64,`:
//! those are put in a file of the app's own. One of the web is a link, and
//! nothing is fetched on an agent's word.
//!
//! What is there is a picture only by its first bytes, whatever it is called,
//! and only as a file: a pipe or a device is not even opened.
//!
//! An agent draws one file over and over under the same name. So what an answer
//! shows is a copy, in a folder for that one place of that one answer, under a
//! name that is another as soon as the picture is ([`take`]): NSH keeps what it
//! read under a name.

pub(crate) mod small;

use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use image::{ImageFormat, ImageReader};
use sha2::{Digest, Sha256};

use crate::format::in_digits;

/// What a thread's agent is told of it as it begins.
#[cfg(not(windows))]
pub(crate) const TOLD: &str = "The user reads your answers in 618code, an app that shows \
    pictures in them, on the user's phone too. To show one that is a file on this computer, such \
    as a screenshot, write `![what it shows](/absolute/path.png)` on a line of its own: naming \
    the path alone shows nothing.";
/// The same with a path of Windows. Markdown takes a backslash for a sign of its own.
#[cfg(windows)]
pub(crate) const TOLD: &str = "The user reads your answers in 618code, an app that shows \
    pictures in them, on the user's phone too. To show one that is a file on this computer, such \
    as a screenshot, write `![what it shows](C:/absolute/path.png)`, with forward slashes, on a \
    line of its own: naming the path alone shows nothing.";

/// The largest file that is read, and the most pixels a picture may have.
const MOST_BYTES: u64 = 30 * 1024 * 1024;
const MOST_PIXELS: u64 = 60_000_000;
/// How long the copies are kept, and how much there is of them at the most.
const KEEPS: Duration = Duration::from_hours(30 * 24);
const MOST_KEPT: u64 = 1 << 30;
/// How one is called that is not whole yet.
const PART: &str = "part";
/// Enough of a file to tell what it is.
const FIRST_BYTES: usize = 12;

/// What the user is told where there is none to show.
const NOT_THERE: &str = "picture not found";
const NO_PICTURE: &str = "not a picture";
const TOO_LARGE: &str = "picture too large";
pub(crate) const UNREADABLE: &str = "picture cannot be read";

/// A picture that is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) file: PathBuf,
    /// In pixels, as they are in the file: how a camera was held is not
    /// looked at, nor is it where NSH draws it.
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// Whether a picture at `address` would be one of this computer, and not a link
/// to somewhere else.
pub(crate) fn is_address(address: &str) -> bool {
    let address = address.trim();
    let is_here = |scheme: &str| {
        ["data", "file"]
            .iter()
            .any(|is| is.eq_ignore_ascii_case(scheme))
    };
    !address.is_empty() && !address.starts_with("//") && scheme(address).is_none_or(is_here)
}

/// What is before the colon of an address that is no path: "12:30.png" is one, and
/// so is "C:/a.png", of a computer with Windows.
fn scheme(address: &str) -> Option<&str> {
    let (scheme, _) = address.split_once(':')?;
    let is_one = scheme.len() > 1
        && scheme.starts_with(|first: char| first.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || "+-.".contains(letter));
    is_one.then_some(scheme)
}

/// Copies the picture at `address`, in a text of a thread that works in
/// `folder`, into `keeps`, in the place of what was there; says why where there
/// is none. Without a folder to keep it in it is the file itself. It reads
/// files: not for the UI's thread, and one at a time for a folder.
pub(crate) fn take(
    address: &str,
    folder: Option<&Path>,
    keeps: Option<&Path>,
) -> Result<Found, String> {
    if is_data(address) {
        let keeps = keeps.ok_or("no folder to keep the picture in")?;
        return put(&within(address.trim())?, keeps);
    }
    let places = places(address.trim(), folder, std::env::home_dir().as_deref());
    let there = places.into_iter().find(|at| at.exists());
    let file = there.ok_or(NOT_THERE)?;
    let found = found(file)?.0;
    let Some(keeps) = keeps else {
        return Ok(found);
    };
    kept_as(keeps, |part| fs::copy(&found.file, part).map(drop))
}

/// The same with a picture that is these `bytes`.
pub(crate) fn put(bytes: &[u8], keeps: &Path) -> Result<Found, String> {
    kept_as(keeps, |part| fs::write(part, bytes))
}

/// The picture that was taken into this folder, if one was.
pub(crate) fn kept(keeps: &Path) -> Option<Found> {
    let files = fs::read_dir(keeps).ok()?.flatten().map(|of| of.path());
    let mut files = files.filter(|file| file.extension().is_some_and(|end| end != PART));
    found(files.next()?).ok().map(|(found, _)| found)
}

/// The file that is meant by `address`, there or not; none for one that is no
/// file.
pub(crate) fn named(address: &str, folder: Option<&Path>) -> Option<PathBuf> {
    if is_data(address) {
        return None;
    }
    let places = places(address.trim(), folder, std::env::home_dir().as_deref());
    let there = places.iter().find(|at| at.exists());
    there.or(places.first()).cloned()
}

fn is_data(address: &str) -> bool {
    scheme(address.trim()).is_some_and(|of| of.eq_ignore_ascii_case("data"))
}

/// Looks at the picture in a file.
fn found(file: PathBuf) -> Result<(Found, ImageFormat), String> {
    let (mut reads, format) = open(&file)?;
    reads.rewind().map_err(|error| why(&error))?;
    let (width, height) = size(BufReader::new(reads), format)?;
    let found = Found {
        file,
        width,
        height,
    };
    Ok((found, format))
}

/// Has the one picture in `keeps` be what `writes` puts in a file, called by
/// what is in it. It is there as a whole or not at all, and what is no picture
/// leaves the one before it.
fn kept_as(keeps: &Path, writes: impl FnOnce(&Path) -> io::Result<()>) -> Result<Found, String> {
    let unkept = |error: io::Error| format!("picture cannot be kept: {error}");
    let part = keeps.join(PART).with_extension(PART);
    fs::create_dir_all(keeps)
        .and_then(|()| writes(&part))
        .map_err(unkept)?;
    let kept = found(part.clone()).and_then(|(found, format)| {
        let name = digest(&part).map_err(|error| why(&error))?;
        let file = keeps.join(name).with_extension(format.extensions_str()[0]);
        fs::rename(&part, &file).map_err(unkept)?;
        Ok(Found { file, ..found })
    });
    match &kept {
        Ok(kept) => {
            let others = fs::read_dir(keeps).into_iter().flatten().flatten();
            for other in others.map(|of| of.path()).filter(|at| *at != kept.file) {
                delete(&other);
            }
        }
        Err(_) => delete(&part),
    }
    kept
}

/// What a file is called by what is in it.
fn digest(file: &Path) -> io::Result<String> {
    let mut reads = File::open(file)?;
    let mut digest = Sha256::new();
    let mut bytes = vec![0; 1 << 16];
    loop {
        match reads.read(&mut bytes)? {
            0 => return Ok(in_digits(&digest.finalize()[..16])),
            read => digest.update(&bytes[..read]),
        }
    }
}

/// What the folder is called for what is known as `place`.
pub(crate) fn folder_of(place: &str) -> String {
    in_digits(&Sha256::digest(place.as_bytes())[..16])
}

fn delete(file: &Path) {
    if let Err(error) = fs::remove_file(file) {
        log::warn!("618code: {} stays: {error}", file.display());
    }
}

/// Deletes the pictures in the folders of `all` that are old, and the oldest of
/// those that are too much.
pub(crate) fn tidy(all: &Path) {
    tidy_to(all, SystemTime::now(), MOST_KEPT);
}

fn tidy_to(all: &Path, now: SystemTime, most: u64) {
    // There is none before the first picture.
    let Ok(folders) = fs::read_dir(all) else {
        return;
    };
    let mut kept = Vec::new();
    for folder in folders.flatten().map(|of| of.path()) {
        let Ok(files) = fs::read_dir(&folder) else {
            // Of a version before this one, which had no folders.
            delete(&folder);
            continue;
        };
        let known = kept.len();
        for file in files.flatten() {
            if let Ok(about) = file.metadata()
                && let Ok(at) = about.modified()
            {
                kept.push((at, about.len(), file.path()));
            }
        }
        if kept.len() == known {
            // One that something was put in just now stays.
            let _ = fs::remove_dir(&folder);
        }
    }
    // The last ones first.
    kept.sort_unstable_by(|one, other| other.cmp(one));
    let mut size = 0;
    for (at, length, file) in kept {
        size += length;
        let age = now.duration_since(at).unwrap_or_default();
        if age > KEEPS || size > most {
            delete(&file);
        }
    }
}

/// Whether the system would open the file as the picture it is: it goes by the
/// name, and one that ends otherwise could be a page or a program as well.
pub(crate) fn is_called_one(file: &str) -> bool {
    let end = Path::new(file).extension().and_then(|end| end.to_str());
    end.and_then(ImageFormat::from_extension)
        .is_some_and(|format| FORMATS.contains(&format))
}

/// Where the file of `address` may be, the likeliest first: as it is written
/// or, as in the address of a page, with `%20` for a space.
fn places(address: &str, folder: Option<&Path>, home: Option<&Path>) -> Vec<PathBuf> {
    if let Some(scheme) = scheme(address) {
        let rest = &address[scheme.len() + 1..];
        let path = match rest.strip_prefix("//") {
            Some(rest) => rest.strip_prefix("localhost").unwrap_or(rest),
            None => rest,
        };
        let path = decoded(path).filter(|path| path.starts_with('/'));
        // Before a drive it is not of the path.
        let drive = |path: String| match path[1..].contains(':') {
            true if cfg!(windows) => path[1..].into(),
            _ => PathBuf::from(path),
        };
        return path.map(drive).into_iter().collect();
    }
    let at = |path: &str| match path.strip_prefix("~/") {
        Some(rest) => Some(home?.join(rest)),
        None if Path::new(path).has_root() => Some(PathBuf::from(path)),
        None => Some(folder?.join(path)),
    };
    let other = decoded(address).filter(|other| other != address);
    let written = [Some(address.to_owned()), other];
    written
        .iter()
        .flatten()
        .filter_map(|path| at(path))
        .collect()
}

/// `text` with its `%20` as what they stand for; none where that is no text.
fn decoded(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, more @ ..] = rest {
        let digit = |at: usize| char::from(*more.get(at)?).to_digit(16);
        let stands_for = (*first == b'%').then(|| Some(digit(0)? * 16 + digit(1)?));
        match stands_for.flatten() {
            Some(byte) => {
                bytes.push(byte as u8);
                rest = &more[2..];
            }
            None => {
                bytes.push(*first);
                rest = more;
            }
        }
    }
    String::from_utf8(bytes).ok()
}

const FORMATS: [ImageFormat; 4] = [
    ImageFormat::Png,
    ImageFormat::Jpeg,
    ImageFormat::WebP,
    ImageFormat::Gif,
];

/// The kind of picture that begins so.
fn format(bytes: &[u8]) -> Option<ImageFormat> {
    let format = image::guess_format(bytes).ok();
    format.filter(|format| FORMATS.contains(format))
}

/// Opens the file of a picture, and tells its kind by how it begins.
fn open(file: &Path) -> Result<(File, ImageFormat), String> {
    let about = fs::metadata(file).map_err(|error| why(&error))?;
    // To open a pipe is to wait for who writes in it.
    if !about.is_file() {
        return Err(NO_PICTURE.to_owned());
    }
    if about.len() > MOST_BYTES {
        return Err(TOO_LARGE.to_owned());
    }
    let mut reads = File::open(file).map_err(|error| why(&error))?;
    let mut first = Vec::with_capacity(FIRST_BYTES);
    (&mut reads)
        .take(FIRST_BYTES as u64)
        .read_to_end(&mut first)
        .map_err(|error| why(&error))?;
    Ok((reads, format(&first).ok_or(NO_PICTURE)?))
}

fn why(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::NotFound => NOT_THERE,
        _ => UNREADABLE,
    }
    .to_owned()
}

/// How many pixels a picture has across and down, by its head alone.
fn size(reads: impl io::BufRead + Seek, format: ImageFormat) -> Result<(u32, u32), String> {
    let size = ImageReader::with_format(reads, format).into_dimensions();
    let (width, height) = size.map_err(|_| UNREADABLE)?;
    match u64::from(width) * u64::from(height) {
        0 => Err(UNREADABLE.to_owned()),
        1..=MOST_PIXELS => Ok((width, height)),
        _ => Err(TOO_LARGE.to_owned()),
    }
}

/// The picture that is in its address.
fn within(address: &str) -> Result<Vec<u8>, String> {
    let (about, data) = address.split_once(',').ok_or(NO_PICTURE)?;
    let about = about.to_ascii_lowercase();
    if !about.starts_with("data:image/") || !about.ends_with(";base64") {
        return Err(NO_PICTURE.to_owned());
    }
    // Four letters are three bytes.
    if data.len() as u64 / 4 * 3 > MOST_BYTES {
        return Err(TOO_LARGE.to_owned());
    }
    BASE64_STANDARD
        .decode(data)
        .map_err(|_| UNREADABLE.to_owned())
}

#[cfg(test)]
mod tests;
