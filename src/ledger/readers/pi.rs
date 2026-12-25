//! Pi's files. The title is an entry, and so is a call outside the
//! conversation; that of a summary is with it, and does not say its model.

use std::path::{Path, PathBuf};

use super::entries::{self, parse, take_in};
use super::{Agent, Names, Page, Reader};

pub(super) struct Pi;

const WANTED: [&[u8]; 6] = [
    b"session",
    b"session_info",
    b"model_change",
    b"usage",
    b"compaction",
    b"branch_summary",
];

impl Reader for Pi {
    fn agent(&self) -> Agent {
        Agent::Pi
    }

    fn folder(&self, home: &Path) -> PathBuf {
        home.join(".pi/agent/sessions")
    }

    fn passes_over(&self, line: &[u8]) -> bool {
        entries::passes_over(line, &WANTED)
    }

    fn read(&self, line: &[u8], page: &mut Page, names: &mut Names) {
        let Some(mut entry) = parse(line) else {
            return;
        };
        take_in(&mut entry, page, names);
        let id = entry.model.as_deref().or(entry.model_id.as_deref());
        let named = entry.provider.as_deref().zip(id);
        let model = named.map(|(provider, id)| entries::model(names, provider, id));
        match (entry.kind.as_str(), &entry.usage) {
            ("session_info", _) => {
                if let Some(title) = entry.name.take().filter(|title| !title.is_empty()) {
                    page.title = title;
                }
            }
            ("model_change", _) => page.model = model.or(page.model),
            ("usage" | "compaction" | "branch_summary", Some(usage)) => {
                if let Some(model) = model.or(page.model) {
                    entries::aside(&entry, usage, model, page);
                }
            }
            _ => {}
        }
    }
}
