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

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the app on the phone asks for it, and is to come")
)]
pub(crate) mod small;

use std::fs::{self, File};
use std::io::{self, BufReader, Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::Once;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use image::{ImageFormat, ImageReader};
use sha2::{Digest, Sha256};

/// What a thread's agent is told of it as it begins.
pub(crate) const TOLD: &str = "The user reads your answers in 618code, an app that shows \
    pictures in them, on the user's phone too. To show one that is a file on this computer, such \
    as a screenshot, write `![what it shows](/absolute/path.png)` on a line of its own: naming \
    the path alone shows nothing.";

/// The largest file that is read, and the most pixels a picture may have.
const MOST_BYTES: u64 = 30 * 1024 * 1024;
const MOST_PIXELS: u64 = 60_000_000;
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

/// What is before the colon of an address that is no path: "12:30.png" is one.
fn scheme(address: &str) -> Option<&str> {
    let (scheme, _) = address.split_once(':')?;
    let is_one = scheme.starts_with(|first: char| first.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || "+-.".contains(letter));
    is_one.then_some(scheme)
}

/// Looks for the picture at `address` in a text of a thread that works in
/// `folder`; says why where there is none. One that is in the text itself is
/// kept in `keeps`. It reads files: not for the UI's thread.
pub(crate) fn look(
    address: &str,
    folder: Option<&Path>,
    keeps: Option<&Path>,
) -> Result<Found, String> {
    let address = address.trim();
    if scheme(address).is_some_and(|of| of.eq_ignore_ascii_case("data")) {
        let (bytes, format) = within(address)?;
        let (width, height) = size(Cursor::new(&bytes), format)?;
        let file = keep(&bytes, format, keeps)?;
        return Ok(Found {
            file,
            width,
            height,
        });
    }
    let places = places(address, folder, std::env::home_dir().as_deref());
    let there = places.iter().find(|at| at.exists());
    let file = there.ok_or(NOT_THERE)?.clone();
    let (mut reads, format) = open(&file)?;
    reads.rewind().map_err(|error| why(&error))?;
    let (width, height) = size(BufReader::new(reads), format)?;
    Ok(Found {
        file,
        width,
        height,
    })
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
        return path.map(PathBuf::from).into_iter().collect();
    }
    let at = |path: &str| match path.strip_prefix("~/") {
        Some(rest) => Some(home?.join(rest)),
        None if path.starts_with('/') => Some(PathBuf::from(path)),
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
    match bytes {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some(ImageFormat::Png),
        [0xff, 0xd8, 0xff, ..] => Some(ImageFormat::Jpeg),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some(ImageFormat::WebP),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some(ImageFormat::Gif),
        _ => None,
    }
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
fn within(address: &str) -> Result<(Vec<u8>, ImageFormat), String> {
    let (about, data) = address.split_once(',').ok_or(NO_PICTURE)?;
    let about = about.to_ascii_lowercase();
    if !about.starts_with("data:image/") || !about.ends_with(";base64") {
        return Err(NO_PICTURE.to_owned());
    }
    // Four letters are three bytes.
    if data.len() as u64 / 4 * 3 > MOST_BYTES {
        return Err(TOO_LARGE.to_owned());
    }
    let bytes = BASE64_STANDARD.decode(data).map_err(|_| UNREADABLE)?;
    let format = format(&bytes).ok_or(NO_PICTURE)?;
    Ok((bytes, format))
}

/// Puts a picture in a file of its own in `folder`. What an earlier run of the
/// app put there goes before the first one of this run.
fn keep(bytes: &[u8], format: ImageFormat, folder: Option<&Path>) -> Result<PathBuf, String> {
    static TIDIED: Once = Once::new();
    let folder = folder.ok_or("no folder to keep the picture in")?;
    TIDIED.call_once(|| {
        // There is none yet, as a rule.
        let _ = fs::remove_dir_all(folder);
    });
    let digest = Sha256::digest(bytes);
    let name: String = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let file = folder.join(name).with_extension(format.extensions_str()[0]);
    // The same one may be in two threads: it is there as a whole or not at all.
    let next = file.with_extension(format!("{:?}", std::thread::current().id()));
    fs::create_dir_all(folder)
        .and_then(|()| fs::write(&next, bytes))
        .and_then(|()| fs::rename(&next, &file))
        .map_err(|error| format!("picture cannot be kept: {error}"))?;
    Ok(file)
}

#[cfg(test)]
mod tests;
