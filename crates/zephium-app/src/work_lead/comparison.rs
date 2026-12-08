use serde::Deserialize;
use serde_json::{json, Value};
use zephium_core::work::{artifact::*, comparison::*, runtime::*, *};

use super::{run::LeadRun, task::Task};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    source: String,
    name: Option<String>,
    #[serde(default)]
    facts: Vec<Fact>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fact {
    field: String,
    value: String,
    source: String,
}

pub(super) fn record(run: &LeadRun, args: &Value) -> Result<String, String> {
    let obs: Observation = serde_json::from_value(args.clone())
        .map_err(|_| "Give one native row or a product page citation with its name and facts.")?;
    let fields = run.task().fields.clone();
    if fields.is_empty() || obs.facts.len() > 8 {
        return Err("Plan the comparison fields first.".into());
    }
    let mut candidate = if obs.source.starts_with('r') {
        run.records
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .candidate(&obs.source, &fields)
            .ok_or("That native row has no cited candidate link.")?
    } else {
        let source = run
            .source(&obs.source)
            .ok_or("Unknown candidate citation.")?;
        let preview = source
            .preview
            .ok_or("Use a citation from a read of the candidate page.")?;
        let WorkEvidenceSourceV1::PublicPage { url, title } = preview.source else {
            return Err("Use a native row or a read of the candidate's own page.".into());
        };
        let name = obs
            .name
            .as_deref()
            .ok_or("Name the candidate shown on the page.")?;
        if !line(name, 72) || !contains(&title, name) {
            return Err("The cited page title must identify this candidate.".into());
        }
        if run
            .task()
            .candidates
            .iter()
            .any(|c| c.url == url && !c.name.eq_ignore_ascii_case(name))
        {
            return Err(
                "Use the individual candidate page or a native row for a shared catalog.".into(),
            );
        }
        let mut values = Vec::new();
        if fields.iter().any(|f| f == "link") {
            values.push(WorkComparisonValueV1 {
                field: "link".into(),
                value: url.clone(),
                source: source.link.clone(),
            });
        }
        WorkCandidateV1 {
            id: String::new(),
            name: name.into(),
            url,
            source: source.link,
            values,
        }
    };
    if obs
        .name
        .as_ref()
        .is_some_and(|n| !n.eq_ignore_ascii_case(&candidate.name))
    {
        return Err("The candidate name differs from the native row.".into());
    }
    for fact in obs.facts {
        let field = fact.field.to_lowercase();
        let source = run.source(&fact.source).ok_or("Unknown field citation.")?;
        let preview = source
            .preview
            .ok_or("The cited field needs an observed page excerpt.")?;
        if !fields.contains(&field) || !supports(&candidate, &field, &fact.value, &preview) {
            return Err(format!(
                "The cited candidate page does not verify {field} with that value."
            ));
        }
        let observed = WorkComparisonValueV1 {
            field,
            value: fact.value,
            source: source.link,
        };
        if let Some(prior) = candidate
            .values
            .iter_mut()
            .find(|v| v.field == observed.field)
        {
            if prior.value != observed.value {
                if !refines(prior, &observed) {
                    return Err(format!("The observed row disagrees on {}.", observed.field));
                }
                *prior = observed;
            }
        } else {
            candidate.values.push(observed);
        }
    }
    let id = run.task().add(candidate)?;
    Ok(format!("Recorded {id}. {}", run.task().language()))
}

fn contains(text: &str, value: &str) -> bool {
    let text = text.to_lowercase();
    let value = value.to_lowercase();
    !value.is_empty()
        && text.match_indices(&value).any(|(i, _)| {
            let before = text[..i].chars().next_back();
            let after = text[i + value.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
}

fn supports(
    c: &WorkCandidateV1,
    field: &str,
    value: &str,
    preview: &WorkEvidencePreviewV1,
) -> bool {
    let WorkEvidenceSourceV1::PublicPage { url, title } = &preview.source else {
        return false;
    };
    let media = matches!(field, "picture" | "photo" | "image");
    if preview.truncated
        || &c.url != url
        || !contains(title, &c.name)
        || !line(value, if media { 4096 } else { 120 })
    {
        return false;
    }
    if matches!(field, "picture" | "photo" | "image") {
        let lower = value.to_ascii_lowercase();
        if !value.starts_with("https://")
            || ["favicon", "apple-touch-icon", "logo.", "/logo/"]
                .iter()
                .any(|s| lower.contains(s))
        {
            return false;
        }
        return preview.text.split(" ;; ").any(|record| {
            let pairs: Vec<_> = record
                .split(" | ")
                .filter_map(|s| s.split_once(": "))
                .collect();
            pairs
                .iter()
                .any(|(k, v)| *k == "product" && v.eq_ignore_ascii_case(&c.name))
                && pairs.contains(&("url", url.as_str()))
                && pairs.contains(&("image", value))
        });
    }
    if preview.text.contains("product: ") {
        return preview.text.split(" ;; ").any(|record| {
            let pairs: Vec<_> = record
                .split(" | ")
                .filter_map(|s| s.split_once(": "))
                .collect();
            pairs
                .iter()
                .any(|(k, v)| *k == "product" && v.eq_ignore_ascii_case(&c.name))
                && pairs
                    .iter()
                    .any(|(k, v)| k.eq_ignore_ascii_case(field) && v.eq_ignore_ascii_case(value))
        });
    }
    preview.text.split(['\n', ';', '|']).any(|s| {
        let Some((label, shown)) = s.trim().split_once(':') else {
            return false;
        };
        label.trim().eq_ignore_ascii_case(field) && shown.trim().eq_ignore_ascii_case(value)
    })
}

fn quantity(field: &str, text: &str) -> Option<(String, String)> {
    if field == "price" {
        let (amount, currency) = verified_price(text)?;
        return Some((amount, currency));
    }
    if field == "rating" {
        let rating = structured_rating(text)?;
        return Some((
            rating["value"].as_str()?.into(),
            format!("/{}", rating["max"]),
        ));
    }
    let (value, unit) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let value = match value.split_once(',') {
        Some((whole, fraction)) if fraction.len() <= 2 => format!("{whole}.{fraction}"),
        Some(_) => return None,
        None => value.to_owned(),
    };
    (value.parse::<f64>().ok()?.is_finite()
        && unit.chars().count() <= zephium_core::work::objects::limit::PLOT_UNIT
        && !unit.contains(char::is_whitespace))
    .then(|| (value, unit.to_owned()))
}

fn verified_price(text: &str) -> Option<(String, String)> {
    if let Some((amount, currency)) = text.split_once(' ') {
        if currency.len() == 3
            && currency.bytes().all(|b| b.is_ascii_uppercase())
            && amount
                .parse::<f64>()
                .is_ok_and(|n| n.is_finite() && n >= 0.)
        {
            return Some((amount.into(), currency.into()));
        }
    }
    let currency_marks = [
        "us$", "usd", "eur", "gbp", "pln", "czk", "chf", "€", "£", "zł", "kč",
    ];
    let lower = text.to_lowercase();
    let mark = currency_marks
        .iter()
        .find(|mark| lower.starts_with(**mark) || lower.ends_with(**mark))?;
    let amount = lower
        .strip_prefix(mark)
        .or_else(|| lower.strip_suffix(mark))?
        .trim();
    if !amount
        .chars()
        .all(|c| c.is_ascii_digit() || c.is_whitespace() || matches!(c, ',' | '.'))
    {
        return None;
    }
    let (amount, currency) = super::found::price(text);
    Some((amount?, currency?.into()))
}

pub(super) fn verified_field(value: &WorkComparisonValueV1) -> bool {
    match value.field.as_str() {
        "price" => verified_price(&value.value).is_some(),
        "rating" => structured_rating(&value.value).is_some(),
        _ => true,
    }
}

pub(super) fn refines(old: &WorkComparisonValueV1, new: &WorkComparisonValueV1) -> bool {
    if old.field != new.field || verified_field(old) || !verified_field(new) {
        return false;
    }
    match old.field.as_str() {
        "rating" => {
            let previous = old
                .value
                .split_once('/')
                .map_or(old.value.as_str(), |(score, _)| score);
            let Some((score, _)) = new.value.split_once('/') else {
                return false;
            };
            (old.value == previous
                || new
                    .value
                    .strip_prefix(&old.value)
                    .is_some_and(|suffix| suffix.starts_with(" (")))
                && previous
                    .parse::<f64>()
                    .ok()
                    .zip(score.parse::<f64>().ok())
                    .is_some_and(|(a, b)| a == b)
        }
        "price" => {
            let Some((new_amount, currency)) = verified_price(&new.value) else {
                return false;
            };
            if old.value.starts_with('$')
                && !matches!(
                    currency.as_str(),
                    "USD" | "CAD" | "AUD" | "NZD" | "SGD" | "HKD" | "MXN"
                )
            {
                return false;
            }
            let old_amount = old.value.trim().trim_start_matches('$').trim();
            old_amount
                .parse::<f64>()
                .ok()
                .zip(new_amount.parse::<f64>().ok())
                .is_some_and(|(a, b)| a == b)
        }
        _ => false,
    }
}

fn pick(candidate: &WorkCandidateV1, winner: Option<&str>, source: usize) -> Value {
    let mut facts = Vec::new();
    let mut item = json!({"name":candidate.name,"url":candidate.url,"source":source,"recommended":Some(candidate.id.as_str())==winner,"media_attempted":true});
    for value in &candidate.values {
        match value.field.as_str() {
            "picture" | "photo" | "image" => {
                item["image_candidates"] = json!([value.value]);
                item["media_attempted"] = json!(false);
            }
            "price" => {
                let mut price = json!({"display":value.value});
                if let Some((amount, currency)) = verified_price(&value.value) {
                    price["amount"] = json!(amount);
                    price["currency"] = json!(currency);
                }
                item["price"] = price;
            }
            "rating" => match structured_rating(&value.value) {
                Some(rating) => item["rating"] = rating,
                None => facts.push(json!({"label":"Rating","value":value.value,"kind":"text"})),
            },
            "link" => {}
            field => facts.push(json!({"label":field,"value":value.value,"kind":"text"})),
        }
    }
    item["facts"] = json!(facts);
    item
}

fn make(kind: &str, data: Value) -> Result<WorkArtifactDataV1, String> {
    let mut data = data;
    data["kind"] = json!(kind);
    serde_json::from_value(data)
        .map_err(|_| format!("The observed {kind} values could not be displayed."))
}

pub(super) struct ResultSet {
    contract: WorkComparisonV1,
    objects: Vec<(String, WorkArtifactDataV1)>,
    evidence: Vec<WorkEvidenceLink>,
    pub ending: Option<String>,
    pub continuation: Option<WorkContinuationV1>,
}

pub(super) fn build(task: &Task, winner: Option<&str>) -> Result<ResultSet, String> {
    let mut contract = WorkComparisonV1 {
        required: task.fields.clone(),
        candidates: task.candidates.clone(),
        recommended: winner.map(str::to_owned),
    };
    contract.validate().map_err(|_| "Choose exactly one recorded candidate id, or omit the winner when no candidate was verified.".to_owned())?;
    contract
        .candidates
        .sort_by_key(|c| Some(c.id.as_str()) != winner);
    let gaps = task.missing();
    let continuation = task.continuation();
    let ending = (!gaps.is_empty()).then(|| {
        let mut fields = gaps.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        if gaps.len() > 3 {
            fields.push_str(&format!(" and {} more details", gaps.len() - 3));
        }
        if let Some(WorkContinuationV1::OpenSite { site, reason }) = &continuation {
            format!(
                "Still missing {fields}. {} Open {site} to check.",
                reason.note()
            )
        } else {
            format!(
                "Still missing {fields}. {} Check the product page for these details.",
                task.stopped.unwrap_or("The sources did not show them.")
            )
        }
    });
    let mut evidence = Vec::new();
    for c in &contract.candidates {
        for link in std::iter::once(&c.source).chain(c.values.iter().map(|v| &v.source)) {
            if !evidence.contains(link) {
                evidence.push(link.clone());
            }
        }
    }
    let mut objects = Vec::new();
    let recommended = contract
        .candidates
        .iter()
        .find(|c| Some(c.id.as_str()) == winner);
    let (headline, text) = match recommended {
        Some(c) => {
            let deciding = c
                .values
                .iter()
                .filter(|v| {
                    !matches!(v.field.as_str(), "link" | "picture" | "photo" | "image")
                        && v.value.chars().count() <= 24
                })
                .take(2)
                .map(|v| format!("{} {}", v.field, v.value))
                .collect::<Vec<_>>()
                .join(", ");
            let text = if deciding.is_empty() {
                format!("My pick is {}.", c.name)
            } else {
                format!(
                    "I recommend {} based on the verified specifications ({deciding}).",
                    c.name
                )
            };
            (c.name.clone(), text)
        }
        None => ("No verified choice yet".into(), String::new()),
    };
    let text = match (&ending, text.is_empty()) {
        (Some(note), true) => note.clone(),
        (Some(note), false) => format!("{text} {note}"),
        _ => text,
    };
    let figures = recommended
        .into_iter()
        .flat_map(|c| &c.values)
        .filter(|v| {
            verified_field(v)
                && quantity(&v.field, &v.value).is_some()
                && v.value.chars().count() <= 20
                && v.field.chars().count() <= 24
        })
        .take(3)
        .map(|v| json!({"label":v.field,"value":v.value}))
        .collect::<Vec<_>>();
    objects.push((
        "Recommendation".into(),
        make(
            "reply",
            json!({"headline":headline,"text":text,"figures":figures}),
        )?,
    ));
    if !contract.candidates.is_empty() {
        let shopping = contract.required.iter().any(|f| {
            matches!(
                f.as_str(),
                "price" | "rating" | "picture" | "photo" | "image"
            )
        });
        let source_index = |link: &WorkEvidenceLink| {
            evidence
                .iter()
                .position(|s| s == link)
                .expect("all candidate citations registered")
        };
        let fits_picks = contract.candidates.iter().all(|c| {
            use zephium_core::work::objects::limit;
            c.values.iter().all(|v| match v.field.as_str() {
                "price" => v.value.chars().count() <= limit::PICK_PRICE,
                _ => v.field.chars().count() <= limit::FACT_LABEL,
            }) && c
                .values
                .iter()
                .filter(|v| {
                    !matches!(
                        v.field.as_str(),
                        "picture" | "image" | "photo" | "link" | "price"
                    )
                })
                .count()
                <= zephium_core::work::objects::limit::PICK_FACTS
        });
        if shopping && fits_picks {
            let items = contract
                .candidates
                .iter()
                .map(|candidate| pick(candidate, winner, source_index(&candidate.source)))
                .collect::<Vec<_>>();
            objects.push((
                "Compared options".into(),
                make("picks", json!({"facet":"product","items":items}))?,
            ));
        } else {
            let fields = contract
                .required
                .iter()
                .filter(|f| {
                    !matches!(f.as_str(), "picture" | "photo" | "image")
                        && contract
                            .candidates
                            .iter()
                            .any(|c| c.values.iter().any(|v| &v.field == *f))
                })
                .collect::<Vec<_>>();
            let named_entity = contract
                .candidates
                .iter()
                .all(|c| c.name.chars().count() <= zephium_core::work::objects::limit::CELL_ENTITY);
            let mut columns =
                vec![json!({"label":"Option","kind":if named_entity {"entity"} else {"text"}})];
            columns.extend(
                fields
                    .iter()
                    .map(|f| json!({"label":f,"kind":if f.as_str()=="link"{"link"}else{"text"}})),
            );
            let rows = contract
                .candidates
                .iter()
                .map(|c| {
                    let mut cells = vec![c.name.clone()];
                    cells.extend(fields.iter().map(|f| {
                        c.values
                            .iter()
                            .find(|v| &v.field == *f)
                            .map_or(String::new(), |v| v.value.clone())
                    }));
                    let mut row = json!({"cells":cells,"source":source_index(&c.source)});
                    if named_entity {
                        if let Some(photo) = c
                            .values
                            .iter()
                            .find(|v| matches!(v.field.as_str(), "picture" | "image" | "photo"))
                        {
                            row["entity"] = json!({"image":photo.value});
                        }
                    }
                    row
                })
                .collect::<Vec<_>>();
            objects.push((
                "Compared options".into(),
                make("sheet", json!({"columns":columns,"rows":rows}))?,
            ));
        }
        for field in &contract.required {
            let amounts: Vec<_> = contract
                .candidates
                .iter()
                .map(|candidate| {
                    candidate
                        .values
                        .iter()
                        .find(|value| &value.field == field)
                        .and_then(|value| quantity(field, &value.value))
                })
                .collect();
            let mut units = std::collections::BTreeMap::new();
            for (_, unit) in amounts.iter().flatten() {
                *units.entry(unit).or_insert(0usize) += 1;
            }
            let winner_unit = amounts.first().and_then(Option::as_ref).map(|(_, u)| u);
            let Some((unit, _)) = units
                .into_iter()
                .filter(|(_, count)| *count >= 3)
                .max_by_key(|(unit, count)| (Some(*unit) == winner_unit, *count))
            else {
                continue;
            };
            let points: Vec<_> = contract
                .candidates
                .iter()
                .zip(&amounts)
                .map(|(c, amount)| {
                    let value = amount
                        .as_ref()
                        .filter(|(_, u)| u == unit)
                        .map(|(value, _)| value);
                    json!({"x":chart_label(c),"y":value})
                })
                .collect();
            let plot = make(
                "plot",
                json!({
                    "style":"bar_horizontal",
                    "x":{"kind":"category"},
                    "y":{"format":"number","unit":(!unit.is_empty()).then_some(unit)},
                    "series":[{"name":field,"points":points}],
                    "basis":format!("Observed {field} per option. Gaps mean no comparable value.")
                }),
            )?;
            objects.push((field.clone(), plot));
            break;
        }
    }
    for (_, data) in &objects {
        data.validate(evidence.len()).map_err(|_|"The comparison exceeds an answer field limit. Shorten the display names or narrow the selection.".to_owned())?;
    }
    Ok(ResultSet {
        contract,
        objects,
        evidence,
        ending,
        continuation,
    })
}

pub(super) fn partial(task: &Task) -> Result<ResultSet, String> {
    let count = |candidate: &WorkCandidateV1| {
        candidate
            .values
            .iter()
            .filter(|v| verified_field(v))
            .count()
    };
    let best = task
        .candidates
        .iter()
        .min_by_key(|c| std::cmp::Reverse(count(c)));
    let mut result = build(task, best.map(|c| c.id.as_str()))?;
    if let Some(candidate) = best {
        let reason = result.ending.get_or_insert_with(|| {
            format!(
                "{} Check the specifications before choosing.",
                task.stopped
                    .unwrap_or("The final choice could not be verified.")
            )
        });
        if let WorkArtifactDataV1::Reply { text, .. } = &mut result.objects[0].1 {
            *text = format!(
                "{} has {}/{} requested fields verified. {}",
                candidate.name,
                count(candidate),
                task.fields.len(),
                reason
            );
        }
    }
    Ok(result)
}

fn chart_label(candidate: &WorkCandidateV1) -> String {
    let limit = zephium_core::work::objects::limit::PLOT_X;
    if candidate.name.chars().count() <= limit {
        return candidate.name.clone();
    }
    let prefix = format!("{} · ", candidate.id);
    format!(
        "{prefix}{}",
        super::call::clip(&candidate.name, limit - prefix.chars().count())
    )
}

fn structured_rating(value: &str) -> Option<Value> {
    let (score, rest) = value.split_once('/')?;
    let (scale, count) = rest.split_once(" (")?;
    let max = scale.parse::<u8>().ok()?;
    let count = count.strip_suffix(')')?.parse::<u32>().ok()?;
    (count > 0
        && matches!(max, 5 | 10)
        && (0.0..=f64::from(max)).contains(&score.parse::<f64>().ok()?))
    .then(|| json!({"value":score,"max":max,"count":count}))
}

pub(super) async fn publish(
    run: &LeadRun,
    result: &ResultSet,
) -> Result<WorkArtifactId, WorkError> {
    let mut artifacts = Vec::new();
    for (title, data) in &result.objects {
        let mut data = data.clone();
        if run.grant.private || run.is_private() {
            match &mut data {
                WorkArtifactDataV1::Picks { items, .. } => {
                    for item in items {
                        item.image_candidates.clear();
                        item.media_attempted = true;
                    }
                }
                WorkArtifactDataV1::Sheet { rows, .. } => {
                    for row in rows {
                        if let Some(entity) = &mut row.entity {
                            entity.image = None;
                            entity.media_attempted = true;
                        }
                    }
                }
                _ => {}
            }
        }
        let revises = run
            .task()
            .prior_objects
            .iter()
            .find(|(kind, _)| kind == data.kind_name())
            .map(|(_, id)| *id);
        let artifact = WorkArtifactV1 {
            version: 1,
            id: WorkArtifactId::generate(),
            execution: run.probe.execution(),
            node: run.probe.node(),
            attempt: run.probe.attempt(),
            output: run.output.name.clone(),
            title: title.clone(),
            data,
            evidence: result.evidence.clone(),
            review: run.output.review,
            presentation: WorkArtifactPresentationV1::Automatic,
            general_knowledge: result.evidence.is_empty(),
            revises,
            part: None,
        };
        artifact.validate()?;
        artifacts.push(artifact);
    }
    let reply = artifacts.first().ok_or(WorkError::Invalid)?.id;
    let mut step = run.step(WorkStepKindV1::Publish, WorkStepStatus::Succeeded, None);
    step.artifacts = artifacts.iter().map(|a| a.id).collect();
    step.local = Some(Box::new(WorkLocalStepV1 {
        comparison: Some(result.contract.clone()),
        ..Default::default()
    }));
    run.begin(step, artifacts).await?;
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate() -> WorkCandidateV1 {
        WorkCandidateV1 {
            id: "c1".into(),
            name: "Samsung T7".into(),
            url: "https://samsung.com/t7".into(),
            source: WorkEvidenceLink {
                extraction_id: WorkArtifactId::from(7),
                source_id: 1,
            },
            values: vec![],
        }
    }

    #[test]
    fn photo_must_name_this_product_and_its_page_in_the_same_record() {
        let c = candidate();
        let image = "https://images.samsung.com/t7.jpg";
        let mut page = WorkEvidencePreviewV1 {
            version: 1,
            link: c.source.clone(),
            source: WorkEvidenceSourceV1::PublicPage {
                url: c.url.clone(),
                title: c.name.clone(),
            },
            origin: "https://samsung.com".into(),
            role: "paragraph".into(),
            link_destination: None,
            source_bytes: "220".into(),
            truncated: false,
            text: format!("product: Samsung T7 | image: {image} | url: {}", c.url),
        };
        assert!(supports(&c, "picture", image, &page));
        let logo = "https://samsung.com/logo.png";
        page.text = page.text.replace(image, logo);
        assert!(!supports(&c, "picture", logo, &page));
        page.text = format!(
            "product: Samsung T7 | url: {} ;; product: Samsung T9 | image: {image} | url: {}",
            c.url, c.url
        );
        assert!(!supports(&c, "picture", image, &page));
        page.text = "product: Samsung T9 | capacity: 4 TB".into();
        assert!(!supports(&c, "capacity", "4 TB", &page));
        page.text = "capacity: 500 GB".into();
        page.source = WorkEvidenceSourceV1::PublicPage {
            url: "https://samsung.com/t9".into(),
            title: c.name.clone(),
        };
        assert!(!supports(&c, "capacity", "500 GB", &page));
    }

    #[test]
    fn figures_need_observed_currency_scale_and_count() {
        assert!(verified_price("$99").is_none());
        assert!(verified_price("from 99 to 400 EUR").is_none());
        assert_eq!(
            verified_price("20.50 PLN"),
            Some(("20.50".into(), "PLN".into()))
        );
        for rating in ["4.9", "4.9/5", "9/5 (32)", "4.9/5 (many)"] {
            assert!(structured_rating(rating).is_none());
        }
        let rating = structured_rating("4.9/5 (559)").unwrap();
        assert_eq!(rating, json!({"value":"4.9","max":5,"count":559}));
        let mut c = candidate();
        c.values.push(WorkComparisonValueV1 {
            field: "rating".into(),
            value: "4.9".into(),
            source: c.source.clone(),
        });
        let item = pick(&c, Some("c1"), 0);
        assert!(item.get("rating").is_none());
        assert_eq!(item["facts"][0]["value"], "4.9");
    }

    #[test]
    fn numeric_chart_compares_only_like_units_and_follows_the_recommendation() {
        let limits = WorkExecutionLimits {
            operations: 30,
            timeout_seconds: 300,
            model_tokens: 5000,
            cost_micro_usd: 100,
            max_workers: 1,
        };
        let mut task = Task::new("Compare prices", limits, true);
        for (i, price) in ["100 USD", "95 USD", "89 PLN"].into_iter().enumerate() {
            let mut c = candidate();
            c.name = format!("Drive {}", i + 1);
            c.url = format!("https://example.com/{}", i + 1);
            c.source.extraction_id = WorkArtifactId::from(1 + i as u128);
            c.values = vec![WorkComparisonValueV1 {
                field: "price".into(),
                value: price.into(),
                source: c.source.clone(),
            }];
            task.add(c).unwrap();
        }
        let result = build(&task, Some("c2")).unwrap();
        assert_eq!(
            result
                .objects
                .iter()
                .map(|(_, data)| data.kind_name())
                .collect::<Vec<_>>(),
            ["reply", "picks"]
        );
        let WorkArtifactDataV1::Picks { items, .. } = &result.objects[1].1 else {
            panic!()
        };
        assert!(items[0].recommended);
        assert_eq!(
            items[0].price.as_ref().unwrap().currency.as_deref(),
            Some("USD")
        );
        task.candidates[2].values[0].value = "89 USD".into();
        let result = build(&task, Some("c3")).unwrap();
        let WorkArtifactDataV1::Plot { series, y, .. } = &result.objects[2].1 else {
            panic!()
        };
        assert_eq!(series[0].points[0].x, "Drive 3");
        assert_eq!(series[0].points[0].y.as_deref(), Some("89"));
        assert_eq!(y.unit.as_deref(), Some("USD"));
        assert!(result.ending.is_none());
        assert!(build(&task, Some("missing")).is_err());
    }
}
