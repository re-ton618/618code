//! What the app plays, all of it: as samples of its own, scaled by the
//! app's volume ([`crate::model::settings::Settings::volume`]) and given to
//! the sound server by one player, under the app's name. So the system's
//! mixer has one entry for it, whose level is the user's to set there too,
//! and nothing of another app's is touched.

use std::process::Command;

use crate::TITLE;
use crate::app::APP_ID;
use crate::model::capri::Cue;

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

/// What plays the samples it is given to read, and ends after the last.
pub(super) fn player() -> Command {
    let mut player = Command::new("paplay");
    player
        .args(["--raw", "--format=s16le", "--channels=1"])
        .arg(format!("--rate={RATE}"))
        .arg(format!("--client-name={TITLE}"))
        .arg(format!("--stream-name={TITLE}"))
        // Else some mixers call it by the player's name.
        .arg(format!("--property=application.process.binary={TITLE}"))
        .arg(format!("--property=application.icon_name={APP_ID}"));
    player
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
    let count = (RATE as f32 * NOTE_SECONDS) as u32;
    let note = |pitch: f32| {
        (0..count).flat_map(move |at| {
            let time = at as f32 / RATE as f32;
            // Swells and fades, so that neither end clicks.
            let swell = (std::f32::consts::PI * at as f32 / count as f32).sin();
            let wave = (std::f32::consts::TAU * pitch * time).sin();
            ((wave * swell * LOUDNESS * f32::from(i16::MAX)) as i16).to_le_bytes()
        })
    };
    notes.into_iter().flat_map(note).collect()
}

/// A file of these samples, as OMP writes one.
#[cfg(test)]
pub(crate) fn wav(samples: &[i16]) -> Vec<u8> {
    let data: Vec<u8> = samples.iter().flat_map(|of| of.to_le_bytes()).collect();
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
        let loud = || wav(&[10_000, -10_000, i16::MIN]);
        let at = |volume| peak(&at_volume(samples(&loud()).unwrap(), volume));
        assert_eq!(at(0), 0);
        assert_eq!(at(20), 1_311);
        assert_eq!(at(50), 8_192);
        assert_eq!(at(100), i16::MAX);
        assert_eq!(at(200), i16::MAX);
    }

    #[test]
    fn a_file_the_player_cannot_play_is_not_played() {
        let whole = wav(&[1, 2, 3]);
        assert_eq!(samples(&whole).unwrap(), [1, 0, 2, 0, 3, 0]);
        // What was cut short, has two channels, or is something else.
        assert_eq!(samples(&whole[..whole.len() - 1]), None);
        let mut stereo = whole;
        stereo[22] = 2;
        assert_eq!(samples(&stereo), None);
        assert_eq!(samples(b"saved to nowhere"), None);
    }
}
