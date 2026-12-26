//! The keys that work the workspace and the threads: what each does, and
//! the presets they come in.
//!
//! A preset names its keys by layer, as window managers do by `$mod`: the
//! main layer is the user's choice ([`Base`]), so that no key is one the
//! window manager around the app takes.

use nsh_core::keymap::Keystroke;
use nsh_core::platform::Os;
use serde::{Deserialize, Serialize};

/// Shortcuts follow Apple's conventions here: `mod` is Command.
pub(crate) const APPLE: bool = cfg!(target_vendor = "apple");
/// The system that keeps some keystrokes for itself.
pub(crate) const OS: Os = if cfg!(target_os = "windows") {
    Os::Windows
} else if cfg!(target_os = "macos") {
    Os::MacOs
} else {
    Os::Linux
};

/// How far a press of a resizing key goes, in percent of the workspace.
pub(crate) const STEPS: [u8; 3] = [2, 5, 10];
const DEFAULT_STEP: u8 = 5;

/// What the page of the keys lists an action under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    Panes,
    Sizes,
    Tabs,
    Threads,
}

impl Section {
    pub(crate) const ALL: [Self; 4] = [Self::Threads, Self::Panes, Self::Sizes, Self::Tabs];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Panes => "Panes",
            Self::Sizes => "Pane size",
            Self::Tabs => "Tabs",
            Self::Threads => "Threads",
        }
    }
}

struct Entry {
    label: &'static str,
    section: Section,
    /// Its keys in each preset, in the order of [`Preset::ALL`].
    keys: [&'static str; 3],
}

macro_rules! actions {
    ($($action:ident $label:literal $section:ident [$($keys:literal),+];)+) => {
        /// What a key does.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum Action {
            $($action,)+
        }

        impl Action {
            /// Every action, in the order the page of the keys lists them.
            pub(crate) const ALL: &[Self] = &[$(Self::$action,)+];

            const fn entry(self) -> Entry {
                match self {
                    $(Self::$action => Entry {
                        label: $label,
                        section: Section::$section,
                        keys: [$($keys),+],
                    },)+
                }
            }
        }
    };
}

// `main`, `second` and `third` are the layers ([`written`]). The keys of a
// preset differ from the others' only where its namesake's do.
actions! {
    NewThread "New thread" Threads ["mod+n", "mod+n", "mod+n"];
    NextWaiting "Next thread that needs you" Threads ["mod+j", "mod+j", "mod+j"];
    FocusComposer "Write a message" Threads ["mod+l", "mod+l", "mod+l"];
    // i3 opens a tab with the other's.
    Dictate "Speak a message" Threads ["mod+shift+d", "mod+d", "mod+shift+d"];
    Stop "Stop the turn" Threads ["mod+.", "mod+.", "mod+."];
    Find "Find in the thread" Threads ["mod+f", "mod+f", "mod+f"];
    Search "Search all threads" Threads ["mod+k", "mod+k", "mod+k"];
    ToggleSidebar "Show or hide the sidebar" Threads
        ["mod+b", "mod+b", "mod+b"];
    ToggleFolder "Show or hide files and changes" Threads
        ["mod+e", "mod+e", "mod+e"];
    ToggleTerminal "Show or hide the terminal" Threads ["mod+`", "mod+`", "mod+`"];
    OpenAgents "Open Agents" Threads ["mod+shift+a", "mod+shift+a", "mod+shift+a"];
    OpenSettings "Open Settings" Threads ["mod+,", "mod+,", "mod+,"];
    FocusLeft "Focus left" Panes ["main+left", "main+left", "main+h"];
    FocusDown "Focus down" Panes ["main+down", "main+down", "main+j"];
    FocusUp "Focus up" Panes ["main+up", "main+up", "main+k"];
    FocusRight "Focus right" Panes ["main+right", "main+right", "main+l"];
    SplitRight "Split right" Panes ["main+enter", "main+h", "main+v"];
    SplitDown "Split down" Panes ["second+enter", "main+v", "main+s"];
    SwapLeft "Swap pane left" Panes ["second+left", "second+left", "second+h"];
    SwapDown "Swap pane down" Panes ["second+down", "second+down", "second+j"];
    SwapUp "Swap pane up" Panes ["second+up", "second+up", "second+k"];
    SwapRight "Swap pane right" Panes ["second+right", "second+right", "second+l"];
    Turn "Switch between side by side and stacked" Panes ["main+j", "main+e", "main+e"];
    Zoom "Fill the workspace" Panes ["main+f", "main+f", "main+f"];
    Wider "Wider" Sizes ["main+=", "main+=", "main+="];
    Narrower "Narrower" Sizes ["main+-", "main+-", "main+-"];
    Taller "Taller" Sizes ["second+=", "second+=", "second+="];
    Shorter "Shorter" Sizes ["second+-", "second+-", "second+-"];
    CycleWidth "Next width: third, half, two thirds" Sizes ["main+r", "main+r", "main+r"];
    Equalize "Make all panes equal" Sizes ["main+b", "main+b", "main+b"];
    OpenTab "Open a tab" Tabs ["main+t", "main+d", "main+t"];
    NextTab "Next tab" Tabs ["ctrl+tab", "ctrl+tab", "ctrl+tab"];
    PreviousTab "Previous tab" Tabs
        ["ctrl+shift+tab", "ctrl+shift+tab", "ctrl+shift+tab"];
    CloseTab "Close tab" Tabs ["main+w", "second+q", "main+w"];
    TabLeft "Move tab left" Tabs ["third+left", "third+left", "third+h"];
    TabDown "Move tab down" Tabs ["third+down", "third+down", "third+j"];
    TabUp "Move tab up" Tabs ["third+up", "third+up", "third+k"];
    TabRight "Move tab right" Tabs ["third+right", "third+right", "third+l"];
    ToNewWindow "Move tab to a new window" Tabs
        ["mod+shift+n", "mod+shift+n", "mod+shift+n"];
    SendOther "Send the other way: steer or queue" Threads
        ["mod+enter", "mod+enter", "mod+enter"];
    AskOnSide "Ask about the thread on the side" Threads ["mod+i", "mod+i", "mod+i"];
}

impl Action {
    pub(crate) const fn label(self) -> &'static str {
        self.entry().label
    }

    pub(crate) fn of(section: Section) -> impl Iterator<Item = Self> {
        Self::ALL
            .iter()
            .copied()
            .filter(move |action| action.entry().section == section)
    }

    /// Whether a held key goes on doing it.
    pub(crate) const fn repeats(self) -> bool {
        matches!(
            self,
            Self::Wider | Self::Narrower | Self::Taller | Self::Shorter
        )
    }
}

/// The keys to start from: those of what the user tiles windows with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Preset {
    /// Omarchy's Hyprland: the arrows, J to turn a split.
    #[default]
    Omarchy,
    /// i3's: the arrows, H and V to split, E to turn a split, D to open.
    I3,
    /// Vim's directions, and its S and V to split.
    Vim,
}

impl Preset {
    pub(crate) const ALL: [Self; 3] = [Self::Omarchy, Self::I3, Self::Vim];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Omarchy => "Omarchy",
            Self::I3 => "i3",
            Self::Vim => "Vim",
        }
    }
}

/// What is held for the main layer of a preset's keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Base {
    /// What a tiling window manager leaves to the apps.
    CtrlShift,
    /// One key less, where nothing around the app takes it.
    Alt,
}

impl Default for Base {
    /// Windows tiles with the Windows key alone, so Alt is free there. The tests
    /// press one row of keys everywhere.
    fn default() -> Self {
        if cfg!(all(windows, not(test))) {
            Self::Alt
        } else {
            Self::CtrlShift
        }
    }
}

impl Base {
    pub(crate) const ALL: [Self; 2] = [Self::CtrlShift, Self::Alt];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::CtrlShift => "Ctrl+Shift",
            Self::Alt if APPLE => "Option",
            Self::Alt => "Alt",
        }
    }

    const fn keys(self) -> &'static str {
        match self {
            Self::CtrlShift => "ctrl+shift",
            Self::Alt => "alt",
        }
    }
}

/// The keystroke a preset names `keys` with `base` for its main layer.
fn written(keys: &str, base: Base) -> String {
    match keys.split_once('+') {
        Some(("main", key)) => format!("{}+{key}", base.keys()),
        Some(("second", key)) => format!("alt+shift+{key}"),
        Some(("third", key)) => format!("ctrl+alt+shift+{key}"),
        _ => keys.to_owned(),
    }
}

/// The keys the user chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Keybinds {
    pub(crate) preset: Preset,
    pub(crate) base: Base,
    /// How far a press of a resizing key goes, in percent.
    pub(crate) step: u8,
}

impl Default for Keybinds {
    fn default() -> Self {
        Self {
            preset: Preset::default(),
            base: Base::default(),
            step: DEFAULT_STEP,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Change {
    Preset(Preset),
    Base(Base),
    Step(u8),
}

impl Keybinds {
    pub(super) fn update(&mut self, change: Change) {
        match change {
            Change::Preset(preset) => self.preset = preset,
            Change::Base(base) => self.base = base,
            Change::Step(step) => self.step = step,
        }
    }

    /// The keystroke of `action`; none that the system keeps for itself,
    /// which cannot be bound.
    pub(crate) fn keystroke(&self, action: Action) -> Option<Keystroke> {
        let keys = action.entry().keys[self.preset as usize];
        Keystroke::parse_with(&written(keys, self.base), APPLE)
            .ok()
            .filter(|keystroke| keystroke.reserved(OS).is_none())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_preset_gives_each_action_a_key_of_its_own_no_system_keeps() {
        for (at, preset) in Preset::ALL.into_iter().enumerate() {
            assert_eq!(preset as usize, at);
            for base in Base::ALL {
                for apple in [false, true] {
                    let mut taken = HashSet::new();
                    for action in Action::ALL {
                        let keys = written(action.entry().keys[at], base);
                        let keystroke = Keystroke::parse_with(&keys, apple)
                            .unwrap_or_else(|error| panic!("{action:?}: {error}"));
                        for os in [Os::MacOs, Os::Windows, Os::Linux] {
                            let kept = keystroke.reserved(os);
                            assert!(kept.is_none(), "{keys} on {os:?}: {kept:?}");
                        }
                        assert!(taken.insert(keystroke), "{preset:?} has {keys} twice");
                    }
                }
            }
        }
    }

    #[test]
    fn every_action_is_listed() {
        let listed: usize = Section::ALL
            .into_iter()
            .map(|section| Action::of(section).count())
            .sum();
        assert_eq!(listed, Action::ALL.len());
    }
}
