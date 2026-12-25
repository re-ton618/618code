//! What the keys do ([`super::keybinds`] names them, [`crate::shell`] binds
//! them in every window).

use nsh_core::element::Placement;
use nsh_core::geometry::{Axis, Points, Size};
use nsh_core::keymap::{Key, Keystroke, Modifiers, When};

use super::keybinds::{APPLE, Action};
use super::settings::ProfileId;
use super::tabs::{Direction, Kind, Message as TabMessage, Tile};
use super::thread::Draft;
use super::threads::{self, Message as ThreadMessage};
use super::windows::{Message as WindowMessage, Region};
use super::{Effect, Millis, Model, ThreadId, WindowId, select, windows};

/// Where the tab picked from the list a key opens goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spot {
    /// The focused pane, as a tab.
    Tab,
    /// A pane of its own, the half on this side of the focused one.
    Aside(Placement),
}

/// The list of tabs a key opened over a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Opening {
    pub(crate) window: WindowId,
    pub(crate) spot: Spot,
}

/// What can be picked from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pick {
    Tab(Kind),
    /// A thread that is yet to begin.
    NewThread(ProfileId),
}

/// Whether a text field that is typed in leaves the keystroke to the app.
/// What moves the caret, selects or types stays the field's; nsh counts
/// Ctrl with Tab or Enter and Alt with an arrow among those, which do
/// nothing there (but Option with one does on a Mac).
///
/// The keyboard is in the composer most of the time, and the arrows that
/// select in it are the ones that work the panes: while nothing is `typed`
/// there is nothing to select, and all of them are the app's.
pub(crate) fn when(keystroke: Keystroke, typed: bool) -> When {
    let Modifiers { ctrl, alt, .. } = keystroke.modifiers;
    let idle_there = matches!(keystroke.key, Key::Tab | Key::Enter);
    if !typed || (ctrl && idle_there) || (alt && !APPLE) {
        When::Always
    } else {
        When::Auto
    }
}

impl Model {
    /// What a key of `action` does in `window`, its workspace laid out as
    /// large as `area`.
    pub(super) fn key_pressed(
        &mut self,
        now: Millis,
        window: WindowId,
        action: Action,
        area: Size<Points>,
    ) -> Vec<Effect> {
        use Placement::{Bottom, Left, Right, Top};

        if let Some(effects) = self.terminal_key(window, action) {
            return effects;
        }
        let step = f32::from(self.settings.keybinds.step) / 100.0;
        let focus = self.windows.get(window).and_then(|of| of.tabs.focus());
        let tile = |tile| TabMessage::Tile { tile, area };
        let resize = |axis, by| tile(Tile::Resize { axis, by });
        let message = match action {
            Action::NewThread => return self.start(now, window, None, None),
            Action::NextWaiting => {
                let Some(next) = self.next_waiting(focus.and_then(Kind::thread)) else {
                    return Vec::new();
                };
                return self.shown_by_key(window, Kind::Thread(next));
            }
            Action::FocusComposer => return self.focus_composer(now, window, focus),
            Action::Dictate => return self.speak_by_key(now, window, focus),
            Action::Stop => {
                return match focus.and_then(Kind::thread) {
                    Some(thread) => {
                        threads::update(self, now, ThreadMessage::Stopped(thread)).effects
                    }
                    None => Vec::new(),
                };
            }
            Action::Find => return self.find_here(window, focus),
            Action::SendOther => {
                // Only from its own message box: another field has the key for
                // what is typed there, or for nothing.
                let writes = |thread: &ThreadId| self.field.of(*thread).focused;
                let Some(thread) = focus.and_then(Kind::thread).filter(writes) else {
                    return Vec::new();
                };
                let sent = ThreadMessage::SentOther(thread);
                return threads::update(self, now, sent).effects;
            }
            Action::AskOnSide => {
                return match select::current(self, window) {
                    Some(thread) => self.ask_on_side(now, thread, Draft::default()),
                    None => Vec::new(),
                };
            }
            Action::Search => return vec![Effect::FocusSearch(window)],
            Action::ToggleSidebar => {
                let toggled = WindowMessage::SidebarToggled(window, Region::Threads);
                return windows::update(self, toggled).effects;
            }
            Action::ToggleFolder => {
                let toggled = WindowMessage::SidebarToggled(window, Region::Folder);
                return windows::update(self, toggled).effects;
            }
            Action::ToggleTerminal => return self.toggle_terminal(window),
            Action::OpenAgents => return self.shown_by_key(window, Kind::Agents),
            Action::OpenSettings => return self.shown_by_key(window, Kind::Settings),
            Action::ToNewWindow => {
                return match focus {
                    Some(kind) => self.move_tab(kind, None),
                    None => Vec::new(),
                };
            }
            Action::OpenTab | Action::SplitRight | Action::SplitDown => {
                let spot = match action {
                    Action::SplitRight => Spot::Aside(Right),
                    Action::SplitDown => Spot::Aside(Bottom),
                    _ => Spot::Tab,
                };
                self.opening = Some(Opening { window, spot });
                return Vec::new();
            }
            Action::FocusLeft => tile(Tile::Focus(Left)),
            Action::FocusDown => tile(Tile::Focus(Bottom)),
            Action::FocusUp => tile(Tile::Focus(Top)),
            Action::FocusRight => tile(Tile::Focus(Right)),
            Action::SwapLeft => tile(Tile::Swap(Left)),
            Action::SwapDown => tile(Tile::Swap(Bottom)),
            Action::SwapUp => tile(Tile::Swap(Top)),
            Action::SwapRight => tile(Tile::Swap(Right)),
            Action::Turn => tile(Tile::Turn),
            Action::Zoom => tile(Tile::Zoom),
            Action::Wider => resize(Axis::Horizontal, step),
            Action::Narrower => resize(Axis::Horizontal, -step),
            Action::Taller => resize(Axis::Vertical, step),
            Action::Shorter => resize(Axis::Vertical, -step),
            Action::CycleWidth => tile(Tile::CycleWidth),
            Action::Equalize => tile(Tile::Equalize),
            Action::TabLeft => tile(Tile::MoveTab(Left)),
            Action::TabDown => tile(Tile::MoveTab(Bottom)),
            Action::TabUp => tile(Tile::MoveTab(Top)),
            Action::TabRight => tile(Tile::MoveTab(Right)),
            Action::NextTab => TabMessage::Cycle(Direction::Forward),
            Action::PreviousTab => TabMessage::Cycle(Direction::Backward),
            Action::CloseTab => TabMessage::CloseActive,
        };
        // The pane shows that it was worked, unless it only went on to its
        // next tab.
        let within = matches!(message, TabMessage::Cycle(_));
        let mut effects = self.arrange(window, message);
        self.hand_over(window, !within, &mut effects);
        effects
    }

    /// Opens what was picked where the key that asked for it said, or
    /// closes the list.
    pub(super) fn picked(
        &mut self,
        now: Millis,
        pick: Option<Pick>,
        area: Size<Points>,
    ) -> Vec<Effect> {
        let (Some(Opening { window, spot }), Some(pick)) = (self.opening.take(), pick) else {
            return Vec::new();
        };
        let mut effects = Vec::new();
        let kind = match pick {
            Pick::Tab(kind) => kind,
            Pick::NewThread(profile) => {
                effects = self.start(now, window, Some(profile), None);
                // It waits for a folder, and is then a tab.
                if self.projects.is_empty() {
                    return effects;
                }
                match self.windows.get(window).and_then(|of| of.tabs.focus()) {
                    Some(kind) => kind,
                    None => return effects,
                }
            }
        };
        let message = match spot {
            Spot::Aside(side) => WindowMessage::OpenAside {
                window,
                kind,
                side,
                area,
            },
            Spot::Tab => WindowMessage::OpenBeside {
                window,
                kind,
                beside: self.windows.get(window).and_then(|of| of.tabs.focus()),
            },
        };
        effects.extend(windows::update(self, message).effects);
        // A thread that begins has the keyboard in its composer.
        if matches!(pick, Pick::Tab(_)) {
            self.hand_over(window, true, &mut effects);
        }
        effects
    }

    fn shown_by_key(&mut self, window: WindowId, kind: Kind) -> Vec<Effect> {
        let mut effects = self.show(window, kind);
        let home = self.windows.window_of(kind).unwrap_or(window);
        self.hand_over(home, true, &mut effects);
        effects
    }

    /// Gives the focused pane the keyboard, which may be in the search or
    /// in a pane that is no longer the focused one.
    fn hand_over(&self, window: WindowId, light: bool, effects: &mut Vec<Effect>) {
        if let Some(kind) = self.windows.get(window).and_then(|of| of.tabs.focus()) {
            effects.push(Effect::FocusPane(window, kind));
            if light {
                effects.push(Effect::LightPane(window, kind));
            }
        }
    }

    /// The composer of the thread in front. With none there, one is begun
    /// to have it.
    fn focus_composer(
        &mut self,
        now: Millis,
        window: WindowId,
        focus: Option<Kind>,
    ) -> Vec<Effect> {
        match focus.and_then(Kind::thread) {
            Some(thread) => vec![Effect::FocusComposer(thread)],
            None => self.start(now, window, None, None),
        }
    }

    /// The thread that has waited for the user the longest, or the next one
    /// after `after` when that waits too: pressed again and again, the key
    /// goes through all of them.
    fn next_waiting(&self, after: Option<ThreadId>) -> Option<ThreadId> {
        let mut waiting: Vec<_> = select::listed(self)
            .filter(|thread| thread.status.awaits_user())
            .map(|thread| (thread.changed_at, thread.id))
            .collect();
        waiting.sort_unstable();
        let at = waiting.iter().position(|&(_, id)| Some(id) == after);
        let next = at.map_or(0, |at| (at + 1) % waiting.len());
        waiting.get(next).map(|&(_, id)| id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_with_text_in_it_keeps_what_moves_its_caret() {
        let fires = |keys: &str, typed| when(Keystroke::parse_with(keys, false).unwrap(), typed);
        for own in ["ctrl+shift+left", "shift+right", "ctrl+left"] {
            assert_eq!(fires(own, true), When::Auto, "{own}");
            assert_eq!(fires(own, false), When::Always, "{own}");
        }
        assert_eq!(fires("ctrl+tab", true), When::Always);
        assert_eq!(fires("ctrl+shift+enter", true), When::Always);
        if !APPLE {
            assert_eq!(fires("alt+left", true), When::Always);
        }
    }
}
