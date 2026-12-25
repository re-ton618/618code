//! What a phone is told but what was said, as documents: a name and its fields,
//! as JSON has them. Who tells keeps what the other has of each, and tells of a
//! document only the fields that are others by now.
//!
//! So a field that one of the two does not know yet harms nothing: it is passed
//! on, kept and not read.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub(crate) type Fields = Map<String, Value>;

/// The documents one of the two has, by their names.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub(crate) struct Docs(BTreeMap<String, Fields>);

/// What is new of a document.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Change {
    pub(crate) name: String,
    /// The fields that are new or others.
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub(crate) set: Fields,
    /// Those that are gone.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) unset: Vec<String>,
    /// All of it is.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) gone: bool,
}

impl Docs {
    pub(crate) fn get(&self, name: &str) -> Option<&Fields> {
        self.0.get(name)
    }

    /// Those whose names begin so, by the rest of their names.
    pub(crate) fn all<'a>(&'a self, of: &'a str) -> impl Iterator<Item = (&'a str, &'a Fields)> {
        let all = self.0.range(of.to_owned()..);
        all.map_while(move |(name, fields)| Some((name.strip_prefix(of)?, fields)))
    }

    /// The document is `now` this: what there is to tell of that, if anything.
    pub(crate) fn is(&mut self, name: &str, now: Fields) -> Option<Change> {
        let known = self.0.get(name);
        let known = |field: &String| known.and_then(|of| of.get(field));
        let set = now
            .iter()
            .filter(|(field, value)| known(field) != Some(*value));
        let set: Fields = set
            .map(|(field, value)| (field.clone(), value.clone()))
            .collect();
        let had = self.0.get(name).into_iter().flat_map(Map::keys);
        let unset: Vec<String> = had
            .filter(|field| !now.contains_key(*field))
            .cloned()
            .collect();
        let is_new = !self.0.contains_key(name);
        self.0.insert(name.to_owned(), now);
        (is_new || !set.is_empty() || !unset.is_empty()).then(|| Change {
            name: name.to_owned(),
            set,
            unset,
            gone: false,
        })
    }

    /// Only these are there now: what there is to tell of the others.
    pub(crate) fn are_only(&mut self, names: &BTreeSet<String>) -> Vec<Change> {
        let gone = self.0.extract_if(.., |name, _| !names.contains(name));
        gone.map(|(name, _)| Change {
            name,
            gone: true,
            ..Change::default()
        })
        .collect()
    }

    /// Takes in what the other told.
    pub(crate) fn take(&mut self, change: Change) {
        let Change {
            name,
            set,
            unset,
            gone,
        } = change;
        if gone {
            self.0.remove(&name);
            return;
        }
        let fields = self.0.entry(name).or_default();
        for field in unset {
            fields.remove(&field);
        }
        fields.extend(set);
    }
}

/// What is told as a document.
pub(crate) fn fields(of: &impl Serialize) -> Fields {
    match serde_json::to_value(of) {
        Ok(Value::Object(fields)) => fields,
        _ => Fields::new(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn fields(of: Value) -> Fields {
        super::fields(&of)
    }

    #[test]
    fn only_the_fields_that_are_others_are_told_and_the_other_has_the_same_then() {
        let (mut here, mut there) = (Docs::default(), Docs::default());
        let mut tell = |name: &str, now: Value| {
            let change = here.is(name, fields(now));
            if let Some(change) = change.clone() {
                // As it goes over the line.
                let line = serde_json::to_string(&change).unwrap();
                there.take(serde_json::from_str(&line).unwrap());
            }
            assert_eq!(here, there);
            change
        };
        assert!(tell("thread/1", json!({})).is_some());
        assert!(tell("thread/1", json!({})).is_none());
        tell(
            "thread/1",
            json!({"title": "One", "doing": "Editing", "limit": 3}),
        );
        let change = tell("thread/1", json!({"title": "One", "doing": "Running"})).unwrap();
        assert_eq!(change.set, fields(json!({"doing": "Running"})));
        assert_eq!(change.unset, ["limit"]);
        assert!(tell("thread/1", json!({"title": "One", "doing": "Running"})).is_none());
        tell("thread/12", json!({"title": "Twelve"}));
        tell("usage", json!({"of": []}));

        let threads: Vec<_> = there.all("thread/").map(|(id, _)| id.to_owned()).collect();
        assert_eq!(threads, ["1", "12"]);
        let left = BTreeSet::from(["thread/12".to_owned(), "usage".to_owned()]);
        for gone in here.are_only(&left) {
            there.take(gone);
        }
        assert_eq!(here, there);
        assert!(there.get("thread/1").is_none() && there.get("thread/12").is_some());
    }
}
