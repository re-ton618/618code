//! A window's tab groups as one line of text, which a saved layout holds
//! for each window ([`crate::storage`]).

use nsh_base::dock::DockNode;
use nsh_core::geometry::{Axis, Points, px};

use super::tabs::Kind;

type Decoded<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Splits inside splits a layout may hold.
const MAX_DEPTH: usize = 16;

/// A layout as one line: a split is `h(..)` (side by side) or `v(..)`
/// (stacked) of what it holds, each with its size in points after a colon
/// when it has one; a tab group is `t(..)` of its tabs' slugs, the one it
/// shows starred. `h(t(thread-1*,agents):420,t(settings*))`.
pub(crate) fn encode(node: &DockNode) -> String {
    match node {
        DockNode::Split {
            axis,
            children,
            sizes,
            ..
        } => {
            let children: Vec<String> = children
                .iter()
                .enumerate()
                .map(|(index, child)| match sizes.get(index).copied().flatten() {
                    Some(size) => format!("{}:{}", encode(child), size.0),
                    None => encode(child),
                })
                .collect();
            let axis = match axis {
                Axis::Horizontal => 'h',
                Axis::Vertical => 'v',
            };
            format!("{axis}({})", children.join(","))
        }
        DockNode::Tabs {
            panels,
            active_index,
            ..
        } => {
            let tabs: Vec<String> = panels
                .iter()
                .enumerate()
                .map(|(index, panel)| match index == *active_index {
                    true => format!("{panel}*"),
                    false => panel.to_string(),
                })
                .collect();
            format!("t({})", tabs.join(","))
        }
    }
}

/// The layout [`encode`] wrote. A tab may be open once, and every group
/// shows one of its tabs. One that a later version of the app has is passed
/// over.
pub(crate) fn decode(text: &str) -> Decoded<DockNode> {
    let mut decoder = Decoder {
        rest: text,
        seen: Vec::new(),
    };
    let node = decoder.node(0)?;
    if !decoder.rest.is_empty() {
        return Err("text after the layout".into());
    }
    Ok(node)
}

struct Decoder<'a> {
    rest: &'a str,
    /// The tabs read so far.
    seen: Vec<Kind>,
}

impl Decoder<'_> {
    fn take(&mut self, token: &str) -> bool {
        match self.rest.strip_prefix(token) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn node(&mut self, depth: usize) -> Decoded<DockNode> {
        if depth > MAX_DEPTH {
            return Err("splits nested too deep".into());
        }
        if self.take("t(") {
            return self.tabs();
        }
        let axis = if self.take("h(") {
            Axis::Horizontal
        } else if self.take("v(") {
            Axis::Vertical
        } else {
            return Err("expected a split or a tab group".into());
        };
        let mut children = Vec::new();
        let mut sizes = Vec::new();
        while !self.take(")") {
            if !children.is_empty() && !self.take(",") {
                return Err("expected , or ) in a split".into());
            }
            children.push(self.node(depth + 1)?);
            sizes.push(match self.take(":") {
                true => Some(self.size()?),
                false => None,
            });
        }
        Ok(DockNode::Split {
            id: None,
            axis,
            children,
            sizes,
        })
    }

    fn tabs(&mut self) -> Decoded<DockNode> {
        let (tabs, rest) = self.rest.split_once(')').ok_or("unclosed tab group")?;
        self.rest = rest;
        let mut panels = Vec::new();
        let mut shown = None;
        let mut showed_another = false;
        for slug in tabs.split(',') {
            let (slug, starred) = match slug.strip_suffix('*') {
                Some(slug) => (slug, true),
                None => (slug, false),
            };
            if slug.is_empty() {
                return Err("a tab without a name".into());
            }
            let Some(kind) = Kind::from_slug(slug) else {
                log::warn!("618code: a tab that is not known is passed over: {slug}");
                showed_another |= starred;
                continue;
            };
            if self.seen.contains(&kind) {
                return Err("duplicate tab kind".into());
            }
            self.seen.push(kind);
            if starred && shown.replace(panels.len()).is_some() {
                return Err("a tab group shows one tab".into());
            }
            panels.push(kind.panel());
        }
        Ok(DockNode::Tabs {
            id: None,
            panels,
            active_index: shown
                .or(showed_another.then_some(0))
                .ok_or("a tab group shows one tab")?,
        })
    }

    fn size(&mut self) -> Decoded<Points> {
        let end = self.rest.find([',', ')']).ok_or("unclosed split")?;
        let (number, rest) = self.rest.split_at(end);
        self.rest = rest;
        let size: f32 = number.parse()?;
        if !size.is_finite() || size <= 0.0 {
            return Err("a size is a positive number".into());
        }
        Ok(px(size))
    }
}

#[cfg(test)]
mod tests {
    use super::{decode, encode};
    use crate::model::tabs::State;

    /// The layout as the workspace keeps it, tidied.
    fn tidied(layout: &str) -> String {
        encode(&State::from_node(&decode(layout).unwrap()).layout().center)
    }

    #[test]
    fn split_single_and_empty_workspaces_round_trip() {
        for layout in [
            "h(t(thread-4,thread-1*,agents))",
            "h(t(thread-1*,thread-3):412.5,v(t(thread-2*),t(settings*,thread-5):300))",
            "v(t(thread-1*),t(settings*))",
            "h()",
        ] {
            assert_eq!(tidied(layout), layout);
        }
    }

    #[test]
    fn a_layout_is_tidied_as_it_is_read() {
        // A split of one, and a split in a split of its own direction.
        assert_eq!(tidied("v(h(t(thread-1*)))"), "v(t(thread-1*))");
        assert_eq!(
            tidied("h(t(thread-1*),h(t(thread-3*),t(settings*)))"),
            "h(t(thread-1*),t(thread-3*),t(settings*))"
        );
        // A lone group sits in the root split.
        assert_eq!(tidied("t(thread-1*,agents)"), "h(t(thread-1*,agents))");
        // Tabs of a later version are not known here.
        assert_eq!(
            tidied("h(t(agents,library*,settings):300,t(library*):200,t(library,usage*))"),
            "h(t(agents*,settings):300,t(usage*))"
        );
        assert_eq!(tidied("h(t(library*))"), "h()");
    }

    #[test]
    fn rejects_layouts_that_are_not_a_workspace() {
        for layout in [
            "",
            "x(t(thread-1*))",
            "h(t(thread-1*)",
            "h(t(thread-1*)))",
            "h(t(thread-1*) t(thread-3*))",
            "h(t(thread-1*),)",
            "h(t())",
            "h(t(thread-1))",
            "h(t(thread-1*,thread-3*))",
            "h(t(thread-1*,thread-1))",
            "h(t(thread-1*),t(thread-1*))",
            "h(t(thread-1*):wide,t(thread-3*))",
            "h(t(thread-1*):-4,t(thread-3*))",
            "h(t(thread-1*):inf,t(thread-3*))",
            &format!("{}t(thread-1*){}", "h(".repeat(40), ")".repeat(40)),
        ] {
            assert!(decode(layout).is_err(), "accepted {layout:?}");
        }
    }
}
