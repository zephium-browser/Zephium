//! The list of parts in words, for whoever reads it before putting one up.
//! It says each thing once: a program from outside reads it in one piece.

use super::tools;
use serde_json::{Map, Value as Json};
use std::collections::HashSet;

type Fields = Map<String, Json>;

/// Every part with what goes into it. `*` stands at what it can't do without.
pub fn written() -> String {
    let all = tools();
    let thing = all.iter().find(|t| t.name == "thing");
    let thing = thing.and_then(|t| fields(&t.schema["properties"]["item"]));
    let mut words = Words {
        thing: thing.cloned().unwrap_or_default(),
        said: HashSet::new(),
    };
    let mut out = String::from("thing = ");
    out.push_str(&words.whole(&words.thing.clone(), &["name".into()]));
    // What every part has is said once.
    let own = |name: &str| ["id", "title", "of"].contains(&name);
    let first = all.first().and_then(|t| t.schema["properties"].as_object());
    let shared: Fields = first
        .into_iter()
        .flatten()
        .filter(|(name, _)| own(name))
        .map(|(name, schema)| (name.clone(), schema.clone()))
        .collect();
    out.push_str("\nevery part = ");
    out.push_str(&words.whole(&shared, &["id".into()]));
    for tool in &all {
        let Some(all) = tool.schema["properties"].as_object() else {
            continue;
        };
        let mut more = all.clone();
        more.retain(|name, _| !own(name));
        let needs = needs(&tool.schema);
        out.push_str(&format!("\n\n{}: {}\n", tool.name, tool.description));
        out.push_str(&words.whole(&more, &needs));
    }
    out
}

fn fields(schema: &Json) -> Option<&Fields> {
    schema["properties"].as_object()
}

fn needs(schema: &Json) -> Vec<String> {
    let all = schema["required"].as_array().into_iter().flatten();
    all.filter_map(Json::as_str).map(str::to_owned).collect()
}

struct Words {
    /// What is known of a thing anywhere.
    thing: Fields,
    said: HashSet<String>,
}

impl Words {
    fn whole(&mut self, fields: &Fields, needs: &[String]) -> String {
        let all = fields.iter().map(|(name, schema)| {
            let star = if needs.contains(name) { "*" } else { "" };
            format!("{name}{star}: {}", self.of(schema))
        });
        format!("{{{}}}", all.collect::<Vec<_>>().join(", "))
    }

    fn of(&mut self, schema: &Json) -> String {
        let shape = self.shape(schema);
        // What a field is for stands where it is met first.
        match schema["description"].as_str() {
            Some(words) if self.said.insert(words.to_owned()) => format!("{shape} ({words})"),
            _ => shape,
        }
    }

    fn shape(&mut self, schema: &Json) -> String {
        if let Some(all) = schema["enum"].as_array() {
            let all = all.iter().filter_map(Json::as_str);
            return all.collect::<Vec<_>>().join("|");
        }
        if let Some(own) = fields(schema) {
            let is_thing = !self.thing.is_empty() && self.thing.keys().all(|k| own.contains_key(k));
            if !is_thing {
                return self.whole(&own.clone(), &needs(schema));
            }
            let mut more = own.clone();
            more.retain(|name, _| !self.thing.contains_key(name));
            return match more.is_empty() {
                true => "thing".into(),
                false => format!("thing and {}", self.whole(&more, &[])),
            };
        }
        match &schema["type"] {
            Json::String(is) => match is.as_str() {
                "array" => format!("[{}]", self.of(&schema["items"])),
                "object" => "{name: text or number}".into(),
                "string" => "text".into(),
                "boolean" => "true or false".into(),
                is => is.into(),
            },
            _ => "text or number".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_in_words_leaves_nothing_out_and_says_nothing_twice() {
        let words = written();
        fn names(schema: &Json, out: &mut Vec<String>) {
            for (name, of) in fields(schema).into_iter().flatten() {
                out.push(name.clone());
                names(of, out);
            }
            if schema["items"].is_object() {
                names(&schema["items"], out);
            }
        }
        for tool in tools() {
            assert!(
                words.contains(&format!("\n{}: ", tool.name)),
                "{}",
                tool.name
            );
            let mut all = vec![];
            names(&tool.schema, &mut all);
            for name in all {
                assert!(
                    words.contains(&format!("{name}: ")) || words.contains(&format!("{name}*: "))
                );
            }
        }
        let what = "As the page writes it";
        assert_eq!(words.matches(what).count(), 1);
        // One answer of the tool server holds it, with room to spare.
        assert!(words.len() < 16 * 1024, "{}", words.len());
    }
}
