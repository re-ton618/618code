//! A slider: a line filled in the accent as far as its value goes, as
//! 618player's volume is.

use nsh_base::{SliderElement, SliderValue, slider, theme};
use nsh_core::prelude::*;

/// What can be pressed, the line in it, and the mark at its value.
const HIT_HEIGHT: f32 = 16.0;
const TRACK_HEIGHT: f32 = 3.0;
const THUMB_WIDTH: f32 = 2.0;
const THUMB_HEIGHT: f32 = 11.0;

/// One of whole percents, as wide as its row leaves it.
pub(crate) fn percent_slider(
    label: &'static str,
    percent: Memo<u8>,
    choose: impl Fn(u8) + 'static,
) -> SliderElement {
    slider()
        .min(0.0)
        .max(100.0)
        .step(1.0)
        .value(move || Some(SliderValue::Single(f64::from(percent.get()))))
        .on_change(move |value: &SliderValue| {
            if let SliderValue::Single(value) = value {
                choose(value.round().clamp(0.0, 100.0) as u8);
            }
        })
        .accessibility_label(label)
        .flex_1()
        .min_w(px(0.0))
        .track_style(|s| s.h(px(HIT_HEIGHT)).justify_center())
        .indicator_style(|s| s.h(px(TRACK_HEIGHT)).bg(move || theme().border))
        .range_style(|s| s.bg(move || theme().primary))
        .thumb_class("bg-primary hover:bg-foreground active:bg-foreground")
        .thumb_style(|s| s.w(px(THUMB_WIDTH)).h(px(THUMB_HEIGHT)))
}
