use super::*;

pub(super) fn tools() -> Vec<WorkModelTool> {
    let string = json!({"type":"string"});
    let number = json!({"type":"number"});
    let integer = json!({"type":"integer","minimum":0});
    let source =
        json!({"type":"integer","minimum":0,"description":"Page number or 0 for local input"});
    let array = |items: &Value| json!({"type":"array","items":items});
    let object = |props: Value, required: &str| {
        json!({
            "type":"object","properties":props,"additionalProperties":false,
            "required":required.split_whitespace().collect::<Vec<_>>()
        })
    };
    let fact = object(json!({"text":string,"source":source}), "text source");
    let formula = json!({"type":"string","description":"Arithmetic with question numbers, c1 for control 1, s2('18 kg') for a page quote"});
    let amount = object(json!({"value":formula,"unit":string}), "value unit");
    let mut tools = vec![];
    let mut add = |name: &str, description: &str, mut props: Value, required: &str| {
        if matches!(
            name,
            "time" | "calculation" | "conversion" | "message_draft" | "day_plan"
        ) {
            props["complete"] = json!({"type":"boolean","description":"Set true when this result alone answers the request. Use alone to finish without repeating it."});
        }
        props["id"] = json!({"type":"integer","minimum":1,"maximum":99,"description":"Optional small block ID"});
        tools.push(WorkModelTool {
            name: format!("show_{name}"),
            description: description.into(),
            schema: object(props, required),
            strict: false,
        });
    };
    add("calculation","Calculate from this question or an earlier answer. A price for a group is a total. Use group size as a multiplier only for an explicitly per-unit price. Include the output unit and a short label when known. Use the original figures in an expression such as (80 + 80 * 15%) / 4.",json!({"label":string,"formula":formula,"unit":string}),"formula");
    add(
        "time",
        "Show the current clock with at='now', from='UTC' and to=IANA zone. Or convert local YYYY-MM-DDTHH:MM between IANA zones. For a follow-up use ONE call with the original at and shift_minutes. Show only the new instant.",
        json!({"at":string,"from":string,"to":string,"source":source,"shift_minutes":{"type":"integer","description":"Elapsed minutes after the original time, negative for earlier"}}),
        "at from to",
    );
    add(
        "conversion",
        "Convert a signed number. Use mi km m cm ft in kg lb g oz C F K L or US gal. Omit source for the person’s own input.",
        json!({"value":number,"from":string,"to":string,"source":source}),
        "value from to",
    );
    add(
        "message_draft",
        "Show a ready-to-send draft without sending.",
        json!({"to":string,"subject":string,"body":string,"source":source}),
        "body source",
    );
    let event = object(
        json!({"start":string,"minutes":{"type":"integer","minimum":1,"maximum":1439,"description":"Full uninterrupted duration in minutes, e.g. two hours = 120."},"title":{"type":"string","description":"One activity as named, no added numbers. Combine adjacent time for the same task."},"source":source}),
        "start minutes title source",
    );
    add(
        "day_plan",
        "Schedule ONE interval for each named activity on YYYY-MM-DD. A duration is elapsed time, never a count of tasks. Use HH:MM start and the full duration in minutes. Preserve original titles without numbering.",
        json!({"date":string,"events":array(&event)}),
        "date events",
    );
    add(
        "products",
        "Compare several real choices in one call. The page supplies picture, price and site.",
        json!({"items":review::references()}),
        "items",
    );
    add(
        "stays",
        "Show accommodation options from named listings. Dates and prices must match the request.",
        json!({"items":review::references()}),
        "items",
    );
    add(
        "place",
        "Show a place named on a page.",
        json!({"name":string,"address":string,"source":integer}),
        "name source",
    );
    add(
        "flight",
        "Copy a verified flight and its times from one page.",
        json!({"carrier":string,"from":string,"to":string,"depart":string,"arrive":string,"price":string,"source":integer}),
        "carrier from to depart arrive source",
    );
    let point = object(
        json!({"label":fact,"value":{"anyOf":[number,formula]}}),
        "label value",
    );
    add(
        "chart",
        "Chart numbers the person supplied or calculated formulas. Use source 0 for local inputs. Use show_measurements for data from pages.",
        json!({"title":string,"unit":string,"points":array(&point)}),
        "unit points",
    );
    let cell = json!({"anyOf":[string,object(json!({"observed":fact}),"observed"),object(json!({"calculated":formula,"unit":string}),"calculated unit")]});
    add("table","Only for calculations or exact quotes. Use strings for headings and {observed:{text,source}} for each verbatim page value. Put interpretation in the answer.",json!({"title":string,"rows":array(&array(&cell)),"columns":array(&string),"pick":{"type":"string","enum":["least","most"]}}),"columns rows");
    let bounds = object(json!({"min":number,"max":number}), "min max");
    add(
        "control",
        "Make an editable input with units like km. Reference its ID in a calculation.",
        json!({"label":string,"unit":string,"decimals":integer,"value":number,"input":object(json!({"number":bounds}),"number")}),
        "label value input",
    );
    let item = object(json!({"label":string,"fact":fact,"amount":amount}), "label");
    add(
        "figures",
        "Highlight whole numbers, each from a fact or a calculated amount.",
        json!({"items":array(&item)}),
        "items",
    );
    add(
        "excerpt",
        "Quote an exact passage.",
        json!({"quote":fact}),
        "quote",
    );
    add(
        "image",
        "Show a relevant page picture. Prefer sources marked picture. If the picture fails, choose another source for the same subject.",
        json!({"source":integer,"alt":string}),
        "source alt",
    );
    add(
        "plan",
        "Show a sourced sequence of tasks.",
        json!({"title":string,"items":array(&fact),"tasks":{"type":"boolean"}}),
        "items",
    );
    let node = object(
        json!({"id":string,"label":string,"source":integer}),
        "id label",
    );
    let edge = object(json!({"from":string,"to":string,"label":string}), "from to");
    add(
        "diagram",
        "Draw a requested network or process. Skip for ordinary comparisons.",
        json!({"title":string,"nodes":array(&node),"edges":array(&edge)}),
        "title nodes edges",
    );
    add(
        "text",
        "Only for a dynamic sentence containing calculated {1}, {2} placeholders.",
        json!({"text":string,"values":array(&amount),"sources":array(&integer)}),
        "text values sources",
    );
    let op = json!({"anyOf":[object(json!({"field":string}),"field"),
        object(json!({"control":integer}),"control"),object(json!({"constant":{"type":"integer"}}),"constant"),
        {"type":"string","enum":["add","sub","mul","div","le","eq","if"]}]});
    let option = object(
        json!({"name":fact,"eligible":array(&op),"score":array(&op)}),
        "name eligible score",
    );
    add(
        "comparison",
        "Rank options with fields from cited pages and an eligibility and score formula.",
        json!({"fields":array(&string),"options":array(&option)}),
        "fields options",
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

/// Store the end time calculated from each task's requested duration.
/// Older turns already supplied both endpoints.
pub(super) fn intervals(args: &mut Value) -> std::result::Result<(), String> {
    use jiff::civil::Time;
    let invalid = "Give each activity its HH:MM start and duration within one day.";
    for event in args["events"].as_array_mut().ok_or(invalid)? {
        let Some(duration) = event.as_object_mut().and_then(|o| o.remove("minutes")) else {
            continue;
        };
        let minutes = duration
            .as_i64()
            .filter(|n| (1..1440).contains(n))
            .ok_or(invalid)?;
        let start = Time::strptime("%H:%M", event["start"].as_str().ok_or(invalid)?)
            .map_err(|_| invalid)?;
        let end = start
            .checked_add(jiff::Span::new().minutes(minutes))
            .map_err(|_| invalid)?;
        if event.get("end").is_some() || start >= end {
            return Err(invalid.into());
        }
        event["end"] = json!(end.strftime("%H:%M").to_string());
    }
    Ok(())
}
