//! Wraps the lines of a screen again as it gets another width. NSH's
//! emulator cuts them off instead, so another is made that is given the
//! lines anew.
//!
//! It does not tell which of its lines were wrapped. One that is full and
//! goes on as text does is taken for it, but for the line the cursor is in: a
//! shell draws that anew itself, by the rows it had.

use std::fmt::Write;

use nsh_base::{
    TerminalColor, TerminalEmulator, TerminalLine, TerminalSize, TerminalStyle, VtEmulator,
};
use unicode_width::UnicodeWidthChar;

/// So many of the same character at its end make a line a rule, which ends
/// where the screen did.
const RULE: usize = 4;

/// A cell with what is drawn in it, and how many it takes.
#[derive(Clone, Copy)]
struct Cell {
    character: char,
    style: TerminalStyle,
    width: u8,
}

impl Cell {
    fn width(&self) -> usize {
        usize::from(self.width)
    }

    /// A space at the end of a line that was wrapped here: dim, which is not
    /// seen but keeps the emulator from leaving it out.
    fn is_kept_space(&self) -> bool {
        self.character == ' ' && self.style.dim
    }
}

/// Where a cursor is, in rows of all there are and in cells.
type Place = (usize, usize);

/// A cursor on the screen, and how it writes. One past the end of a row that
/// is full is in the column after its last: what comes next begins another.
#[derive(Clone, Copy, PartialEq, Default)]
struct Pen {
    row: usize,
    col: usize,
    style: TerminalStyle,
}

/// The same lines on a screen of the size `to`, and the cursors where they
/// were in them. `most` lines that left the screen are kept. The old screen
/// is written over to see what it is about to do: it is of no use after.
pub(super) fn rewrapped(
    old: &mut VtEmulator,
    from: TerminalSize,
    to: TerminalSize,
    most: usize,
) -> VtEmulator {
    let (cols, rows) = (usize::from(to.cols), usize::from(to.rows));
    let first = old.line_count().saturating_sub(usize::from(from.rows));
    let (all, ends) = cells(old);
    let modes = old.modes();
    let is_hidden = old.cursor().is_none();
    let pen = pen(old, from);
    old.feed(b"\x1b8");
    let place = old.cursor_position();
    let saved = Some(Pen {
        row: usize::from(place.row),
        col: usize::from(place.col),
        style: style(old, from),
    });
    let saved = saved.filter(|saved| *saved != Pen::default());

    let row = |at: usize| &all[at.checked_sub(1).map_or(0, |before| ends[before])..ends[at]];
    let goes_on = |at: usize| goes_on(row(at), row(at + 1), usize::from(from.cols));
    let cursor_at = first + pen.row;
    // From here on every row stays one. What left the screen is out of the
    // shell's reach.
    let mut own = cursor_at;
    while own > first && goes_on(own - 1) {
        own -= 1;
    }
    let said = (0..ends.len()).rev().find(|&at| !row(at).is_empty());
    let last = said.unwrap_or(0).max(cursor_at);

    let mut written = String::with_capacity(all.len() + 2 * ends.len());
    let mut count = 0;
    let (mut now, mut saved_now) = (Place::default(), None);
    let mut shown_from = None;
    let mut at = 0;
    while at <= last {
        if at >= first {
            shown_from.get_or_insert(count);
        }
        // With the rows that go on from it.
        let begins = at;
        while at + 1 < own && goes_on(at) {
            at += 1;
        }
        let start = begins.checked_sub(1).map_or(0, |before| ends[before]);
        let along = |of: Pen| {
            let is_here = (begins..=at).contains(&(first + of.row));
            is_here.then(|| {
                let before = first + of.row;
                let before = before.checked_sub(1).map_or(0, |before| ends[before]);
                width(&all[start..before.max(start)]) + of.col
            })
        };
        if count > 0 {
            written.push_str("\r\n");
        }
        let line = &all[start..ends[at]];
        let wanted = [along(pen), saved.and_then(along)];
        let (taken, [cursor, kept]) = write_line(&mut written, line, cols, wanted);
        let placed = |(row, col)| (count + row, col);
        if let Some(place) = cursor {
            now = placed(place);
        }
        saved_now = saved_now.or(kept.map(placed));
        count += taken;
        at += 1;
    }
    // What was cleared stays out of sight: a screen with room at its bottom
    // begins with the line it began with.
    if at < first + usize::from(from.rows) {
        let under = rows.saturating_sub(count - shown_from.unwrap_or(count));
        if count + under > rows {
            written.push_str(&"\r\n".repeat(under));
            count += under;
        }
    }

    let left = count.saturating_sub(rows);
    let on_screen = |row: usize| row.saturating_sub(left);
    if let Some(saved) = saved {
        let (row, col) = saved_now.map_or((saved.row.min(rows - 1), saved.col), |(row, col)| {
            (on_screen(row), col)
        });
        go(&mut written, (row, col.min(cols - 1)));
        write_style(&mut written, saved.style);
        written.push_str("\x1b7");
    }
    for (set, mode) in [
        (modes.application_cursor, "\x1b[?1h"),
        (modes.bracketed_paste, "\x1b[?2004h"),
        (is_hidden, "\x1b[?25l"),
    ] {
        if set {
            written.push_str(mode);
        }
    }
    let mut new = VtEmulator::new(to, most);
    new.feed(written.as_bytes());
    let mut end = String::new();
    let place = (on_screen(now.0), now.1);
    if place.1 < cols {
        go(&mut end, place);
    } else {
        // Only what fills the row brings one past its end.
        let line: Vec<_> = of_line(&new.line(new.line_count() - rows + place.0)).collect();
        let fills = line.last().filter(|_| width(&line) == cols);
        let blank = Cell {
            character: ' ',
            style: TerminalStyle::default(),
            width: 1,
        };
        let filling = fills.copied().unwrap_or(blank);
        go(&mut end, (place.0, cols - filling.width()));
        write_style(&mut end, filling.style);
        end.push(filling.character);
    }
    write_style(&mut end, pen.style);
    new.feed(end.as_bytes());
    new
}

fn go(to: &mut String, (row, col): Place) {
    let _ = write!(to, "\x1b[{};{}H", row + 1, col + 1);
}

/// The pen of the emulator, whose screen is of this size. It tells neither
/// the color nor whether a row is full, but shows both as it writes.
fn pen(of: &mut VtEmulator, size: TerminalSize) -> Pen {
    let cursor = of.cursor_position();
    let (row, mut col) = (usize::from(cursor.row), usize::from(cursor.col));
    if cursor.col + 1 == size.cols && size.cols > 1 {
        of.feed(b"x");
        if of.cursor_position().col != cursor.col {
            col += 1;
        }
    }
    let style = style(of, size);
    Pen { row, col, style }
}

/// What is written now looks so.
fn style(of: &mut VtEmulator, size: TerminalSize) -> TerminalStyle {
    let cursor = of.cursor_position();
    // It is to stay in the row.
    of.feed(b"\x1b[?7lx");
    let first = of.line_count() - usize::from(size.rows);
    let line = of.line(first + usize::from(cursor.row));
    let mut from = 0;
    let mut cells = of_line(&line).map(|cell| {
        from += cell.width();
        (from, cell.style)
    });
    let here = cells.find(|&(to, _)| to > usize::from(cursor.col));
    here.map(|(_, style)| style).unwrap_or_default()
}

/// The cells of all lines, one after another, and where each line ends.
fn cells(of: &VtEmulator) -> (Vec<Cell>, Vec<usize>) {
    let count = of.line_count();
    let (mut all, mut ends) = (Vec::new(), Vec::with_capacity(count));
    for at in 0..count {
        all.extend(of_line(&of.line(at)));
        ends.push(all.len());
    }
    (all, ends)
}

fn of_line(line: &TerminalLine) -> impl Iterator<Item = Cell> {
    line.runs.iter().flat_map(|run| {
        run.text.chars().map(|character| Cell {
            character,
            style: run.style,
            width: character.width().unwrap_or(0) as u8,
        })
    })
}

fn width(cells: &[Cell]) -> usize {
    cells.iter().map(Cell::width).sum()
}

/// Whether the row was wrapped into the `next` one on a screen `cols` wide.
fn goes_on(row: &[Cell], next: &[Cell], cols: usize) -> bool {
    let (Some(end), Some(begin)) = (row.last(), next.first()) else {
        return false;
    };
    let width = width(row);
    let is_full = width == cols || (width + 1 == cols && begin.width == 2);
    let is_rule = || {
        let mut end_of_it = row.iter().rev().take(RULE);
        row.len() >= RULE && end_of_it.all(|cell| cell.character == end.character)
    };
    // The frame of something, which was drawn to fit.
    let is_frame = matches!(end.character, '|' | '\u{2500}'..='\u{259f}');
    let is_text = end.character != ' ' || end.is_kept_space();
    is_full && is_text && !is_frame && !is_rule()
}

/// Writes the cells of a line, for a screen `cols` wide. Tells how many rows
/// it takes, and in which one and where those cells are that were so many
/// `along`.
fn write_line(
    to: &mut String,
    cells: &[Cell],
    cols: usize,
    along: [Option<usize>; 2],
) -> (usize, [Option<Place>; 2]) {
    let (mut row, mut col, mut done) = (0, 0, 0);
    let mut found = [None; 2];
    let mut style = TerminalStyle::default();
    for (number, cell) in cells.iter().enumerate() {
        if col + cell.width() > cols {
            (row, col) = (row + 1, 0);
        }
        for (found, along) in found.iter_mut().zip(along) {
            if found.is_none() && along.is_some_and(|along| along < done + cell.width()) {
                *found = Some((row, col));
            }
        }
        let mut wanted = cell.style;
        if cell.character == ' ' && col + 1 == cols && number + 1 < cells.len() {
            wanted.dim = true;
        }
        if wanted != style {
            write_style(to, wanted);
            style = wanted;
        }
        to.push(cell.character);
        col += cell.width();
        done += cell.width();
    }
    if style != TerminalStyle::default() {
        to.push_str("\x1b[0m");
    }
    // Past its end, where one types.
    for (found, along) in found.iter_mut().zip(along) {
        let past = along.map(|along| match along.saturating_sub(done) {
            0 => (row, col),
            more => (row, (col + more).min(cols - 1)),
        });
        *found = found.or(past);
    }
    (row + 1, found)
}

fn write_style(to: &mut String, of: TerminalStyle) {
    to.push_str("\x1b[0");
    for (is, code) in [
        (of.bold, 1),
        (of.dim, 2),
        (of.italic, 3),
        (of.underline, 4),
        (of.inverse, 7),
        (of.hidden, 8),
        (of.strikethrough, 9),
    ] {
        if is {
            let _ = write!(to, ";{code}");
        }
    }
    for (color, code) in [(of.fg, 38), (of.bg, 48)] {
        let _ = match color {
            Some(TerminalColor::Indexed(number)) => write!(to, ";{code};5;{number}"),
            Some(TerminalColor::Rgb(r, g, b)) => write!(to, ";{code};2;{r};{g};{b}"),
            None => Ok(()),
        };
    }
    to.push('m');
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOST: usize = 100;

    fn screen(cols: u16, rows: u16, written: &str) -> (VtEmulator, TerminalSize) {
        let size = TerminalSize::new(cols, rows);
        let mut emulator = VtEmulator::new(size, MOST);
        emulator.feed(written.as_bytes());
        (emulator, size)
    }

    fn to(
        (old, from): &mut (VtEmulator, TerminalSize),
        cols: u16,
        rows: u16,
    ) -> (VtEmulator, TerminalSize) {
        let size = TerminalSize::new(cols, rows);
        (rewrapped(old, *from, size, MOST), size)
    }

    fn lines((of, _): &(VtEmulator, TerminalSize)) -> Vec<String> {
        (0..of.line_count())
            .map(|at| of.line(at).text().trim_end().to_owned())
            .collect()
    }

    fn cursor((of, _): &(VtEmulator, TerminalSize)) -> (u16, u16) {
        let at = of.cursor_position();
        (at.col, at.row)
    }

    #[test]
    fn a_line_is_whole_again_as_there_is_room() {
        let mut wide = screen(
            24,
            4,
            "one two three four five\r\n\x1b[31mred\x1b[0m\r\n$ ls",
        );
        let mut narrow = to(&mut wide, 8, 4);
        let wrapped = ["one two", "three fo", "ur five", "red", "$ ls"];
        assert_eq!(lines(&narrow), wrapped);
        assert_eq!(cursor(&narrow), (4, 3));
        let again = to(&mut narrow, 24, 4);
        assert_eq!(
            lines(&again),
            ["one two three four five", "red", "$ ls", ""]
        );
        assert_eq!(cursor(&again), (4, 2));
        let red = &again.0.line(1).runs[0];
        assert_eq!(red.style.fg, Some(TerminalColor::Indexed(1)));
        // What was typed goes on where it was.
        let mut typed = again;
        typed.0.feed(b" -l");
        assert_eq!(lines(&typed)[2], "$ ls -l");
    }

    #[test]
    fn a_wide_character_is_never_parted() {
        for cols in [2, 3, 4, 5] {
            let mut wide = screen(8, 3, "a\u{4f60}\u{597d}\u{4f60}\u{597d}");
            let narrow = to(&mut wide, cols, 6);
            assert_eq!(
                lines(&narrow).concat(),
                "a\u{4f60}\u{597d}\u{4f60}\u{597d}",
                "{cols}"
            );
        }
    }

    #[test]
    fn a_rule_and_a_frame_end_where_they_did() {
        let mut narrow = screen(6, 5, "======\r\ntext\r\n|a  b|\r\n|c  d|");
        let wide = to(&mut narrow, 12, 5);
        assert_eq!(lines(&wide), ["======", "text", "|a  b|", "|c  d|", ""]);
    }

    #[test]
    fn what_was_cleared_stays_out_of_sight() {
        for (cols, rows) in [(5, 3), (20, 3), (20, 6)] {
            let mut old = screen(10, 3, "a\r\nb\r\nc\r\nd\r\n\x1b[H\x1b[2J$ ");
            let new = to(&mut old, cols, rows);
            assert_eq!(cursor(&new), (2, 0), "{cols} {rows}");
        }
    }

    #[test]
    fn the_line_of_the_cursor_stays_as_it_is() {
        // A prompt of two rows, the first of which fills the screen.
        let mut old = screen(10, 4, "0123456789abc\r\nmain is ok\r\n$ ls");
        let new = to(&mut old, 20, 4);
        assert_eq!(lines(&new), ["0123456789abc", "main is ok", "$ ls", ""]);
        assert_eq!(cursor(&new), (4, 2));

        // What of it left the screen is whole again all the same.
        let said = "0123456789".repeat(6);
        let new = to(&mut screen(10, 3, &said), 40, 3);
        let ten = "0123456789";
        assert_eq!(lines(&new), [&ten.repeat(3), ten, ten, ten]);
    }

    #[test]
    fn wide_characters_are_whole_again() {
        let said = "\u{4e2d}".repeat(12);
        let mut wide = screen(40, 4, &format!("{said}\r\n$ "));
        let mut narrow = to(&mut wide, 5, 8);
        assert_eq!(lines(&narrow).len(), 8);
        assert_eq!(lines(&to(&mut narrow, 40, 4))[0], said);
    }

    #[test]
    fn what_is_written_next_is_as_it_would_have_been() {
        // In its color, and past the end of a row that is full now.
        for (cols, row, col) in [(5, 1, 3), (8, 0, 11), (12, 0, 8)] {
            let mut old = screen(10, 4, "\x1b[4;31mabcdefgh");
            let mut new = to(&mut old, cols, 4);
            new.0.feed(b"XYZ");
            let all = lines(&new).concat();
            assert_eq!(all, "abcdefghXYZ", "{cols}");
            let line = new.0.line(row);
            let style = line.runs.last().unwrap().style;
            assert!(style.underline && style.fg == Some(TerminalColor::Indexed(1)));
            assert_eq!(line.runs.len(), 1, "{cols} {col}");
        }
        // From a full row to a wider one, too.
        let mut new = to(&mut screen(8, 4, "abcdefgh"), 12, 4);
        new.0.feed(b"XY");
        assert_eq!(lines(&new)[0], "abcdefghXY");
    }

    #[test]
    fn a_kept_cursor_is_with_its_text() {
        let mut old = screen(10, 4, "abcdefgh\r\nij\x1b[32m\x1b7\x1b[0m\r\nkl");
        let mut new = to(&mut old, 4, 6);
        new.0.feed(b"+\x1b8-");
        assert_eq!(lines(&new)[..4], ["abcd", "efgh", "ij-", "kl+"]);
        let style = new.0.line(2).runs[1].style;
        assert_eq!(style.fg, Some(TerminalColor::Indexed(2)));
    }
}
