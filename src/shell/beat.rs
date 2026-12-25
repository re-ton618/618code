//! What goes on is drawn from here: the marks of all that works and the
//! light of a thread's line change with one value of the whole app, which
//! never ends and moves in steps. So they change in the same few frames of a
//! second, and only by their opacity: what moves is laid out again, and then
//! the engine passes over all that is mounted.

use nsh_core::prelude::*;

/// How long a light takes from one end to the other, and a mark to fade and
/// to come back.
const BEAT_MS: f32 = 1_800.0;
/// In how many steps: some 14 a second. Each is a frame of the window, which
/// costs the same however little changes in it. At every frame of a screen of
/// 144 Hz a silent thread took a seventh of a core; this takes a tenth of that.
pub(super) const STEPS: usize = 25;
/// How many beats are one run of the value: an hour of them. In sight again it
/// makes up for the runs it missed, 64 a frame: were each a beat, the light
/// would stand still for seconds after a night.
const BEATS: f32 = 2_000.0;

/// A mark at its faintest.
const FAINT: f32 = 0.5;

/// The step the beat is at, from 0 up to [`STEPS`].
#[derive(Clone, Copy)]
pub(crate) struct Beat(AnimatedNode);

impl Beat {
    /// Made once, by the root: it is to outlive every window. While nothing
    /// in sight is drawn from it the host asks for no frame.
    pub(crate) fn begin() -> Self {
        let steps = STEPS as f32 * BEATS;
        let step = animated_value(0.0);
        step.keyframes(
            [Keyframe::new(0.0), Keyframe::new(steps)],
            KeyframeTiming::new(BEAT_MS * BEATS)
                .easing(Easing::Steps(steps as u32, StepPosition::JumpEnd))
                .infinite(),
        );
        Self(step.modulo(STEPS as f32))
    }

    /// The opacity of a mark.
    pub(super) fn mark(self) -> AnimatedNode {
        let whole = STEPS as f32;
        self.0.interpolate_with(
            &[0.0, whole / 2.0, whole],
            AnimationOutput::Numbers(vec![1.0, FAINT, 1.0]),
            Interpolation {
                easing: Easing::EaseInOut,
                ..Interpolation::default()
            },
        )
    }

    /// What is `values[n]` in step `n`.
    pub(super) fn through(self, values: &[f32; STEPS]) -> AnimatedNode {
        let steps: Vec<f32> = (0..=STEPS).map(|step| step as f32).collect();
        let around: Vec<f32> = values.iter().chain(&values[..1]).copied().collect();
        self.0.interpolate(&steps, &around)
    }
}

/// The app's beat, in the body of any view.
pub(super) fn beat() -> Beat {
    use_context::<Beat>().expect("the root provides the beat")
}
