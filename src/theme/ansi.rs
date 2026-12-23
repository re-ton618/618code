//! The colors a program in a terminal names by number, made of the theme's
//! roles. A theme has no more than its text, three that mean something and
//! the accent: the two that are missing are turned from the accent. Each is
//! moved from the background until it can be read on it.

use nsh_base::{TerminalPalette, theme};
use nsh_core::prelude::*;

/// Where magenta and cyan are on the wheel of hues, from 0 to 1.
const MAGENTA: f32 = 5.0 / 6.0;
const CYAN: f32 = 0.5;
/// How much color those two have: the accent may be a gray, or glow.
const SATURATION: (f32, f32) = (0.35, 0.6);
/// How far a color is to be from the background, as contrast is measured
/// for text; a quiet one less.
const CONTRAST: f32 = 4.5;
const QUIET_CONTRAST: f32 = 3.0;
/// How far a bright color is on the way to the text's.
const BRIGHTER: f32 = 0.3;
/// How light black is on a light background, of the text's lightness: it is
/// written on the other colors too, which are dark there.
const INK: f32 = 0.3;
const STEP: f32 = 0.02;

/// The palette of the theme in use.
pub(crate) fn terminal_palette() -> TerminalPalette {
    let theme = theme();
    let mut palette = TerminalPalette::default();
    palette.foreground = Some(color(theme.foreground));
    palette.background = Some(color(theme.background));
    palette.ansi = Some(
        colors(Roles {
            background: color(theme.background),
            foreground: color(theme.foreground),
            muted: color(theme.muted_foreground),
            faint: color(super::text_faint()),
            line: color(theme.border),
            red: color(theme.destructive),
            green: color(super::success()),
            yellow: color(super::warning()),
            blue: color(theme.primary),
        })
        .into(),
    );
    palette
}

/// What it is made of.
#[derive(Clone, Copy)]
struct Roles {
    background: Hsla,
    foreground: Hsla,
    muted: Hsla,
    faint: Hsla,
    line: Hsla,
    red: Hsla,
    green: Hsla,
    yellow: Hsla,
    blue: Hsla,
}

/// Black, red, green, yellow, blue, magenta, cyan and white, then the bright
/// ones. On a light background black is the text and white a gray, as
/// programs write with either and mean to be read.
fn colors(roles: Roles) -> [Hsla; 16] {
    let on = roles.background;
    let is_light = on.l > 0.5;
    let turned = |hue| Hsla {
        h: hue,
        s: roles.blue.s.clamp(SATURATION.0, SATURATION.1),
        ..roles.blue
    };
    let hues = [
        roles.red,
        roles.green,
        roles.yellow,
        roles.blue,
        turned(MAGENTA),
        turned(CYAN),
    ]
    .map(|of| readable(of, on, CONTRAST));
    let quiet = readable(roles.faint, on, QUIET_CONTRAST);
    let (black, white, bright_white) = if is_light {
        let black = Hsla {
            l: roles.foreground.l * INK,
            ..roles.foreground
        };
        (black, roles.muted, quiet)
    } else {
        (roles.line, roles.foreground, roles.foreground)
    };
    let mut all = [black; 16];
    all[1..7].copy_from_slice(&hues);
    all[7] = white;
    all[8] = quiet;
    for (bright, hue) in all[9..15].iter_mut().zip(hues) {
        let brighter = hue.blend(roles.foreground.opacity(BRIGHTER));
        *bright = readable(brighter, on, CONTRAST);
    }
    all[15] = bright_white;
    all
}

/// The color, as much lighter or darker as it takes to be told from the
/// background.
fn readable(mut of: Hsla, on: Hsla, contrast: f32) -> Hsla {
    let step = if on.l > 0.5 { -STEP } else { STEP };
    while contrast_of(of, on) < contrast && (STEP..=1.0 - STEP).contains(&of.l) {
        of.l += step;
    }
    of
}

/// How far two colors are from each other, from 1 to 21 (WCAG 2).
fn contrast_of(one: Hsla, other: Hsla) -> f32 {
    let light = |of: Hsla| {
        let of: Rgba = of.into();
        let part = |part: f32| {
            if part <= 0.040_45 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(of.r) + 0.7152 * part(of.g) + 0.0722 * part(of.b)
    };
    let (one, other) = (light(one), light(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Id;

    #[test]
    fn what_a_program_writes_can_be_read_in_every_theme() {
        for id in Id::ALL {
            let theme = nsh_base::Theme::from_json(id.json()).unwrap();
            let color = |of: AdaptiveColor| if id.is_light() { of.light } else { of.dark };
            let named = |name: &str| color(theme.color(name).unwrap());
            let on = color(theme.background);
            let all = colors(Roles {
                background: on,
                foreground: color(theme.foreground),
                muted: color(theme.muted_foreground),
                faint: named("text-faint"),
                line: color(theme.border),
                red: color(theme.destructive),
                green: named("success"),
                yellow: named("warning"),
                blue: color(theme.primary),
            });
            let text = contrast_of(color(theme.foreground), on);
            for (number, of) in all.into_iter().enumerate() {
                // Black on a dark background is there to write on.
                if number == 0 && !id.is_light() {
                    continue;
                }
                let least = match number {
                    0 | 7 | 8 | 15 => QUIET_CONTRAST,
                    _ => CONTRAST.min(text),
                };
                let is = contrast_of(of, on);
                assert!(is >= least - 0.1, "{} {number}: {is}", id.slug());
            }
        }
    }
}
