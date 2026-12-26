//! What Capri says, from its words to the loudspeaker. `omp say` makes the
//! sound, on this computer, and the app plays it ([`crate::omp::sound`]),
//! as OMP has no say in how loud it is. It would be heard only once all of
//! it is made: so the first sentence is made on its own, and plays while
//! the rest is made beside it.

use std::any::Any;
use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use tokio::sync::mpsc::UnboundedSender;

use super::Heard;
use crate::omp::process::Programs;
use crate::omp::{own, sound};

/// Whose voice she has, of those OMP has on this computer.
const VOICE: &str = "delia";
/// `omp say` reads what it is to say from a file. Unix has one that is its input.
const INPUT: &str = "/dev/stdin";
/// The least letters of what is made first: it has to last until the rest
/// is there.
const FIRST: usize = 40;

/// What came of a part of a speech.
#[derive(Debug)]
pub(crate) struct News {
    /// The number of the part, given once.
    part: u32,
    what: What,
}

#[derive(Debug)]
enum What {
    /// Its sound is there.
    Made(Result<Vec<u8>, String>),
    Played(Result<(), String>),
}

/// A speech, which ends as this is dropped.
pub(super) struct Speech {
    /// The number it was given.
    pub(super) number: u32,
    /// What is still to be played, the first of which may play now.
    parts: VecDeque<Part>,
    plays: Option<Box<dyn Any>>,
    /// It was heard, or some of it.
    pub(super) sounds: bool,
}

struct Part {
    number: u32,
    /// Its sound, or why there is none, once that is known.
    made: Option<Result<Vec<u8>, String>>,
    /// What makes that, which ends as this is dropped; and only then the
    /// files go that it reads and writes.
    _makes: Box<dyn Any>,
    _files: Vec<Scratch>,
}

/// A file that is gone as this is dropped.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        // One that was ended early may have made none.
        let _ = fs::remove_file(&self.0);
    }
}

impl Speech {
    pub(super) fn begin(
        programs: &Arc<dyn Programs>,
        heard: &UnboundedSender<Heard>,
        number: u32,
        what: &str,
    ) -> Result<Self, String> {
        let parts = parts(what).map(|what| make(programs, heard, what));
        Ok(Self {
            number,
            parts: parts.collect::<Result<_, _>>()?,
            plays: None,
            sounds: false,
        })
    }

    /// Takes in what came of a part; whether all of it was said now. One of
    /// an earlier speech has nothing more to say.
    pub(super) fn take(
        &mut self,
        programs: &Arc<dyn Programs>,
        heard: &UnboundedSender<Heard>,
        volume: u8,
        news: News,
    ) -> Result<bool, String> {
        let Some(at) = self.parts.iter().position(|of| of.number == news.part) else {
            return Ok(false);
        };
        match news.what {
            What::Made(made) => self.parts[at].made = Some(made),
            What::Played(how) => {
                how?;
                self.parts.remove(at);
                self.plays = None;
            }
        }
        if self.plays.is_none()
            && let Some(first) = self.parts.front_mut()
            && let Some(made) = first.made.take()
        {
            // Not before its turn: what plays is to be heard to its end.
            let samples = made?;
            let (heard, part) = (heard.clone(), first.number);
            self.plays = Some(programs.play(
                sound::at_volume(samples, volume),
                Box::new(move |how| {
                    let what = What::Played(how);
                    let _ = heard.send(Heard::Spoke(News { part, what }));
                }),
            )?);
            self.sounds = true;
        }
        Ok(self.parts.is_empty())
    }
}

/// Has the sound of `what` made, in a file of the app's own. OMP can write
/// to a pipe as well, but begins again in the middle of one that is full.
fn make(
    programs: &Arc<dyn Programs>,
    heard: &UnboundedSender<Heard>,
    what: &str,
) -> Result<Part, String> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let number = COUNT.fetch_add(1, Ordering::Relaxed);
    // Another copy of the app may speak too.
    let name = format!("say-{}-{number}", std::process::id());
    let at = own::file(&format!("{name}.wav"))?;
    let out = at.to_string_lossy().into_owned();
    let mut files = vec![Scratch(at.clone())];
    let words = if cfg!(unix) {
        INPUT.to_owned()
    } else {
        let words = own::file(&format!("{name}.txt"))?;
        fs::write(&words, what).map_err(|error| error.to_string())?;
        files.push(Scratch(words.clone()));
        words.to_string_lossy().into_owned()
    };
    let heard = heard.clone();
    let makes = programs.begin(
        &["say", "--file", &words, "--out", &out, "--voice", VOICE],
        what,
        Box::new(move |how| {
            let samples = how.and_then(|()| {
                let wav = fs::read(&at).map_err(|error| error.to_string())?;
                sound::samples(&wav).ok_or_else(|| "OMP made an unknown sound.".to_owned())
            });
            let what = What::Made(samples);
            let _ = heard.send(Heard::Spoke(News { part: number, what }));
        }),
    )?;
    Ok(Part {
        number,
        made: None,
        _makes: makes,
        _files: files,
    })
}

/// The first sentences, of [`FIRST`] letters at least, and the rest.
fn parts(what: &str) -> impl Iterator<Item = &str> {
    let ends = what.match_indices(['.', '!', '?']).map(|(at, _)| at + 1);
    let mut ends = ends.filter(|&end| end >= FIRST && what[end..].starts_with(' '));
    let (first, rest) = what.split_at(ends.next().unwrap_or(what.len()));
    [first, rest.trim_start()]
        .into_iter()
        .filter(|part| !part.is_empty())
}

#[cfg(test)]
mod tests {
    use super::parts;

    #[test]
    fn a_long_speech_is_made_in_two_at_the_end_of_a_sentence() {
        let of = |what: &'static str| parts(what).collect::<Vec<_>>();
        assert_eq!(
            of("All quiet. Go kill your boss."),
            ["All quiet. Go kill your boss."]
        );
        assert_eq!(
            of(
                "Two things. The build one, version 2.1, wants a yes from you. The rest is fine. Go."
            ),
            [
                "Two things. The build one, version 2.1, wants a yes from you.",
                "The rest is fine. Go."
            ]
        );
        assert_eq!(
            of("\u{e9}\u{e9}\u{e9} no end at all"),
            ["\u{e9}\u{e9}\u{e9} no end at all"]
        );
    }
}
