//! The files of OMP and Pi, which come of one program and are nearly the
//! same: a header, then an entry a line, each with an id. What a call used
//! is with the message that came of it, together with what it cost.

use std::fmt;

use serde::Deserialize;
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

use super::work::{self, Given};
use super::{Call, Cost, Names, Page, Tokens, claude_code, kind, pages, time, word_after};

/// How much of what was asked first stands for a title.
pub(super) const ASKED: usize = 80;
/// How far into a line the role of its message is.
const HEAD: usize = 512;
const ROLE: &[u8] = b"\"message\":{\"role\":\"";
/// What the provider is called of models that are run through Claude Code.
const THROUGH_CLAUDE_CODE: &str = "claude-code";

/// An entry of any type, with what is of use here.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Entry {
    #[serde(rename = "type")]
    pub(super) kind: String,
    #[serde(default)]
    pub(super) id: String,
    pub(super) timestamp: Option<String>,
    // The header's.
    cwd: Option<String>,
    continuation_of: Option<String>,
    branch_of: Option<String>,
    pub(super) title: Option<String>,
    pub(super) name: Option<String>,
    message: Option<Message>,
    // Those of a call outside the conversation.
    pub(super) provider: Option<String>,
    pub(super) model: Option<String>,
    pub(super) model_id: Option<String>,
    pub(super) usage: Option<Usage>,
    duration: Option<f64>,
    ttft: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    role: String,
    provider: Option<String>,
    model: Option<String>,
    usage: Option<Usage>,
    #[serde(default)]
    content: Blocks,
    stop_reason: Option<String>,
    response_id: Option<String>,
    timestamp: Option<i64>,
    /// OMP's name and Pi's for how long it took.
    #[serde(alias = "durationMs")]
    duration: Option<f64>,
    ttft: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Usage {
    #[serde(default)]
    input: u64,
    #[serde(default)]
    output: u64,
    #[serde(default)]
    cache_read: u64,
    #[serde(default)]
    cache_write: u64,
    /// Pi's name for what is kept for an hour, and where OMP has it.
    #[serde(default, rename = "cacheWrite1h")]
    for_an_hour: u64,
    cttl: Option<Kept>,
    cost: Option<Dollars>,
}

#[derive(Deserialize)]
struct Kept {
    #[serde(default, rename = "ephemeral1h")]
    for_an_hour: u64,
}

#[derive(Deserialize)]
struct Dollars {
    #[serde(default)]
    output: f64,
    #[serde(default)]
    total: f64,
}

/// What is of use of what is in a message.
#[derive(Default)]
pub(super) struct Blocks {
    /// The tools it uses.
    tools: Vec<Block>,
    /// The first words in it.
    says: String,
}

#[derive(Deserialize)]
pub(super) struct Block {
    #[serde(rename = "type")]
    pub(super) kind: String,
    pub(super) name: Option<String>,
    text: Option<String>,
    /// The two names of what the tool is given.
    #[serde(default, alias = "input")]
    pub(super) arguments: Given,
}

/// Whether the line has no call and nothing of the conversation.
pub(super) fn passes_over(line: &[u8], wanted: &[&[u8]]) -> bool {
    let Some(kind) = kind(line) else {
        return false;
    };
    if kind != b"message" {
        return !wanted.contains(&kind);
    }
    let head = &line[..line.len().min(HEAD)];
    let role = head.windows(ROLE.len()).position(|part| part == ROLE);
    let role = role.and_then(|at| word_after(&line[at..], ROLE));
    role.is_some_and(|role| role != b"assistant" && role != b"user")
}

pub(super) fn parse(line: &[u8]) -> Option<Entry> {
    serde_json::from_slice(line).ok()
}

/// Takes in what the entries of both agents have in common.
pub(super) fn take_in(entry: &mut Entry, page: &mut Page, names: &mut Names) {
    let at = entry.timestamp.as_deref().and_then(time);
    if let Some(at) = at {
        page.heard(at);
    }
    match entry.kind.as_str() {
        "session" => {
            page.session = std::mem::take(&mut entry.id);
            page.folder = entry.cwd.take().unwrap_or_default();
            let on = entry.continuation_of.take();
            page.goes_on_with = on.or_else(|| entry.branch_of.take());
        }
        "message" => {
            let Some(message) = entry.message.take() else {
                return;
            };
            if message.role == "assistant" {
                answered(&entry.id, message, at, page, names);
            } else if page.asked.is_empty() {
                page.asked = crate::format::one_line(&message.content.says, ASKED);
            }
        }
        _ => {}
    }
}

/// The number of the model, which is its maker's whoever runs it.
pub(super) fn model(names: &mut Names, provider: &str, id: &str) -> u16 {
    let provider = match provider {
        THROUGH_CLAUDE_CODE => claude_code::PROVIDER,
        _ => provider,
    };
    names.model(provider, id)
}

/// An answer of the model's in the conversation.
fn answered(id: &str, message: Message, at: Option<i64>, page: &mut Page, names: &mut Names) {
    let Some(usage) = message.usage else {
        return;
    };
    let provider = message.provider.as_deref().unwrap_or_default();
    let model = model(
        names,
        provider,
        message.model.as_deref().unwrap_or_default(),
    );
    page.model = Some(model);
    let at = message.timestamp.or(at).unwrap_or(page.latest);
    let mut call = Call {
        key: pages::key(message.response_id.as_deref(), id, at),
        at,
        model,
        took: message.duration.unwrap_or_default() as u32,
        first: message.ttft.unwrap_or_default() as u32,
        ..usage.call()
    };
    take_tools(&mut call, message.content, names);
    page.add(call, message.stop_reason.as_deref() != Some("toolUse"));
}

/// Notes which tools the call used, and what kind of work that is.
pub(super) fn take_tools(call: &mut Call, blocks: Blocks, names: &mut Names) {
    for Block {
        name, arguments, ..
    } in blocks.tools
    {
        let name = name.unwrap_or_default();
        call.marks |= work::marks(&name, &arguments);
        call.tools.push(names.tool(&name));
    }
}

/// A call outside the conversation, of the model `model` names.
pub(super) fn aside(entry: &Entry, usage: &Usage, model: u16, page: &mut Page) {
    let at = entry.timestamp.as_deref().and_then(time);
    let at = at.unwrap_or(page.latest);
    page.add_aside(Call {
        key: pages::key(None, &entry.id, at),
        at,
        model,
        took: entry.duration.unwrap_or_default() as u32,
        first: entry.ttft.unwrap_or_default() as u32,
        ..usage.call()
    });
}

impl Usage {
    /// The tokens and the cost of a call that used this.
    fn call(&self) -> Call {
        let kept = self.cttl.as_ref().map_or(0, |of| of.for_an_hour);
        let tokens = Tokens {
            input: self.input,
            output: self.output,
            cached: self.cache_read,
            caching: self.cache_write,
            for_an_hour: self.for_an_hour.max(kept),
        };
        // Nothing for tokens is what a price that is not known comes to.
        let told = self.cost.as_ref().filter(|cost| cost.total > 0.0);
        Call {
            tokens,
            cost: told.map(|cost| Cost {
                all: pages::billionths(cost.total),
                read: pages::billionths((cost.total - cost.output).max(0.0)),
            }),
            ..Call::default()
        }
    }
}

impl<'de> Deserialize<'de> for Blocks {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Tools;
        impl<'de> Visitor<'de> for Tools {
            type Value = Blocks;

            fn expecting(&self, to: &mut fmt::Formatter) -> fmt::Result {
                to.write_str("what a message has in it")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut of: A) -> Result<Blocks, A::Error> {
                let mut blocks = Blocks::default();
                while let Some(block) = of.next_element::<Block>()? {
                    match block.kind.as_str() {
                        "toolCall" | "tool_use" => blocks.tools.push(block),
                        "text" if blocks.says.is_empty() => {
                            blocks.says = block.text.unwrap_or_default();
                        }
                        _ => {}
                    }
                }
                Ok(blocks)
            }

            fn visit_str<E>(self, says: &str) -> Result<Blocks, E> {
                Ok(Blocks {
                    says: says.to_owned(),
                    ..Blocks::default()
                })
            }
        }
        from.deserialize_any(Tools)
    }
}

impl<'de> Deserialize<'de> for Given {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Arguments;
        impl<'de> Visitor<'de> for Arguments {
            type Value = Given;

            fn expecting(&self, to: &mut fmt::Formatter) -> fmt::Result {
                to.write_str("what a tool is given")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut of: A) -> Result<Given, A::Error> {
                let mut given = Given::default();
                while let Some(name) = of.next_key::<String>()? {
                    let to = match name.as_str() {
                        "command" | "code" => &mut given.command,
                        "path" | "file_path" => &mut given.path,
                        _ => {
                            of.next_value::<IgnoredAny>()?;
                            continue;
                        }
                    };
                    // Another tool may mean something else by it.
                    if let Value::String(text) = of.next_value()? {
                        *to = text;
                    }
                }
                Ok(given)
            }

            fn visit_unit<E>(self) -> Result<Given, E> {
                Ok(Given::default())
            }

            fn visit_str<E>(self, _: &str) -> Result<Given, E> {
                Ok(Given::default())
            }
        }
        from.deserialize_any(Arguments)
    }
}
