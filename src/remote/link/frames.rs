//! What goes over a stream: frames, each its length in 4 bytes, a byte of flags,
//! and so many bytes of JSON. Longer ones are deflated, as a phone pays for them.
//! Beside what the app has the link carry there is what its two ends tell each
//! other ([`Own`]).

use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use iroh::endpoint::RecvStream;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::remote::pairing::Place;
use crate::remote::wire::Want;

/// The JSON is deflated.
const DEFLATED: u8 = 1;
/// It is the link's own.
const OWN: u8 = 2;
/// The length and the flags.
const HEAD: usize = 5;
/// From how many bytes on it may be shorter deflated.
const WORTH_IT: usize = 200;
/// The most bytes a frame may have, deflated or not.
pub(super) const MOST: usize = 16 * 1024 * 1024;
/// The most of one that begins a stream.
pub(super) const MOST_FIRST: usize = 16 * 1024;

/// What the two ends of a link tell each other themselves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Own {
    /// First on the first stream, by the phone: it is to be the line. With the
    /// secret of a code, in hexadecimal digits, and what the phone is called.
    Line {
        secret: Option<String>,
        name: String,
    },
    /// The answer: the phone is let in. And where the computer is found, here and
    /// again as that changes.
    In(Place),
    Found(Place),
    /// Whether the other is still there, and that it is.
    There,
    Here,
    /// First on a stream beside the line: something is asked for, or a file of so
    /// many bytes is put there, which follow.
    Want(Want),
    Put {
        name: String,
        length: u64,
    },
}

#[derive(Debug)]
pub(super) enum Frame<T> {
    Own(Own),
    Said(T),
    /// A later app may say what this one does not know.
    Unknown,
}

/// Why no more frames come.
#[derive(Debug, PartialEq)]
pub(super) enum Ended {
    /// The stream is over.
    Over,
    /// What came is out of all bounds.
    Unfit,
}

pub(super) fn own(own: &Own) -> Vec<u8> {
    pack(own, OWN).expect("what the link says itself is short and is JSON")
}

pub(super) fn said(what: &impl Serialize) -> Result<Vec<u8>, String> {
    pack(what, 0)
}

fn pack(what: &impl Serialize, mut flags: u8) -> Result<Vec<u8>, String> {
    let mut frame = vec![0; HEAD];
    serde_json::to_writer(&mut frame, what).map_err(|error| error.to_string())?;
    let length = frame.len() - HEAD;
    if length > MOST {
        return Err(format!("it has {length} bytes"));
    }
    if length >= WORTH_IT {
        let mut deflated = DeflateEncoder::new(vec![0; HEAD], Compression::default());
        let written = deflated.write_all(&frame[HEAD..]);
        let deflated = written.and_then(|()| deflated.finish());
        if let Ok(deflated) = deflated
            && deflated.len() < frame.len()
        {
            frame = deflated;
            flags |= DEFLATED;
        }
    }
    let length = (frame.len() - HEAD) as u32;
    frame[..4].copy_from_slice(&length.to_be_bytes());
    frame[4] = flags;
    Ok(frame)
}

/// The next frame, of at most `most` bytes.
pub(super) async fn read<T: DeserializeOwned>(
    from: &mut RecvStream,
    most: usize,
) -> Result<Frame<T>, Ended> {
    let mut head = [0; HEAD];
    let over = |_| Ended::Over;
    from.read_exact(&mut head).await.map_err(over)?;
    let [length @ .., flags] = head;
    let length = u32::from_be_bytes(length) as usize;
    if length > most {
        return Err(Ended::Unfit);
    }
    let mut body = vec![0; length];
    from.read_exact(&mut body).await.map_err(over)?;
    unpack(body, flags, most)
}

fn unpack<T: DeserializeOwned>(
    mut body: Vec<u8>,
    flags: u8,
    most: usize,
) -> Result<Frame<T>, Ended> {
    if flags & !(DEFLATED | OWN) != 0 {
        log::warn!("the link passes over a frame of a kind it does not know");
        return Ok(Frame::Unknown);
    }
    if flags & DEFLATED != 0 {
        let mut inflated = Vec::new();
        // Never more than that, whatever a few bytes would become.
        let reads = DeflateDecoder::new(&body[..]).take(most as u64 + 1);
        let read = { reads }.read_to_end(&mut inflated);
        if read.is_err() || inflated.len() > most {
            return Err(Ended::Unfit);
        }
        body = inflated;
    }
    let read = if flags & OWN != 0 {
        serde_json::from_slice(&body).map(Frame::Own)
    } else {
        serde_json::from_slice(&body).map(Frame::Said)
    };
    Ok(read.unwrap_or_else(|error| {
        // Where it went wrong, and nothing of what was said.
        let (kind, at) = (error.classify(), error.column());
        log::warn!("the link passes over what it cannot read: {kind:?} at {at}");
        Frame::Unknown
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unpacked(frame: &[u8], most: usize) -> Result<Frame<String>, Ended> {
        let length = u32::from_be_bytes(frame[..4].try_into().unwrap()) as usize;
        assert_eq!(length, frame.len() - HEAD);
        unpack(frame[HEAD..].to_vec(), frame[4], most)
    }

    #[test]
    fn a_frame_is_what_it_was_and_a_long_one_is_shorter_on_the_way() {
        for text in ["é".to_owned(), "say it again. ".repeat(1_000)] {
            let frame = said(&text).unwrap();
            assert!(frame.len() < 400, "{}", frame.len());
            let Ok(Frame::Said(read)) = unpacked(&frame, MOST) else {
                panic!("it is read");
            };
            assert_eq!(read, text);
        }
    }

    #[test]
    fn an_endless_frame_is_refused_and_one_of_a_later_app_passed_over() {
        let endless = said(&"a".repeat(1_000_000)).unwrap();
        assert!(endless.len() < 2_000);
        assert_eq!(unpacked(&endless, 100_000).unwrap_err(), Ended::Unfit);
        assert!(matches!(
            unpack::<String>(b"\"a\"".to_vec(), 4, MOST),
            Ok(Frame::Unknown)
        ));
        assert!(matches!(
            unpack::<String>(b"{\"dances\":1}".to_vec(), OWN, MOST),
            Ok(Frame::Unknown)
        ));
        assert!(said(&"a".repeat(MOST)).is_err());
    }
}
