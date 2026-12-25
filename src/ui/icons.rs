//! The app's icons: line glyphs on a 24 × 24 grid, drawn in the text color.

use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Icon {
    Settings,
    /// The window buttons the app draws (none on macOS).
    Minimize,
    Maximize,
    Close,
    Add,
    Search,
    /// A tick: done, or what takes what a row offers.
    Check,
    /// Down and to the right: what opens or unfolds that way.
    ChevronDown,
    ChevronRight,
    /// A window with a column at its left.
    Sidebar,
    Send,
    /// Down, and off into what goes on at the right.
    Steer,
    /// Lines, and one more under them.
    Queue,
    /// Filled: an outline of its size is a box to tick.
    Stop,
    /// A paper clip.
    Attach,
    Folder,
    /// The same with a plus in it.
    AddFolder,
    Terminal,
    File,
    /// A pencil.
    Edit,
    Warning,
    /// A question mark.
    Question,
    /// Four panes: every thread at once.
    Agents,
    /// A pane under another: what an agent handed work to.
    Subagents,
    /// How much of a limit is used up.
    Gauge,
    /// What an agent thinks: a bulb.
    Thinking,
    /// The model an agent runs: a chip.
    Model,
    /// A window with a pane at its right half.
    Beside,
    /// Two angle brackets: an editor.
    Code,
    /// Filled, as its outline has no room inside.
    Microphone,
    /// A loudspeaker with a wave before it.
    Speaker,
    ChevronUp,
    /// Filled, as what stops it is.
    Play,
    /// An arrow that turns back: what was put away is there again.
    Restore,
    ChevronLeft,
    /// A bell with a line through it.
    Muted,
    /// A shield with a question mark in it.
    AskFirst,
    /// A lock that is open.
    Unlocked,
    /// Three squares in a row: what more there is to do.
    More,
    /// A phone, held upright.
    Phone,
    /// A shield with a question mark in it.
    AskFirst,
    /// A lock that is open.
    Unlocked,
    /// The marks of the agents, filled as their makers have them: from
    /// `omp.sh/favicon.svg`…
    Omp,
    /// …and `pi.dev/favicon.svg`.
    Pi,
}

impl Icon {
    fn paths(self) -> &'static str {
        match self {
            Self::Settings => {
                r#"<path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>"#
            }
            Self::Minimize => r#"<path d="M5 12h14"/>"#,
            Self::Maximize => r#"<rect x="5" y="5" width="14" height="14"/>"#,
            Self::Close => r#"<path d="M18 6 6 18M6 6l12 12"/>"#,
            Self::Add => r#"<path d="M12 5v14M5 12h14"/>"#,
            Self::Search => r#"<circle cx="11" cy="11" r="7"/><path d="m21 21-4.35-4.35"/>"#,
            Self::Check => r#"<path d="M20 6 9 17l-5-5"/>"#,
            Self::ChevronDown => r#"<path d="m6 9 6 6 6-6"/>"#,
            Self::ChevronRight => r#"<path d="m9 18 6-6-6-6"/>"#,
            Self::Sidebar => r#"<path d="M3 4h18v16H3zM9 4v16"/>"#,
            Self::Send => r#"<path d="M12 20V4M5 11l7-7 7 7"/>"#,
            Self::Steer => r#"<path d="M5 4v11h15M15 10l5 5-5 5"/>"#,
            Self::Queue => r#"<path d="M4 5h16M4 11h16M4 17h7M17 14v6M14 17h6"/>"#,
            Self::Stop => r#"<path d="M4 4h16v16H4z" fill="currentColor"/>"#,
            Self::Attach => {
                r#"<path d="m20 11-8.5 8.5a5 5 0 0 1-7-7L13 4a3.3 3.3 0 0 1 4.7 4.7l-8.5 8.5a1.7 1.7 0 0 1-2.4-2.4L15 6.700"/>"#
            }
            Self::Folder => r#"<path d="M3 5h6l3 3h9v11H3z"/>"#,
            Self::AddFolder => r#"<path d="M3 5h6l3 3h9v11H3zM12 10.500v6M9 13.500h6"/>"#,
            Self::Terminal => r#"<path d="m5 7 5 5-5 5M12 18h7"/>"#,
            Self::File => r#"<path d="M14 3H5v18h14V8zM14 3v5h5"/>"#,
            Self::Edit => r#"<path d="M4 20v-4L16 4l4 4L8 20zM13 7l4 4"/>"#,
            Self::Warning => r#"<path d="M12 3 2 21h20zM12 10v5M12 18v.01"/>"#,
            Self::Question => {
                r#"<path d="M8 8a4 4 0 1 1 6 3.500c-1.300.8-2 1.500-2 3.500M12 19v.01"/>"#
            }
            Self::Agents => r#"<path d="M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z"/>"#,
            Self::Subagents => r#"<path d="M4 3h7v7H4zM14 14h7v7h-7zM7.500 10v7.500H14"/>"#,
            Self::Gauge => r#"<path d="M5 19a9 9 0 1 1 14 0M12 14l4-5"/>"#,
            Self::Thinking => r#"<path d="M9 18h6M10 21h4M8.500 15a6 6 0 1 1 7 0"/>"#,
            Self::Model => {
                r#"<path d="M6 6h12v12H6zM9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 15h4M18 9h4M18 15h4"/>"#
            }
            Self::Beside => r#"<path d="M3 4h18v16H3zM12 4v16"/>"#,
            Self::Code => r#"<path d="m8 6-6 6 6 6M16 6l6 6-6 6"/>"#,
            Self::Microphone => {
                r#"<path d="M9.500 3h5v9h-5z" fill="currentColor"/><path d="M4 11v6h16v-6M12 17v5"/>"#
            }
            Self::Speaker => r#"<path d="M3 9v6h4l6 5V4L7 9zM19 8v8"/>"#,
            Self::ChevronUp => r#"<path d="m6 15 6-6 6 6"/>"#,
            Self::Play => r#"<path d="M6 4v16l14-8z" fill="currentColor"/>"#,
            Self::Restore => r#"<path d="M9 4 4 9l5 5M4 9h16v11H9"/>"#,
            Self::ChevronLeft => r#"<path d="m15 6-6 6 6 6"/>"#,
            Self::Muted => {
                r#"<path d="M9 5a5 5 0 0 1 8 4v6l2 2M15 17H5l2-2V9M10 21h4M3 3l18 18"/>"#
            }
            Self::AskFirst => {
                r#"<path d="M12 2 3 5v7c0 5 4 8.500 9 10 5-1.500 9-5 9-10V5z"/><path d="M9.500 9a2.500 2.500 0 1 1 3.500 2.300c-.7.400-1 .9-1 1.900M12 16.700v.01" stroke-width="1.700"/>"#
            }
            Self::Unlocked => r#"<path d="M5 11h14v10H5zM8 11V7a4 4 0 0 1 7.700-1.500"/>"#,
            Self::More => {
                r#"<path d="M3 10h4v4H3zM10 10h4v4h-4zM17 10h4v4h-4z" fill="currentColor" stroke="none"/>"#
            }
            Self::Phone => r#"<path d="M6 2h12v20H6zM11 18h2"/>"#,
            Self::AskFirst => {
                r#"<path d="M12 2 3 5v7c0 5 4 8.500 9 10 5-1.500 9-5 9-10V5z"/><path d="M9.500 9a2.500 2.500 0 1 1 3.500 2.300c-.7.400-1 .9-1 1.900M12 16.700v.01" stroke-width="1.700"/>"#
            }
            Self::Unlocked => r#"<path d="M5 11h14v10H5zM8 11V7a4 4 0 0 1 7.700-1.500"/>"#,
            Self::Omp => {
                r#"<path d="M2 2.700h20v4h-4v14.700h-4V6.700h-4v9.800H6V6.700H2z" fill="currentColor" stroke="none"/>"#
            }
            Self::Pi => {
                r#"<path d="M4 4h12v8h-4V8H8v4h4v4H8v4H4zM16 12h4v8h-4z" fill="currentColor" stroke="none"/>"#
            }
        }
    }

    fn markup(self) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="square" stroke-linejoin="miter">{}</svg>"#,
            self.paths()
        )
    }

    /// The glyph, `size` points square, in its text color.
    pub(crate) fn view(self, size: f32) -> Svg {
        svg(ImageSrc::svg_markup(&self.markup()))
            .w(px(size))
            .h(px(size))
            .flex_shrink_0()
    }
}
