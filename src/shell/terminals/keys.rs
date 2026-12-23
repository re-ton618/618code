//! The keys a program can get that NSH's terminal does not send. Those that
//! have no bytes for a program are bound to nothing: the hidden field that has
//! the keyboard would act on them, and GTK opens a picker of its own for one
//! and its inspector for another.

use nsh_core::keymap::{Key, Keystroke, Modifiers};

use crate::model::keybinds::{APPLE, OS};

/// The keys that write, but for the letters, and what they write with Shift,
/// as NSH names them: by a US keyboard.
const OTHERS: [(char, char); 22] = [
    (' ', ' '),
    ('`', '~'),
    ('1', '!'),
    ('2', '@'),
    ('3', '#'),
    ('4', '$'),
    ('5', '%'),
    ('6', '^'),
    ('7', '&'),
    ('8', '*'),
    ('9', '('),
    ('0', ')'),
    ('-', '_'),
    ('=', '+'),
    ('[', '{'),
    (']', '}'),
    ('\\', '|'),
    (';', ':'),
    ('\'', '"'),
    (',', '<'),
    ('.', '>'),
    ('/', '?'),
];
/// The ones NSH sends with Ctrl.
const SENT: [char; 3] = ['[', ']', '\\'];
/// What F5 and those after it are in a sequence; the first four are letters.
const FUNCTIONS: [u8; 8] = [15, 17, 18, 19, 20, 21, 23, 24];

/// Each key with what it sends, as xterm sends it.
pub(super) fn keys() -> Vec<(Keystroke, String)> {
    let mut all = Vec::new();
    let mut add = |[ctrl, alt, shift]: [bool; 3], key, sends: String| {
        let modifiers = Modifiers {
            ctrl,
            alt,
            shift,
            ..Modifiers::default()
        };
        let keystroke = Keystroke { modifiers, key };
        // Those the system keeps cannot be bound.
        if keystroke.reserved(OS).is_none() {
            all.push((keystroke, sends));
        }
    };
    const CTRL: [bool; 3] = [true, false, false];
    const CTRL_SHIFT: [bool; 3] = [true, false, true];
    const ALT: [bool; 3] = [false, true, false];
    const ALT_SHIFT: [bool; 3] = [false, true, true];

    for letter in 'a'..='z' {
        let code = char::from(letter as u8 & 0x1f);
        add(CTRL_SHIFT, Key::Char(letter), code.to_string());
        // Windows tells AltGr as both, which writes characters there.
        if !cfg!(windows) {
            add(
                [true, true, false],
                Key::Char(letter),
                format!("\x1b{code}"),
            );
        }
        // Option writes characters on a Mac.
        if !APPLE {
            let upper = letter.to_ascii_uppercase();
            add(ALT_SHIFT, Key::Char(letter), format!("\x1b{upper}"));
        }
    }
    for (plain, shifted) in OTHERS {
        let key = Key::Char(plain);
        let code = |of| code(of).map(String::from).unwrap_or_default();
        if !SENT.contains(&plain) {
            add(CTRL, key, code(plain));
        }
        add(CTRL_SHIFT, key, code(shifted));
        if !APPLE {
            add(ALT, key, format!("\x1b{plain}"));
            add(ALT_SHIFT, key, format!("\x1b{shifted}"));
        }
    }
    let shift = [false, false, true];
    for held in [shift, CTRL, CTRL_SHIFT] {
        add(held, Key::Enter, "\r".into());
    }
    add(ALT, Key::Enter, "\x1b\r".into());
    add(shift, Key::Backspace, "\x7f".into());
    add(CTRL, Key::Backspace, "\x08".into());
    add([false; 3], Key::Insert, "\x1b[2~".into());
    for (held, number) in [(shift, 2), (ALT, 3), (CTRL, 5), (CTRL_SHIFT, 6)] {
        for (at, letter) in (1..).zip(['P', 'Q', 'R', 'S']) {
            add(held, Key::F(at), format!("\x1b[1;{number}{letter}"));
        }
        for (at, code) in (5..).zip(FUNCTIONS) {
            add(held, Key::F(at), format!("\x1b[{code};{number}~"));
        }
    }
    all
}

/// What Ctrl makes of a character that is no letter, where it makes anything.
fn code(of: char) -> Option<char> {
    Some(match of {
        ' ' | '2' | '@' => '\0',
        '3' => '\x1b',
        '4' => '\x1c',
        '5' => '\x1d',
        '6' | '^' => '\x1e',
        '7' | '/' | '_' => '\x1f',
        '8' | '?' => '\x7f',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_key_is_there_twice_and_all_can_be_bound() {
        let all = keys();
        for (at, (keystroke, _)) in all.iter().enumerate() {
            let written = Keystroke::parse_with(&keystroke.to_string(), APPLE);
            assert_eq!(written.unwrap(), *keystroke);
            assert!(!all[..at].iter().any(|(other, _)| other == keystroke));
        }
    }
}
