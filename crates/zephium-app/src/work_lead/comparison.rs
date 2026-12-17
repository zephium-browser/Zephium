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

/// Why a comparison tool call was sent back, as a closed fact for the log.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComparisonHold {
    /// The call's arguments do not have the tool's shape.
    Shape,
    /// No comparison fields were planned yet.
    NotPlanned,
    /// The plan itself was refused.
    Plan,
    /// The citation names no source of this run.
    Citation,
    /// The cited page is not the candidate's own page or row.
    NotItsPage,
    /// The candidate's name differs from what its page or row shows.
    Name,
    /// A value disagrees with one already recorded.
    Disagrees,
    /// The winner is no recorded candidate.
    Winner,
    /// A named option has no page read in this run.
    Unread,
    /// A reply already stands.
    Published,
    /// The result could not be displayed or saved.
    Display,
}

type Held = (ComparisonHold, String);

pub(super) fn record(run: &LeadRun, args: &Value) -> Result<String, Held> {
    use ComparisonHold as H;
    let obs: Observation = serde_json::from_value(args.clone()).map_err(|_| {
        (
            H::Shape,
            "Give one native row or a product page citation with its name and facts.".to_owned(),
        )
    })?;
    if run.task().skilled && !run.task().comparison {
        return Err((H::NotPlanned, super::task::NOT_A_COMPARISON.into()));
    }
    let fields = run.task().fields.clone();
    if fields.is_empty() || obs.facts.len() > 8 {
        return Err((H::NotPlanned, "Plan the comparison fields first.".into()));
    }
    let mut candidate = if obs.source.starts_with('r') {
        run.records
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .candidate(&obs.source, &fields)
            .ok_or((
                H::NotItsPage,
                "That native row has no cited candidate link.".to_owned(),
            ))?
    } else {
        let source = run
            .source(&obs.source)
            .ok_or((H::Citation, "Unknown candidate citation.".to_owned()))?;
        let preview = preview(run, source.clone()).ok_or((
            H::NotItsPage,
            "Use a citation from a read of the candidate page.".to_owned(),
        ))?;
        let WorkEvidenceSourceV1::PublicPage { url, .. } = &preview.source else {
            return Err((
                H::NotItsPage,
                "Use a native row or a read of the candidate's own page.".into(),
            ));
        };
        let name = obs
            .name
            .as_deref()
            .ok_or((H::Shape, "Name the candidate shown on the page.".to_owned()))?;
        if !line(name, 72) || !identifies(name, &preview) {
            return Err((
                H::Name,
                "The cited page must identify this candidate.".into(),
            ));
        }
        if run
            .task()
            .candidates
            .iter()
            .any(|c| &c.url == url && !c.name.eq_ignore_ascii_case(name))
        {
            return Err((
                H::NotItsPage,
                "Use the individual candidate page or a native row for a shared catalog.".into(),
            ));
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
            url: url.clone(),
            source: source.link,
            values,
        }
    };
    if obs
        .name
        .as_ref()
        .is_some_and(|n| !n.eq_ignore_ascii_case(&candidate.name))
    {
        return Err((
            H::Name,
            "The candidate name differs from the native row.".into(),
        ));
    }
    let mut left = Vec::new();
    for fact in obs.facts {
        let field = field_label(&fact.field);
        if !fields.contains(&field) {
            left.push(format!("{field} (not a planned field)"));
            continue;
        }
        // The cited page when it shows the value, else the one read page of
        // this candidate that holds it; never a value no single page holds.
        let cited = run
            .source(&fact.source)
            .and_then(|source| {
                let page = preview(run, source.clone())?;
                supports(&candidate, &field, &fact.value, &page).then_some(source.link)
            })
            .or_else(|| holding_page(run, &candidate.name, &fact.value));
        let Some(link) = cited else {
            left.push(format!(
                "{field} (no read page of {} holds that value as written)",
                candidate.name
            ));
            continue;
        };
        let observed = WorkComparisonValueV1 {
            field,
            value: fact.value,
            source: link,
        };
        if let Some(prior) = candidate
            .values
            .iter_mut()
            .find(|v| v.field == observed.field)
        {
            if prior.value != observed.value {
                if !refines(prior, &observed) {
                    return Err((
                        H::Disagrees,
                        format!("The observed row disagrees on {}.", observed.field),
                    ));
                }
                *prior = observed;
            }
        } else {
            candidate.values.push(observed);
        }
    }
    let id = run.task().add(candidate).map_err(|e| (H::Display, e))?;
    let left = if left.is_empty() {
        String::new()
    } else {
        format!(" Left empty: {}.", left.join("; "))
    };
    Ok(format!("Recorded {id}.{left} {}", run.task().language()))
}

/// The one page of this run that names `name` and holds `value` as written.
fn holding_page(run: &LeadRun, name: &str, value: &str) -> Option<WorkEvidenceLink> {
    let mut pages = run.source_previews().into_iter().filter_map(|source| {
        let page = source.preview?;
        (!page.truncated
            && matches!(page.source, WorkEvidenceSourceV1::PublicPage { .. })
            && identifies(name, &page)
            && contains(&page.text, value))
        .then_some(source.link)
    });
    let first = pages.next()?;
    pages
        .all(|other| other.extraction_id == first.extraction_id)
        .then_some(first)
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

fn price_currency(label: &str) -> Option<&'static str> {
    [
        "USD", "EUR", "GBP", "PLN", "CZK", "CHF", "AUD", "CAD", "NZD", "JPY",
    ]
    .into_iter()
    .find(|currency| {
        label
            .split(|c: char| !c.is_ascii_alphabetic())
            .any(|w| w.eq_ignore_ascii_case(currency))
    })
}

pub(super) fn field_label(field: &str) -> String {
    let words = field
        .trim()
        .replace(['_', '-', '(', ')'], " ")
        .to_lowercase();
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    match words.as_str() {
        "pricing" | "cost" => "price".into(),
        "extension support" | "extensions support" => "extensions".into(),
        _ if price_currency(&words).is_some()
            && words
                .split_whitespace()
                .any(|w| matches!(w, "price" | "cost")) =>
        {
            "price".into()
        }
        _ => words,
    }
}

pub(super) fn priced_cell(label: &str, value: &str) -> String {
    match price_currency(label) {
        Some(currency)
            if value
                .parse::<f64>()
                .is_ok_and(|v| v.is_finite() && v >= 0.0) =>
        {
            format!("{value} {currency}")
        }
        _ => value.to_owned(),
    }
}

fn labeled_value<'a>(segment: &'a str, field: &str) -> Option<&'a str> {
    let (label, value) = segment.trim().split_once(':')?;
    let value = value.trim();
    (field_label(label) == field_label(field) && line(value, 120)).then_some(value)
}

pub(super) fn page_value(
    name: &str,
    field: &str,
    preview: &WorkEvidencePreviewV1,
) -> Option<String> {
    for record in preview.text.split(" ;; ") {
        let segments = || record.split(['|', ';', '\n']).map(str::trim);
        let subject = segments()
            .find_map(|s| labeled_value(s, "product").or_else(|| labeled_value(s, "option")));
        if subject.is_some_and(|s| !s.eq_ignore_ascii_case(name)) {
            continue;
        }
        let plan = segments().find_map(|s| labeled_value(s, "plan"));
        for segment in segments() {
            if let Some(value) = labeled_value(segment, field) {
                if preview.truncated && preview.text.ends_with(value) {
                    continue;
                }
                let value = if field == "price" {
                    priced_cell(segment.split_once(':')?.0, value)
                } else {
                    value.to_owned()
                };
                let display = match plan {
                    Some(plan) if field == "price" => format!("{plan}: {value}"),
                    _ => value,
                };
                if line(&display, 120) {
                    return Some(display);
                }
            }
            if field == "price" {
                for sentence in segment.split(". ") {
                    let sentence = sentence.trim_end_matches(['.', '!', '?']).trim();
                    if preview.truncated && preview.text.ends_with(sentence) {
                        continue;
                    }
                    if let Some(value) = prose_price(name, sentence) {
                        return Some(value);
                    }
                }
            }
        }
    }
    None
}

fn prose_price(name: &str, sentence: &str) -> Option<String> {
    let lower = sentence.to_ascii_lowercase();
    let name = name.to_ascii_lowercase();
    let start = lower.match_indices(&name).find_map(|(i, _)| {
        let before = lower[..i].chars().next_back();
        let after = lower[i + name.len()..].chars().next();
        (!before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric))
            .then_some(i)
    })?;
    let rest = &lower[start + name.len()..];
    let price = [
        " costs ",
        " starts at ",
        " is priced at ",
        " is available for ",
        " is ",
        " for ",
        ": ",
        ", ",
        " (",
    ]
    .into_iter()
    .filter_map(|verb| rest.split_once(verb).map(|(plan, _)| (plan, verb)))
    .find_map(|(plan, verb)| {
        let at = start + name.len() + plan.len() + verb.len();
        let value = sentence[at..].trim().trim_end_matches(')');
        if !price_token(
            value,
            matches!(verb, " costs " | " is priced at " | " starts at "),
        ) {
            return None;
        }
        let qualifier = plan.trim();
        if qualifier.is_empty() && start == 0 {
            return Some(value.to_owned());
        }
        // Keep the full statement when words intervene: a saving or an
        // optional add-on cannot serve as the product's verified price.
        line(sentence, 120).then(|| sentence.to_owned())
    })?;
    line(&price, 120).then_some(price)
}

fn price_token(value: &str, allows_bare: bool) -> bool {
    let amount = value.split('/').next().unwrap_or(value);
    let mut words = amount.split_whitespace();
    let Some(token) = words.next() else {
        return false;
    };
    let next = words.next().unwrap_or_default();
    verified_price(&format!("{token} {next}")).is_some()
        || verified_price(token).is_some()
        || ((token.starts_with('$')
            || (allows_bare
                && (next.is_empty() || matches!(next, "per" | "monthly" | "annually"))))
            && token
                .trim_start_matches('$')
                .parse::<f64>()
                .is_ok_and(|v| v.is_finite() && v >= 0.0))
}

pub(super) fn identifies(name: &str, page: &WorkEvidencePreviewV1) -> bool {
    let WorkEvidenceSourceV1::PublicPage { title, .. } = &page.source else {
        return false;
    };
    contains(title, name)
        || page
            .text
            .split(" ;; ")
            .flat_map(|row| row.split(" | "))
            .filter_map(|s| labeled_value(s, "product").or_else(|| labeled_value(s, "option")))
            .any(|shown| shown.eq_ignore_ascii_case(name))
        || prose_price(name, &page.text).is_some()
}

fn supports(
    c: &WorkCandidateV1,
    field: &str,
    value: &str,
    preview: &WorkEvidencePreviewV1,
) -> bool {
    let WorkEvidenceSourceV1::PublicPage { url, .. } = &preview.source else {
        return false;
    };
    if c.url != *url || !identifies(&c.name, preview) {
        return false;
    }
    if matches!(field, "picture" | "photo" | "image") {
        let lower = value.to_ascii_lowercase();
        return line(value, 4096)
            && value.starts_with("https://")
            && !["favicon", "apple-touch-icon", "logo.", "/logo/"]
                .iter()
                .any(|s| lower.contains(s))
            && preview.text.split(" ;; ").any(|record| {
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
    page_value(&c.name, field, preview).is_some_and(|v| v.eq_ignore_ascii_case(value))
}

fn preview(run: &LeadRun, source: super::run::LeadSource) -> Option<WorkEvidencePreviewV1> {
    source.preview.or_else(|| {
        run.task()
            .excerpts
            .iter()
            .find(|p| p.link == source.link)
            .cloned()
    })
}

fn collect_records(run: &LeadRun) {
    let records = run
        .records
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut task = run.task();
    for row in records.candidates(&task.fields) {
        if task.expected.is_empty()
            || task
                .expected
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&row.name))
        {
            task.observe(row);
        }
    }
}

pub(super) async fn collect_reads(run: &LeadRun) {
    let links = std::mem::take(&mut run.task().pending_reads);
    if links.is_empty() {
        return;
    }
    collect_records(run);
    let cached = run.source_previews();
    for link in links {
        let saved = cached.iter().find(|s| s.link == link);
        let page = match saved.and_then(|s| s.preview.clone()) {
            Some(page) => page,
            None => match run.probe.read_evidence(link).await {
                Ok(page) if page.text.len() <= 8192 => page,
                _ => continue,
            },
        };
        let WorkEvidenceSourceV1::PublicPage { url, title } = &page.source else {
            continue;
        };
        if run.skipped(url) || zephium_agentic::contains_recognized_secret(&page.text) {
            continue;
        }
        let mut task = run.task();
        let names = task
            .expected
            .iter()
            .chain(task.candidates.iter().map(|c| &c.name));
        let mut names = names
            .filter(|n| identifies(n, &page))
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter();
        if let Some(name) = names.next().filter(|_| names.next().is_none()) {
            let existing = task
                .candidates
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case(&name));
            let same_origin = existing.is_none_or(|c| {
                url::Url::parse(&c.url)
                    .ok()
                    .zip(url::Url::parse(url).ok())
                    .is_some_and(|(a, b)| a.origin() == b.origin())
            });
            let mut values = task
                .fields
                .iter()
                .filter(|f| !matches!(f.as_str(), "picture" | "image" | "photo" | "link"))
                .filter_map(|field| {
                    Some(WorkComparisonValueV1 {
                        field: field.clone(),
                        value: page_value(&name, field, &page)?,
                        source: page.link.clone(),
                    })
                })
                .collect::<Vec<_>>();
            if same_origin && (!values.is_empty() || (existing.is_none() && contains(title, &name)))
            {
                if task.fields.iter().any(|f| f == "link")
                    && existing.is_none_or(|c| !c.values.iter().any(|v| v.field == "link"))
                {
                    values.push(WorkComparisonValueV1 {
                        field: "link".into(),
                        value: existing.map_or(url, |c| &c.url).clone(),
                        source: existing.map_or(&page.link, |c| &c.source).clone(),
                    });
                }
                let row = WorkCandidateV1 {
                    id: String::new(),
                    name,
                    url: existing.map_or(url, |c| &c.url).clone(),
                    source: existing.map_or(&page.link, |c| &c.source).clone(),
                    values,
                };
                task.observe(row);
            }
        }
        if saved.is_none() && task.excerpts.len() < 32 {
            task.excerpts.push(page);
        }
    }
}

pub(super) fn currency_missing(value: &str) -> bool {
    let price = value.split_once(": ").map_or(value, |(_, p)| p);
    let amount = price
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .split('/')
        .next()
        .unwrap_or_default();
    amount.trim_start_matches('$').parse::<f64>().is_ok() && price_currency(price).is_none()
}

fn shown_value(value: &WorkComparisonValueV1) -> String {
    if value.field == "price" && !verified_field(value) {
        let note = if currency_missing(&value.value) {
            "currency unconfirmed"
        } else {
            "unconfirmed"
        };
        format!("{} ({note})", value.value)
    } else {
        value.value.clone()
    }
}

pub(super) fn quantity(field: &str, text: &str) -> Option<(String, String)> {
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
    if amount.is_empty() || !amount.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    if amount.parse::<f64>() == Ok(0.0) {
        let (_, currency) = super::found::price(text);
        return Some(("0".into(), currency?.into()));
    }
    let (amount, currency) = super::found::price(text);
    Some((amount?, currency?.into()))
}

pub(super) fn verified_field(value: &WorkComparisonValueV1) -> bool {
    if value.value.starts_with("Listed values: ") {
        return false;
    }
    if matches!(
        value.value.to_ascii_lowercase().as_str(),
        "unknown"
            | "uncertain"
            | "unconfirmed"
            | "not confirmed"
            | "not listed"
            | "not specified"
            | "n/a"
    ) {
        return false;
    }
    match value.field.as_str() {
        "price" => {
            let price = value
                .value
                .split_once(": ")
                .map_or(value.value.as_str(), |(_, p)| p);
            let mut words = price.split_whitespace();
            let token = words
                .next()
                .unwrap_or_default()
                .split('/')
                .next()
                .unwrap_or_default();
            let next = words.next().unwrap_or_default();
            price.eq_ignore_ascii_case("free")
                || verified_price(price).is_some()
                || verified_price(token).is_some()
                || verified_price(&format!("{token} {next}")).is_some()
        }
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
                let mut price = json!({"display":shown_value(value)});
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
            field => {
                facts.push(json!({"label":field_label(field),"value":value.value,"kind":"text"}))
            }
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
    valued: bool,
}

impl ResultSet {
    /// Leaves out the built reply: the lead's own reply stands instead, and
    /// no note of ours is added to it.
    pub(super) fn drop_reply(&mut self) {
        if self
            .objects
            .first()
            .is_some_and(|(_, data)| data.kind_name() == "reply")
        {
            self.objects.remove(0);
        }
        self.ending = None;
    }

    pub(super) fn has_objects(&self) -> bool {
        !self.objects.is_empty()
    }

    /// Marks the named recorded option as the pick in the contract and its
    /// picks card.
    pub(super) fn mark_pick(&mut self, name: &str) {
        let Some(id) = self
            .contract
            .candidates
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name))
            .map(|c| c.id.clone())
        else {
            return;
        };
        self.contract.recommended = Some(id);
        for (_, data) in &mut self.objects {
            if let WorkArtifactDataV1::Picks { items, .. } = data {
                for item in items {
                    item.recommended = item.name.eq_ignore_ascii_case(name);
                }
            }
        }
    }
}

fn deciding_fields(task: &Task) -> Vec<&String> {
    task.fields
        .iter()
        .filter(|f| !matches!(f.as_str(), "link" | "picture" | "image" | "photo"))
        .collect()
}

pub(super) fn supported_choice<'a>(
    task: &'a Task,
    winner: Option<&str>,
) -> Option<(&'a WorkCandidateV1, String)> {
    let deciding = deciding_fields(task);
    let covered = |c: &WorkCandidateV1| {
        !deciding.is_empty()
            && task
                .fields
                .iter()
                .all(|f| c.values.iter().any(|v| &v.field == f && verified_field(v)))
    };
    winner
        .and_then(|id| task.candidates.iter().find(|c| c.id == id && covered(c)))
        .filter(|_| task.scope_covered())
        .and_then(|candidate| {
            let alternative = task
                .candidates
                .iter()
                .filter(|c| c.id != candidate.id && covered(c));
            for other in alternative {
                for field in &deciding {
                    let value = candidate.values.iter().find(|v| &v.field == *field)?;
                    let comparison = other.values.iter().find(|v| &v.field == *field)?;
                    if !value.value.eq_ignore_ascii_case(&comparison.value) {
                        return Some((
                            candidate,
                            format!(
                                "I recommend {}. For {}, {} lists {} and {} lists {}.",
                                candidate.name,
                                field_label(field),
                                candidate.name,
                                shown_value(value),
                                other.name,
                                shown_value(comparison)
                            ),
                        ));
                    }
                }
            }
            None
        })
}

pub(super) fn build(task: &Task, winner: Option<&str>) -> Result<ResultSet, String> {
    if winner.is_some_and(|id| !task.candidates.iter().any(|c| c.id == id)) {
        return Err("Choose a recorded candidate id or omit the winner.".into());
    }
    let choice = supported_choice(task, winner);
    let winner = choice.as_ref().map(|(c, _)| c.id.as_str());
    let mut contract = WorkComparisonV1 {
        required: task.fields.clone(),
        candidates: task.candidates.clone(),
        recommended: winner.map(str::to_owned),
    };
    if !contract.required.is_empty() || !contract.candidates.is_empty() {
        contract
            .validate()
            .map_err(|_| "The recorded comparison could not be displayed.".to_owned())?;
    }
    contract
        .candidates
        .sort_by_key(|c| Some(c.id.as_str()) != winner);
    let gaps = task.missing();
    let continuation = task.continuation();
    let choosing = task.shape.choice;
    let ending = if gaps.is_empty() && winner.is_none() && contract.candidates.len() < 2 {
        choosing.then(|| "Only one option could be compared on these details.".into())
    } else if gaps.is_empty() {
        None
    } else {
        let note = match &continuation {
            Some(WorkContinuationV1::OpenSite { site, reason }) => {
                format!("{} Check {site} for {}.", reason.note(), gaps.join(", "))
            }
            None => format!("The pages read did not show {}.", gaps.join(", ")),
        };
        Some(super::call::clip(&note, MAX_WORK_STEP_NOTE_BYTES - 4))
    };
    let valued = |c: &&WorkCandidateV1| {
        c.values
            .iter()
            .any(|v| !matches!(v.field.as_str(), "link" | "picture" | "image" | "photo"))
    };
    let valued_any = contract.candidates.iter().any(|c| valued(&c));
    let shared = deciding_fields(task).iter().any(|f| {
        contract
            .candidates
            .iter()
            .filter(|c| c.values.iter().any(|v| &v.field == *f))
            .count()
            >= 2
    });
    let mut evidence = Vec::new();
    for link in contract.candidates.iter().map(|c| &c.source).chain(
        contract
            .candidates
            .iter()
            .flat_map(|c| c.values.iter().map(|v| &v.source)),
    ) {
        if evidence.len() < MAX_ARTIFACT_EVIDENCE && !evidence.contains(link) {
            evidence.push(link.clone());
        }
    }
    for link in &task.additional_sources {
        if evidence.len() < MAX_ARTIFACT_EVIDENCE && !evidence.contains(link) {
            evidence.push(link.clone());
        }
    }
    let mut objects = Vec::new();
    let recommended = contract
        .candidates
        .iter()
        .find(|c| Some(c.id.as_str()) == winner);
    let (headline, text) = match choice {
        Some((candidate, reason)) => (candidate.name.clone(), reason),
        None => {
            let details = contract
                .candidates
                .iter()
                .filter_map(|c| {
                    let fact = c.values.iter().find(|v| {
                        !matches!(v.field.as_str(), "link" | "picture" | "image" | "photo")
                    })?;
                    Some(format!(
                        "{} — {}: {}.",
                        c.name,
                        field_label(&fact.field),
                        shown_value(fact)
                    ))
                })
                .take(3)
                .collect::<Vec<_>>()
                .join(" ");
            (COMPARED.into(), details)
        }
    };
    let limit = zephium_core::work::objects::limit::REPLY_TEXT;
    let text = match &ending {
        Some(note) if text.is_empty() => super::call::clip(note, limit - 3),
        Some(note) => {
            let note = super::call::clip(note, limit * 2 / 3);
            format!(
                "{} {note}",
                super::call::clip(&text, limit - note.len() - 3)
            )
        }
        None if text.is_empty() => "The pages read did not show the requested details.".into(),
        None if winner.is_none() && choosing => format!(
            "{} Choose according to which of these details matters most to you.",
            super::call::clip(&text, limit - 72)
        ),
        None => super::call::clip(&text, limit - 3),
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
        .map(|v| json!({"label":field_label(&v.field),"value":v.value}))
        .collect::<Vec<_>>();
    objects.push((
        if winner.is_some() {
            "Recommendation".into()
        } else {
            "Comparison".into()
        },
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
                "price" => shown_value(v).chars().count() <= limit::PICK_PRICE,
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
        if shopping && fits_picks && valued_any {
            let items = contract
                .candidates
                .iter()
                .map(|candidate| pick(candidate, winner, source_index(&candidate.source)))
                .collect::<Vec<_>>();
            objects.push((
                "Compared options".into(),
                make("picks", json!({"facet":"product","items":items}))?,
            ));
        }
        if shared {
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
            let mut labels = std::collections::BTreeSet::from(["option".to_owned()]);
            let fields: Vec<_> = fields
                .into_iter()
                .filter(|f| labels.insert(field_label(f)))
                .collect();
            let named_entity = contract
                .candidates
                .iter()
                .all(|c| c.name.chars().count() <= zephium_core::work::objects::limit::CELL_ENTITY);
            let mut columns =
                vec![json!({"label":"Option","kind":if named_entity {"entity"} else {"text"}})];
            columns.extend(
                fields
                    .iter()
                    .map(|f| json!({"label":field_label(f),"kind":if f.as_str()=="link"{"link"}else{"text"}})),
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
                            .map_or_else(String::new, shown_value)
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
                "Comparison table".into(),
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
            let field = field_label(field);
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
    objects[0]
        .1
        .validate(evidence.len())
        .map_err(|_| "The answer could not be displayed.")?;
    objects.retain(|(_, data)| data.validate(evidence.len()).is_ok());
    Ok(ResultSet {
        contract,
        objects,
        evidence,
        ending,
        continuation,
        valued: valued_any,
    })
}

pub(super) async fn ending(
    run: &LeadRun,
    request: &str,
    winner: Option<&str>,
) -> Result<ResultSet, String> {
    collect_reads(run).await;
    collect_records(run);
    let execution = run
        .execution()
        .await
        .map_err(|_| "The page findings could not be loaded.")?;
    let skipped: Vec<String> = execution
        .steps
        .iter()
        .filter_map(|step| match &step.kind {
            WorkStepKindV1::Read { url, .. } if run.skipped(url) => Some(url.clone()),
            _ => None,
        })
        .collect();
    let rows = finding_values(&run.task(), &execution, |url| {
        skipped.iter().any(|s| s == url)
    });
    for row in rows {
        run.task().observe(row);
    }
    let mut result = build(&run.task(), winner)?;
    // Only a request that compares keeps comparison wording.
    let choosing = run.task().shape.choice || compares(request);
    let asked = super::lead::request_phrase(
        request,
        16,
        zephium_core::work::objects::limit::REPLY_HEADLINE,
    );
    if !choosing {
        // Nothing was compared: the reply is named for what was asked, never "how the options compare".
        if let (Some(asked), Some((_, WorkArtifactDataV1::Reply { headline, .. }))) =
            (&asked, result.objects.first_mut())
        {
            if headline == COMPARED {
                *headline = asked.clone();
            }
        }
    }
    if !result.valued {
        // Without a plan there are no field labels to hold findings to.
        let planned = !run.task().fields.is_empty();
        let (points, links) = if planned {
            labeled_findings(run, &execution)
        } else {
            read_findings(run, &execution, request)
        };
        let read = read_hosts(run, &execution);
        if let WorkArtifactDataV1::Reply {
            headline,
            text,
            points: shown,
            ..
        } = &mut result.objects[0].1
        {
            let limit = zephium_core::work::objects::limit::REPLY_TEXT;
            if !points.is_empty() {
                *headline = "What the pages show".into();
                *text =
                    super::call::clip(&format!("Here is what the pages show. {text}"), limit - 3);
            } else if !choosing {
                // Said in the person's words, never the plan's field names.
                let wanted = asked
                    .as_deref()
                    .map_or_else(|| "what you asked for".to_owned(), lower_first);
                let said = if read.0 > 0 {
                    let pages = if read.0 == 1 { "page" } else { "pages" };
                    format!(
                        "I read {} {pages} on {} but couldn't find {wanted} there.",
                        read.0,
                        read_sites(&read.1)
                    )
                } else {
                    format!("I couldn't read {wanted} on the pages I reached.")
                };
                *text = super::call::clip(&said, limit - 3);
            } else if read.0 > 0 {
                let pages = if read.0 == 1 { "page" } else { "pages" };
                *text = super::call::clip(
                    &format!("I read {} {pages} on {}. {text}", read.0, read.1.join(", ")),
                    limit - 3,
                );
            }
            *shown = points;
        }
        result.evidence = links;
    }
    Ok(result)
}

/// A comparison's points when no option holds a value: only findings that
/// state one of the planned fields ("Price: 8 USD") on a page of one of its
/// options, each named by its option. Page furniture never qualifies.
fn labeled_findings(
    run: &LeadRun,
    execution: &WorkExecutionFact,
) -> (Vec<String>, Vec<WorkEvidenceLink>) {
    let key = |text: &str| {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase()
    };
    let (fields, options) = {
        let task = run.task();
        let mut options = task.expected.clone();
        for c in &task.candidates {
            if !options.iter().any(|o| o.eq_ignore_ascii_case(&c.name)) {
                options.push(c.name.clone());
            }
        }
        (task.fields.clone(), options)
    };
    let mut points = Vec::new();
    let mut links = Vec::new();
    for step in &execution.steps {
        let WorkStepKindV1::Read { url, .. } = &step.kind else {
            continue;
        };
        if step.status != WorkStepStatus::Succeeded || run.skipped(url) {
            continue;
        }
        let pages: Vec<_> = execution
            .artifacts
            .iter()
            .filter(|a| step.artifacts.contains(&a.id))
            .collect();
        let page = key(&format!(
            "{} {}",
            crate::work_sites::host_of(url).unwrap_or_default(),
            pages
                .iter()
                .map(|a| a.title.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        ));
        let mut named = options.iter().filter(|o| page.contains(&key(o)));
        let (Some(option), None) = (named.next(), named.next()) else {
            continue;
        };
        for a in pages {
            let WorkArtifactDataV1::Findings { items, .. } = &a.data else {
                continue;
            };
            for item in items {
                if item.general_knowledge
                    || item.confidence != WorkConfidence::Supported
                    || zephium_agentic::contains_recognized_secret(&item.claim)
                    || !informative(&item.claim)
                {
                    continue;
                }
                let Some((label, value)) = item.claim.split_once(':') else {
                    continue;
                };
                let field = field_label(label);
                let value = value.trim();
                if !fields.contains(&field)
                    || matches!(field.as_str(), "link" | "picture" | "image" | "photo")
                    || !line(value, 120)
                {
                    continue;
                }
                let Some(link) = item
                    .evidence
                    .first()
                    .and_then(|i| a.evidence.get(usize::from(*i)))
                else {
                    continue;
                };
                let point = super::call::clip(
                    &format!("{option} — {}: {value}", label.trim()),
                    zephium_core::work::objects::limit::REPLY_POINT - 3,
                );
                if points.contains(&point) {
                    continue;
                }
                if !links.contains(link) {
                    links.push(link.clone());
                }
                points.push(point);
                if points.len() == zephium_core::work::objects::limit::REPLY_POINTS {
                    return (points, links);
                }
            }
        }
    }
    (points, links)
}

const COMPARED: &str = "How the options compare";

fn compares(request: &str) -> bool {
    request
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| {
            matches!(
                word,
                "compare"
                    | "versus"
                    | "vs"
                    | "best"
                    | "recommend"
                    | "choose"
                    | "porównaj"
                    | "poleć"
            )
        })
}

/// The sites a person knows the read hosts by: "YouTube", not "www.youtube.com".
fn read_sites(hosts: &[String]) -> String {
    let mut names: Vec<String> = Vec::new();
    for host in hosts {
        let name = crate::work_sites::site_of(&format!("https://{host}/"))
            .map_or_else(|| host.clone(), |site| crate::work_sites::site_name(&site));
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.join(", ")
}

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        // "Three recent YouTube videos" reads on inside a sentence; "YouTube videos" stays.
        Some(first) if chars.clone().next().is_some_and(char::is_lowercase) => {
            first.to_lowercase().collect::<String>() + chars.as_str()
        }
        _ => text.to_owned(),
    }
}

fn read_hosts(run: &LeadRun, execution: &WorkExecutionFact) -> (usize, Vec<String>) {
    let mut count = 0;
    let mut hosts = Vec::new();
    for step in &execution.steps {
        let WorkStepKindV1::Read { url, .. } = &step.kind else {
            continue;
        };
        if step.status != WorkStepStatus::Succeeded || run.skipped(url) {
            continue;
        }
        count += 1;
        if let Some(host) = url::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
        {
            if hosts.len() < 3 && !hosts.contains(&host) {
                hosts.push(host);
            }
        }
    }
    (count, hosts)
}

/// Values a candidate's own page stated as labeled findings ("Offline: yes"),
/// cited to that finding, for the planned fields the page excerpt left open.
fn finding_values(
    task: &Task,
    execution: &WorkExecutionFact,
    skipped: impl Fn(&str) -> bool,
) -> Vec<WorkCandidateV1> {
    let mut rows = Vec::new();
    for step in &execution.steps {
        let WorkStepKindV1::Read { url, .. } = &step.kind else {
            continue;
        };
        if step.status != WorkStepStatus::Succeeded || skipped(url) {
            continue;
        }
        for candidate in task.candidates.iter().filter(|c| &c.url == url) {
            let mut values: Vec<WorkComparisonValueV1> = Vec::new();
            for a in execution
                .artifacts
                .iter()
                .filter(|a| step.artifacts.contains(&a.id))
            {
                let WorkArtifactDataV1::Findings { items, .. } = &a.data else {
                    continue;
                };
                for item in items {
                    if item.general_knowledge
                        || item.confidence != WorkConfidence::Supported
                        || zephium_agentic::contains_recognized_secret(&item.claim)
                    {
                        continue;
                    }
                    let Some(source) = item
                        .evidence
                        .first()
                        .and_then(|i| a.evidence.get(usize::from(*i)))
                    else {
                        continue;
                    };
                    let Some((label, value)) = item.claim.split_once(':') else {
                        continue;
                    };
                    let field = field_label(label);
                    let value = value.trim();
                    if !task.fields.contains(&field)
                        || matches!(field.as_str(), "link" | "picture" | "image" | "photo")
                        || !line(value, 120)
                        || candidate.values.iter().any(|v| v.field == field)
                        || values.iter().any(|v| v.field == field)
                    {
                        continue;
                    }
                    values.push(WorkComparisonValueV1 {
                        field,
                        value: value.to_owned(),
                        source: source.clone(),
                    });
                }
            }
            if !values.is_empty() {
                rows.push(WorkCandidateV1 {
                    values,
                    ..candidate.clone()
                });
            }
        }
    }
    rows
}

/// Whether a page finding says something: not a heading, a byline, a bare
/// label or a note about the page itself.
fn informative(claim: &str) -> bool {
    let lower = claim.to_lowercase();
    let words: Vec<&str> = claim.split_whitespace().collect();
    if !claim.chars().any(char::is_alphanumeric)
        || claim.trim_end().ends_with(':')
        || words.len() < 3
        || ["this article", "this page", "this document", "see also"]
            .iter()
            .any(|p| lower.starts_with(p))
        || announcement(&lower)
        || credit(&lower)
        || promotion(&lower)
        || legal(&lower)
    {
        return false;
    }
    words.iter().any(|w| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric());
        w.chars().next().is_some_and(|c| !c.is_uppercase())
            && !matches!(
                w,
                "and"
                    | "of"
                    | "the"
                    | "in"
                    | "for"
                    | "to"
                    | "with"
                    | "on"
                    | "a"
                    | "an"
                    | "van"
                    | "von"
                    | "de"
                    | "da"
                    | "del"
                    | "di"
            )
    })
}

/// A release post's own opening: it announces, it does not say what changed.
fn announcement(lower: &str) -> bool {
    let lower = lower.replace('\u{2019}', "'");
    [
        "we're excited",
        "we are excited",
        "we're happy",
        "we are happy",
        "we're pleased",
        "we are pleased",
        "we're thrilled",
        "we are thrilled",
        "we're proud",
        "we are proud",
        "i'm excited",
        "today we",
        "as a reminder",
    ]
    .iter()
    .any(|p| lower.starts_with(p))
}

/// A page's legal footer: who owns the site, never what it says.
fn legal(lower: &str) -> bool {
    lower.contains('\u{a9}')
        || lower.starts_with("(c) ")
        || [
            "copyright",
            "all rights reserved",
            "or its affiliates",
            "terms of use",
            "terms of service",
            "privacy policy",
            "privacy notice",
        ]
        .iter()
        .any(|p| lower.contains(p))
}

/// Whether a line bears on the request: it shares a word the request asks
/// about, never only the site it names, or it states a labelled value
/// ("VRAM: 32 GB"), or gives a figure a price question wants.
fn bears_on(claim: &str, request: &str) -> bool {
    const ASKED_ABOUT_NOTHING: &[&str] = &[
        "what",
        "does",
        "do",
        "did",
        "the",
        "and",
        "for",
        "with",
        "right",
        "now",
        "how",
        "much",
        "are",
        "is",
        "on",
        "can",
        "you",
        "this",
        "that",
        "from",
        "about",
        "which",
        "who",
        "when",
        "where",
        "why",
        "will",
        "there",
        "their",
        "have",
        "has",
        "any",
        "all",
        "some",
        "get",
        "find",
        "show",
        "tell",
        "me",
        "please",
        "current",
        "currently",
        "today",
        "latest",
        "its",
        "into",
        "out",
        "than",
        "then",
        "your",
        "my",
        "our",
        "www",
        "com",
        "org",
        "net",
    ];
    let sites: Vec<String> = request
        .split_whitespace()
        .filter(|w| w.contains('.'))
        .flat_map(|w| w.split('.').map(str::to_lowercase).collect::<Vec<_>>())
        .collect();
    let terms = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() >= 3)
            .map(str::to_lowercase)
            .collect()
    };
    let asked: Vec<String> = terms(request)
        .into_iter()
        .filter(|w| !ASKED_ABOUT_NOTHING.contains(&w.as_str()) && !sites.contains(w))
        .collect();
    if asked.is_empty() {
        return true;
    }
    if claim.chars().any(|c| c.is_ascii_digit()) && claim.contains(':') {
        return true;
    }
    let priced = asked.iter().any(|w| {
        [
            "cost", "costs", "price", "prices", "fare", "fares", "fee", "fees", "cheap",
        ]
        .contains(&w.as_str())
    });
    if priced
        && claim.chars().any(|c| c.is_ascii_digit())
        && claim.contains(['$', '\u{20ac}', '\u{a3}'])
    {
        return true;
    }
    terms(claim).iter().any(|word| {
        asked.iter().any(|term| {
            word == term
                || (term.chars().count() >= 4
                    && word.chars().count() >= 4
                    && (word.starts_with(term.as_str()) || term.starts_with(word.as_str())))
        })
    })
}

/// A site's sign-up box or slogan, not a fact about the option.
fn promotion(lower: &str) -> bool {
    [
        "no spam",
        "in your inbox",
        "newsletter",
        "subscribe",
        "sign up for",
        "award-winning",
        "cookies",
    ]
    .iter()
    .any(|p| lower.contains(p))
}

/// Who made a change, not the change: credit lines and changelog entries.
fn credit(lower: &str) -> bool {
    let changelog = lower.starts_with("[ ")
        && lower[2..]
            .split_whitespace()
            .next()
            .is_some_and(|hash| hash.len() >= 7 && hash.chars().all(|c| c.is_ascii_hexdigit()));
    changelog
        || lower.contains("(semver-")
        || lower.contains("was a contribution by")
        || lower.contains("was contributed by")
        || [
            "contributed by",
            "a contribution by",
            "thanks to",
            "authored by",
            "written by",
        ]
        .iter()
        .any(|p| lower.starts_with(p))
}

/// The answer to what changed or differs, from the findings of the pages the
/// run read: the page of the changed subject first, summaries of the changes
/// as the text and the listed changes as points, each finding cited.
pub(super) fn difference_answer(
    run: &LeadRun,
    execution: &WorkExecutionFact,
) -> Option<(String, String, Vec<String>, Vec<WorkEvidenceLink>)> {
    use zephium_core::work::objects::limit;
    let shape = run.task().shape.clone();
    let mut found: Vec<(bool, u8, String, WorkEvidenceLink)> = Vec::new();
    for step in &execution.steps {
        let WorkStepKindV1::Read { url, .. } = &step.kind else {
            continue;
        };
        if step.status != WorkStepStatus::Succeeded || run.skipped(url) {
            continue;
        }
        for a in execution
            .artifacts
            .iter()
            .filter(|a| step.artifacts.contains(&a.id))
        {
            let WorkArtifactDataV1::Findings { items, .. } = &a.data else {
                continue;
            };
            let subject_page = shape.directed
                && shape
                    .subjects
                    .first()
                    .is_some_and(|s| contains(&a.title, s));
            for item in items {
                let claim = item.claim.split_whitespace().collect::<Vec<_>>().join(" ");
                if item.general_knowledge
                    || item.confidence != WorkConfidence::Supported
                    || zephium_agentic::contains_recognized_secret(&claim)
                    || !informative(&claim)
                {
                    continue;
                }
                let Some(source) = item
                    .evidence
                    .first()
                    .and_then(|i| a.evidence.get(usize::from(*i)))
                else {
                    continue;
                };
                let lower = claim.to_lowercase();
                let rank = if lower.contains("change") {
                    0
                } else if claim
                    .split_once(": ")
                    .is_some_and(|(label, _)| label.split_whitespace().count() <= 6)
                {
                    1
                } else {
                    2
                };
                if !found.iter().any(|(_, _, c, _)| c == &claim) {
                    found.push((subject_page, rank, claim, source.clone()));
                }
            }
        }
    }
    if found.iter().any(|(on, ..)| *on) {
        found.retain(|(on, ..)| *on);
    }
    found.sort_by_key(|(_, rank, ..)| *rank);
    let mut found = found.into_iter();
    let (_, _, lead, lead_source) = found.next()?;
    let mut links = vec![lead_source];
    let mut points = Vec::new();
    for (_, _, claim, source) in found {
        let point = super::call::clip(&claim, limit::REPLY_POINT - 3);
        if points.contains(&point) {
            continue;
        }
        if !links.contains(&source) {
            links.push(source);
        }
        points.push(point);
        if points.len() == limit::REPLY_POINTS {
            break;
        }
    }
    let headline = match (shape.directed, shape.subjects.as_slice()) {
        (true, [a, ..]) => format!("What changed in {a}"),
        (false, [a, b, ..]) => format!("How {a} and {b} differ"),
        _ => "What changed".into(),
    };
    Some((
        super::call::clip(&headline, limit::REPLY_HEADLINE - 3),
        super::call::clip(&lead, limit::REPLY_TEXT - 3),
        points,
        links,
    ))
}

pub(super) fn read_findings(
    run: &LeadRun,
    execution: &WorkExecutionFact,
    request: &str,
) -> (Vec<String>, Vec<WorkEvidenceLink>) {
    let mut points = Vec::new();
    let mut links = Vec::new();
    for step in &execution.steps {
        let WorkStepKindV1::Read { url, .. } = &step.kind else {
            continue;
        };
        if step.status != WorkStepStatus::Succeeded || run.skipped(url) {
            continue;
        }
        for a in execution
            .artifacts
            .iter()
            .filter(|a| step.artifacts.contains(&a.id))
        {
            let finding = match &a.data {
                WorkArtifactDataV1::Findings { items, .. } => items.iter().find_map(|item| {
                    let source = item
                        .evidence
                        .first()
                        .and_then(|i| a.evidence.get(usize::from(*i)))?;
                    if item.general_knowledge
                        || zephium_agentic::contains_recognized_secret(&item.claim)
                        || !informative(&item.claim)
                        || !bears_on(&item.claim, request)
                    {
                        return None;
                    }
                    let claim = match item.confidence {
                        WorkConfidence::Supported => item.claim.clone(),
                        _ => format!("Unconfirmed: {}", item.claim),
                    };
                    Some((claim, source))
                }),
                WorkArtifactDataV1::ComparisonMatrix {
                    subjects,
                    criteria,
                    cells,
                    ..
                } => subjects.iter().zip(cells).find_map(|(subject, cells)| {
                    criteria.iter().zip(cells).find_map(|(criterion, cell)| {
                        if cell.general_knowledge {
                            return None;
                        }
                        let source = cell
                            .evidence
                            .first()
                            .and_then(|i| a.evidence.get(usize::from(*i)))?;
                        let value = super::records::observed_cell(criterion, cell)?;
                        if value.starts_with("https://") {
                            return None;
                        }
                        Some((
                            format!(
                                "{} — {}: {value}",
                                subject.name,
                                field_label(&criterion.name)
                            ),
                            source,
                        ))
                    })
                }),
                _ => None,
            };
            let Some((claim, link)) = finding else {
                continue;
            };
            if zephium_agentic::contains_recognized_secret(&claim) {
                continue;
            }
            let point = super::call::clip(
                &claim.split_whitespace().collect::<Vec<_>>().join(" "),
                zephium_core::work::objects::limit::REPLY_POINT - 3,
            );
            if point.is_empty() || points.contains(&point) {
                continue;
            }
            if !links.contains(link) {
                links.push(link.clone());
            }
            points.push(point);
            if points.len() == zephium_core::work::objects::limit::REPLY_POINTS {
                return (points, links);
            }
        }
    }
    (points, links)
}

fn chart_label(candidate: &WorkCandidateV1) -> String {
    let limit = zephium_core::work::objects::limit::PLOT_X;
    if candidate.name.chars().count() <= limit {
        return candidate.name.clone();
    }
    super::call::clip(&candidate.name, limit)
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
    let held = run.execution().await.ok();
    for (title, data) in &result.objects {
        let mut data = data.clone();
        if let Some(execution) = &held {
            let current: Vec<&WorkArtifactDataV1> = execution
                .artifacts
                .iter()
                .filter(|a| !execution.artifacts.iter().any(|b| b.revises == Some(a.id)))
                .map(|a| &a.data)
                .collect();
            super::objects::say_unpriced(&mut data, &current);
        }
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
        if let WorkArtifactDataV1::Picks { items, .. } = &mut data {
            let asked = run.task().asked.clone();
            for item in items.iter_mut() {
                super::found::gate_pick(item, &asked, None);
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
        comparison: (!result.contract.required.is_empty()).then(|| result.contract.clone()),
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
    fn prices_keep_their_plan_currency_and_source_without_guessing_an_amount() {
        let c = candidate();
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
            source_bytes: "300".into(),
            truncated: false,
            text: String::new(),
        };
        for (text, value, covered) in [
            ("Plan: Single | Price (USD): 34", "Single: 34 USD", true),
            ("Price: 34", "34", false),
            ("Samsung T7 costs $34.", "$34", false),
            (
                "Samsung T7 costs 34 EUR per month.",
                "34 EUR per month",
                true,
            ),
        ] {
            page.text = text.into();
            assert!(supports(&c, "price", value, &page));
            let fact = WorkComparisonValueV1 {
                field: "price".into(),
                value: value.into(),
                source: page.link.clone(),
            };
            assert_eq!(verified_field(&fact), covered);
            assert_eq!(shown_value(&fact).contains("unconfirmed"), !covered);
        }
        page.truncated = true;
        page.text = "Cost: 34 EUR | More plans fol".into();
        assert!(supports(&c, "price", "34 EUR", &page));
        page.text = "Cost: 3".into();
        assert!(!supports(&c, "price", "3", &page));
        page.text = "Samsung T7 is 10 years old.".into();
        assert_eq!(page_value(&c.name, "price", &page), None);
        page.text = "A warranty costs 34 EUR.".into();
        assert_eq!(page_value(&c.name, "price", &page), None);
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
    fn different_prices_keep_both_citations_and_do_not_decide_a_choice() {
        let limits = WorkExecutionLimits {
            operations: 30,
            timeout_seconds: 300,
            model_tokens: 5000,
            cost_micro_usd: 100,
            max_workers: 1,
        };
        let mut task = Task::new("Compare prices", limits, true);
        let mut item = candidate();
        let other_link = WorkEvidenceLink {
            source_id: 2,
            ..item.source.clone()
        };
        item.values.push(WorkComparisonValueV1 {
            field: "price".into(),
            value: "8 USD".into(),
            source: item.source.clone(),
        });
        task.observe(item.clone());
        item.values[0].value = "12 USD".into();
        item.values[0].source = other_link.clone();
        task.observe(item.clone());
        item.name = "Another drive".into();
        item.url = "https://example.com/drive".into();
        task.observe(item);
        let result = build(&task, Some("c1")).unwrap();
        assert_eq!(result.contract.recommended, None);
        assert!(result.evidence.contains(&other_link));
        let price = &result.contract.candidates[0].values[0];
        assert!(
            price.value.contains("8 USD")
                && price.value.contains("12 USD")
                && !verified_field(price)
        );
    }

    #[test]
    fn options_without_shared_values_get_no_table_and_choosing_words_only_for_a_choice() {
        let limits = WorkExecutionLimits {
            operations: 30,
            timeout_seconds: 300,
            model_tokens: 5000,
            cost_micro_usd: 100,
            max_workers: 1,
        };
        for (request, choosing) in [
            ("Compare Python 3.14 and Python 3.13", false),
            ("Recommend Python 3.14 or Python 3.13", true),
        ] {
            let mut task = Task::new(request, limits, false);
            task.fields = vec!["language".into(), "runtime".into()];
            for (i, name) in ["Python 3.14", "Python 3.13"].into_iter().enumerate() {
                let mut c = candidate();
                c.name = name.into();
                c.url = format!("https://docs.python.org/{i}");
                task.add(c).unwrap();
            }
            let result = build(&task, None).unwrap();
            assert!(!result.valued);
            assert_eq!(result.objects.len(), 1, "{request}");
            let WorkArtifactDataV1::Reply { text, .. } = &result.objects[0].1 else {
                panic!()
            };
            assert!(!text.contains("did not establish"));
            // A gap is stated, never handed to the person as homework.
            assert!(!text.contains("before choosing"), "{choosing} {text}");
            assert!(text.contains("did not show"), "{text}");
            assert!(text.contains("language, runtime"), "{text}");
            let source = task.candidates[0].source.clone();
            task.candidates[0].values.push(WorkComparisonValueV1 {
                field: "language".into(),
                value: "Template strings".into(),
                source,
            });
            let result = build(&task, None).unwrap();
            assert!(result.valued);
            assert!(result.objects.iter().all(|(_, o)| o.kind_name() != "sheet"));
            let source = task.candidates[1].source.clone();
            task.candidates[1].values.push(WorkComparisonValueV1 {
                field: "language".into(),
                value: "Free threading".into(),
                source,
            });
            let result = build(&task, None).unwrap();
            let WorkArtifactDataV1::Sheet { columns, rows, .. } = &result.objects[1].1 else {
                panic!()
            };
            assert_eq!(columns.len(), 2);
            assert_eq!(rows[1].cells, ["Python 3.13", "Free threading"]);
        }
    }

    #[test]
    fn page_furniture_is_not_a_finding() {
        for junk in [
            ":",
            "See also",
            "Interpreter improvements:",
            "Adam Turner and Hugo van Kemenade",
            "This article explains the new features in Python 3.14.",
            // The Node.js 24 release post's opening and its credits.
            "We\u{2019}re excited to announce the release of Node.js 24! This release brings several significant updates.",
            "As a reminder, Node.js 24 will enter long-term support (LTS) in October.",
            "The V8 update was a contribution by Michaël Zasso in #58070.",
            "This change was a contribution by Stephen Belanger in #55552.",
            "Contributed by Joyee Cheung in #51977",
            "[ 02b0bc01fe ] - (SEMVER-MAJOR) deps: update V8 to 12.4.254.14 (Michaël Zasso) #52465",
            "Rafael Gonzaga",
            "RG",
            // The Raycast and Alfred pages' furniture.
            "Get product updates and news in your inbox. No spam.",
            "Mastering Quicklinks in Raycast",
            "⌘2",
            "Alfred is an award-winning productivity app for macOS.",
        ] {
            assert!(!informative(junk), "{junk}");
        }
        for claim in [
            "VRAM: 32 GB",
            "PEP 750: Template strings",
            "A new type of interpreter",
            "The V8 engine is updated to version 13.6.",
            "AsyncLocalStorage now uses AsyncContextFrame by default.",
            "32-bit Windows (x86) as of Node.js 23.0.0.",
        ] {
            assert!(informative(claim), "{claim}");
        }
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
            ["reply", "picks", "sheet"]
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
        let WorkArtifactDataV1::Plot { series, y, .. } = &result.objects[3].1 else {
            panic!()
        };
        assert_eq!(series[0].points[0].x, "Drive 3");
        assert_eq!(series[0].points[0].y.as_deref(), Some("89"));
        assert_eq!(y.unit.as_deref(), Some("USD"));
        assert!(result.ending.is_none());
        assert!(build(&task, Some("missing")).is_err());
    }
}
