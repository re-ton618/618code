//! How a phone and the computer come to know each other. Each has a key it keeps
//! for good, and is known by it. The computer shows a [`Code`], which a phone
//! scans: with the computer's key, where it can be found, and a secret that only
//! who saw the code has. Who shows that is let in, once, and from then on by its
//! key.

use std::fmt::{self, Display, Formatter};
use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::format::visible;

/// What every code begins with, so that a phone's camera opens the app with it.
/// The rest is bytes in letters that need no care in a link: as few as can be,
/// so that the picture of it stays coarse.
const BEGINS: &str = "code618://pair?";
/// How a code is written.
const VERSION: u8 = 1;
/// The bytes at its end that tell whether all of it is there.
const SUM: usize = 4;
/// The most addresses that are told of a place.
pub(crate) const MOST_ADDRESSES: usize = 6;
/// How many of them a code has, the likeliest: the others are told once the two
/// are in touch. With those its picture has four pixels for each of its squares.
const IN_A_CODE: usize = 3;
/// The most letters of what a device is called.
const MOST_NAME: usize = 60;

const NO_CODE: &str = "This is not a code from 618code.";
const DAMAGED: &str = "Part of this code is missing. Scan or copy it again.";
const OTHER_VERSION: &str =
    "This code is from another version of 618code. Update the app on both devices.";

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

/// What a device is called, as it is shown and kept: another device says it.
pub(crate) fn called(name: &str) -> String {
    let name: String = visible(name).chars().take(MOST_NAME).collect();
    name.trim_end().to_owned()
}

impl Secret {
    /// Whether they are the same, in a time that does not tell how much of it is.
    pub(crate) fn is(&self, other: &Self) -> bool {
        let pairs = self.0.iter().zip(other.0);
        std::hint::black_box(pairs.fold(0, |differs, (one, two)| differs | (one ^ two))) == 0
    }
}

fn sum(bytes: &[u8]) -> [u8; SUM] {
    let sum: [u8; 32] = Sha256::digest(bytes).into();
    [sum[0], sum[1], sum[2], sum[3]]
}

impl Display for Code {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let Computer { key, name, place } = &self.computer;
        let mut bytes = vec![VERSION];
        bytes.extend(key.0);
        bytes.extend(self.secret.0);
        let name = called(name);
        // What is too long to be told is not told.
        let relay = place.relay.as_deref().filter(|relay| relay.len() < 256);
        for text in [&name, relay.unwrap_or_default()] {
            bytes.push(text.len() as u8);
            bytes.extend(text.as_bytes());
        }
        for address in place.addresses.iter().take(IN_A_CODE) {
            match address.ip() {
                IpAddr::V4(ip) => {
                    bytes.push(4);
                    bytes.extend(ip.octets());
                }
                IpAddr::V6(ip) => {
                    bytes.push(6);
                    bytes.extend(ip.octets());
                }
            }
            bytes.extend(address.port().to_be_bytes());
        }
        bytes.extend(sum(&bytes));
        write!(f, "{BEGINS}{}", URL_SAFE_NO_PAD.encode(bytes))
    }
}

/// The bytes of a code that are not read yet.
struct Rest<'a>(&'a [u8]);

impl Rest<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (taken, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*taken)
    }

    fn text(&mut self) -> Option<String> {
        let [length] = self.take()?;
        let (text, rest) = self.0.split_at_checked(length.into())?;
        self.0 = rest;
        String::from_utf8(text.to_vec()).ok()
    }

    fn address(&mut self) -> Option<SocketAddr> {
        let ip: IpAddr = match self.take()? {
            [4] => self.take::<4>()?.into(),
            [6] => self.take::<16>()?.into(),
            _ => return None,
        };
        Some((ip, u16::from_be_bytes(self.take()?)).into())
    }

    fn code(mut self) -> Option<Code> {
        let key = Key(self.take()?);
        iroh::EndpointId::from_bytes(&key.0).ok()?;
        let secret = Secret(self.take()?);
        let name = called(&self.text()?);
        let relay = Some(self.text()?).filter(|relay| !relay.is_empty());
        let mut addresses = Vec::new();
        while !self.0.is_empty() {
            addresses.push(self.address()?);
        }
        let place = Place { relay, addresses };
        let known = place.addresses.len() <= MOST_ADDRESSES;
        let computer = Computer { key, name, place };
        known.then_some(Code { computer, secret })
    }
}

impl FromStr for Code {
    /// Why it is none, for the user.
    type Err = &'static str;

    /// Reads what was scanned or pasted: where text is copied from may have
    /// broken it into lines.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text: String = text.split_whitespace().collect();
        let code = text.strip_prefix(BEGINS).ok_or(NO_CODE)?;
        let bytes = URL_SAFE_NO_PAD.decode(code).map_err(|_| DAMAGED)?;
        let (told, its_sum) = bytes.split_last_chunk::<SUM>().ok_or(DAMAGED)?;
        if sum(told) != *its_sum {
            return Err(DAMAGED);
        }
        match told {
            [VERSION, rest @ ..] => Rest(rest).code().ok_or(DAMAGED),
            _ => Err(OTHER_VERSION),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code() -> Code {
        let addresses = ["192.168.1.20:26180", "[2001:db8::7]:26180"];
        Code {
            computer: Computer {
                key: Key(*iroh::SecretKey::from_bytes(&[7; 32]).public().as_bytes()),
                name: "Büro".to_owned(),
                place: Place {
                    relay: Some("https://euc1-1.relay.n0.iroh.link./".to_owned()),
                    addresses: addresses.map(|at| at.parse().unwrap()).to_vec(),
                },
            },
            secret: Secret([9; 16]),
        }
    }

    #[test]
    fn a_code_is_read_as_it_was_shown_also_when_pasted_with_space_around() {
        let text = code().to_string();
        assert!(text.len() < 200, "{}", text.len());
        assert_eq!(text.parse(), Ok(code()));
        let (one, two) = text.split_at(60);
        assert_eq!(format!(" {one}\n{two}\r\n").parse(), Ok(code()));

        let mut bare = code();
        bare.computer.place = Place::default();
        assert_eq!(bare.to_string().parse(), Ok(bare));
    }

    #[test]
    fn what_is_no_code_a_part_of_one_and_one_of_another_version_are_told_apart() {
        let text = code().to_string();
        assert_eq!("https://the618.app".parse::<Code>(), Err(NO_CODE));
        assert_eq!("".parse::<Code>(), Err(NO_CODE));
        for until in BEGINS.len()..text.len() {
            assert_eq!(text[..until].parse::<Code>(), Err(DAMAGED));
        }
        let mut bytes = URL_SAFE_NO_PAD.decode(&text[BEGINS.len()..]).unwrap();
        bytes.truncate(bytes.len() - SUM);
        bytes[0] = VERSION + 1;
        bytes.extend(sum(&bytes));
        let other = format!("{BEGINS}{}", URL_SAFE_NO_PAD.encode(bytes));
        assert_eq!(other.parse::<Code>(), Err(OTHER_VERSION));
    }

    #[test]
    fn a_name_from_elsewhere_is_one_short_line() {
        assert_eq!(called(" My\n\tphone\u{7} \u{1b}[2J"), "My phone [2J");
        assert_eq!(called("my \u{202e}rewot\u{200b}"), "my rewot");
        assert_eq!(called(&"é".repeat(90)).chars().count(), MOST_NAME);
    }
}
