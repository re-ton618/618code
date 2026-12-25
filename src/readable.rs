//! What an earlier run kept, read as far as this build can. A later build may
//! have written it: with an agent that is not known here, or anything else in a
//! place where this one expects something of its own. That takes along as
//! little as it can: a field has its default then, an entry of a list is passed
//! over, and all else is there ([`read`], [`List`]). Whether anything was left
//! out is noted meanwhile ([`watched`]), as saving again would lose it.

use std::cell::Cell;

use serde::de::DeserializeOwned;
use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// What is kept as an object. Its fields can be read one by one, so all but
/// those it needs have a default.
pub(crate) trait Readable: DeserializeOwned {
    /// Without what these say it would be something else than what was kept:
    /// where one cannot be read, all of it is passed over.
    const NEEDS: &'static [&'static str] = &[];
    /// Whether one in a list that is passed over is saved again as it is
    /// ([`List::unread`]).
    const GOES_ON: bool = false;
}

/// What was left out of something that was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub(crate) enum LeftOut {
    #[default]
    Nothing,
    /// Only what is saved again as it is.
    Kept,
    /// Something that is gone once this is saved.
    Lost,
}

thread_local! {
    /// The most that was left out so far: what is read has no way to say so.
    static LEFT_OUT: Cell<LeftOut> = const { Cell::new(LeftOut::Nothing) };
}

fn leave_out(what: LeftOut) {
    LEFT_OUT.set(LEFT_OUT.get().max(what));
}

/// What `reads` gives, and what was left out of that.
pub(crate) fn watched<T>(reads: impl FnOnce() -> T) -> (T, LeftOut) {
    let before = LEFT_OUT.take();
    let read = reads();
    (read, LEFT_OUT.replace(before))
}

/// As much as can be read of what was `saved`; none where it would be
/// something else without the rest.
pub(crate) fn read<T: Readable>(saved: &Value) -> Option<T> {
    let why = match T::deserialize(saved) {
        Ok(read) => return Some(read),
        Err(why) => why,
    };
    log::warn!("618code: something that was kept cannot be read whole: {why}");
    let (mut needed, others): (Map<_, _>, Vec<_>) = {
        let fields = saved.as_object()?.iter();
        let (needed, others) =
            fields.partition::<Vec<_>, _>(|(name, _)| T::NEEDS.contains(&name.as_str()));
        let own = |(name, value): (&String, &Value)| (name.clone(), value.clone());
        (needed.into_iter().map(own).collect(), others)
    };
    T::deserialize(&needed).ok()?;
    let mut readable = Vec::new();
    for (name, value) in others {
        needed.insert(name.clone(), value.clone());
        if T::deserialize(&needed).is_ok() {
            readable.push((name, value));
        } else {
            leave_out(LeftOut::Lost);
        }
        needed.remove(name);
    }
    for (name, value) in readable {
        needed.insert(name.clone(), value.clone());
    }
    T::deserialize(&needed).ok()
}

/// For a field that has fields of its own: not all of them are to go with one.
pub(crate) fn fields<'de, D, T>(from: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Readable + Default,
{
    let saved = Value::deserialize(from)?;
    Ok(read(&saved).unwrap_or_else(|| {
        leave_out(LeftOut::Lost);
        T::default()
    }))
}

/// A list that is kept, each entry read by itself.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct List<T> {
    pub(crate) read: Vec<T>,
    pub(crate) unread: Unread,
}

/// The entries of a list that were passed over, as they were kept, each with
/// its place there.
pub(crate) type Unread = Vec<(usize, Value)>;

impl<T> Default for List<T> {
    fn default() -> Self {
        Vec::new().into()
    }
}

impl<T> From<Vec<T>> for List<T> {
    fn from(read: Vec<T>) -> Self {
        Self {
            read,
            unread: Vec::new(),
        }
    }
}

impl<T: Serialize> Serialize for List<T> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let mut list = to.serialize_seq(Some(self.read.len() + self.unread.len()))?;
        let mut unread = self.unread.iter().peekable();
        let mut at = 0;
        for entry in &self.read {
            while let Some((_, entry)) = unread.next_if(|(place, _)| *place <= at) {
                list.serialize_element(entry)?;
                at += 1;
            }
            list.serialize_element(entry)?;
            at += 1;
        }
        for (_, entry) in unread {
            list.serialize_element(entry)?;
        }
        list.end()
    }
}

impl<'de, T: Readable> Deserialize<'de> for List<T> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let mut list = Self::default();
        for (at, entry) in Vec::<Value>::deserialize(from)?.into_iter().enumerate() {
            match read(&entry) {
                Some(read) => list.read.push(read),
                None => {
                    leave_out(if T::GOES_ON {
                        LeftOut::Kept
                    } else {
                        LeftOut::Lost
                    });
                    list.unread.push((at, entry));
                }
            }
        }
        Ok(list)
    }
}

/// The number that an entry which was passed over has in this field.
pub(crate) fn number(entry: &Value, field: &str) -> Option<u32> {
    entry[field].as_u64()?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[derive(Debug, PartialEq, Default, Serialize, Deserialize)]
    #[serde(default)]
    struct Group {
        loud: bool,
        first: u8,
    }

    impl Readable for Group {}

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct One {
        id: u32,
        #[serde(default = "seven")]
        many: u8,
        #[serde(default, deserialize_with = "fields")]
        group: Group,
    }

    fn seven() -> u8 {
        7
    }

    impl Readable for One {
        const NEEDS: &'static [&'static str] = &["id"];
        const GOES_ON: bool = true;
    }

    fn list(saved: &Value) -> (List<One>, LeftOut) {
        watched(|| serde_json::from_value(saved.clone()).unwrap())
    }

    fn one(id: u32, many: u8, loud: bool, first: u8) -> One {
        let group = Group { loud, first };
        One { id, many, group }
    }

    #[test]
    fn what_cannot_be_read_takes_as_little_along_as_it_can() {
        let (read, left_out) = list(&json!([
            {"id": 1, "many": "lots", "group": {"loud": true, "first": "none"}},
            {"id": 2, "many": 3, "group": 5, "later": "field"},
        ]));
        assert_eq!(read.read, [one(1, 7, true, 0), one(2, 3, false, 0)]);
        assert_eq!((read.unread.len(), left_out), (0, LeftOut::Lost));
    }

    #[test]
    fn an_entry_that_is_passed_over_is_saved_again_as_it_was() {
        let saved = json!([{"id": "a", "many": 3}, {"id": 3}, 5]);
        let (read, left_out) = list(&saved);
        assert_eq!(read.read, [one(3, 7, false, 0)]);
        assert_eq!(left_out, LeftOut::Kept);
        let written = |list: &List<One>| serde_json::to_value(list).unwrap();
        let whole = json!({"id": 3, "many": 7, "group": {"loud": false, "first": 0}});
        assert_eq!(written(&read), json!([saved[0], whole, saved[2]]));
        // Where there are fewer by now, they are the last.
        let fewer = List {
            read: Vec::new(),
            ..read
        };
        assert_eq!(written(&fewer), json!([saved[0], saved[2]]));
        assert_eq!(list(&json!([{"id": 3}])).1, LeftOut::Nothing);
    }
}
