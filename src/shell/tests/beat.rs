//! What the host is asked to draw while threads work, on an animation graph
//! of the test's own that its clock moves frame by frame.

use std::collections::HashMap;
use std::sync::mpsc;

use nsh_core::MountBatch;
use nsh_core::animation::{AnimValues, Animator};
use nsh_core::platform::Environment;
use nsh_engine::Engine;

use super::*;
use crate::shell::beat::STEPS;

/// The frames a second of a fast screen; how long a beat is, and a night, in
/// seconds.
const RATE: f64 = 144.0;
const BEAT: f64 = 1.8;
const NIGHT: f64 = 9.0 * 3_600.0;

struct Host {
    engine: Engine,
    environment: Environment,
    batches: Box<dyn Iterator<Item = MountBatch>>,
    graph: Animator,
    shown: HashMap<u32, AnimValues>,
    /// How often a view was moved, and not only seen through more or less.
    moved: usize,
    now: f64,
}

impl Host {
    fn start(empty: bool) -> Self {
        let config = config(MemoryStorage::new(None), Arc::default(), empty, None);
        let environment = Environment {
            window: config.viewport,
            ..config.environment
        };
        let (engine, batches) = nsh_testing::start(config).unwrap();
        let mut host = Self {
            engine,
            environment,
            batches: Box::new(std::iter::from_fn(move || batches.try_recv().ok())),
            graph: Animator::default(),
            shown: HashMap::new(),
            moved: 0,
            now: 0.0,
        };
        host.hear();
        host
    }

    /// Takes in all that the app has to say by now.
    fn hear(&mut self) {
        let (done, told) = mpsc::channel();
        let control = self.engine.control();
        control.advance_clock(Duration::from_secs(1), move || done.send(()).unwrap());
        told.recv().unwrap();
        for item in self.batches.by_ref().flat_map(|batch| batch.items) {
            self.graph.apply(&item);
        }
        self.frame(0.0);
    }

    /// A frame that long after the last: how many views it changes.
    fn frame(&mut self, after: f64) -> usize {
        self.now += after;
        self.graph.tick_frame(self.now);
        let (shown, moved, mut changed) = (&mut self.shown, &mut self.moved, 0);
        self.graph.write_dirty(Some, |view, values, _| {
            let was = shown.insert(view, values).unwrap_or_default();
            changed += usize::from(was != values);
            *moved += usize::from(was.transform != values.transform);
        });
        changed
    }

    /// In how many frames of one beat something changes.
    fn drawn(&mut self) -> usize {
        let frames = (BEAT * RATE) as usize;
        (0..frames).filter(|_| self.frame(1.0 / RATE) > 0).count()
    }

    /// How many views are drawn from the graph.
    fn bound(&self) -> usize {
        let bound = |values: &&AnimValues| **values != AnimValues::default();
        self.shown.values().filter(bound).count()
    }
}

#[test]
fn all_that_goes_on_changes_in_the_same_few_frames() {
    let mut host = Host::start(false);
    assert!(host.bound() > 3, "the light and the marks");
    host.moved = 0;
    assert!(host.drawn().abs_diff(STEPS) <= 1);
    assert_eq!(host.moved, 0, "each would have the window laid out again");
}

#[test]
fn it_goes_on_at_once_after_a_night_out_of_sight() {
    let mut host = Host::start(false);
    host.drawn();
    host.frame(NIGHT);
    assert!(host.drawn().abs_diff(STEPS) <= 1);
}

#[test]
fn with_less_motion_the_marks_stand_still() {
    let mut host = Host::start(false);
    let all = host.bound();
    let calm = Environment {
        reduce_motion: true,
        ..host.environment
    };
    host.engine.control().set_environment(calm);
    host.hear();
    let light = host.bound();
    assert!(light < all, "{light} of {all}");
}

#[test]
fn nothing_is_drawn_while_nothing_works() {
    let host = Host::start(true);
    assert!(host.graph.animating() && !host.graph.wants_frames(|_| true));
}
