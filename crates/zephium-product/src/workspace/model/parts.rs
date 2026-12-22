use super::*;

/// What a page of words cannot do: work something out, and let the person
/// change what it was worked out from.
pub(super) fn tools() -> Vec<WorkModelTool> {
    let string = json!({"type":"string"});
    let number = json!({"type":"number"});
    let integer = json!({"type":"integer","minimum":0});
    let source = json!({"type":"integer","minimum":0,"description":"Page number, or 0 for the person's own"});
    let array = |items: &Value| json!({"type":"array","items":items});
    let object = |props: Value, required: &str| {
        json!({
            "type":"object","properties":props,"additionalProperties":false,
            "required":required.split_whitespace().collect::<Vec<_>>()
        })
    };
    let formula = json!({"type":"string","description":"Arithmetic over the person's numbers, c1 for control 1 and s2('18 kg') for a figure copied from page 2"});
    let mut tools = vec![];
    let mut add = |name: &str, description: &str, mut props: Value, required: &str| {
        if matches!(name, "time" | "calculation" | "conversion") {
            props["complete"] =
                json!({"type":"boolean","description":"True when this alone is the answer"});
        }
        props["id"] = json!({"type":"integer","minimum":1,"maximum":99});
        tools.push(WorkModelTool {
            name: format!("show_{name}"),
            description: description.into(),
            schema: object(props, required),
            strict: false,
        });
    };
    add(
        "calculation",
        "Work out one sum from the person's own figures, such as (80 + 80 * 15%) / 4. A price for a group is its total already.",
        json!({"label":string,"formula":formula,"unit":string}),
        "formula",
    );
    add(
        "time",
        "Tell a time in another place. asked is the time of day they name, in their words, such as 4pm or noon, and at is that time as YYYY-MM-DDTHH:MM on the clock of from: 4pm in San Francisco is 2027-03-04T16:00 from America/Los_Angeles. Only when they name no time and want to know what time it is now, asked is empty and at is \"now\". shift_minutes moves it on.",
        json!({"asked":string,"at":string,"from":string,"to":string,"source":source,"shift_minutes":{"type":"integer"}}),
        "asked at from to",
    );
    add(
        "conversion",
        "Convert a number between mi km m cm ft in, kg lb g oz, C F K, L US gal.",
        json!({"value":number,"from":string,"to":string,"source":source}),
        "value from to",
    );
    let bounds = object(json!({"min":number,"max":number}), "min max");
    add(
        "control",
        "A number the person can move, when the answer depends on one they know better, such as km a year. A show_table has to use it as c1.",
        json!({"label":string,"unit":string,"decimals":integer,"value":number,"input":object(json!({"number":bounds}),"number")}),
        "label value input",
    );
    let fact = object(json!({"text":string,"source":source}), "text source");
    let cell = json!({"anyOf":[string,object(json!({"observed":fact}),"observed"),object(json!({"calculated":formula,"unit":string}),"calculated unit")]});
    add(
        "table",
        "A table whose cells are worked out, best together with a control. pick marks the least or most of its last row. For anything only compared, write a table.",
        json!({"title":string,"rows":array(&array(&cell)),"columns":array(&string),"pick":{"type":"string","enum":["least","most"]}}),
        "columns rows",
    );
    tools
}

// Apply elapsed time in the origin zone before making the stored clock.
// A skipped or repeated wall time cannot identify an instant by itself.
pub(super) fn shifted(args: &Value, minutes: &Value) -> Option<String> {
    let at = args["at"].as_str()?.parse::<jiff::civil::DateTime>().ok()?;
    let zone = jiff::tz::TimeZone::get(args["from"].as_str()?).ok()?;
    let origin = zone.to_ambiguous_zoned(at).unambiguous().ok()?;
    let seconds = minutes.as_i64()?.checked_mul(60)?;
    let next = origin
        .checked_add(jiff::SignedDuration::from_secs(seconds))
        .ok()?;
    Some(next.datetime().to_string())
}
