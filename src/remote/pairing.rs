//! How a phone and the computer come to know each other. Each has a key it keeps
//! for good, and is known by it. The computer shows a [`Code`], which a phone
//! scans: with the computer's key, where it can be found, and a secret that only
//! who saw the code has. Who shows that is let in, once, and from then on by its
//! key.

use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

/// What one of the two is known by to the other: the public half of its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct Key(pub(crate) [u8; 32]);

/// What only who saw the code has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Secret(pub(crate) [u8; 16]);

/// Where the computer is found beside by its key alone: hints, which may be old.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Place {
    /// The address of the relay it is at.
    pub(crate) relay: Option<String>,
    /// Its own addresses, those of the network it is in first.
    pub(crate) addresses: Vec<SocketAddr>,
}

/// The computer, as a phone that is paired with it keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Computer {
    pub(crate) key: Key,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) place: Place,
}

/// What the computer shows for a phone to scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Code {
    pub(crate) computer: Computer,
    pub(crate) secret: Secret,
}

/// A phone that is paired, as the computer keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Phone {
    pub(crate) key: Key,
    pub(crate) name: String,
    /// When it was paired and when it was last there, in milliseconds of the
    /// system's clock.
    pub(crate) since: i64,
    #[serde(default)]
    pub(crate) last_seen: i64,
}

impl From<Key> for String {
    fn from(key: Key) -> Self {
        key.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

impl TryFrom<String> for Key {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        const WRONG: &str = "a key has 64 hexadecimal digits";
        let (pairs, rest) = text.as_bytes().as_chunks::<2>();
        let digit = |byte: &u8| (*byte as char).to_digit(16);
        let byte = |[high, low]: &[u8; 2]| Some((digit(high)? << 4 | digit(low)?) as u8);
        let bytes: Option<Vec<u8>> = pairs.iter().map(byte).collect();
        let key = bytes.filter(|_| rest.is_empty()).ok_or(WRONG)?;
        key.try_into().map(Self).map_err(|_| WRONG)
    }
}
