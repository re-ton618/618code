//! OMP's files. The title is in a first line of its own, which is written
//! again in its place. A subagent has a file of its own, and a call outside
//! the conversation is an entry with what it was for.

use std::path::{Path, PathBuf};

use super::entries::{self, parse, take_in};
use super::{Agent, Names, Page, Reader};

pub(super) struct Omp;

const WANTED: [&[u8]; 4] = [b"title", b"title_change", b"session", b"model_usage"];

impl Reader for Omp {
    fn agent(&self) -> Agent {
        Agent::Omp
    }

    fn folder(&self, home: &Path) -> PathBuf {
        home.join(".omp/agent/sessions")
    }

    fn passes_over(&self, line: &[u8]) -> bool {
        entries::passes_over(line, &WANTED)
    }

    fn rewrites_first_line(&self) -> bool {
        true
    }

    fn read(&self, line: &[u8], page: &mut Page, names: &mut Names) {
        let Some(mut entry) = parse(line) else {
            return;
        };
        take_in(&mut entry, page, names);
        let title = entry.title.take().filter(|title| !title.is_empty());
        match (entry.kind.as_str(), title, &entry.usage) {
            // The header has the one it began with.
            ("session", Some(title), _) if page.title.is_empty() => page.title = title,
            ("title" | "title_change", Some(title), _) => page.title = title,
            ("model_usage", _, Some(usage)) => {
                let provider = entry.provider.as_deref().unwrap_or_default();
                let id = entry.model.as_deref().unwrap_or_default();
                let model = entries::model(names, provider, id);
                entries::aside(&entry, usage, model, page);
            }
            _ => {}
        }
    }
}
