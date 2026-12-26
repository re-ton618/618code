//! The window's title bar: the File menu, the thread sidebar's toggle and a
//! new thread on the left, the search centered, the folder sidebar's toggle,
//! a newer release while there is one, the phones, Settings and the window
//! buttons on the right.

mod found;
mod phone;
mod release;
mod search;

use nsh_base::{button, theme};
#[cfg(not(target_os = "macos"))]
use nsh_core::desktop::WindowControl;
#[cfg(target_os = "macos")]
use nsh_core::desktop::{TitleBarOptions, TitleBarStyle};
#[cfg(target_os = "macos")]
use nsh_core::element::desktop::title_bar;
use nsh_core::prelude::*;

use self::search::{Place, search};
use super::parts::{BAR_CELL_WIDTH, BAR_HEIGHT, BAR_ICON_SIZE};
use super::{DEFAULT_SIZE, Here, here};
use crate::model::background::Message as BackgroundMessage;
use crate::model::keybinds::Action;
use crate::model::settings::{Message as SettingsMessage, WhileWorking};
use crate::model::tabs::Kind;
use crate::model::threads::Message as ThreadMessage;
use crate::model::windows::Region;
use crate::model::{Message, select};
use crate::ui::{
    Icon, Popup, Tone, bar_menu, cell_label, chrome_button, chrome_glyph, chrome_text_glyph, glyph,
    menu_choice, menu_divider, menu_row, menu_title, pressable,
};

/// Between a cell's icon and its text, and the cell's inset.
const CELL_ICON_GAP: f32 = 6.0;
const CELL_PADDING: f32 = 12.0;
/// From this width of the bar on a new thread's cell says what it is, and
/// the search has all of its room beside it.
const LABEL_FROM: f32 = 652.0;
/// The cell at the bar's left end that macOS's traffic lights sit centered
/// in, as wide as two of its cells.
#[cfg(target_os = "macos")]
const TRAFFIC_LIGHTS_CELL_WIDTH: f32 = 2.0 * BAR_CELL_WIDTH;
/// AppKit's traffic lights: from the close button's left to the zoom
/// button's right, and a button's frame height.
#[cfg(target_os = "macos")]
const TRAFFIC_LIGHTS_SPAN: f32 = 54.0;
#[cfg(target_os = "macos")]
const TRAFFIC_LIGHT_HEIGHT: f32 = 16.0;

/// The bar. Its background drags the window. Leading cells own their right
/// edge, the search both, and trailing cells their left, so every seam is
/// one line.
pub(super) fn top_bar() -> impl IntoElement {
    let here = here();
    let border = move || theme().border;
    let bar = signal(DEFAULT_SIZE.0 as f32);
    let (leading, trailing) = (signal(0.0f32), signal(0.0f32));
    let labeled = computed(move || bar.get() >= LABEL_FROM);
    let measure = |width: Signal<f32>| {
        move |frame: &Bounds<Points>| {
            width.set(frame.size.width.0);
        }
    };
    let phones = Popup::new();
    let place = computed(move || Place::of(bar.get(), leading.get(), trailing.get()));

    let first = view()
        .flex_row()
        .h_full()
        .flex_shrink_0()
        .on_layout(measure(leading))
        .child(traffic_lights_room())
        .child(file_menu(here, phones))
        .child(
            sidebar_toggle(here, Region::Threads)
                .border_r_1()
                .border_color(border),
        )
        .child(new_thread(here, labeled))
        .child(profiles_menu(here));
    let last = view()
        .flex_row()
        .h_full()
        .flex_shrink_0()
        .on_layout(measure(trailing))
        .child(
            sidebar_toggle(here, Region::Folder)
                .border_l_1()
                .border_color(border),
        )
        .child(release::cell())
        .child(phone::cell(phones))
        .child(
            chrome_button(
                Icon::Settings,
                BAR_ICON_SIZE,
                "Settings",
                Tone::Quiet,
                move || here.show(Kind::Settings),
            )
            .w(px(BAR_CELL_WIDTH))
            .border_l_1()
            .border_color(border),
        )
        .child(window_controls());

    view()
        .h(px(BAR_HEIGHT))
        .flex_shrink_0()
        .bg(move || theme().card)
        .border_1()
        .border_color(border)
        .window_drag(true)
        .child(
            view()
                .flex_1()
                .flex_row()
                .on_layout(measure(bar))
                .child(first)
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .h_full()
                        .flex_row()
                        .child(search(here, place)),
                )
                .child(last),
        )
}

/// Shows and hides a sidebar: in the accent while it shows. The caller gives
/// it its edge.
fn sidebar_toggle(Here { store, window }: Here, region: Region) -> View {
    let shown = store.select(move |model| select::shows_sidebar(model, window, region));
    let (icon, action, show, hide) = match region {
        Region::Threads => (
            Icon::Sidebar,
            Action::ToggleSidebar,
            "Show the sidebar",
            "Hide the sidebar",
        ),
        Region::Folder => (
            Icon::Folder,
            Action::ToggleFolder,
            "Show files and changes",
            "Hide files and changes",
        ),
    };
    let toggle = move |label, tone| {
        chrome_button(icon, BAR_ICON_SIZE, label, tone, move || {
            store.press(window, action);
        })
        .w_full()
    };
    view().w(px(BAR_CELL_WIDTH)).h_full().child(
        when(shown, move || toggle(hide, Tone::Accent))
            .otherwise(move || toggle(show, Tone::Quiet)),
    )
}

/// File: what else the window's cells and keys do, by name.
fn file_menu(here: Here, phones: Popup) -> impl IntoElement {
    bar_menu(
        chrome_text_glyph("File")
            .border_r_1()
            .border_color(move || theme().border),
        move || file_rows(here, phones),
    )
}

fn file_rows(here: Here, phones: Popup) -> Vec<AnyElement> {
    let Here { store, window } = here;
    let (composer, sidebar, folder) = store.peek(|model| {
        let shows = |region| select::shows_sidebar(model, window, region);
        let composer = model.settings.composer;
        (composer, shows(Region::Threads), shows(Region::Folder))
    });
    let mut rows = vec![menu_title("New thread").into_element()];
    rows.extend(profile_rows(here));
    rows.push(menu_divider().into_element());
    rows.push(menu_title("Message box").into_element());
    rows.extend(WhileWorking::ALL.map(|choice| {
        menu_choice(choice.label(), choice == composer, move || {
            here.dispatch(Message::Settings(SettingsMessage::ComposerChosen(choice)));
        })
        .into_element()
    }));
    rows.push(menu_divider().into_element());
    let sidebar = if sidebar {
        "Hide sidebar"
    } else {
        "Show sidebar"
    };
    rows.push(menu_row(sidebar, move || store.press(window, Action::ToggleSidebar)).into_element());
    let folder = if folder {
        "Hide files and changes"
    } else {
        "Show files and changes"
    };
    rows.push(menu_row(folder, move || store.press(window, Action::ToggleFolder)).into_element());
    rows.push(menu_row("Agents", move || here.show(Kind::Agents)).into_element());
    rows.push(menu_row("Usage", move || here.show(Kind::Usage)).into_element());
    rows.push(menu_row("Phone", move || phones.open()).into_element());
    rows.push(menu_row("Settings", move || here.show(Kind::Settings)).into_element());
    rows.push(menu_row("Capri", move || here.show(Kind::Capri)).into_element());
    rows.push(menu_divider().into_element());
    let quit = Message::Background(BackgroundMessage::Quitting(Some(window)));
    rows.push(menu_row("Quit", move || store.dispatch(quit.clone())).into_element());
    rows
}

/// Begins a thread, with what the last one here was begun with. It is only
/// its icon, in a square, where the bar has no room for more.
fn new_thread(Here { store, window }: Here, labeled: Memo<bool>) -> impl IntoElement {
    let cell = button()
        .group()
        .h_full()
        .flex_shrink_0()
        .min_w(px(BAR_CELL_WIDTH))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(CELL_ICON_GAP))
        .px(px(CELL_PADDING))
        .border_r_1()
        .border_color(move || theme().border);
    pressable!(cell, background)
        .accessibility_label("New thread")
        .on_press(move || store.press(window, Action::NewThread))
        .child(glyph(Icon::Add, BAR_ICON_SIZE, Tone::Quiet))
        .child(when(labeled, || cell_label("New thread")))
}

/// The cell beside it: the menu that picks the profile.
fn profiles_menu(here: Here) -> impl IntoElement {
    bar_menu(
        chrome_glyph(
            Icon::ChevronDown,
            BAR_ICON_SIZE,
            "Choose a profile for a new thread",
            Tone::Quiet,
        )
        .w(px(BAR_CELL_WIDTH))
        .border_r_1()
        .border_color(move || theme().border),
        move || {
            let mut rows = vec![menu_title("New thread with").into_element()];
            rows.extend(profile_rows(here));
            rows
        },
    )
}

/// A row for each profile, which begins a thread with it.
fn profile_rows(here: Here) -> impl Iterator<Item = AnyElement> {
    let Here { store, window } = here;
    let profiles = store.peek(select::profiles);
    profiles.into_iter().map(move |(id, name)| {
        menu_row(name, move || {
            here.dispatch(Message::Threads(ThreadMessage::Started {
                window,
                profile: Some(id),
                project: None,
            }));
        })
        .into_element()
    })
}

/// The hidden title bar macOS's windows keep, its traffic lights centered
/// in the cell the bar leaves them.
#[cfg(target_os = "macos")]
pub(super) fn traffic_lights_title_bar() -> TitleBarOptions {
    let inset = super::WINDOW_PADDING;
    let mut title_bar = TitleBarOptions::default();
    title_bar.style = TitleBarStyle::Hidden;
    // As tall as the bar with the padding above and below it.
    title_bar.height = Some(px(2.0 * inset + BAR_HEIGHT));
    title_bar.controls_offset = Some(point(
        px(inset + (TRAFFIC_LIGHTS_CELL_WIDTH - TRAFFIC_LIGHTS_SPAN) / 2.0),
        px(inset + (BAR_HEIGHT - TRAFFIC_LIGHT_HEIGHT) / 2.0),
    ));
    title_bar
}

/// The cell macOS draws its traffic lights centered in
/// ([`traffic_lights_title_bar`] places them), with its own right edge. In full
/// screen, where the title bar is the system's, it closes up.
#[cfg(target_os = "macos")]
fn traffic_lights_room() -> View {
    let shown = move || title_bar().left.0 > 0.0;
    view()
        .h_full()
        .w(move || {
            px(if shown() {
                TRAFFIC_LIGHTS_CELL_WIDTH
            } else {
                0.0
            })
        })
        .border_r_1()
        .border_color(move || {
            if shown() {
                theme().border
            } else {
                theme().card
            }
        })
}

#[cfg(not(target_os = "macos"))]
fn traffic_lights_room() -> View {
    view()
}

/// The window buttons the app draws: macOS shows its traffic lights instead.
#[cfg(target_os = "macos")]
fn window_controls() -> View {
    view()
}

/// Under a tiling window manager only Close: such managers minimize no
/// window and lay it out themselves (Omarchy's Hyprland ignores maximize
/// requests), so the other two would do nothing.
#[cfg(not(target_os = "macos"))]
fn window_controls() -> View {
    let border = move || theme().border;
    let window_button = |icon, label, tone, control| {
        chrome_glyph(icon, BAR_ICON_SIZE, label, tone)
            .w(px(BAR_CELL_WIDTH))
            .border_l_1()
            .border_color(border)
            // Linux reads the bar's drag before the button: a press here
            // would wait to drag the window and never press the button.
            .window_drag(false)
            .window_control(control)
    };
    let mut controls = view().flex_row().h_full();
    if !tiling_window_manager() {
        controls = controls
            .child(window_button(
                Icon::Minimize,
                "Minimize",
                Tone::Warning,
                WindowControl::Minimize,
            ))
            .child(window_button(
                Icon::Maximize,
                "Maximize",
                Tone::Success,
                WindowControl::Maximize,
            ));
    }
    controls.child(window_button(
        Icon::Close,
        "Close",
        Tone::Danger,
        WindowControl::Close,
    ))
}

/// Whether the session's window manager tiles: named by
/// `XDG_CURRENT_DESKTOP` (a `:`-separated list), or its IPC socket set.
#[cfg(target_os = "linux")]
fn tiling_window_manager() -> bool {
    const DESKTOPS: [&str; 12] = [
        "Hyprland",
        "sway",
        "i3",
        "niri",
        "river",
        "qtile",
        "bspwm",
        "dwm",
        "awesome",
        "xmonad",
        "herbstluftwm",
        "leftwm",
    ];
    const SOCKETS: [&str; 3] = ["HYPRLAND_INSTANCE_SIGNATURE", "SWAYSOCK", "NIRI_SOCKET"];
    let named = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktops| {
        desktops
            .split(':')
            .any(|d| DESKTOPS.iter().any(|t| d.eq_ignore_ascii_case(t)))
    });
    named || SOCKETS.iter().any(|v| std::env::var_os(v).is_some())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn tiling_window_manager() -> bool {
    false
}
