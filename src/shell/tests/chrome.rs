//! What is around the chat: the Agents tab, the bars, the sidebar and
//! Settings.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use nsh_core::prelude::*;
use nsh_testing::{DragOptions, Headless, MemoryStorage};
use serde_json::json;

use super::{bounds, count, fresh, gone, on_a_large_screen, seconds, start, start_on};
use crate::storage::SETTINGS_KEY;
use crate::testing::Fake;

const HEIGHT: f32 = 900.0;

/// A window opens as large as it likes, and is then tiled.
fn tiled(app: &mut Headless, width: f32) {
    app.set_viewport(size(px(width), px(HEIGHT))).unwrap();
    seconds(app, 1);
}

fn wide() -> Headless {
    let mut app = fresh();
    tiled(&mut app, 1440.0);
    app
}

/// Where what `selector` finds begins and ends across the window.
fn across(app: &Headless, selector: &str) -> (f32, f32) {
    let bounds = bounds(app, selector);
    (bounds.origin.x.0, bounds.origin.x.0 + bounds.size.width.0)
}

fn width_of(app: &Headless, selector: &str) -> f32 {
    bounds(app, selector).size.width.0
}

#[test]
fn the_search_goes_through_what_it_finds_and_opens_the_one_picked() {
    let mut app = wide();
    app.type_text("label:Search threads", "lattice").unwrap();
    app.wait_for("label:Threads found").unwrap();
    // The sidebar lists what is found, too.
    gone(&mut app, "label:Collapse harbor");
    app.wait_for("label:Collapse lattice").unwrap();

    app.press_key("down").unwrap();
    app.press_key("enter").unwrap();
    app.wait_for("role:tab >> text:Chart axis").unwrap();
    // It is over: nothing hangs there, and every project is back.
    gone(&mut app, "label:Threads found");
    app.wait_for("label:Collapse harbor").unwrap();

    app.type_text("label:Search threads", "no such thing")
        .unwrap();
    app.wait_for("text:No threads found.").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for("label:Collapse harbor").unwrap();
}

#[test]
fn the_agents_tab_answers_and_stops_threads_in_place() {
    let mut app = wide();
    app.press("role:tab >> text:Agents").unwrap();
    app.wait_for("text:2 waiting").unwrap();
    app.press("label:Allow once").unwrap();
    gone(&mut app, "label:Allow once");
    app.wait_for("text:4 running").unwrap();
    app.press("label:Error at once").unwrap();
    app.wait_for("text:5 running").unwrap();
    gone(&mut app, "label:Needs you");
    // Without leaving the tab.
    assert!(app.shows("CHANGES"));

    app.press("label:All threads >> label:Stop >> nth=0")
        .unwrap();
    app.wait_for("text:4 running").unwrap();
}

#[test]
fn the_overview_popup_answers_and_opens_threads() {
    let mut app = wide();
    app.press("label:Active threads").unwrap();
    app.press("label:Allow once").unwrap();
    app.wait_for("text:4 running").unwrap();
    app.wait_for("text:1 waiting").unwrap();
    // It is still up. Its first cell stops the one that waits yet; the bar
    // has one of its own before it.
    app.press("label:Stop >> nth=1").unwrap();
    app.wait_for("text:0 waiting").unwrap();
    app.press("label:Stop >> nth=1").unwrap();
    app.wait_for("text:3 running").unwrap();
    // Opening a thread closes it.
    app.press("label:Open Crosshair picks the wrong candle")
        .unwrap();
    app.wait_for("role:tab >> text:Crosshair picks the wrong candle")
        .unwrap();
    gone(&mut app, "text:Show all agents");
}

#[test]
fn a_projects_threads_fold_away_and_those_that_wait_are_counted() {
    let mut app = wide();
    app.wait_for("label:Flaky checkout test").unwrap();
    assert!(!app.shows("1 waiting"));
    app.press("label:Collapse harbor").unwrap();
    gone(&mut app, "label:Flaky checkout test");
    app.wait_for("text:1 waiting").unwrap();
    app.press("label:Expand harbor").unwrap();
    app.wait_for("label:Flaky checkout test").unwrap();
    gone(&mut app, "text:1 waiting");
}

#[test]
fn a_threads_menu_opens_moves_stops_and_archives_it() {
    let mut app = wide();
    let row = "label:Merge notes edited offline";
    let choose = |app: &mut Headless, item: &str| {
        app.right_click(row).unwrap();
        app.press(&format!("text:{item}")).unwrap();
    };
    choose(&mut app, "Open");
    app.wait_for("role:tab >> text:Merge notes edited offline")
        .unwrap();
    choose(&mut app, "Open beside");
    let tab = |app: &Headless, title: &str| across(app, &format!("role:tab >> text:{title}")).0;
    assert!(tab(&app, "Merge notes edited offline") > tab(&app, "Agents"));
    choose(&mut app, "Move to new window");
    assert_eq!(app.window_ids().unwrap(), ["main", "window-1"]);

    choose(&mut app, "Stop");
    app.wait_for("text:2 running").unwrap();
    // At rest there is nothing to stop. Its window goes with it.
    app.right_click(row).unwrap();
    app.wait_for("text:Archive").unwrap();
    assert_eq!(app.screen().count("text:Stop").unwrap(), 0);
    app.press("text:Archive").unwrap();
    gone(&mut app, row);
    assert_eq!(app.window_ids().unwrap(), ["main"]);
}

#[test]
fn the_usage_popup_tells_every_limit_and_when_it_starts_over() {
    let mut app = wide();
    app.press("label:Usage limits").unwrap();
    app.wait_for("text:87%").unwrap();
    assert_eq!(app.screen().count("text:/^Resets in /").unwrap(), 3);
    app.wait_for("text:Resets in 40m").unwrap();
    // The time goes on while it is up.
    seconds(&mut app, 61);
    app.wait_for("text:Resets in 39m").unwrap();
    app.press_key("escape").unwrap();
    gone(&mut app, "text:Resets in 39m");
}

/// The app in which a provider tells of this many limits.
fn limited(limits: u32) -> Headless {
    let limits: Vec<_> = (0..limits)
        .map(|at| json!({ "label": format!("Limit {at}"), "amount": { "usedFraction": 0.5 } }))
        .collect();
    let fake = Arc::<Fake>::default();
    let printed = json!({ "reports": [{ "provider": "anthropic", "limits": limits }] });
    let mut prints = fake.prints.lock().unwrap();
    prints.insert("usage --json".to_owned(), printed.to_string());
    drop(prints);
    start_on(MemoryStorage::new(None), fake, false)
}

#[test]
fn a_popup_of_the_bar_ends_with_it_and_scrolls_where_the_window_is_low() {
    let mut app = limited(14);
    let bar = |app: &Headless| bounds(app, "label:Bottom bar");
    for (width, height) in [(1440.0, 900.0), (700.0, 500.0), (560.0, 360.0)] {
        app.set_viewport(size(px(width), px(height))).unwrap();
        seconds(&mut app, 1);
        app.press("label:Usage limits").unwrap();
        app.wait_for("text:Limit 0").unwrap();
        seconds(&mut app, 1);
        // As wide as the popup inside its line.
        let (first, last) = (bounds(&app, "text:ANTHROPIC"), "text:Limit 13");
        assert!(first.origin.y.0 >= 8.0, "{width}: {first:?}");
        let (_, end) = across(&app, "label:Anthropic");
        let (_, bar_end) = across(&app, "label:Bottom bar");
        assert_eq!(end + 1.0, bar_end, "{width}");
        if height < 900.0 {
            // The rest is there, further down.
            let hidden = bounds(&app, last);
            let under = hidden.origin.y.0 + hidden.size.height.0 - bar(&app).origin.y.0;
            app.scroll(last, px(under + 12.0)).unwrap();
            seconds(&mut app, 1);
        }
        let last = bounds(&app, last);
        let over = last.origin.y.0 + last.size.height.0;
        assert!(over <= bar(&app).origin.y.0, "{width}: {last:?}");
        app.press_key("escape").unwrap();
        gone(&mut app, "text:Limit 0");
    }
}

#[test]
fn a_popup_goes_by_its_window_where_the_screen_has_more_room() {
    let mut app = fresh();
    on_a_large_screen(&app);
    let folder = "label:Collapse fieldnotes";
    for (height, under) in [(1000.0, true), (680.0, false)] {
        app.set_viewport(size(px(1280.0), px(height))).unwrap();
        seconds(&mut app, 1);
        app.right_click(folder).unwrap();
        app.press("text:Run command\u{2026}").unwrap();
        app.wait_for("label:Run command").unwrap();
        let (folder, field) = (bounds(&app, folder), bounds(&app, "label:Run command"));
        let is_under = field.origin.y > folder.origin.y;
        assert_eq!(is_under, under, "{height}: {field:?} at {folder:?}");
        assert!(field.bottom() < px(height), "{height}: {field:?}");
        app.press_key("escape").unwrap();
        gone(&mut app, "label:Run command");
    }
}

#[test]
fn a_new_tab_is_whole_in_sight_where_the_strip_is_full() {
    let mut app = fresh();
    for width in [1440.0, 700.0] {
        tiled(&mut app, width);
        for title in [
            "Flaky checkout test",
            "Merge notes edited offline",
            "Chart axis",
            "Release notes for 2.4",
        ] {
            app.type_text("label:Search threads", title).unwrap();
            app.wait_for("label:Threads found").unwrap();
            app.press_key("enter").unwrap();
            seconds(&mut app, 1);
        }
        app.press("label:Settings >> nth=0").unwrap();
        seconds(&mut app, 1);
        let tab = across(&app, "role:tab >> text:Settings");
        let more = across(&app, "label:Open tab").0;
        assert!(tab.0 >= 8.0 && tab.1 <= more, "{width}: {tab:?} {more}");
        app.press("role:tab >> text:Settings").unwrap();
        app.press_key("ctrl+w").unwrap();
    }
}

#[test]
fn a_name_longer_than_its_cell_stays_in_it() {
    let storage = MemoryStorage::new([(
        crate::storage::WORK_KEY.to_owned(),
        json!({
            "projects": [
                { "id": 0, "folder": "/nowhere/618player" },
                { "id": 1, "folder": "/nowhere/nsh-showcases-618git-with-a-long-name" },
                { "id": 2, "folder": "/nowhere/a-folder-with-an-even-longer-name-than-that" },
            ],
            "threads": [], "next_thread": 1,
        })
        .to_string(),
    )]);
    let mut app = start_on(storage, Arc::default(), true);
    tiled(&mut app, 700.0);
    app.press("label:New thread").unwrap();
    for name in [
        "nsh-showcases-618git-with-a-long-name",
        "a-folder-with-an-even-longer-name-than-that",
    ] {
        let cell = across(&app, &format!("label:{name} >> nth=0"));
        let text = across(&app, &format!("text:{name} >> nth=0"));
        assert!(cell.0 <= text.0 && text.1 <= cell.1, "{cell:?} {text:?}");
    }
}

#[test]
fn the_cells_of_a_settings_page_begin_in_line() {
    let mut app = wide();
    app.press("label:Settings").unwrap();
    app.press("label:Layout").unwrap();
    app.wait_for("text:While it works").unwrap();
    let begins = |label: &str| across(&app, &format!("label:{label} >> nth=0")).0;
    let first = begins("Shown");
    for label in ["Compact while working", "Steer"] {
        assert_eq!(begins(label), first, "{label}");
    }
}

#[test]
fn a_limit_that_starts_over_is_asked_for_again() {
    let fake = Arc::<Fake>::default();
    let tells = |used: f32, resets_at: u64| {
        let printed = json!({ "reports": [{ "provider": "anthropic", "limits": [{
            "label": "5 Hours", "window": { "resetsAt": resets_at },
            "amount": { "usedFraction": used },
        }] }] });
        let mut prints = fake.prints.lock().unwrap();
        prints.insert("usage --json".to_owned(), printed.to_string());
    };
    // The tests' clock begins at this second.
    let in_seconds = |seconds: u64| (1_800_000_000 + seconds) * 1_000;
    tells(0.5, in_seconds(90));
    let mut app = start_on(MemoryStorage::new(None), fake.clone(), false);
    tiled(&mut app, 1440.0);
    app.wait_for("label:Usage limits >> text:50%").unwrap();
    tells(0.25, in_seconds(9_000));
    seconds(&mut app, 80);
    assert_eq!(count(&app, "label:Usage limits >> text:50%"), 1);
    seconds(&mut app, 20);
    app.wait_for("label:Usage limits >> text:25%").unwrap();
}

#[test]
fn a_limit_that_runs_out_before_it_starts_over_is_told_until_it_lasts() {
    let fake = Arc::<Fake>::default();
    // Of five hours three are left.
    let tells = |used: f32| {
        let printed = json!({ "reports": [{ "provider": "anthropic", "limits": [{
            "label": "5 Hour", "amount": { "usedFraction": used },
            "window": { "label": "5 Hour", "resetsAt": (1_800_000_000 + 3 * 3_600) * 1_000_u64 },
        }] }] });
        let mut prints = fake.prints.lock().unwrap();
        prints.insert("usage --json".to_owned(), printed.to_string());
    };
    tells(0.6);
    let mut app = start_on(MemoryStorage::new(None), fake.clone(), false);
    tiled(&mut app, 1440.0);
    let cell = "label:Usage limits";
    app.wait_for(&format!("{cell} >> text:Runs out 1h early"))
        .unwrap();
    app.press(cell).unwrap();
    let says = "text:At this pace it runs out about 1h before the reset.";
    app.wait_for(says).unwrap();
    // Threads run on, and next to nothing more is used: nobody has to end a
    // turn for that to be seen.
    tells(0.61);
    seconds(&mut app, 30 * 60);
    app.wait_for("text:61%").unwrap();
    gone(&mut app, says);
    app.wait_for(&format!("{cell} >> text:5 hour \u{b7} 2h left"))
        .unwrap();
}

#[test]
fn limits_that_are_not_told_are_not_asked_for_twice() {
    let fake = Arc::<Fake>::default();
    let printed = json!({ "reports": [{ "provider": "anthropic", "limits": [{
        "label": "5 Hour", "amount": { "usedFraction": 0.2 },
    }] }] });
    let mut prints = fake.prints.lock().unwrap();
    prints.insert("usage --json".to_owned(), printed.to_string());
    drop(prints);
    let asked = |fake: &Fake| {
        let ran = fake.ran.lock().unwrap();
        ran.iter()
            .filter(|(args, _)| args == "usage --json")
            .count()
    };
    let mut app = start_on(MemoryStorage::new(None), fake.clone(), false);
    app.wait_until("they are told", Duration::from_secs(5), |_| {
        asked(&fake) == 1
    })
    .unwrap();
    // A thread that counts against one runs all the time.
    fake.hangs.store(true, Ordering::Relaxed);
    seconds(&mut app, 30 * 60);
    assert_eq!(asked(&fake), 2);
    fake.hangs.store(false, Ordering::Relaxed);
    app.wait_until("they are asked for again", Duration::from_secs(5), |_| {
        asked(&fake) == 3
    })
    .unwrap();
}

#[test]
fn the_bar_opens_the_current_folder_in_the_editor_that_is_chosen() {
    let storage = MemoryStorage::new(None);
    let fake = Arc::<Fake>::default();
    let mut app = start_on(storage.clone(), fake.clone(), false);
    tiled(&mut app, 1440.0);
    let opened = |app: &mut Headless| {
        app.press("label:Open in editor").unwrap();
        seconds(app, 1);
        std::mem::take(&mut *fake.opened.lock().unwrap())
    };
    app.wait_for("label:Open in editor").unwrap();
    assert_eq!(opened(&mut app), ["Zed /nowhere/harbor"]);
    app.press("role:tab >> text:Gapless playback of Opus")
        .unwrap();
    assert_eq!(opened(&mut app), ["Zed /nowhere/618player"]);

    app.press("label:Open in another editor").unwrap();
    app.press("text:VS Code").unwrap();
    seconds(&mut app, 1);
    assert!(storage.entries()[SETTINGS_KEY].contains(r#""editor":"vscode""#));
    // It was to open at once and did not start, which the cell tells.
    app.hover("label:Open in editor").unwrap();
    app.wait_for("text:VS Code did not start.").unwrap();
}

#[test]
fn a_composer_grows_with_its_text_inside_its_tab() {
    let mut app = wide();
    let cells = ["Active threads", "Model", "Usage limits", "Attach files"];
    let height = |app: &Headless, label: &str| {
        let bounds = bounds(app, &format!("label:{label}"));
        (bounds.size.height.0, bounds.origin.y.0)
    };
    app.type_text("label:Message", "One").unwrap();
    let before = cells.map(|label| height(&app, label));
    let message = height(&app, "Message");
    app.clear("label:Message").unwrap();
    app.type_text("label:Message", "One\ntwo\nthree\nfour")
        .unwrap();
    assert!(height(&app, "Message").0 >= 4.0 * 18.0);
    // As high as they were, and in the same place at the bottom.
    assert_eq!(cells.map(|label| height(&app, label)), before);
    // Nor is anything left of it once the text is gone.
    app.clear("label:Message").unwrap();
    assert_eq!(cells.map(|label| height(&app, label)), before);
    assert_eq!(height(&app, "Message"), message);
}

#[test]
fn the_sidebar_dragged_in_a_window_at_its_least_is_as_it_was_in_a_wide_one() {
    let row = "label:Flaky checkout test";
    let mut app = wide();
    let was = width_of(&app, row);
    tiled(&mut app, 900.0);
    let least = width_of(&app, row);
    assert!(least < was);
    let by = point(px(80.0), px(0.0));
    app.drag("label:Resize the sidebar", by, DragOptions::default())
        .unwrap();
    assert!((width_of(&app, row) - least - 80.0).abs() < 2.0);
    tiled(&mut app, 1440.0);
    assert_eq!(width_of(&app, row), was);
}

#[test]
fn the_bar_tells_of_the_thread_used_last() {
    let mut app = wide();
    let cell = "label:Switch thread >> text";
    app.press("role:tab >> text:Gapless playback of Opus")
        .unwrap();
    app.wait_for(&format!("{cell}:Gapless playback of Opus"))
        .unwrap();
    // Another kind of tab has no composer, and the bar goes on about it.
    app.press("label:Settings").unwrap();
    gone(&mut app, "label:Message");
    app.wait_for(&format!("{cell}:Gapless playback of Opus"))
        .unwrap();
    app.wait_for("text:618player").unwrap();
    app.wait_for("text:/% context$/").unwrap();

    app.press("role:tab >> text:Fix login").unwrap();
    app.wait_for(&format!("{cell}:Fix login")).unwrap();
    for title in ["Fix login", "Gapless playback of Opus"] {
        app.right_click(&format!("role:tab >> text:{title}"))
            .unwrap();
        app.press("text:Move to new window").unwrap();
    }
    app.wait_for(&format!("{cell}:No thread")).unwrap();
}

#[test]
fn the_bar_shows_every_thread_at_work_and_goes_to_the_one_pressed() {
    let mut app = wide();
    let strip = "label:Agents at work";
    // The current one is told of without its title, which is beside it.
    app.wait_for(&format!("{strip} >> label:Show Fix login"))
        .unwrap();
    let title = "text:Fix login";
    assert_eq!(
        app.screen().count(&format!("{strip} >> {title}")).unwrap(),
        0
    );
    app.press(&format!(
        "{strip} >> label:Show Rate limit the token endpoint"
    ))
    .unwrap();
    app.wait_for("role:tab >> text:Rate limit the token endpoint")
        .unwrap();
    app.wait_for(&format!("{strip} >> {title}")).unwrap();

    // One at rest leaves the room to the others, and says nothing there.
    app.press("label:New thread").unwrap();
    app.wait_for("role:tab >> text:New thread").unwrap();
    let nothing = format!("{strip} >> text:No messages yet");
    assert_eq!(app.screen().count(&nothing).unwrap(), 0);

    // Those that do not fit are counted.
    tiled(&mut app, 700.0);
    app.wait_for(&format!("{strip} >> text:+4")).unwrap();
    app.press(&format!("{strip} >> label:Show all agents"))
        .unwrap();
    app.wait_for("text:CHANGES").unwrap();
}

#[test]
fn a_theme_is_drawn_at_once_and_kept() {
    let storage = MemoryStorage::new(None);
    let mut app = start(storage.clone());
    app.press("label:Settings").unwrap();
    app.press("label:Next theme").unwrap();
    app.wait_for("text:Graphite").unwrap();
    app.press("label:Light").unwrap();
    app.wait_for("text:Light Modern").unwrap();
    seconds(&mut app, 1);
    assert!(storage.entries()[SETTINGS_KEY].contains(r#""theme":"light-modern""#));
}

#[test]
fn a_profiles_model_is_what_the_next_thread_begins_with() {
    let mut app = wide();
    app.press("label:Settings").unwrap();
    app.press("label:Profiles").unwrap();
    // The first profile's.
    app.press("label:OMP \u{b7} Opus >> nth=0").unwrap();
    app.wait_for("text:Sonnet").unwrap();
    app.press("text:Sonnet").unwrap();
    app.press("label:New thread").unwrap();
    app.wait_for("role:tab >> text:New thread").unwrap();
    app.wait_for("text:/^Sonnet .* effort/").unwrap();
}

#[test]
fn a_profile_is_called_what_is_typed_and_never_nothing() {
    let mut app = wide();
    app.press("label:Settings").unwrap();
    app.press("label:Profiles").unwrap();
    let field = "label:Profile name >> nth=0";
    let typed = |app: &Headless| {
        let typed = app.screen().input_text(field).unwrap();
        typed.map(str::to_owned)
    };
    app.clear(field).unwrap();
    app.type_text(field, "Night shift").unwrap();
    app.wait_for("text:NIGHT SHIFT").unwrap();
    app.press("label:New thread").unwrap();
    app.wait_for("label:Night shift").unwrap();
    // Everything that names it follows.
    app.press("role:tab >> text:Fix login").unwrap();
    app.wait_for("text:Steer Night shift\u{2026}").unwrap();

    app.press("role:tab >> text:Settings").unwrap();
    app.clear(field).unwrap();
    assert_eq!(typed(&app).as_deref(), Some(""));
    app.wait_for("text:NIGHT SHIFT").unwrap();
    app.type_text("label:Search threads", "Hi").unwrap();
    assert_eq!(typed(&app).as_deref(), Some("Night shift"));
}

#[test]
fn a_long_name_leaves_what_can_be_done_with_the_profile_in_sight() {
    // From before there was a most to how long one may be.
    let name = "A long name ".repeat(9);
    let profile =
        |id, name| json!({ "id": id, "name": name, "model": "a/b", "agent": "omp", "limits": {} });
    let kept = json!({ "profiles": [profile(1, "Opus"), profile(2, &name)], "default_profile": 1 });
    let storage = MemoryStorage::new([(SETTINGS_KEY.to_owned(), kept.to_string())]);
    let mut app = start_on(storage, Arc::<Fake>::default(), true);
    app.press("label:Settings").unwrap();
    app.press("label:Profiles").unwrap();
    tiled(&mut app, 700.0);
    for cell in ["label:Make default", "label:Remove >> nth=1"] {
        let (_, end) = across(&app, cell);
        assert!(end <= 692.0, "{cell} ends at {end}");
    }
}

#[test]
fn at_half_a_screen_nothing_overlaps() {
    let mut app = fresh();
    tiled(&mut app, 700.0);
    // It begins without the sidebar, which takes its least when asked for.
    gone(&mut app, "label:Collapse harbor");
    app.press("label:Show the sidebar").unwrap();
    app.wait_for("label:Collapse harbor").unwrap();
    let row = width_of(&app, "label:Flaky checkout test");
    assert!(row >= 190.0, "a thread's row is {row} wide");

    for width in [700.0, 560.0] {
        tiled(&mut app, width);
        assert!(across(&app, "label:Usage limits").1 <= width - 8.0);
        let (strip, strip_end) = across(&app, "label:Agents at work");
        let (terminals, terminals_end) = across(&app, "label:Terminals");
        assert!(strip >= terminals_end);
        // The least window has no room for the editor.
        if width == 700.0 {
            assert!(terminals >= across(&app, "label:Open in another editor").1);
        }
        assert!(strip_end <= across(&app, "label:Usage limits").0);
        assert!(across(&app, "label:Model").1 <= across(&app, "label:Attach files").0);
        let (search, search_end) = across(&app, "label:Search threads");
        assert!(search >= across(&app, "label:Choose a profile for a new thread").1);
        assert!(search_end <= across(&app, "label:Show files and changes").0);
        let wide = search_end - search;
        // The window has two buttons more where nothing tiles it.
        let tiles = count(&app, "label:Minimize") == 0;
        let least = if tiles { 175.0 } else { 100.0 };
        assert!(wide >= least, "the search is {wide} wide at {width}");
        assert!(across(&app, "label:Stop").1 <= width - 8.0);
    }

    // At the least width with every cell the strip still has words.
    app.press("label:Hide the sidebar").unwrap();
    seconds(&mut app, 1);
    let first = "label:Agents at work >> label:Show Fix login";
    let (_, end) = across(&app, first);
    let (rest, _) = across(&app, "label:Agents at work >> label:Show all agents");
    assert!(end <= rest);
    let (_, time_end) = across(&app, &format!("{first} >> text:/s$/"));
    assert!(time_end <= end);
    assert!(width_of(&app, &format!("{first} >> text:/^[A-Z]/")) >= 20.0);
}

#[test]
fn a_cell_with_only_an_icon_is_as_wide_as_it_is_tall() {
    let square = |app: &Headless, label: &str| {
        let cell = bounds(app, &format!("label:{label} >> nth=0")).size;
        // One line of its own at most.
        let line = cell.width.0 - cell.height.0;
        assert!((0.0..=1.0).contains(&line), "{label}: {cell:?}");
    };
    let mut app = wide();
    app.type_text("label:Search threads", "harbor").unwrap();
    app.wait_for("label:Clear the search").unwrap();
    for label in [
        "Choose a profile for a new thread",
        "Clear the search",
        "Close tab",
        "Open tab",
        "Open in editor",
        "Open in another editor",
        "Give a command to run",
    ] {
        square(&app, label);
    }
    // Where it says what it does it is wider.
    tiled(&mut app, 560.0);
    square(&app, "New thread");
    app.press("label:Terminals").unwrap();
    app.wait_for("label:End terminal").unwrap();
    square(&app, "End terminal");
}
