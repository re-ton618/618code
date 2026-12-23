//! What the simulated agents say and do, by project: enough of each kind
//! that a turn put together from it ([`super::script`]) reads as work on
//! that project. None of it is real: no file is read, no command runs.

/// A project of the demo world, and what an agent finds in it.
pub(super) struct Kit {
    pub(super) name: &'static str,
    pub(super) folder: &'static str,
    pub(super) branches: &'static [&'static str],
    pub(super) thoughts: &'static [&'static str],
    pub(super) openings: &'static [&'static str],
    pub(super) searches: &'static [Search],
    pub(super) reads: &'static [Read],
    pub(super) edits: &'static [Edit],
    pub(super) commands: &'static [Run],
    pub(super) questions: &'static [Ask],
    /// The steps of a turn's plan.
    pub(super) plan: &'static [&'static str],
    /// What a turn that changed something ends with.
    pub(super) answers: &'static [&'static str],
    /// What a turn that was only asked something ends with.
    pub(super) explanations: &'static [&'static str],
    /// What the user says next, in the threads that go on for long.
    pub(super) follow_ups: &'static [&'static str],
}

pub(super) struct Search {
    pub(super) query: &'static str,
    pub(super) path: &'static str,
    pub(super) output: &'static str,
}

pub(super) struct Read {
    pub(super) path: &'static str,
    pub(super) from: u32,
    pub(super) output: &'static str,
}

pub(super) struct Edit {
    pub(super) path: &'static str,
    pub(super) from: u32,
    pub(super) patch: &'static str,
    pub(super) reason: &'static str,
}

pub(super) struct Run {
    pub(super) line: &'static str,
    pub(super) output: &'static str,
    pub(super) succeeds: bool,
    /// How long it takes, in milliseconds.
    pub(super) took: i64,
    pub(super) reason: &'static str,
}

pub(super) struct Ask {
    pub(super) text: &'static str,
    pub(super) choices: &'static [&'static str],
}

/// In the order the sidebar lists them.
pub(super) static KITS: [Kit; 4] = [HARBOR, PLAYER, LATTICE, FIELDNOTES];

/// The project in `folder`.
pub(super) fn of(folder: &str) -> &'static Kit {
    KITS.iter()
        .find(|kit| kit.folder == folder)
        .unwrap_or(&KITS[0])
}

const HARBOR: Kit = Kit {
    name: "harbor",
    folder: "~/Work/harbor",
    branches: &["main", "fix/login-redirect", "redis-sessions"],
    thoughts: &[
        "The redirect is lost between the form and the callback. The form posts `next` in the query, but the handler reads it from the body, so it falls back to `/`. I should check how the callback builds its URL before I touch either.\n\nIf `next` is taken from the query it has to be checked: an absolute URL there would be an open redirect.",
        "Two places write the session cookie. The one in the middleware runs last and wins, which explains why `maxAge` never sticks. The fix belongs in one helper that both of them call.",
        "The test fails about one run in twenty. It waits for a fixed 50 ms after the request, and the queue is flushed by a timer. Waiting for the flush itself would make it certain.",
        "The limiter counts by IP. Behind the proxy every request has the proxy's address, so one busy client blocks everyone. `X-Forwarded-For` is only trustworthy when the hop is ours.",
    ],
    openings: &[
        "I'll look at where the callback sends people first.",
        "Let me find where the session is written.",
        "I'll reproduce it before changing anything.",
    ],
    searches: &[
        Search {
            query: "redirectTo",
            path: "src/auth",
            output: "src/auth/callback.ts:18:  const redirectTo = req.body.next ?? '/';\nsrc/auth/callback.ts:41:  return res.redirect(redirectTo);\nsrc/auth/login.ts:27:  url.searchParams.set('next', redirectTo);\n",
        },
        Search {
            query: "setSessionCookie",
            path: "src",
            output: "src/auth/session.ts:9:export function setSessionCookie(res: Response, id: string) {\nsrc/middleware/session.ts:33:    res.cookie('sid', session.id);\n",
        },
    ],
    reads: &[
        Read {
            path: "src/auth/callback.ts",
            from: 12,
            output: "export async function callback(req: Request, res: Response) {\n  const user = await verify(req.body.token);\n  if (!user) {\n    return res.status(401).render('login', { error: 'expired' });\n  }\n\n  const redirectTo = req.body.next ?? '/';\n  const session = await sessions.create(user.id);\n  setSessionCookie(res, session.id);\n  return res.redirect(redirectTo);\n}\n",
        },
        Read {
            path: "src/middleware/session.ts",
            from: 21,
            output: "export function session(store: SessionStore): Handler {\n  return async (req, res, next) => {\n    const id = req.cookies.sid;\n    const session = id ? await store.get(id) : undefined;\n    if (session) {\n      req.user = session.user;\n      res.cookie('sid', session.id);\n    }\n    next();\n  };\n}\n",
        },
        Read {
            path: "test/checkout.test.ts",
            from: 48,
            output: "it('charges the card once', async () => {\n  await post('/checkout', cart);\n  await sleep(50);\n  expect(gateway.charges).toHaveLength(1);\n});\n",
        },
    ],
    edits: &[
        Edit {
            path: "src/auth/callback.ts",
            from: 16,
            patch: "   }\n \n-  const redirectTo = req.body.next ?? '/';\n+  const redirectTo = localPath(req.query.next) ?? '/';\n   const session = await sessions.create(user.id);\n   setSessionCookie(res, session.id);\n   return res.redirect(redirectTo);\n }\n+\n+/** `next` as a path of this site, so that a link cannot send anyone away. */\n+function localPath(next: unknown): string | undefined {\n+  if (typeof next !== 'string' || !next.startsWith('/')) return undefined;\n+  return next.startsWith('//') ? undefined : next;\n+}",
            reason: "Reads the redirect from the query and checks it.",
        },
        Edit {
            path: "src/middleware/session.ts",
            from: 25,
            patch: "     if (session) {\n       req.user = session.user;\n-      res.cookie('sid', session.id);\n+      setSessionCookie(res, session.id);\n     }\n     next();",
            reason: "Makes both places write the cookie the same way.",
        },
        Edit {
            path: "test/checkout.test.ts",
            from: 48,
            patch: " it('charges the card once', async () => {\n   await post('/checkout', cart);\n-  await sleep(50);\n+  await queue.drained();\n   expect(gateway.charges).toHaveLength(1);\n });",
            reason: "Makes the test wait for the queue, not for a fixed time.",
        },
    ],
    commands: &[
        Run {
            line: "pnpm test auth",
            output: "\n> harbor@4.2.0 test\n> vitest run auth\n\n \u{2713} test/auth/callback.test.ts (9 tests) 212ms\n \u{2713} test/auth/login.test.ts (6 tests) 148ms\n \u{2713} test/auth/session.test.ts (11 tests) 305ms\n\n Test Files  3 passed (3)\n      Tests  26 passed (26)\n   Duration  1.42s\n",
            succeeds: true,
            took: 4_200,
            reason: "Runs the login tests against the change.",
        },
        Run {
            line: "pnpm tsc --noEmit",
            output: "src/auth/callback.ts(18,34): error TS2345: Argument of type 'string | ParsedQs | (string | ParsedQs)[] | undefined' is not assignable to parameter of type 'string'.\n",
            succeeds: false,
            took: 5_600,
            reason: "Checks the types of the whole project.",
        },
        Run {
            line: "docker compose up -d redis",
            output: "[+] Running 2/2\n \u{2714} Network harbor_default    Created\n \u{2714} Container harbor-redis-1  Started\n",
            succeeds: true,
            took: 3_100,
            reason: "The session tests need a Redis to talk to.",
        },
    ],
    questions: &[Ask {
        text: "Should a client over its limit get an error at once, or wait up to a second?",
        choices: &["Error at once", "Wait up to a second"],
    }],
    plan: &[
        "Reproduce it with a test",
        "Read the return path from the query and check it",
        "Write the cookie in one place",
        "Run the login tests",
    ],
    answers: &[
        "The login now returns you to the page you came from.\n\n**What was wrong.** The form sends `next` in the query, and the callback read it from the body. It never found it and fell back to `/`.\n\n**What changed**\n\n- `callback` reads `next` from the query.\n- `localPath` only lets paths of this site through, so a crafted link cannot send anyone elsewhere.\n- The middleware writes the cookie with `setSessionCookie`, which keeps its `maxAge`.\n\n```ts\nfunction localPath(next: unknown): string | undefined {\n  if (typeof next !== 'string' || !next.startsWith('/')) return undefined;\n  return next.startsWith('//') ? undefined : next;\n}\n```\n\nThe 26 login tests pass. I have not touched the magic link flow, which builds its own URL.",
        "The test waited 50 ms and hoped the queue was done by then. It now waits for `queue.drained()`, which resolves when the last job has run.\n\nI ran it 200 times without a failure; before, about ten of 200 failed.",
        "Sessions are in one place now:\n\n| Where | Before | After |\n| --- | --- | --- |\n| Login | `setSessionCookie` | `setSessionCookie` |\n| Middleware | `res.cookie` without `maxAge` | `setSessionCookie` |\n| Logout | cleared `sid` only | clears `sid` and the record |\n\nA session that was open before this change keeps working and gets the right lifetime on its next request.",
        "Done. The limiter counts by the account when there is one, and by the client's address otherwise. It takes that address from `X-Forwarded-For` only when the request came through our own proxy.\n\n1. A client over its limit gets `429` with `Retry-After`.\n2. The counters live in Redis, so all instances share them.\n3. Health checks are not counted.",
    ],
    explanations: &[
        "The session goes through three steps:\n\n1. `callback` verifies the token and creates a record in the store.\n2. `setSessionCookie` sends its id to the browser, `httpOnly` and `sameSite=lax`.\n3. The middleware looks the id up on every request and puts the user on `req.user`.\n\nThe record is what counts. Deleting it signs the user out everywhere, whatever cookies are still around.",
    ],
    follow_ups: &[
        "Does this also hold for the magic link?",
        "Add a test for a link that points to another site.",
        "The middleware still sets the cookie on static files. Skip those.",
        "Rename localPath to something clearer.",
        "Run the whole suite once more, please.",
        "Now do the same for the logout page.",
        "CI is red on Node 20. Can you see why?",
    ],
};

const PLAYER: Kit = Kit {
    name: "618player",
    folder: "~/Work/618player",
    branches: &["main", "gapless-opus", "cover-cache"],
    thoughts: &[
        "The cover blinks because the row is drawn before the thumbnail is there. The cache is keyed by the path, and the path changes when the album is rescanned, so every scan throws all of them away.\n\nA key made of the file's size and its time would survive that.",
        "Opus files say in their header how many samples to skip at the start. We skip none, which is the click between tracks. The end has the same problem: the last page's granule position says where the music stops.",
        "The queue holds ids, and a removed track leaves one that points to nothing. The view asks for it on every frame and gets a default title. It is better to drop the id when the track goes.",
        "The spectrum is worked out on the audio thread, and that is why it stutters with small buffers. Handing the samples over a ring buffer keeps the callback free of anything that waits.",
    ],
    openings: &[
        "I'll follow the cover from the scan to the row.",
        "Let me see what the decoder does with the pre-skip.",
        "I'll check the cache's key first.",
    ],
    searches: &[
        Search {
            query: "pre_skip",
            path: "src/audio",
            output: "src/audio/decoder.rs:212:    // The header's pre_skip is not honored yet.\n",
        },
        Search {
            query: "Thumbnails::new",
            path: "src",
            output: "src/app/store.rs:171:            thumbnails: Thumbnails::new(Limits::ROWS),\nsrc/app/store.rs:172:            album_covers: Thumbnails::new(Limits::TILES),\n",
        },
    ],
    reads: &[
        Read {
            path: "src/audio/decoder.rs",
            from: 204,
            output: "fn open(path: &Path) -> Result<Decoder> {\n    let source = File::open(path)?;\n    let mut format = probe(source)?;\n    let track = format.default_track().ok_or(Error::NoTrack)?;\n    // The header's pre_skip is not honored yet.\n    let decoder = codecs().make(&track.codec_params)?;\n    Ok(Decoder { format, decoder, position: 0 })\n}\n",
        },
        Read {
            path: "src/app/thumbnails.rs",
            from: 88,
            output: "    fn key(source: &Source) -> Key {\n        Key(source.path.clone())\n    }\n\n    pub(super) fn cover(&self, source: Memo<Option<Source>>) -> Memo<Option<ImageSrc>> {\n        let pictures = self.pictures;\n        computed(move || source.get().and_then(|source| pictures.get(&Self::key(&source))))\n    }\n",
        },
        Read {
            path: "src/app/queue.rs",
            from: 301,
            output: "    /// The tracks after the current one, in play order.\n    pub(super) fn upcoming(&self) -> &[Entry] {\n        let from = self.current.map_or(0, |at| at + 1);\n        self.order.get(from..).unwrap_or_default()\n    }\n",
        },
    ],
    edits: &[
        Edit {
            path: "src/app/thumbnails.rs",
            from: 88,
            patch: "     fn key(source: &Source) -> Key {\n-        Key(source.path.clone())\n+        Key { size: source.size, modified: source.modified, hash: source.hash }\n     }\n ",
            reason: "Uses a cache key that stays the same after a scan.",
        },
        Edit {
            path: "src/audio/decoder.rs",
            from: 207,
            patch: "     let track = format.default_track().ok_or(Error::NoTrack)?;\n-    // The header's pre_skip is not honored yet.\n+    // Opus begins with samples that only warm the decoder up.\n+    let skip = opus_pre_skip(&track.codec_params).unwrap_or(0);\n     let decoder = codecs().make(&track.codec_params)?;\n-    Ok(Decoder { format, decoder, position: 0 })\n+    Ok(Decoder { format, decoder, skip, position: 0 })\n }",
            reason: "Skips the extra samples that cause the click between tracks.",
        },
        Edit {
            path: "src/app/queue.rs",
            from: 318,
            patch: "+    /// Removes the tracks that left the library.\n+    pub(super) fn forget(&mut self, gone: &HashSet<i64>) {\n+        let playing = self.current.and_then(|at| self.order.get(at)).map(|e| e.key);\n+        self.order.retain(|entry| !gone.contains(&entry.track));\n+        self.current = playing.and_then(|key| self.order.iter().position(|e| e.key == key));\n+    }\n+",
            reason: "Removes deleted tracks from the queue.",
        },
    ],
    commands: &[
        Run {
            line: "cargo test audio::decoder",
            output: "   Compiling player618 v0.1.17\n    Finished `test` profile [optimized + debuginfo] target(s) in 11.62s\n     Running unittests src/lib.rs\n\nrunning 14 tests\n..............\ntest result: ok. 14 passed; 0 failed; 0 ignored; 0 measured; 902 filtered out; finished in 0.38s\n",
            succeeds: true,
            took: 9_400,
            reason: "Checks the decoder against the sample files.",
        },
        Run {
            line: "cargo clippy --all-targets -- -D warnings",
            output: "    Checking player618 v0.1.17\nerror: this `if` statement can be collapsed\n   --> src/app/thumbnails.rs:132:9\n    |\n132 | /         if let Some(picture) = self.pictures.get(&key) {\n133 | |             if picture.ready() {\n    | |________________________________^\n    = note: `-D clippy::collapsible-if` implied by `-D warnings`\n\nerror: could not compile `player618` (lib) due to 1 previous error\n",
            succeeds: false,
            took: 7_800,
            reason: "The project allows no warnings.",
        },
        Run {
            line: "cargo run --release -- --measure-gaps ~/Music/test",
            output: "0001 -> 0002  gap 0 samples\n0002 -> 0003  gap 0 samples\n0003 -> 0004  gap 0 samples\n",
            succeeds: true,
            took: 6_300,
            reason: "Measures the silence between two tracks.",
        },
    ],
    questions: &[Ask {
        text: "If a file is deleted while its track is playing, should the track play to its end or stop?",
        choices: &["Play to its end", "Stop at once"],
    }],
    plan: &[
        "Find out why the covers are read again",
        "Key the cache by the file, not by its path",
        "Keep the old cover until the new one is there",
        "Time a scan of the whole library",
    ],
    answers: &[
        "The covers no longer blink while the library is scanned.\n\nThe cache was keyed by the path of the file, and a scan rewrites the path. Every cover was thrown away and read again. It is now keyed by the file's **size, time and hash**, which a scan leaves as they are.\n\n```rust\nfn key(source: &Source) -> Key {\n    Key { size: source.size, modified: source.modified, hash: source.hash }\n}\n```\n\nA scan of 12,000 tracks reads 3 covers now, the ones that did change. It read 1,140 before.",
        "Opus tracks follow one another without the click.\n\n- The decoder skips the samples the header calls *pre-skip*.\n- It stops at the granule position of the last page, so the padding at the end is not heard either.\n- Seeking counts from the first real sample, so positions are right too.\n\nThe gap between all three test files is 0 samples. MP3 is as it was: its encoder delay is handled elsewhere.",
        "Tracks that are removed from the library now leave the queue too. The current one keeps playing, and its place in the queue is found by its key, not by its index.\n\nI added three tests:\n\n1. a track before the current one is removed;\n2. the current one is removed;\n3. all of them are removed at once.",
        "`clippy` found one thing in the file I changed, a nested `if let`. I collapsed it. Nothing else in the crate warns.",
    ],
    explanations: &[
        "The audio runs on three threads:\n\n- the **decoder** fills a ring buffer about 300 ms ahead;\n- the **callback** empties it and does nothing that could wait;\n- the **UI** sends commands over a channel and hears events back.\n\nThe equalizer sits in the callback, so that you hear a change at once and not 300 ms later. It is a chain of biquads, so it costs next to nothing.",
    ],
    follow_ups: &[
        "Does this hold for embedded covers too?",
        "What happens when the disk is slow?",
        "Fix the clippy warning as well.",
        "Can the old cover stay until the new one is read?",
        "Write that down in the module's comment, briefly.",
        "Try it with the folder that has no tags.",
    ],
};

const LATTICE: Kit = Kit {
    name: "lattice",
    folder: "~/Work/lattice",
    branches: &["main", "axis-ticks", "renderer-split"],
    thoughts: &[
        "The labels overlap because the step is chosen for the span of the data and not for the room on the screen. At 400 px there is room for five labels, and the code always asks for ten.\n\nSteps of 1, 2 and 5 times a power of ten are what people read easily.",
        "The crosshair rounds to the pixel first and to the candle second. With candles 3 px wide the first rounding can cross into the next one. Going from the pointer to the index in one step avoids it.",
        "The renderer owns the scales, the series and the canvas. If the scales move out, the series can be laid out in a test without a canvas at all.",
        "Panning redraws every candle on every move. Only the ones that come into view are new; the rest could be moved as one picture.",
    ],
    openings: &[
        "I'll look at how the ticks are chosen.",
        "Let me find where the pointer becomes an index.",
        "I'll start with what the renderer owns.",
    ],
    searches: &[
        Search {
            query: "fn ticks",
            path: "src",
            output: "src/axis/linear.rs:44:    pub fn ticks(&self, count: usize) -> Vec<f64> {\nsrc/axis/time.rs:71:    pub fn ticks(&self, count: usize) -> Vec<Timestamp> {\n",
        },
        Search {
            query: "nearest_candle",
            path: "src/chart",
            output: "src/chart/crosshair.rs:58:        let at = self.nearest_candle(x.round());\nsrc/chart/crosshair.rs:90:    fn nearest_candle(&self, x: f64) -> usize {\n",
        },
    ],
    reads: &[
        Read {
            path: "src/axis/linear.rs",
            from: 40,
            output: "impl LinearAxis {\n    /// About `count` values to label, evenly apart.\n    pub fn ticks(&self, count: usize) -> Vec<f64> {\n        let step = (self.max - self.min) / count as f64;\n        (0..=count).map(|i| self.min + step * i as f64).collect()\n    }\n}\n",
        },
        Read {
            path: "src/chart/crosshair.rs",
            from: 52,
            output: "    pub fn moved(&mut self, x: f64, y: f64) {\n        if !self.area.contains(x, y) {\n            self.shown = None;\n            return;\n        }\n        let at = self.nearest_candle(x.round());\n        self.shown = Some(Shown { at, y });\n    }\n",
        },
        Read {
            path: "src/render/mod.rs",
            from: 1,
            output: "//! Draws a chart onto a canvas.\n\npub struct Renderer {\n    canvas: Canvas,\n    x: TimeScale,\n    y: LinearScale,\n    series: Vec<Box<dyn Series>>,\n    dirty: bool,\n}\n",
        },
    ],
    edits: &[
        Edit {
            path: "src/axis/linear.rs",
            from: 41,
            patch: "-    /// About `count` values to label, evenly apart.\n-    pub fn ticks(&self, count: usize) -> Vec<f64> {\n-        let step = (self.max - self.min) / count as f64;\n-        (0..=count).map(|i| self.min + step * i as f64).collect()\n+    /// The round values to label where there is room for `count` of them.\n+    pub fn ticks(&self, count: usize) -> Vec<f64> {\n+        let step = round_step((self.max - self.min) / count.max(1) as f64);\n+        let first = (self.min / step).ceil() as i64;\n+        let last = (self.max / step).floor() as i64;\n+        (first..=last).map(|i| i as f64 * step).collect()\n     }",
            reason: "Puts the labels on round values.",
        },
        Edit {
            path: "src/chart/crosshair.rs",
            from: 57,
            patch: "         }\n-        let at = self.nearest_candle(x.round());\n+        let at = self.nearest_candle(x);\n         self.shown = Some(Shown { at, y });",
            reason: "Stops rounding twice, which picks the wrong candle.",
        },
        Edit {
            path: "src/render/mod.rs",
            from: 3,
            patch: " pub struct Renderer {\n     canvas: Canvas,\n-    x: TimeScale,\n-    y: LinearScale,\n+    layout: Layout,\n     series: Vec<Box<dyn Series>>,\n     dirty: bool,\n }",
            reason: "Moves the scales to the layout, which needs no canvas.",
        },
    ],
    commands: &[
        Run {
            line: "cargo test axis",
            output: "    Finished `test` profile [unoptimized + debuginfo] target(s) in 3.08s\n     Running unittests src/lib.rs\n\nrunning 9 tests\ntest axis::linear::tests::steps_are_round ... ok\ntest axis::linear::tests::ticks_stay_inside ... ok\ntest axis::linear::tests::an_empty_range_has_one_tick ... ok\ntest axis::time::tests::days_begin_at_midnight ... ok\n\ntest result: ok. 9 passed; 0 failed\n",
            succeeds: true,
            took: 5_200,
            reason: "Runs the tests of both axes.",
        },
        Run {
            line: "cargo bench pan",
            output: "pan/10k candles     time: [1.0412 ms 1.0487 ms 1.0571 ms]\n                    change: [-71.204% -70.881% -70.547%] (p = 0.00 < 0.05)\n                    Performance has improved.\n",
            succeeds: true,
            took: 12_500,
            reason: "Compares panning with the last run.",
        },
        Run {
            line: "cargo test --doc",
            output: "running 6 tests\ntest src/axis/linear.rs - axis::linear::LinearAxis::ticks (line 31) ... FAILED\n\nfailures:\n    left: [0.0, 25.0, 50.0]\n   right: [0.0, 20.0, 40.0, 60.0]\n\ntest result: FAILED. 5 passed; 1 failed\n",
            succeeds: false,
            took: 4_400,
            reason: "Runs the examples in the docs.",
        },
    ],
    questions: &[Ask {
        text: "Prices under 1 can be labeled as 0.0012 or as 1.2e-3. Which do you want?",
        choices: &["0.0012", "1.2e-3"],
    }],
    plan: &[
        "Choose the step from the room there is",
        "Round it to 1, 2 or 5",
        "Leave out labels that would touch",
        "Update the examples in the docs",
    ],
    answers: &[
        "The labels fall on round values and no longer touch.\n\nThe axis asked for ten labels whatever its height. It now works out how many fit and rounds the step to **1, 2 or 5** times a power of ten.\n\n```rust\nfn round_step(rough: f64) -> f64 {\n    let power = 10f64.powf(rough.log10().floor());\n    match rough / power {\n        r if r <= 1.0 => power,\n        r if r <= 2.0 => 2.0 * power,\n        r if r <= 5.0 => 5.0 * power,\n        _ => 10.0 * power,\n    }\n}\n```\n\n| Height | Labels before | Labels now |\n| --- | --- | --- |\n| 200 px | 11 | 4 |\n| 400 px | 11 | 6 |\n| 900 px | 11 | 10 |",
        "The crosshair stays on the candle under the pointer. It rounded the pointer to a pixel first, which at three pixels a candle can be the next one already.\n\nI kept the public API as it is.",
        "The scales are in `Layout` now, which knows nothing of a canvas:\n\n- `Layout::new(area, range)` works out the scales;\n- each series asks it where a value goes;\n- `Renderer` only draws.\n\nThat makes the layout testable by itself. I moved the four tests that needed a stub canvas over, and the stub is gone.",
        "Panning 10,000 candles takes **1.05 ms** a frame, down from 3.6 ms. Only the candles that come into view are drawn; the others move as one picture. A zoom still draws them all, as their widths change.",
    ],
    explanations: &[
        "A frame goes through three passes:\n\n1. **Range**: what part of the data is in view.\n2. **Layout**: the scales, the ticks and the room for the labels. The width of the labels depends on the ticks, so this runs twice at most.\n3. **Draw**: grid, series, crosshair, labels.\n\n> The crosshair has a layer of its own. Moving it draws nothing else.",
    ],
    follow_ups: &[
        "What about a range of zero?",
        "Do the same for the time axis.",
        "The doc example is wrong now. Fix it.",
        "How does this look with negative prices?",
        "Benchmark it with a million candles.",
        "Keep the old behavior behind a flag for one release.",
    ],
};

const FIELDNOTES: Kit = Kit {
    name: "fieldnotes",
    folder: "~/Work/fieldnotes",
    branches: &["main", "offline-sync"],
    thoughts: &[
        "Two devices edit the same note offline. The one that syncs last wins, and the other's text is gone. A merge by paragraph would keep both, and only a paragraph changed on both sides is a conflict.",
        "There are 34 commits since the last release. Most of them mean nothing to a user. Grouped by what changed for users, they come to about eight lines.",
        "The search index is built at each start. With 5,000 notes that means two seconds of a blank list. It could be read from disk and then updated.",
    ],
    openings: &[
        "I'll read how a note is merged today.",
        "Let me look at what changed since the last tag.",
        "I'll write a failing case first.",
    ],
    searches: &[Search {
        query: "def merge",
        path: "fieldnotes",
        output: "fieldnotes/sync/merge.py:14:def merge(ours: Note, theirs: Note) -> Note:\nfieldnotes/tags.py:52:def merge_tags(a: set[str], b: set[str]) -> set[str]:\n",
    }],
    reads: &[
        Read {
            path: "fieldnotes/sync/merge.py",
            from: 14,
            output: "def merge(ours: Note, theirs: Note) -> Note:\n    \"\"\"The newer of the two.\"\"\"\n    return ours if ours.edited_at >= theirs.edited_at else theirs\n",
        },
        Read {
            path: "CHANGELOG.md",
            from: 1,
            output: "# Changelog\n\n## Unreleased\n\n## 2.3.0\n\n- Notes can be pinned.\n- The editor keeps its place when a note syncs.\n",
        },
    ],
    edits: &[
        Edit {
            path: "fieldnotes/sync/merge.py",
            from: 14,
            patch: "-def merge(ours: Note, theirs: Note) -> Note:\n-    \"\"\"The newer of the two.\"\"\"\n-    return ours if ours.edited_at >= theirs.edited_at else theirs\n+def merge(base: Note, ours: Note, theirs: Note) -> Merged:\n+    \"\"\"Both sides' changes, paragraph by paragraph.\n+\n+    A paragraph changed on both sides is kept twice and marked.\n+    \"\"\"\n+    parts = [\n+        merge_paragraph(b, o, t)\n+        for b, o, t in aligned(base.text, ours.text, theirs.text)\n+    ]\n+    return Merged(parts, conflicts=sum(p.conflict for p in parts))",
            reason: "Keeps the changes of both devices.",
        },
        Edit {
            path: "CHANGELOG.md",
            from: 3,
            patch: " ## Unreleased\n \n+- Notes edited on two devices are merged paragraph by paragraph.\n+- Search opens at once: its index is kept between starts.\n+- Deleted notes stay in the trash for 30 days.\n+\n ## 2.3.0",
            reason: "Lists what users will notice in this release.",
        },
    ],
    commands: &[
        Run {
            line: "uv run pytest tests/sync -q",
            output: "....................                                     [100%]\n20 passed in 0.71s\n",
            succeeds: true,
            took: 3_300,
            reason: "Runs the sync tests.",
        },
        Run {
            line: "git log --oneline v2.3.0..HEAD",
            output: "9f21c0e Keep the search index on disk\n77ab310 Merge notes by paragraph\n51de9a4 Trash: delete for good after 30 days\n0c8e2f7 Bump ruff\n",
            succeeds: true,
            took: 700,
            reason: "Lists what changed since the last release.",
        },
    ],
    questions: &[Ask {
        text: "When both sides changed the same paragraph, should both be kept, or should I ask in the editor?",
        choices: &["Keep both", "Ask in the editor"],
    }],
    plan: &[
        "Keep the text both sides started from",
        "Merge paragraph by paragraph",
        "Mark paragraphs changed on both sides",
    ],
    answers: &[
        "Notes edited on two devices are merged now.\n\n- A paragraph changed on one side takes that change.\n- One changed on both is **kept twice**, one after the other, with a mark between.\n- Titles are not merged: the newer one wins, as before.\n\nEach device now also keeps the text it last synced, which takes about as much space as the notes themselves.",
        "The release notes are in `CHANGELOG.md`. I left out what a user would not notice: the dependency bumps, the refactoring of the tests and the new linter rules.",
        "The index is now read from disk and updated with the notes that changed. With 5,000 notes the list appears after **40 ms**, down from 2.1 s.",
    ],
    explanations: &[
        "A sync has two halves. First the device *pulls* what is new and merges it, then it *pushes* the result. If something new came in between, the push is refused and it starts over.\n\nThat is why a merge must give the same result on every device. Otherwise two devices could keep correcting each other forever.",
    ],
    follow_ups: &[
        "What if the note was deleted on one side?",
        "Shorten the second line.",
        "Add a test with three devices.",
        "Does this work without a connection?",
    ],
};
