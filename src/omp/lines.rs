//! The lines an agent's process writes, as what they say.
//!
//! With all that a shell command has done and printed so far OMP sends a
//! `trace` of it, for its own terminal to draw, some 25 times a second: a loop
//! that printed 5 KB came to 144 MB. The app shows none of that, so it is
//! passed over as a line is read, and never made. So are the `diagnostics` of a
//! request, nearly half of what Pi keeps of a conversation, and the lines of the
//! files of both are read the same.

use std::fmt;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

/// Whether what a line calls so is on the way to the `details` of a message or
/// of what a tool came to: as it runs and ends, in a conversation as it was
/// kept, and all that of a subagent. Whose they are is not looked at: a `trace`
/// of any tool's or extension's own goes too, which nothing here reads. What a
/// tool is called with is on no such way, and is kept whole.
fn leads_on(key: &str) -> bool {
    matches!(
        key,
        "partialResult"
            | "result"
            | "message"
            | "messages"
            | "toolResults"
            | "data"
            | "entries"
            | "payload"
            | "event"
    )
}

/// Reads the lines, and puts together what is too long for one of the protocol.
#[derive(Default)]
pub(super) struct Chunks(Vec<u8>);

impl Chunks {
    /// What `line` says, unless it is a part of something with more to come.
    pub(super) fn read(&mut self, line: &[u8]) -> serde_json::Result<Option<Value>> {
        let said = parse(line)?;
        if said["type"] != "rpc_chunk" {
            return Ok(Some(said));
        }
        Ok(self.whole(&said))
    }

    fn whole(&mut self, part: &Value) -> Option<Value> {
        let (index, count) = (part["index"].as_u64()?, part["count"].as_u64()?);
        if index == 0 {
            self.0.clear();
        }
        let data = part["data"].as_str()?;
        BASE64_STANDARD.decode_vec(data, &mut self.0).ok()?;
        if index + 1 < count {
            return None;
        }
        parse(&std::mem::take(&mut self.0))
            .inspect_err(|error| log::warn!("618code: OMP was cut short: {error}"))
            .ok()
    }
}

/// The JSON in `line`, with nothing in the traces of tools and in the
/// `diagnostics` of requests.
pub(crate) fn parse(line: &[u8]) -> serde_json::Result<Value> {
    let mut from = serde_json::Deserializer::from_slice(line);
    let said = At::Way.deserialize(&mut from)?;
    from.end()?;
    Ok(said)
}

/// Where in a line something is, which is read as a [`Value`].
#[derive(Clone, Copy)]
enum At {
    /// The line itself, or what [`leads_on`] in it.
    Way,
    Details,
}

impl<'de> DeserializeSeed<'de> for At {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<Value, D::Error> {
        from.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for At {
    type Value = Value;

    fn expecting(&self, to: &mut fmt::Formatter) -> fmt::Result {
        to.write_str("JSON")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut of: A) -> Result<Value, A::Error> {
        let mut all = Map::new();
        while let Some(key) = of.next_key::<String>()? {
            let value = match self {
                // That there was one still tells a result with details from
                // one without.
                Self::Details if key == "trace" => {
                    of.next_value::<IgnoredAny>()?;
                    Value::Null
                }
                Self::Way if key == "diagnostics" => {
                    of.next_value::<IgnoredAny>()?;
                    Value::Null
                }
                Self::Way if key == "details" => of.next_value_seed(Self::Details)?,
                Self::Way if leads_on(&key) => of.next_value_seed(self)?,
                _ => of.next_value()?,
            };
            all.insert(key, value);
        }
        Ok(all.into())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut of: A) -> Result<Value, A::Error> {
        let mut all = Vec::new();
        while let Some(one) = of.next_element_seed(self)? {
            all.push(one);
        }
        Ok(all.into())
    }

    fn visit_str<E>(self, of: &str) -> Result<Value, E> {
        Ok(of.into())
    }

    fn visit_bool<E>(self, of: bool) -> Result<Value, E> {
        Ok(of.into())
    }

    fn visit_u64<E>(self, of: u64) -> Result<Value, E> {
        Ok(of.into())
    }

    fn visit_i64<E>(self, of: i64) -> Result<Value, E> {
        Ok(of.into())
    }

    fn visit_f64<E>(self, of: f64) -> Result<Value, E> {
        Ok(of.into())
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A line that says it in two parts.
    fn in_parts(said: &Value) -> [String; 2] {
        let bytes = said.to_string().into_bytes();
        let (first, second) = bytes.split_at(9);
        let part = |index, data: &[u8]| {
            let part = json!({
                "type": "rpc_chunk", "chunkId": "1", "index": index, "count": 2,
                "byteLength": bytes.len(), "data": BASE64_STANDARD.encode(data),
            });
            part.to_string()
        };
        [part(0, first), part(1, second)]
    }

    #[test]
    fn what_comes_in_parts_is_put_together() {
        let said = json!({ "type": "response", "data": "a long one" });
        let [first, second] = in_parts(&said);
        let mut chunks = Chunks::default();
        assert_eq!(chunks.read(first.as_bytes()).unwrap(), None);
        assert_eq!(chunks.read(second.as_bytes()).unwrap(), Some(said));
        let other = json!({ "type": "ready" });
        let read = chunks.read(other.to_string().as_bytes());
        assert_eq!(read.unwrap(), Some(other));
    }

    /// Every place OMP sends one in, as it was recorded.
    #[test]
    fn the_trace_of_a_tool_is_passed_over_wherever_omp_puts_it() {
        let places = |trace: Value| {
            let result = json!({
                "content": [{ "type": "text", "text": "a" }],
                "details": { "trace": trace, "wallTimeMs": 1.5 },
            });
            let kept = json!([{ "type": "message", "message": result }]);
            let event = json!({ "type": "tool_execution_update", "partialResult": result });
            [
                event.clone(),
                json!({ "type": "tool_execution_end", "result": result }),
                json!({ "type": "message_end", "message": result }),
                json!({ "type": "agent_end", "messages": [result, result] }),
                json!({ "type": "response", "data": { "entries": kept } }),
                json!({ "type": "response", "data": { "messages": [result] } }),
                json!({ "type": "subagent_event", "payload": { "event": event } }),
                json!({
                    "type": "subagent_event",
                    "payload": { "event": { "type": "turn_end", "toolResults": [result] } },
                }),
            ]
        };
        let trace = json!({ "steps": [{ "line": "echo", "out": "a\n" }], "trace": {} });
        for (sent, without) in places(trace).iter().zip(places(Value::Null)) {
            let mut chunks = Chunks::default();
            let read = chunks.read(sent.to_string().as_bytes()).unwrap();
            assert_eq!(read.as_ref(), Some(&without));
            let [first, second] = in_parts(sent);
            chunks.read(first.as_bytes()).unwrap();
            let read = chunks.read(second.as_bytes()).unwrap();
            assert_eq!(read, Some(without));
        }
    }

    #[test]
    fn so_are_the_diagnostics_of_a_request() {
        let args = json!({ "diagnostics": [1] });
        let entry = |of: Value| {
            let content = [json!({ "type": "toolCall", "arguments": args })];
            let message = json!({ "content": content, "details": args, "diagnostics": of });
            json!({ "type": "message", "id": "a", "message": message })
        };
        let kept = entry(json!([{ "type": "retry", "details": { "at": 1 } }])).to_string();
        assert_eq!(parse(kept.as_bytes()).unwrap(), entry(Value::Null));
    }

    #[test]
    fn what_an_agent_calls_a_trace_itself_is_kept() {
        let args = json!({ "details": { "trace": [1, -2, 0.5] }, "trace": "me" });
        let called = json!({ "type": "toolCall", "name": "any", "arguments": args });
        for said in [
            json!({ "type": "tool_execution_start", "args": args, "trace": true }),
            json!({ "type": "message_end", "message": { "content": [called], "trace": null } }),
            json!({ "result": { "details": { "diff": { "trace": "a" }, "files": [args] } } }),
        ] {
            let read = Chunks::default().read(said.to_string().as_bytes());
            assert_eq!(read.unwrap(), Some(said));
        }
    }

    #[test]
    fn a_line_that_was_cut_says_nothing() {
        let line = r#"{"type":"a","result":{"details":{"trace":[{"b":"c"}],"d":1}}}"#;
        let mut chunks = Chunks::default();
        for end in 1..line.len() {
            assert!(chunks.read(&line.as_bytes()[..end]).is_err(), "{end}");
        }
        assert!(chunks.read(format!("{line}{line}").as_bytes()).is_err());
        assert!(chunks.read(format!("{line}\n").as_bytes()).is_ok());
    }
}
