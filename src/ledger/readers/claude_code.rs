//! Claude Code's files. An answer is written in several lines, one for each
//! part of it, and each of them tells of all the tokens; the copies in a
//! conversation that was resumed or forked have the same id. What it cost is
//! not with it. Now and then there is a line with the total so far, which
//! has the calls outside the conversation too, that no other line tells of.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::entries::{ASKED, Blocks, take_tools};
use super::{Agent, Call, Names, Page, Reader, Tokens, Total, kind, pages, time};

pub(super) struct ClaudeCode;

pub(super) const PROVIDER: &str = "anthropic";
/// The model of what Claude Code says by itself.
const NO_MODEL: &str = "<synthetic>";
const WANTED: [&[u8]; 5] = [
    b"assistant",
    b"ai-title",
    b"custom-title",
    b"last-prompt",
    b"cost-state",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    uuid: Option<String>,
    timestamp: Option<String>,
    session_id: Option<String>,
    cwd: Option<String>,
    ai_title: Option<String>,
    custom_title: Option<String>,
    last_prompt: Option<String>,
    message: Option<Message>,
    model_usage: Option<BTreeMap<String, Used>>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Usage>,
    #[serde(default)]
    content: Blocks,
    stop_reason: Option<String>,
}

#[derive(Deserialize)]
struct Usage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    cache_creation: Option<Kept>,
}

#[derive(Deserialize)]
struct Kept {
    #[serde(default)]
    ephemeral_1h_input_tokens: u64,
}

/// What a session used of a model so far.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
struct Used {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_input_tokens: u64,
    cache_creation_input_tokens: u64,
    cache_creation_ephemeral1h_input_tokens: u64,
    #[serde(rename = "costUSD")]
    cost: f64,
}

impl Reader for ClaudeCode {
    fn agent(&self) -> Agent {
        Agent::ClaudeCode
    }

    fn folder(&self, home: &Path) -> PathBuf {
        home.join(".claude/projects")
    }

    fn passes_over(&self, line: &[u8]) -> bool {
        // An answer begins with something else, its type is at the end.
        kind(line).is_some_and(|kind| !WANTED.contains(&kind))
    }

    fn read(&self, line: &[u8], page: &mut Page, names: &mut Names) {
        let Ok(line) = serde_json::from_slice::<Line>(line) else {
            return;
        };
        let at = line.timestamp.as_deref().and_then(time);
        if let Some(at) = at {
            page.heard(at);
        }
        if let Some(session) = line.session_id
            && page.session.is_empty()
        {
            page.session = session;
        }
        // It may change folders; the conversation is of the first.
        if let Some(folder) = line.cwd
            && page.folder.is_empty()
        {
            page.folder = folder;
        }
        match line.kind.as_str() {
            "ai-title" | "custom-title" => {
                if let Some(title) = line.custom_title.or(line.ai_title) {
                    page.title = title;
                }
            }
            "last-prompt" if page.asked.is_empty() => {
                let asked = line.last_prompt.unwrap_or_default();
                page.asked = crate::format::one_line(&asked, ASKED);
            }
            "assistant" => {
                if let Some(message) = line.message {
                    let entry = line.uuid.unwrap_or_default();
                    answered(message, &entry, at.unwrap_or(page.latest), page, names);
                }
            }
            "cost-state" => {
                for (model, used) in line.model_usage.unwrap_or_default() {
                    page.add_total(Total {
                        at: page.latest,
                        model: names.model(PROVIDER, &model),
                        tokens: Tokens {
                            input: used.input_tokens,
                            output: used.output_tokens,
                            cached: used.cache_read_input_tokens,
                            caching: used.cache_creation_input_tokens,
                            for_an_hour: used.cache_creation_ephemeral1h_input_tokens,
                        },
                        cost: pages::billionths(used.cost),
                    });
                }
            }
            _ => {}
        }
    }
}

fn answered(message: Message, entry: &str, at: i64, page: &mut Page, names: &mut Names) {
    let model = message.model.unwrap_or_default();
    let Some(usage) = message.usage.filter(|_| model != NO_MODEL) else {
        return;
    };
    let model = names.model(PROVIDER, &model);
    page.model = Some(model);
    let kept = usage.cache_creation.map(|of| of.ephemeral_1h_input_tokens);
    let mut call = Call {
        key: pages::key(message.id.as_deref(), entry, at),
        at,
        model,
        tokens: Tokens {
            input: usage.input_tokens,
            output: usage.output_tokens,
            cached: usage.cache_read_input_tokens,
            caching: usage.cache_creation_input_tokens,
            for_an_hour: kept.unwrap_or_default(),
        },
        ..Call::default()
    };
    take_tools(&mut call, message.content, names);
    page.add(call, message.stop_reason.as_deref() != Some("tool_use"));
}
