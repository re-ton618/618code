//! The forms OMP asks its questions with: one HTML `<form>` for all of
//! them. The app asks them one after the other, and sends the form as a
//! browser would once the last is answered.

use nsh_core::prelude::SharedString;
use serde_json::{Map, Value};

/// What an answer that leaves a field empty is called.
const SKIP: &str = "Skip";
/// An answer's own words, where a group has a choice that stands for them.
const OTHER: &str = "other";

/// A form that is being filled in.
#[derive(Debug)]
pub(super) struct Form {
    fields: Vec<Field>,
    at: usize,
    data: Map<String, Value>,
}

/// What of a form is asked next.
#[derive(Debug, PartialEq)]
pub(super) struct Asked {
    pub(super) text: SharedString,
    pub(super) choices: Vec<SharedString>,
    pub(super) many: bool,
}

#[derive(Debug, PartialEq)]
struct Field {
    name: String,
    /// All that is said before it, and its own label.
    says: String,
    required: bool,
    kind: Kind,
}

#[derive(Debug, PartialEq)]
enum Kind {
    /// One of these, or what is typed where `open`.
    One {
        options: Vec<Choice>,
        open: bool,
    },
    /// Any of these, and what is typed where `open`.
    Many {
        options: Vec<Choice>,
        open: bool,
    },
    /// Ticked, it has this value.
    Flag(String),
    /// A card: yes or no, as it calls them.
    Card {
        yes: String,
        no: String,
    },
    Text {
        number: bool,
        filled: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
struct Choice {
    label: String,
    value: String,
}

impl Form {
    /// The form in `html`; none where there is nothing to answer in it.
    pub(super) fn parse(html: &str) -> Option<Self> {
        let mut reader = Reader::default();
        reader.read(html);
        let (fields, data) = reader.finish();
        (!fields.is_empty()).then_some(Self {
            fields,
            at: 0,
            data,
        })
    }

    /// The question that waits for an answer; none once all have one.
    pub(super) fn asks(&self) -> Option<Asked> {
        let field = self.fields.get(self.at)?;
        let text = match self.fields.len() {
            1 => field.says.clone(),
            count => format!("{}/{count}  {}", self.at + 1, field.says),
        };
        let labels = |options: &[Choice]| options.iter().map(|of| of.label.clone()).collect();
        let mut choices: Vec<String> = match &field.kind {
            Kind::One { options, .. } | Kind::Many { options, .. } => labels(options),
            Kind::Flag(_) => vec!["Yes".to_owned(), "No".to_owned()],
            Kind::Card { yes, no } => vec![yes.clone(), no.clone()],
            Kind::Text { filled, .. } if !filled.is_empty() => vec![filled.clone()],
            Kind::Text { .. } => Vec::new(),
        };
        let can_skip = match field.kind {
            Kind::Text { .. } => !field.required,
            Kind::Card { .. } => true,
            _ => false,
        };
        if can_skip {
            choices.push(SKIP.to_owned());
        }
        Some(Asked {
            text: text.into(),
            choices: choices.into_iter().map(Into::into).collect(),
            many: matches!(field.kind, Kind::Many { .. }),
        })
    }

    /// Takes the answer to the question that waits. One the field cannot
    /// have is not taken: the question waits on.
    pub(super) fn answer(&mut self, reply: &str) {
        let Some(field) = self.fields.get(self.at) else {
            return;
        };
        if let Some(value) = field.value(reply.trim()) {
            if !value.is_null() {
                self.data.insert(field.name.clone(), value);
            }
            self.at += 1;
        }
    }

    /// The form as it is sent.
    pub(super) fn data(self) -> Value {
        Value::Object(self.data)
    }
}

impl Field {
    /// What `reply` is worth to it: null for nothing, none for what it
    /// cannot take.
    fn value(&self, reply: &str) -> Option<Value> {
        let is = |label: &str| label.eq_ignore_ascii_case(reply);
        match &self.kind {
            Kind::One { options, open } => match pick(options, reply) {
                Some(value) => Some(value.into()),
                None => (*open && !reply.is_empty()).then(|| reply.into()),
            },
            Kind::Many { options, open } => {
                let lines = reply.lines().map(str::trim).filter(|line| !line.is_empty());
                let picked: Option<Vec<&str>> = lines
                    .map(|line| pick(options, line).or_else(|| open.then_some(line)))
                    .collect();
                let picked = picked.filter(|picked| !(self.required && picked.is_empty()))?;
                Some(picked.into())
            }
            Kind::Flag(value) if is("yes") => Some(value.as_str().into()),
            Kind::Flag(_) => (is("no") && !self.required).then_some(Value::Null),
            Kind::Card { yes, .. } if is(yes) => Some(true.into()),
            Kind::Card { no, .. } if is(no) => Some(false.into()),
            Kind::Card { .. } => is(SKIP).then_some(Value::Null),
            Kind::Text { .. } if is(SKIP) && !self.required => Some(Value::Null),
            Kind::Text { number: true, .. } => {
                let whole = reply.parse::<i64>().ok().map(Value::from);
                whole.or_else(|| reply.parse::<f64>().ok().map(Value::from))
            }
            Kind::Text { .. } => (!reply.is_empty()).then(|| reply.into()),
        }
    }
}

/// The value of the option called `label`.
fn pick<'a>(options: &'a [Choice], label: &str) -> Option<&'a str> {
    let found = options
        .iter()
        .find(|of| of.label.eq_ignore_ascii_case(label));
    found.map(|of| of.value.as_str())
}

/// A tag's attributes, their names in lower case.
type Attributes = Vec<(String, String)>;

/// A control as it is read, before those of one name are one field.
#[derive(Debug)]
struct Control {
    /// "radio", "checkbox", "select", "card", or what kind of text it is.
    kind: String,
    name: String,
    id: String,
    value: String,
    required: bool,
    many: bool,
    /// What a label says of it.
    label: String,
    /// What is said before it, since the control before it.
    before: String,
    legend: String,
    options: Vec<Choice>,
}

/// Goes through a form's tags once.
#[derive(Default)]
struct Reader {
    controls: Vec<Control>,
    hidden: Map<String, Value>,
    /// The text since the last block, control or label ended.
    text: String,
    /// The blocks since the last control.
    before: Vec<String>,
    legend: String,
    /// The label that is open: whose it is, and the first control in it.
    label: Option<(String, usize)>,
    label_text: String,
    /// Labels that name a control which may be yet to come.
    labels: Vec<(String, String)>,
    /// How a deck calls its sides.
    sides: (String, String),
}

impl Reader {
    fn read(&mut self, html: &str) {
        let mut rest = html;
        while let Some(open) = rest.find('<') {
            self.text.push_str(&decoded(&rest[..open]));
            rest = &rest[open..];
            if let Some(comment) = rest.strip_prefix("<!--") {
                rest = comment.split_once("-->").map_or("", |(_, after)| after);
                continue;
            }
            let Some((name, closes, attributes, after)) = tag(rest) else {
                self.text.push('<');
                rest = &rest[1..];
                continue;
            };
            rest = after;
            // What is in these is not to be read.
            if !closes && matches!(name.as_str(), "script" | "style" | "svg" | "button") {
                let end = format!("</{name}");
                rest = rest.find(&end).map_or("", |at| &rest[at..]);
                continue;
            }
            if closes {
                self.closed(&name);
            } else {
                self.opened(&name, &attributes);
            }
        }
        self.text.push_str(&decoded(rest));
    }

    fn opened(&mut self, name: &str, attributes: &Attributes) {
        let has = |name: &str| attributes.iter().any(|(of, _)| of == name);
        let get = |name: &str| {
            let found = attributes.iter().find(|(of, _)| of == name);
            found.map(|(_, value)| value.clone()).unwrap_or_default()
        };
        match name {
            "input" => {
                let kind = get("type").to_lowercase();
                match kind.as_str() {
                    "hidden" => {
                        self.hidden.insert(get("name"), get("value").into());
                    }
                    "submit" | "reset" | "button" | "image" => {}
                    _ if has("disabled") => {}
                    _ => {
                        let ticks = matches!(kind.as_str(), "radio" | "checkbox");
                        let value = if ticks && !has("value") {
                            "on".to_owned()
                        } else {
                            get("value")
                        };
                        self.control(kind, attributes, value);
                    }
                }
            }
            "select" | "textarea" => {
                self.control(name.to_owned(), attributes, String::new());
                self.text.clear();
            }
            "option" => {
                self.text.clear();
                let value = has("value").then(|| get("value"));
                if let Some(select) = self.controls.last_mut() {
                    select.options.push(Choice {
                        label: String::new(),
                        // Its label, unless it has one.
                        value: value.unwrap_or_else(|| "\0".to_owned()),
                    });
                }
            }
            "label" => {
                self.block();
                self.label = Some((get("for"), self.controls.len()));
                self.label_text.clear();
            }
            "booldeck" => {
                self.block();
                let side = |name, or: &str| match get(name) {
                    named if named.is_empty() => or.to_owned(),
                    named => named,
                };
                self.sides = (side("yes", "Yes"), side("no", "No"));
            }
            "card" => {
                self.block();
                self.control("card".to_owned(), attributes, String::new());
                let (yes, no) = self.sides.clone();
                let own = |name, or| if has(name) { get(name) } else { or };
                let sides = [own("yes", yes), own("no", no)].map(|label| Choice {
                    value: String::new(),
                    label,
                });
                if let Some(card) = self.controls.last_mut() {
                    card.options = sides.into();
                }
            }
            "img" => {
                self.text.push_str(&get("alt"));
            }
            "br" => self.text.push('\n'),
            "td" | "th" => self.text.push_str("  "),
            "legend" | "fieldset" => {
                self.block();
                self.legend.clear();
            }
            "li" => {
                self.block();
                self.text.push_str("- ");
            }
            _ if is_block(name) => self.block(),
            _ => {}
        }
    }

    fn closed(&mut self, name: &str) {
        match name {
            "option" => {
                let label = squeezed(&std::mem::take(&mut self.text));
                let option = self
                    .controls
                    .last_mut()
                    .and_then(|of| of.options.last_mut());
                if let Some(option) = option {
                    if option.value == "\0" {
                        option.value.clone_from(&label);
                    }
                    option.label = label;
                }
            }
            "textarea" => {
                let filled = std::mem::take(&mut self.text);
                if let Some(area) = self.controls.last_mut() {
                    area.value = filled.trim().to_owned();
                }
            }
            "select" => self.text.clear(),
            "legend" => self.legend = squeezed(&std::mem::take(&mut self.text)),
            "fieldset" => {
                self.block();
                self.legend.clear();
            }
            "label" => {
                self.label_text.push_str(&std::mem::take(&mut self.text));
                let label = squeezed(&std::mem::take(&mut self.label_text));
                let Some((of, first)) = self.label.take() else {
                    return;
                };
                if of.is_empty() {
                    if let Some(control) = self.controls.get_mut(first) {
                        control.label = label;
                    }
                } else {
                    self.labels.push((of, label));
                }
            }
            "card" => {
                self.block();
                let says = std::mem::take(&mut self.before).join("\n");
                if let Some(card) = self.controls.last_mut() {
                    card.label = says;
                }
            }
            _ if is_block(name) => self.block(),
            _ => {}
        }
    }

    fn control(&mut self, kind: String, attributes: &Attributes, value: String) {
        let get = |name: &str| {
            let found = attributes.iter().find(|(of, _)| of == name);
            found.map(|(_, value)| value.clone())
        };
        if self.label.is_some() {
            self.label_text.push_str(&std::mem::take(&mut self.text));
        } else {
            self.block();
        }
        self.controls.push(Control {
            kind,
            name: get("name").unwrap_or_default(),
            id: get("id").unwrap_or_default(),
            value,
            required: get("required").is_some(),
            many: get("multiple").is_some(),
            label: String::new(),
            before: std::mem::take(&mut self.before).join("\n"),
            legend: self.legend.clone(),
            options: Vec::new(),
        });
    }

    /// What was said is a block of its own.
    fn block(&mut self) {
        let text = squeezed(&std::mem::take(&mut self.text));
        if !text.is_empty() {
            self.before.push(text);
        }
    }

    /// The fields, and what is sent with them whatever is answered.
    fn finish(mut self) -> (Vec<Field>, Map<String, Value>) {
        for control in &mut self.controls {
            let named = self
                .labels
                .iter()
                .find(|(of, _)| !of.is_empty() && *of == control.id);
            if let Some((_, label)) = named.filter(|_| control.label.is_empty()) {
                control.label.clone_from(label);
            }
        }
        let mut fields: Vec<Field> = Vec::new();
        let mut controls = self.controls.into_iter().peekable();
        while let Some(control) = controls.next() {
            let ticks = matches!(control.kind.as_str(), "radio" | "checkbox");
            let mut group = vec![control];
            while ticks
                && let Some(next) = controls
                    .next_if(|next| next.kind == group[0].kind && next.name == group[0].name)
            {
                group.push(next);
            }
            if !group[0].name.is_empty() {
                fields.push(field(group));
            }
        }
        (fields, self.hidden)
    }
}

/// The field that controls of one name are.
fn field(mut group: Vec<Control>) -> Field {
    let several = group.len() > 1;
    let required = group.iter().any(|control| control.required);
    let options = |group: &[Control]| {
        let options = group.iter().map(|control| Choice {
            label: if control.label.is_empty() {
                control.value.clone()
            } else {
                control.label.clone()
            },
            value: control.value.clone(),
        });
        // Words of one's own are typed: nothing stands for them.
        let options: Vec<Choice> = options.collect();
        let open = several
            && !options
                .iter()
                .any(|of| of.label.eq_ignore_ascii_case(OTHER));
        (options, open)
    };
    let kind = match group[0].kind.as_str() {
        "radio" => {
            let (options, open) = options(&group);
            Kind::One { options, open }
        }
        "checkbox" if several => {
            let (options, open) = options(&group);
            Kind::Many { options, open }
        }
        "checkbox" => Kind::Flag(group[0].value.clone()),
        "select" => {
            let options = std::mem::take(&mut group[0].options);
            if group[0].many {
                Kind::Many {
                    options,
                    open: false,
                }
            } else {
                Kind::One {
                    options,
                    open: false,
                }
            }
        }
        "card" => {
            let [yes, no] = [0, 1].map(|at| group[0].options[at].label.clone());
            Kind::Card { yes, no }
        }
        kind => Kind::Text {
            number: matches!(kind, "number" | "range"),
            filled: group[0].value.clone(),
        },
    };
    let first = &group[0];
    // The labels of a group are its options'.
    let own = match kind {
        Kind::One { .. } | Kind::Many { .. } if first.kind != "select" => "",
        _ => &first.label,
    };
    let parts = [&first.legend, &first.before, own].into_iter();
    let parts: Vec<&str> = parts
        .map(|part| part as &str)
        .filter(|part| !part.is_empty())
        .collect();
    let says = if parts.is_empty() {
        first.name.clone()
    } else {
        parts.join("\n")
    };
    Field {
        name: first.name.clone(),
        says,
        required,
        kind,
    }
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "form"
            | "ul"
            | "ol"
            | "li"
            | "pre"
            | "table"
            | "tr"
            | "section"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
    )
}

/// The tag that `text` begins with: its name in lower case, whether it
/// closes, its attributes, and what is after it.
fn tag(text: &str) -> Option<(String, bool, Attributes, &str)> {
    let inner = text.strip_prefix('<')?;
    let (closes, inner) = match inner.strip_prefix('/') {
        Some(inner) => (true, inner),
        None => (false, inner),
    };
    if !inner.starts_with(|letter: char| letter.is_ascii_alphabetic()) {
        return None;
    }
    let ends_name = |letter: char| letter.is_whitespace() || matches!(letter, '>' | '/');
    let end = inner.find(ends_name)?;
    let name = inner[..end].to_lowercase();
    let mut attributes = Vec::new();
    let mut rest = &inner[end..];
    loop {
        rest = rest.trim_start_matches(|letter: char| letter.is_whitespace() || letter == '/');
        if let Some(after) = rest.strip_prefix('>') {
            return Some((name, closes, attributes, after));
        }
        let end = rest.find(|letter: char| ends_name(letter) || letter == '=')?;
        let attribute = rest[..end].to_lowercase();
        rest = rest[end..].trim_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            rest = after.trim_start();
            let quote = rest
                .chars()
                .next()
                .filter(|mark| matches!(mark, '"' | '\''));
            if let Some(quote) = quote {
                (value, rest) = rest[1..].split_once(quote)?;
            } else {
                let end = rest.find(|letter: char| letter.is_whitespace() || letter == '>')?;
                (value, rest) = rest.split_at(end);
            }
        }
        attributes.push((attribute, decoded(value)));
    }
}

/// `text` with its entities as the letters they are.
fn decoded(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        plain.push_str(&rest[..at]);
        rest = &rest[at..];
        let known = rest.split_once(';').and_then(|(entity, after)| {
            let letter = match &entity[1..] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                "mdash" => '\u{2014}',
                "ndash" => '\u{2013}',
                "hellip" => '\u{2026}',
                "rarr" => '\u{2192}',
                "middot" => '\u{b7}',
                number => {
                    let number = number.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => number.parse(),
                    };
                    char::from_u32(code.ok()?)?
                }
            };
            Some((letter, after))
        });
        match known {
            Some((letter, after)) => {
                plain.push(letter);
                rest = after;
            }
            None => {
                plain.push('&');
                rest = &rest[1..];
            }
        }
    }
    plain.push_str(rest);
    plain
}

/// `text` with one space where it has several, line by line.
fn squeezed(text: &str) -> String {
    let lines = text
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "));
    lines
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn says(form: &Form) -> (String, Vec<String>, bool) {
        let asked = form.asks().expect("something is asked");
        let choices = asked.choices.iter().map(ToString::to_string).collect();
        (asked.text.to_string(), choices, asked.many)
    }

    #[test]
    fn a_form_is_asked_field_by_field_and_sent_as_one() {
        let mut form = Form::parse(
            r#"<form>
              <p>Sessions live in memory &amp; are lost on restart.</p>
              <fieldset>
                <legend>Session store</legend>
                <label><input type="radio" name="store" value="sqlite" checked> SQLite: one file</label>
                <label><input type="radio" name="store" value="redis"> Redis</label>
              </fieldset>
              <fieldset>
                <legend>Checks</legend>
                <label><input type="checkbox" name="checks" value="ci"> CI</label>
                <label><input type="checkbox" name="checks" value="lint"> Lint</label>
              </fieldset>
              <label>Lifetime (days) <input type="number" name="days" value="30" min="1"></label>
              <label for="r">Region</label>
              <select id="r" name="region"><option value="eu">Europe</option><option>US</option></select>
              <label><input type="checkbox" name="wipe" value="yes" /> Wipe the old ones?</label>
              <label>Notes <textarea name="notes"></textarea></label>
              <input type="hidden" name="v" value="1">
            </form>"#,
        )
        .unwrap();
        let (text, choices, many) = says(&form);
        assert_eq!(
            text,
            "1/6  Session store\nSessions live in memory & are lost on restart."
        );
        assert_eq!(choices, ["SQLite: one file", "Redis"]);
        assert!(!many);
        form.answer("Redis");

        assert_eq!(says(&form).0, "2/6  Checks");
        assert!(says(&form).2);
        form.answer("CI\nterraform");

        assert_eq!(says(&form).1, ["30", "Skip"]);
        // It has to be a number.
        form.answer("a month");
        assert_eq!(says(&form).0, "3/6  Lifetime (days)");
        form.answer("7");

        assert_eq!(says(&form).0, "4/6  Region");
        // Not one of them, and it takes no other.
        form.answer("Asia");
        form.answer("us");

        assert_eq!(says(&form).0, "5/6  Wipe the old ones?");
        form.answer("No");
        assert_eq!(says(&form).0, "6/6  Notes");
        form.answer("Skip");
        assert_eq!(form.asks(), None);
        assert_eq!(
            form.data(),
            json!({ "v": "1", "store": "redis", "checks": ["ci", "terraform"], "days": 7, "region": "US" })
        );
    }

    #[test]
    fn words_of_ones_own_answer_a_choice() {
        let html = r#"<form><p>Which color?</p>
            <label><input type=radio name=color value=red>Red</label>
            <label><input type=radio name=color value=blue>Blue</label></form>"#;
        let mut form = Form::parse(html).unwrap();
        assert_eq!(says(&form).0, "Which color?");
        form.answer("a dark green");
        assert_eq!(form.data(), json!({ "color": "a dark green" }));
    }

    #[test]
    fn a_deck_asks_for_each_card() {
        let html = r#"<form><booldeck yes="Fix" no="Ignore">
            <card name="a"><pre>x --> y</pre><p>N+1 queries</p></card>
            <card name="b"><img src="x.png" alt="Badge"><p>Lags</p></card>
            <card name="c"><p>Typo</p></card></booldeck></form>"#;
        let mut form = Form::parse(html).unwrap();
        let (text, choices, _) = says(&form);
        assert_eq!(text, "1/3  x --> y\nN+1 queries");
        assert_eq!(choices, ["Fix", "Ignore", "Skip"]);
        for reply in ["Fix", "Ignore", "Skip"] {
            form.answer(reply);
        }
        assert_eq!(form.data(), json!({ "a": true, "b": false }));
    }

    #[test]
    fn a_form_without_a_field_is_none() {
        assert!(Form::parse("<form><p>Hello</p></form>").is_none());
        assert!(Form::parse("1 < 2").is_none());
    }
}
