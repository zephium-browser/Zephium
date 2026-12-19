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
        props["id"] = json!({"type":"integer","minimum":1,"maximum":99,"description":"Optional small block ID"});
        tools.push(WorkModelTool {
            name: format!("show_{name}"),
            description: description.into(),
            schema: object(props, required),
            strict: false,
        });
    };
    add("calculation","Compute an exact sum, split, tip or cost. Use an arithmetic expression, never a precomputed total.",json!({"label":string,"formula":formula,"unit":string}),"label formula unit");
    add(
        "time",
        "Convert local YYYY-MM-DDTHH:MM between IANA time zones.",
        json!({"at":string,"from":string,"to":string,"source":source}),
        "at from to source",
    );
    add(
        "conversion",
        "Convert mi km m cm ft in kg lb g oz C F K L or US gal.",
        json!({"value":number,"from":string,"to":string,"source":source}),
        "value from to source",
    );
    add(
        "message_draft",
        "Show a ready-to-send draft without sending.",
        json!({"to":string,"subject":string,"body":string,"source":source}),
        "body source",
    );
    let event = object(
        json!({"start":string,"end":string,"title":string,"source":source}),
        "start end title source",
    );
    add(
        "day_plan",
        "Schedule non-overlapping HH:MM intervals for YYYY-MM-DD.",
        json!({"date":string,"events":array(&event)}),
        "date events",
    );
    add(
        "product",
        "Show a verified product with exact listing name and price.",
        json!({"name":string,"price":string,"detail":string,"source":integer}),
        "name source",
    );
    add(
        "stay",
        "Show a stay from one listing with exact price and rating if known.",
        json!({"name":string,"place":string,"price":string,"rating":string,"source":integer}),
        "name place source",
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
        "Chart two or more values. Use exact labels, raw numbers from the person or formulas quoting pages.",
        json!({"title":string,"unit":string,"points":array(&point)}),
        "unit points",
    );
    let cell = json!({"anyOf":[string,object(json!({"observed":fact}),"observed"),object(json!({"calculated":formula,"unit":string}),"calculated unit")]});
    add("table","Calculate or compare values. Use plain strings for headings, least or most to rank the last row.",json!({"title":string,"rows":array(&array(&cell)),"columns":array(&string),"pick":{"type":"string","enum":["least","most"]}}),"columns rows");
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
        "Show the picture from a page marked picture.",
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
        "Explain a relationship between named nodes.",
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
