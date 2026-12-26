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

use super::rewrap::rewrapped;

/// How many lines that left the screen are kept: some 20 MB where all of
/// them are, and wide.
const SCROLLBACK: usize = 5_000;
const ESCAPE: u8 = 0x1b;
const BELL: u8 = 0x07;
/// The most digits a number in a sequence has that is read here.
const DIGITS: usize = 5;
/// The modes a program sets to have the whole screen, and the longest list of
/// modes that is read.
const WHOLE_SCREEN: [&[u8]; 3] = [b"47", b"1047", b"1049"];
const LONGEST_MODES: usize = 32;
/// The longest sequence that is waited for, but for those of words.
const LONGEST_SEQUENCE: usize = 256;
/// The longest character, in bytes.
const LONGEST: usize = 4;

/// What came of the program's output besides what is on the screen: of what
/// is said over and over, only the last.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Told {
    /// Bytes for the program: the answers to what it asked the terminal.
    pub(crate) reply: Vec<u8>,
    pub(crate) title: Option<String>,
    /// A command ended with this code, where the shell tells: as the marks
    /// of FinalTerm, "133;C" as one begins and "133;D" as it ended. Bash has
    /// the second again with every prompt. Zsh has nothing but that one: any
    /// but its first is then of a command.
    pub(crate) ended: Option<i32>,
}

/// The screen of one terminal, and what left it at the top.
pub(crate) struct Screen {
    emulator: VtEmulator,
    size: TerminalSize,
    /// The screen of the shell, and the size it had, while a program such as
    /// an editor shows one of its own in its place.
    under: Option<(VtEmulator, TerminalSize)>,
    /// The beginning of a sequence, or of a character, whose end is yet to
    /// come.
    begun: Vec<u8>,
    /// The size it is to have once a sequence of words is over: another
    /// emulator would not know that it is in one.
    waits: Option<TerminalSize>,
    /// The last bytes of the text: the last character is in them.
    tail: Vec<u8>,
    /// What comes is of a sequence of any length, such as a title, not text.
    in_words: bool,
    /// A command began, and did not end yet.
    runs: bool,
    /// The shell told that one began, and that one ended, ever.
    tells_begin: bool,
    tells_end: bool,
    /// It told that its prompt begins, ever.
    tells_prompt: bool,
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
    Prompt,
    Began,
    Ended(i32),
    /// A program takes the whole screen for itself, or gives it back.
    Takes,
    Leaves,
}

impl Screen {
    pub(crate) fn new(size: TerminalSize) -> Rc<RefCell<Self>> {
        Rc::new(RefCell::new(Self {
            emulator: VtEmulator::new(size, SCROLLBACK),
            size,
            under: None,
            begun: Vec::new(),
            waits: None,
            tail: Vec::new(),
            in_words: false,
            runs: false,
            tells_begin: false,
            tells_end: false,
            tells_prompt: false,
        }))
    }

    /// Takes what the program wrote.
    pub(crate) fn feed(&mut self, written: &[u8]) -> Told {
        let bytes: Cow<[u8]> = if self.begun.is_empty() {
            written.into()
        } else {
            let mut whole = std::mem::take(&mut self.begun);
            whole.extend_from_slice(written);
            whole.into()
        };
        let mut told = Told::default();
        // Up to where it is fed, and up to where it was read.
        let (mut fed, mut at) = (0, 0);
        while let Some(next) = bytes[at..].iter().position(|&byte| byte == ESCAPE) {
            let begins = at + next;
            self.note(&bytes[at..begins]);
            let rest = &bytes[begins..];
            let length = self.length(rest);
            let is = match sequence(rest) {
                Sequence::Other if length.is_none() && rest.len() < LONGEST_SEQUENCE => {
                    Sequence::Begun
                }
                is => is,
            };
            at = begins + length.unwrap_or(rest.len());
            match is {
                Sequence::Other => {}
                Sequence::Begun => {
                    self.begun = bytes[begins..].to_vec();
                    self.show(&bytes[fed..begins]);
                    (fed, at) = (bytes.len(), bytes.len());
                    break;
                }
                Sequence::Repeat(times, length) => {
                    self.show(&bytes[fed..begins]);
                    self.repeat(times);
                    at = begins + length;
                    fed = at;
                }
                // Both are told the sequence: it keeps a cursor, too.
                Sequence::Takes => {
                    self.show(&bytes[fed..begins]);
                    fed = begins;
                    if self.under.is_none() {
                        let own = VtEmulator::new(self.size, 0);
                        let under = std::mem::replace(&mut self.emulator, own);
                        self.take_modes(&under);
                        self.under = Some((under, self.size));
                    }
                }
                Sequence::Leaves => {
                    self.show(&bytes[fed..begins]);
                    fed = begins;
                    self.give_back();
                }
                Sequence::Prompt => self.tells_prompt = true,
                Sequence::Began => (self.runs, self.tells_begin) = (true, true),
                Sequence::Ended(code) => {
                    let prompted = std::mem::replace(&mut self.tells_end, true);
                    if std::mem::take(&mut self.runs) || (prompted && !self.tells_begin) {
                        told.ended = Some(code);
                    }
                }
            }
        }
        let end = bytes.len() - cut_short(&bytes[at..]);
        self.begun.extend_from_slice(&bytes[end..]);
        self.note(&bytes[at..end]);
        self.show(&bytes[fed..end]);
        for event in self.emulator.take_events() {
            match event {
                TerminalEmulatorEvent::Reply(bytes) => told.reply.extend(bytes),
                TerminalEmulatorEvent::Title(title) => told.title = Some(title),
                _ => {}
            }
        }
        if !self.in_words
            && let Some(size) = self.waits.take()
        {
            self.resize(size);
        }
        told
    }

    fn show(&mut self, bytes: &[u8]) {
        self.emulator.feed(bytes);
    }

    /// Notes the end of what is text, or the end of a sequence of words.
    fn note(&mut self, mut text: &[u8]) {
        if self.in_words {
            let Some(end) = text.iter().position(|&byte| byte == BELL) else {
                return;
            };
            self.in_words = false;
            text = &text[end + 1..];
        }
        let printed = text.iter().rev().filter(|byte| !byte.is_ascii_control());
        let end: Vec<u8> = printed.take(LONGEST).copied().collect();
        self.tail.extend(end.into_iter().rev());
        let before = self.tail.len().saturating_sub(LONGEST);
        self.tail.drain(..before);
    }

    /// How long the sequence is that the bytes begin with; none where they do
    /// not have its end. The words of one are passed over as they come.
    fn length(&mut self, bytes: &[u8]) -> Option<usize> {
        let kind = bytes.get(1)?;
        self.in_words = matches!(kind, b']' | b'P' | b'_' | b'^' | b'X');
        match kind {
            _ if self.in_words => Some(2),
            b'[' => {
                let mut rest = bytes[2..].iter();
                let end = rest.position(|byte| (0x40..0x7f).contains(byte));
                end.map(|at| at + 3)
            }
            _ => {
                let mut rest = bytes[1..].iter();
                let end = rest.position(|byte| !(0x20..0x30).contains(byte));
                end.map(|at| at + 2)
            }
        }
    }

    /// The program that had the whole screen is done with it. The one under
    /// it may have another size by now.
    fn give_back(&mut self) {
        if let Some((under, size)) = self.under.take() {
            let own = std::mem::replace(&mut self.emulator, under);
            self.take_modes(&own);
            self.fit(size);
        }
    }

    /// What a program set for its keys and pastes is so on either screen.
    fn take_modes(&mut self, of: &VtEmulator) {
        let modes = of.modes();
        let set = |on| if on { 'h' } else { 'l' };
        let written = format!(
            "\x1b[?1{}\x1b[?2004{}\x1b[?25{}",
            set(modes.application_cursor),
            set(modes.bracketed_paste),
            set(of.cursor().is_some()),
        );
        self.emulator.feed(written.as_bytes());
    }

    fn resize(&mut self, size: TerminalSize) {
        let before = std::mem::replace(&mut self.size, size);
        if self.in_words {
            self.size = before;
            self.waits = Some(size);
        } else if self.under.is_some() {
            // Its program draws it anew.
            self.emulator.resize(size);
        } else {
            self.fit(before);
        }
    }

    /// Fits the shell's screen, which was as large as `before`, to the size.
    fn fit(&mut self, before: TerminalSize) {
        if before.cols == self.size.cols {
            self.emulator.resize(self.size);
        } else {
            self.emulator = rewrapped(&mut self.emulator, before, self.size, SCROLLBACK);
        }
    }

    /// The shell is at a command, by what it told: one of its own, such as a
    /// loop, has no process to be seen by.
    pub(crate) fn is_in_command(&self) -> bool {
        self.runs && self.tells_end
    }

    /// The shell told of a prompt: what its files had to ask is over.
    pub(crate) fn has_prompted(&self) -> bool {
        self.tells_end || self.tells_prompt
    }

    /// The same, but by the mark that also says how commands end.
    pub(crate) fn has_ended(&self) -> bool {
        self.tells_end
    }

    /// Something edits lines of the user's: a shell at its prompt, or what
    /// asks a question.
    pub(crate) fn takes_lines(&self) -> bool {
        self.emulator.modes().bracketed_paste
    }

    /// The last line that says something.
    pub(crate) fn last_line(&self) -> String {
        let lines = (0..self.emulator.line_count()).rev();
        let mut said = lines.map(|at| self.emulator.line(at).text());
        let last = said.find(|line| !line.trim().is_empty());
        last.unwrap_or_default()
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

/// How many bytes at the end are of a character whose others are to come.
fn cut_short(bytes: &[u8]) -> usize {
    let mut ends =
        (1..LONGEST.min(bytes.len() + 1)).map(|count| (count, bytes[bytes.len() - count]));
    let first = ends.find(|(_, byte)| !(0x80..0xc0).contains(byte));
    let short = first.filter(|&(count, byte)| match byte {
        0xc0..0xe0 => count < 2,
        0xe0..0xf0 => count < 3,
        0xf0.. => count < 4,
        _ => false,
    });
    short.map_or(0, |(count, _)| count)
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
        // What a reset gives back, too.
        [_, b'c', ..] => Sequence::Leaves,
        [_, b'[', b'?', rest @ ..] => {
            let end = rest
                .iter()
                .position(|byte| !matches!(byte, b'0'..=b'9' | b';'));
            let modes = rest[..end.unwrap_or(rest.len())].split(|&byte| byte == b';');
            let whole = modes.into_iter().any(|mode| WHOLE_SCREEN.contains(&mode));
            match end.map(|end| rest[end]) {
                None if rest.len() < LONGEST_MODES => Sequence::Begun,
                Some(b'h') if whole => Sequence::Takes,
                Some(b'l') if whole => Sequence::Leaves,
                _ => Sequence::Other,
            }
        }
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
                [b'A', ..] => Sequence::Prompt,
                [b'C', ..] => Sequence::Began,
                [b'D', b';', ..] => {
                    // A program of Windows that broke down ends with one below 0.
                    let code = &bytes[2 + MARKS.len() + 2..];
                    let is_of_it = |byte: &&u8| byte.is_ascii_digit() || **byte == b'-';
                    let end = code.iter().take_while(is_of_it).count();
                    if end == code.len() {
                        return Sequence::Begun;
                    }
                    let code = str::from_utf8(&code[..end]).ok();
                    Sequence::Ended(code.and_then(|code| code.parse().ok()).unwrap_or(0))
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
        self.0.borrow_mut().resize(size);
    }

    fn line_count(&self) -> usize {
        self.0.borrow().emulator.line_count()
    }

    fn line(&self, index: usize) -> TerminalLine {
        self.0.borrow().emulator.line(index)
    }

    /// Not the one it was last given while that waits.
    fn screen_size(&self) -> Option<TerminalSize> {
        Some(self.0.borrow().size)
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
    fn in_pieces(written: &str, check: impl Fn(&Rc<RefCell<Screen>>, Told)) {
        for cut in 0..written.len() {
            let screen = screen();
            let (first, second) = written.as_bytes().split_at(cut);
            let before = screen.borrow_mut().feed(first);
            let after = screen.borrow_mut().feed(second);
            let told = Told {
                reply: [before.reply, after.reply].concat(),
                title: after.title.or(before.title),
                ended: after.ended.or(before.ended),
            };
            check(&screen, told);
        }
    }

    #[test]
    fn a_character_is_repeated_as_the_programs_were_told_it_can_be() {
        in_pieces("a─\x1b[4b|\x1b[1mx\x1b[bz\x1b[0m", |screen, _| {
            assert_eq!(line(screen, 0), "a─────|xxz");
        });
        // Whatever is between them.
        in_pieces("é\x1b]0;log\x07\x1b[1m\r\x1b[3b", |screen, _| {
            assert_eq!(line(screen, 0), "ééé");
        });
        // A number of any size fills no memory.
        let screen = screen();
        screen.borrow_mut().feed(b"x\x1b[99999b");
        assert!(screen.borrow().emulator.line_count() <= 4);
    }

    #[test]
    fn the_shells_screen_is_whole_after_an_editor_in_a_smaller_window() {
        let written = "one two three four\r\n$ \x1b[?2004h\x1b[?1049h\x1b[?2004l\x1b[Heditor";
        in_pieces(written, |screen, _| {
            assert_eq!(line(screen, 0), "editor");
            screen.borrow_mut().resize(TerminalSize::new(10, 3));
            screen.borrow_mut().feed(b"\x1b[?1049l");
            screen.borrow_mut().resize(TerminalSize::new(20, 3));
            assert_eq!(line(screen, 0), "one two three four");
            let screen = screen.borrow();
            assert_eq!(screen.emulator.cursor_position().col, 2);
            assert_eq!(screen.pasted("a"), "a");
        });
        // One that was killed did not give it back; a reset does.
        in_pieces("shell\x1b[?47;25h\x1bc", |screen, _| {
            assert!(screen.borrow().under.is_none());
        });
    }

    #[test]
    fn a_resize_waits_for_the_end_of_what_is_begun() {
        let written = "a\x1b[38;5;196mred\x1b[0m\u{4f60}\x1b]0;log\x07 b\x1b]2;x\x1b\\ c";
        for cut in 0..written.len() {
            let screen = screen();
            let (first, second) = written.as_bytes().split_at(cut);
            screen.borrow_mut().feed(first);
            screen.borrow_mut().resize(TerminalSize::new(30, 3));
            screen.borrow_mut().feed(second);
            assert_eq!(line(&screen, 0), "ared\u{4f60} b c", "{cut}");
            assert_eq!(screen.borrow().size.cols, 30);
            let red = screen.borrow().emulator.line(0).runs[1].clone();
            assert_eq!(red.text, "red");
            assert_eq!(red.style.fg, Some(nsh_base::TerminalColor::Indexed(196)));
        }
    }

    #[test]
    fn a_command_is_told_to_have_ended_once() {
        let written =
            "\x1b]133;D;1\x07$ \x1b]133;C\x07no\r\n\x1b]133;D;101\x07$ \x1b]133;D;5\x07$ ";
        in_pieces(written, |screen, told| {
            assert_eq!(told.ended, Some(101));
            assert_eq!(
                (line(screen, 0), line(screen, 1)),
                ("$ no".into(), "$ $".into())
            );
        });
        // One of Windows that broke down.
        in_pieces("\x1b]133;C\x07\x1b]133;D;-1073741819\x07> ", |_, told| {
            assert_eq!(told.ended, Some(-1_073_741_819));
        });
        // As zsh tells it, with nothing as one begins.
        in_pieces("\x1b]133;D;0\x07$ ", |screen, told| {
            assert_eq!(told.ended, None);
            let told = screen.borrow_mut().feed(b"no\r\n\x1b]133;D;127\x07$ ");
            assert_eq!(told.ended, Some(127));
        });
        // As fish ends it, and with no code.
        in_pieces("\x1b]133;C\x1b\\\x1b]133;D\x1b\\", |_, told| {
            assert_eq!(told.ended, Some(0));
        });
    }

    #[test]
    fn a_program_is_answered_and_a_paste_cannot_end_itself() {
        let screen = screen();
        let told = screen
            .borrow_mut()
            .feed(b"ab\x1b[6n\x1b]0;a\x07\x1b]0;log\x07");
        assert_eq!(told.reply, b"\x1b[1;3R");
        assert_eq!(told.title.as_deref(), Some("log"));

        assert_eq!(screen.borrow().pasted("a\r\nb\n"), "a\rb\r");
        screen.borrow_mut().feed(b"\x1b[?2004h");
        let pasted = screen.borrow().pasted("a\x1b[201~b\n");
        assert_eq!(pasted, "\x1b[200~a[201~b\r\x1b[201~");
    }
}
