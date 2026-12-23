//! What a terminal's screen shows: NSH's emulator, fed whether anyone looks
//! at it or not. What draws it ([`nsh_base::Terminal`]) has an emulator of
//! its own for as long as it is there: it is given one that reads this
//! ([`shared`]).
//!
//! What goes to the emulator is read on its way for the little it does not
//! know or does not tell.

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

use nsh_base::{
    TerminalCursor, TerminalEmulator, TerminalEmulatorEvent, TerminalEmulatorFactory, TerminalLine,
    TerminalModes, TerminalSize, VtEmulator,
};

/// How many lines that left the screen are kept: some 20 MB where all of
/// them are, and wide.
const SCROLLBACK: usize = 5_000;
const ESCAPE: u8 = 0x1b;
/// The most digits a number in a sequence has that is read here.
const DIGITS: usize = 5;
/// The longest character, in bytes.
const LONGEST: usize = 4;

/// What came of the program's output besides what is on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Told {
    /// Bytes for the program: the answer to something it asked the terminal.
    Reply(Vec<u8>),
    Title(String),
    /// A command ended with this code, where the shell tells: as the marks
    /// of FinalTerm, "133;C" as one begins and "133;D" as it ended. Bash has
    /// the second again with every prompt.
    Ended(i32),
}

/// The screen of one terminal, and what left it at the top.
pub(crate) struct Screen {
    emulator: VtEmulator,
    size: TerminalSize,
    /// The beginning of a sequence whose end is yet to come.
    begun: Vec<u8>,
    /// The last bytes that were fed: the last character is in them.
    tail: Vec<u8>,
    /// A command began, and did not end yet.
    runs: bool,
}

/// A sequence that is read here.
#[derive(Debug, PartialEq)]
enum Sequence {
    Other,
    /// It may become one that is.
    Begun,
    /// The last character again, this many times, in a sequence this long:
    /// the terminal the programs are told of can do it, and the emulator
    /// cannot.
    Repeat(usize, usize),
    Began,
    Ended(i32),
}

impl Screen {
    pub(crate) fn new(size: TerminalSize) -> Rc<RefCell<Self>> {
        Rc::new(RefCell::new(Self {
            emulator: VtEmulator::new(size, SCROLLBACK),
            size,
            begun: Vec::new(),
            tail: Vec::new(),
            runs: false,
        }))
    }

    /// Takes what the program wrote.
    pub(crate) fn feed(&mut self, written: &[u8]) -> Vec<Told> {
        let bytes: Cow<[u8]> = if self.begun.is_empty() {
            written.into()
        } else {
            let mut whole = std::mem::take(&mut self.begun);
            whole.extend_from_slice(written);
            whole.into()
        };
        let mut told = Vec::new();
        // Up to where it is fed, and up to where it was read.
        let (mut fed, mut at) = (0, 0);
        while let Some(next) = bytes[at..].iter().position(|&byte| byte == ESCAPE) {
            let begins = at + next;
            at = begins + 1;
            match sequence(&bytes[begins..]) {
                Sequence::Other => {}
                Sequence::Begun => {
                    self.begun = bytes[begins..].to_vec();
                    self.show(&bytes[fed..begins]);
                    fed = bytes.len();
                    break;
                }
                Sequence::Repeat(times, length) => {
                    self.show(&bytes[fed..begins]);
                    self.repeat(times);
                    at = begins + length;
                    fed = at;
                }
                Sequence::Began => self.runs = true,
                Sequence::Ended(code) => {
                    if std::mem::take(&mut self.runs) {
                        told.push(Told::Ended(code));
                    }
                }
            }
        }
        self.show(&bytes[fed..]);
        let events = self.emulator.take_events().into_iter();
        told.extend(events.filter_map(|event| match event {
            TerminalEmulatorEvent::Reply(bytes) => Some(Told::Reply(bytes)),
            TerminalEmulatorEvent::Title(title) => Some(Told::Title(title)),
            _ => None,
        }));
        told
    }

    fn show(&mut self, bytes: &[u8]) {
        self.emulator.feed(bytes);
        self.tail
            .extend_from_slice(&bytes[bytes.len().saturating_sub(LONGEST)..]);
        let before = self.tail.len().saturating_sub(LONGEST);
        self.tail.drain(..before);
    }

    /// The last character again, `times` and no more than fill the screen.
    fn repeat(&mut self, times: usize) {
        let ends = (1..=self.tail.len()).map(|length| &self.tail[self.tail.len() - length..]);
        let Some(last) = ends.filter_map(|end| str::from_utf8(end).ok()).next() else {
            return;
        };
        if last.chars().any(char::is_control) {
            return;
        }
        let most = usize::from(self.size.cols) * usize::from(self.size.rows);
        let again = last.repeat(times.min(most));
        self.emulator.feed(again.as_bytes());
    }

    /// What the program gets as `text` is pasted: its lines end as Enter ends
    /// them, and it is told where that begins and ends if it asked to be.
    /// An escape in it goes, which could end it early and have the rest run.
    pub(crate) fn pasted(&self, text: &str) -> String {
        let text = text.replace('\x1b', "").replace("\r\n", "\r");
        let text = text.replace('\n', "\r");
        if self.emulator.modes().bracketed_paste {
            format!("\x1b[200~{text}\x1b[201~")
        } else {
            text
        }
    }
}

/// What the bytes begin with, the first of which is an [`ESCAPE`].
fn sequence(bytes: &[u8]) -> Sequence {
    let number = |from: usize| {
        let digits = bytes[from..].iter().take(DIGITS + 1);
        let end = from + digits.take_while(|byte| byte.is_ascii_digit()).count();
        let number = str::from_utf8(&bytes[from..end]).ok();
        (number.and_then(|digits| digits.parse::<u32>().ok()), end)
    };
    match bytes {
        [_] | [_, b'['] => Sequence::Begun,
        [_, b'[', ..] => match number(2) {
            (_, end) if end > 2 + DIGITS => Sequence::Other,
            (_, end) if end == bytes.len() => Sequence::Begun,
            (times, end) if bytes[end] == b'b' => {
                Sequence::Repeat(times.unwrap_or(1).max(1) as usize, end + 1)
            }
            _ => Sequence::Other,
        },
        [_, b']', rest @ ..] => {
            const MARKS: &[u8] = b"133;";
            let same = rest.len().min(MARKS.len());
            if rest[..same] != MARKS[..same] {
                return Sequence::Other;
            }
            match &rest[same..] {
                [] | [b'D'] | [b'D', b';'] => Sequence::Begun,
                [b'C', ..] => Sequence::Began,
                [b'D', b';', ..] => {
                    let from = 2 + MARKS.len() + 2;
                    match number(from) {
                        (_, end) if end == bytes.len() => Sequence::Begun,
                        (code, _) => Sequence::Ended(code.unwrap_or_default() as i32),
                    }
                }
                [b'D', ..] => Sequence::Ended(0),
                _ => Sequence::Other,
            }
        }
        _ => Sequence::Other,
    }
}

/// Makes the emulator of a view that shows `screen`, which others feed.
pub(crate) fn shared(screen: &Rc<RefCell<Screen>>) -> TerminalEmulatorFactory {
    let screen = screen.clone();
    TerminalEmulatorFactory::new(move |_, _| Box::new(Shared(screen.clone())))
}

struct Shared(Rc<RefCell<Screen>>);

impl TerminalEmulator for Shared {
    /// The view is told only that there is something new to show.
    fn feed(&mut self, _: &[u8]) {}

    fn resize(&mut self, size: TerminalSize) {
        let mut screen = self.0.borrow_mut();
        screen.size = size;
        screen.emulator.resize(size);
    }

    fn line_count(&self) -> usize {
        self.0.borrow().emulator.line_count()
    }

    fn line(&self, index: usize) -> TerminalLine {
        self.0.borrow().emulator.line(index)
    }

    fn cursor(&self) -> Option<TerminalCursor> {
        self.0.borrow().emulator.cursor()
    }

    fn cursor_position(&self) -> TerminalCursor {
        self.0.borrow().emulator.cursor_position()
    }

    /// Whoever feeds it hears of them.
    fn take_events(&mut self) -> Vec<TerminalEmulatorEvent> {
        Vec::new()
    }

    fn modes(&self) -> TerminalModes {
        self.0.borrow().emulator.modes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> Rc<RefCell<Screen>> {
        Screen::new(TerminalSize::new(20, 3))
    }

    fn line(screen: &Rc<RefCell<Screen>>, number: usize) -> String {
        screen.borrow().emulator.line(number).text()
    }

    /// What is written, in one piece and in every two there are of it.
    fn in_pieces(written: &str, check: impl Fn(&Rc<RefCell<Screen>>, Vec<Told>)) {
        for cut in 0..written.len() {
            let screen = screen();
            let (first, second) = written.as_bytes().split_at(cut);
            let mut told = screen.borrow_mut().feed(first);
            told.extend(screen.borrow_mut().feed(second));
            check(&screen, told);
        }
    }

    #[test]
    fn a_character_is_repeated_as_the_programs_were_told_it_can_be() {
        in_pieces("a─\x1b[4b|\x1b[1mx\x1b[bz\x1b[0m", |screen, _| {
            assert_eq!(line(screen, 0), "a─────|xxz");
        });
        // A number of any size fills no memory.
        let screen = screen();
        screen.borrow_mut().feed(b"x\x1b[99999b");
        assert!(screen.borrow().emulator.line_count() <= 4);
    }

    #[test]
    fn a_command_is_told_to_have_ended_once() {
        let written =
            "\x1b]133;D;1\x07$ \x1b]133;C\x07no\r\n\x1b]133;D;101\x07$ \x1b]133;D;101\x07$ ";
        in_pieces(written, |screen, told| {
            assert_eq!(told, [Told::Ended(101)]);
            assert_eq!(
                (line(screen, 0), line(screen, 1)),
                ("$ no".into(), "$ $".into())
            );
        });
        // As fish ends it, and with no code.
        in_pieces("\x1b]133;C\x1b\\\x1b]133;D\x1b\\", |_, told| {
            assert_eq!(told, [Told::Ended(0)]);
        });
    }

    #[test]
    fn a_program_is_answered_and_a_paste_cannot_end_itself() {
        let screen = screen();
        let told = screen.borrow_mut().feed(b"ab\x1b[6n\x1b]0;log\x07");
        let answer = Told::Reply(b"\x1b[1;3R".to_vec());
        assert_eq!(told, [answer, Told::Title("log".to_owned())]);

        assert_eq!(screen.borrow().pasted("a\r\nb\n"), "a\rb\r");
        screen.borrow_mut().feed(b"\x1b[?2004h");
        let pasted = screen.borrow().pasted("a\x1b[201~b\n");
        assert_eq!(pasted, "\x1b[200~a[201~b\r\x1b[201~");
    }
}
