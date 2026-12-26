//! What the app plays, all of it: as samples of its own, scaled by the
//! app's volume ([`crate::model::settings::Settings::volume`]) and given to
//! the sound server by one player, under the app's name. So the system's
//! mixer has one entry for it, whose level is the user's to set there too,
//! and nothing of another app's is touched.

use std::process::Command;

use crate::model::capri::Cue;
use crate::model::news::Kind;
use crate::programs;

/// The samples a second, each of 16 bits and all of one channel: as OMP's
/// voices are.
const RATE: u32 = 24_000;
/// How long each of the two notes of a cue is, and how loud at most: as the
/// loudest of her voice is. It has to be heard over a game, and is all that
/// tells who does not look that she listens.
const NOTE_SECONDS: f32 = 0.13;
const LOUDNESS: f32 = 0.85;
/// Up as she begins to listen, down as she has heard.
const LOW: f32 = 587.33;
const HIGH: f32 = 880.0;

/// That a thread needs the user is two short knocks on one high note; that
/// one finished is one low note that rings out. The rhythm tells them apart
/// where they are hardly heard, and from her cues, which go up or down. Both
/// are quieter than those.
const KNOCK: f32 = 1_318.51;
const KNOCK_SECONDS: f32 = 0.09;
const KNOCKS_APART: f32 = 0.07;
const RING: f32 = 523.25;
const RING_SECONDS: f32 = 0.5;
/// How much of the note an octave over it there is with it.
const RING_OVER: f32 = 0.25;
/// How long it takes to begin, to fall to a third, and to end.
const RING_BEGINS: f32 = 0.01;
const RING_FALLS: f32 = 0.14;
const RING_ENDS: f32 = 0.03;
const NEWS_LOUDNESS: f32 = 0.7;

/// What plays these samples, and what it is given to read for that. It ends after
/// the last.
#[cfg(not(windows))]
pub(super) fn player(samples: Vec<u8>) -> (Command, Vec<u8>) {
    use crate::{TITLE, app::APP_ID};
    let mut player = programs::command("paplay");
    player
        .args(["--raw", "--format=s16le", "--channels=1"])
        .arg(format!("--rate={RATE}"))
        .arg(format!("--client-name={TITLE}"))
        .arg(format!("--stream-name={TITLE}"))
        // Else some mixers call it by the player's name.
        .arg(format!("--property=application.process.binary={TITLE}"))
        .arg(format!("--property=application.icon_name={APP_ID}"));
    (player, samples)
}

/// The same on Windows, where each has the player that comes with PowerShell. In
/// the system's mixer it is that one's.
#[cfg(windows)]
pub(super) fn player(samples: Vec<u8>) -> (Command, Vec<u8>) {
    const PLAYS: &str = "$ErrorActionPreference = 'Stop'; \
        (New-Object Media.SoundPlayer ([Console]::OpenStandardInput())).PlaySync()";
    let mut player = programs::command("powershell");
    player.args([
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        PLAYS,
    ]);
    (player, wav(&samples))
}

/// `samples` as loud as `volume`, in percent, has them: squared, which is
/// closer to how loud a setting sounds, and as 618player has it.
pub(super) fn at_volume(mut samples: Vec<u8>, volume: u8) -> Vec<u8> {
    let level = f32::from(volume.min(100)) / 100.0;
    for sample in samples.as_chunks_mut::<2>().0 {
        let loud = f32::from(i16::from_le_bytes(*sample));
        let scaled = (loud * level * level).round() as i16;
        *sample = scaled.to_le_bytes();
    }
    samples
}

/// The samples of a WAV file, if they are as the player takes them.
pub(super) fn samples(wav: &[u8]) -> Option<Vec<u8>> {
    let number = |at: usize| Some(u32::from_le_bytes(wav.get(at..at + 4)?.try_into().ok()?));
    if wav.get(..4)? != b"RIFF" || wav.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut fits = false;
    let mut at = 12;
    loop {
        let (name, length) = (wav.get(at..at + 4)?, number(at + 4)? as usize);
        let from = at + 8;
        match name {
            // PCM in one channel, and 16 bits a sample.
            b"fmt " => {
                fits = number(from)? == 0x0001_0001
                    && number(from + 4)? == RATE
                    && wav.get(from + 14..from + 16)? == [16, 0];
            }
            b"data" => return fits.then(|| Some(wav.get(from..from + length)?.to_vec()))?,
            _ => {}
        }
        at = from + length + length % 2;
    }
}

/// The sound of a cue.
pub(super) fn cue(cue: Cue) -> Vec<u8> {
    let notes = match cue {
        Cue::Listens => [LOW, HIGH],
        Cue::Heard => [HIGH, LOW],
    };
    notes.map(|of| note(of, NOTE_SECONDS, LOUDNESS)).concat()
}

/// What tells that a thread needs the user or finished, as loud as `volume`
/// has it. One that failed needs them too.
pub(crate) fn news(kind: Kind, volume: u8) -> Vec<u8> {
    let samples = match kind {
        Kind::NeedsYou | Kind::Failed => {
            let knock = note(KNOCK, KNOCK_SECONDS, NEWS_LOUDNESS);
            [&knock[..], &made(KNOCKS_APART, |_| 0.0), &knock].concat()
        }
        Kind::Finished => made(RING_SECONDS, |time| {
            let begins = (time / RING_BEGINS).min(1.0);
            let ends = ((RING_SECONDS - time) / RING_ENDS).min(1.0);
            let falls = (-time / RING_FALLS).exp();
            let wave = wave(RING, time) + RING_OVER * wave(2.0 * RING, time);
            wave * begins * falls * ends * NEWS_LOUDNESS
        }),
    };
    at_volume(samples, volume)
}

/// A note that swells and fades, so that neither end clicks.
fn note(pitch: f32, seconds: f32, loud: f32) -> Vec<u8> {
    let swell = |time: f32| (std::f32::consts::PI * time / seconds).sin();
    made(seconds, |time| wave(pitch, time) * swell(time) * loud)
}

fn wave(pitch: f32, time: f32) -> f32 {
    (std::f32::consts::TAU * pitch * time).sin()
}

/// The samples of what is at each time as high as `of` has it, from -1 to 1.
fn made(seconds: f32, of: impl Fn(f32) -> f32) -> Vec<u8> {
    let count = (RATE as f32 * seconds) as u32;
    (0..count)
        .map(|at| of(at as f32 / RATE as f32))
        .flat_map(|high| ((high * f32::from(i16::MAX)) as i16).to_le_bytes())
        .collect()
}

/// A file of these samples, as OMP writes one.
#[cfg(any(test, windows))]
pub(crate) fn wav(data: &[u8]) -> Vec<u8> {
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + data.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    for number in [16, 0x0001_0001, RATE, RATE * 2, 0x0010_0002] {
        wav.extend(number.to_le_bytes());
    }
    wav.extend(b"data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(data);
    wav
}

/// How loud the loudest of the samples is.
#[cfg(test)]
pub(crate) fn peak(samples: &[u8]) -> i16 {
    let samples = samples.as_chunks::<2>().0.iter();
    let loud = samples.map(|of| i16::from_le_bytes(*of).saturating_abs());
    loud.max().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_volume_scales_the_samples_and_never_past_their_own() {
        let loud = || {
            wav(&[10_000_i16, -10_000, i16::MIN]
                .map(i16::to_le_bytes)
                .concat())
        };
        let at = |volume| peak(&at_volume(samples(&loud()).unwrap(), volume));
        assert_eq!(at(0), 0);
        assert_eq!(at(20), 1_311);
        assert_eq!(at(50), 8_192);
        assert_eq!(at(100), i16::MAX);
        assert_eq!(at(200), i16::MAX);
    }

    #[test]
    fn what_tells_of_threads_is_quieter_than_her_cues_and_not_one_sound() {
        let loudest = peak(&cue(Cue::Listens));
        let [needs, finished] = [Kind::NeedsYou, Kind::Finished].map(|kind| news(kind, 100));
        assert!(peak(&needs) < loudest && peak(&finished) < loudest);
        // What sounds within the time the ear takes to tell how loud.
        let energy = |samples: &[u8]| -> f64 {
            let samples = samples
                .as_chunks::<2>()
                .0
                .iter()
                .take(RATE as usize * 2 / 5);
            samples
                .map(|of| f64::from(i16::from_le_bytes(*of)).powi(2))
                .sum()
        };
        let loud = energy(&cue(Cue::Listens));
        assert!(energy(&needs) < loud && energy(&finished) < loud);
        assert_ne!(needs, finished);
        assert_eq!(news(Kind::Failed, 100), needs);
        assert_eq!(peak(&news(Kind::NeedsYou, 0)), 0);
    }

    #[test]
    fn a_file_the_player_cannot_play_is_not_played() {
        let whole = wav(&[1, 0, 2, 0, 3, 0]);
        assert_eq!(samples(&whole).unwrap(), [1, 0, 2, 0, 3, 0]);
        // What was cut short, has two channels, or is something else.
        assert_eq!(samples(&whole[..whole.len() - 1]), None);
        let mut stereo = whole;
        stereo[22] = 2;
        assert_eq!(samples(&stereo), None);
        assert_eq!(samples(b"saved to nowhere"), None);
    }
}
