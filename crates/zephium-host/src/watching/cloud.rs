use super::*;
use serde_json::{json, Value};
use zephium_account::{AccountError, AccountToken, Client, WatchCall};
use zephium_product::watching::{millis, timestamp, Finding, Sync};
use zephium_store::SqliteStore;

pub struct Allowance {
    pub account: String,
    pub used: u64,
    pub limit: u64,
    pub count: usize,
}

struct Session {
    client: Client,
    token: Arc<AccountToken>,
    account: String,
}
impl Session {
    async fn load(store: Arc<SqliteStore>) -> Result<Self, Problem> {
        let (origin, token) = tokio::task::spawn_blocking(move || {
            let session = crate::account::card_session(&store)?;
            session.session().bearer().ok()?;
            session.session().active_session()
        })
        .await
        .ok()
        .flatten()
        .ok_or(Problem::Account)?;
        let client = Client::new(origin).map_err(problem)?;
        let profile = client.profile(&token).await.map_err(problem)?;
        let account = zephium_core::work::context::url_revision(&format!(
            "{}#{}",
            client.origin().as_str(),
            profile.id
        ));
        Ok(Self {
            client,
            token,
            account,
        })
    }
    async fn call(&self, call: WatchCall) -> Result<Value, Problem> {
        self.client
            .watches(&self.token, call)
            .await
            .map_err(problem)
    }
}
fn problem(e: AccountError) -> Problem {
    match e {
        AccountError::SignedOut | AccountError::Vault => Problem::Account,
        AccountError::Invalid => Problem::Unsafe,
        _ => Problem::Cloud,
    }
}
pub(crate) async fn allowance(store: Arc<SqliteStore>) -> Option<Allowance> {
    if battery().await {
        return None;
    }
    let s = Session::load(store).await.ok()?;
    let list = s.call(WatchCall::List).await.ok()?;
    let a = &list["allowance"];
    Some(Allowance {
        account: s.account,
        used: a["used"].as_u64()?,
        limit: a["limit"].as_u64()?,
        count: list["watches"].as_array()?.len(),
    })
}

fn spec(o: &Options, rule: &Rule) -> Value {
    let mut target = match rule {
        Rule::Price(currency, n) => {
            json!({"type":"price","currency":currency,"below":n.to_string()})
        }
        Rule::Release(_) => json!({"type":"version"}),
        Rule::Merged => json!({"type":"text","selector":".State","equals":"Merged"}),
        Rule::Equals(s) => json!({"type":"text","equals":s}),
        Rule::Change => json!({"type":"text"}),
    };
    target["url"] = json!(o.at.url);
    json!({"target":target,"why":o.words,"minutes":o.minutes,"until":o.until.and_then(timestamp)})
}
fn key(anchor: zephium_core::product::ResourceId) -> String {
    let mut bytes = anchor.bytes();
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    let h = format!("{:032x}", u128::from_be_bytes(bytes));
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}
fn text(v: &Value) -> Result<&str, Problem> {
    v.as_str().ok_or(Problem::Cloud)
}
fn number(v: &Value) -> Result<u64, Problem> {
    v.as_u64().ok_or(Problem::Cloud)
}
fn date(v: &Value) -> Result<i64, Problem> {
    millis(text(v)?).ok_or(Problem::Cloud)
}
fn values(v: &Value) -> Result<&[Value], Problem> {
    v.as_array().map(Vec::as_slice).ok_or(Problem::Cloud)
}

fn finding(item: &Value, rule: &Rule, url: &str) -> Result<Option<Finding>, Problem> {
    let e = &item["evidence"];
    let source = text(&e["after"]["source"])?;
    let address = url::Url::parse(url).map_err(|_| Problem::Unsafe)?;
    if e["before"]["source"] != source
        || !public_address(source)
        || url::Url::parse(source)
            .map_err(|_| Problem::Unsafe)?
            .origin()
            != address.origin()
    {
        return Err(Problem::Unsafe);
    }
    let before = text(&e["before"]["value"])?;
    let after = text(&e["after"]["value"])?;
    let at = date(&e["after_at"])?;
    if date(&e["before_at"])? > at || before == after {
        return Err(Problem::Cloud);
    }
    let matched = match rule {
        Rule::Price(currency, limit) => {
            let whole = |v: &str| -> Result<i64, Problem> {
                let (amount, unit) = v.split_once(' ').ok_or(Problem::Currency)?;
                let (digits, fraction) = amount.split_once('.').unwrap_or((amount, ""));
                if unit != currency
                    || !digits.bytes().all(|c| c.is_ascii_digit())
                    || !fraction.bytes().all(|c| c.is_ascii_digit())
                {
                    return Err(Problem::Currency);
                }
                digits.parse().map_err(|_| Problem::Currency)
            };
            whole(before)? >= *limit && whole(after)? < *limit
        }
        Rule::Change => true,
        other => other.matches(after) && !other.matches(before),
    };
    if !matched {
        return Ok(None);
    }
    let id = text(&item["id"])?;
    if id.parse::<u64>().is_err() || !item["seen_at"].is_null() && date(&item["seen_at"]).is_err() {
        return Err(Problem::Cloud);
    }
    Ok(Some(Finding {
        task: None,
        id: id.into(),
        before: Some(before.into()),
        after: after.into(),
        at,
        seen: !item["seen_at"].is_null(),
    }))
}

pub(super) async fn sync(store: Arc<SqliteStore>, row: &Watching) -> Result<Reading, Problem> {
    let options = &row.plan.as_ref().ok_or(Problem::Unsafe)?.options;
    if options.signed || row.signed_in || options.target().as_ref() != Some(&row.target) {
        return Err(Problem::Unsafe);
    }
    let rule = Rule::parse(&options.words).ok_or(Problem::Unsafe)?;
    let mut r = row.remote().cloned().ok_or(Problem::Unsafe)?;
    let anchor = r.anchor.to_string();
    let s = Session::load(store.clone()).await?;
    if options.account.as_ref() != Some(&s.account) {
        return Err(Problem::Account);
    }
    let list = s.call(WatchCall::List).await?;
    let current = values(&list["watches"])?
        .iter()
        .find(|w| w["anchor"] == anchor);
    let mut deleted = false;
    let mut more = false;
    let mut findings = vec![];
    let mut last = None;
    let mut problem = None;
    if let Some(w) = current {
        let id = text(&w["id"])?.to_owned();
        if r.id.as_ref().is_some_and(|known| known != &id) {
            return Err(Problem::Conflict);
        }
        let generation = number(&w["generation"])?;
        r.id = Some(id.clone());
        r.next = Some(date(&w["next_at"])?);
        if r.removing {
            s.call(WatchCall::Delete(id)).await?;
            deleted = true;
        } else {
            let desired = spec(options, &rule);
            let same = ["target", "why", "minutes"]
                .iter()
                .all(|k| w[*k] == desired[*k])
                && w["paused"] == row.paused
                && w["until"].as_str().and_then(millis) == options.until;
            if generation != r.generation && r.generation != 0 && !same {
                return Err(Problem::Conflict);
            }
            if r.dirty && !same {
                let mut patch = json!({"generation":generation,"paused":row.paused,"minutes":options.minutes,"until":desired["until"]});
                if r.reset || r.generation == 0 {
                    patch["target"] = desired["target"].clone();
                    patch["why"] = desired["why"].clone();
                }
                r.generation =
                    number(&s.call(WatchCall::Change(id.clone(), patch)).await?["generation"])?;
                more = true;
            } else {
                r.generation = generation;
                if !w["problem"].is_null() {
                    problem = Some(text(&w["problem"])?.chars().take(180).collect());
                }
                let good = &w["last_good"];
                if !good.is_null()
                    && let Some(entry) = values(&good["entries"])?.first()
                {
                    let value = text(&entry["value"])?.to_owned();
                    last = Some(Sample {
                        captured_ms: date(&good["at"])?,
                        method: Method::PublicPlace,
                        url: Some(options.at.url.clone()),
                        matched: rule.matches(&value),
                        value,
                    });
                }
            }
            r.dirty = false;
            r.reset = false;
            if let Some((finding, ignore)) = r.feedback.first() {
                s.call(WatchCall::Seen(
                    finding.parse().map_err(|_| Problem::Unsafe)?,
                    *ignore,
                ))
                .await?;
                r.feedback.remove(0);
                more |= !r.feedback.is_empty();
            }
            let page = s
                .call(WatchCall::Findings(
                    r.cursor.parse().map_err(|_| Problem::Unsafe)?,
                ))
                .await?;
            let items = values(&page["items"])?;
            if items.len() > 50 {
                return Err(Problem::Cloud);
            }
            for item in items {
                if item["watch_id"] != id
                    || item["anchor"] != anchor
                    || item["generation"] != r.generation
                {
                    continue;
                }
                if let Some(f) = finding(item, &rule, &options.at.url)? {
                    findings.push(f);
                }
            }
            let cursor = text(&page["cursor"])?;
            let previous = r.cursor.parse::<u64>().map_err(|_| Problem::Cloud)?;
            let next = cursor.parse::<u64>().map_err(|_| Problem::Cloud)?;
            if next < previous || (page["more"] == true && next == previous) {
                return Err(Problem::Cloud);
            }
            r.cursor = cursor.into();
            more |= page["more"] == true;
        }
    } else if r.removing {
        deleted = true;
    } else if r.id.is_some() {
        return Err(Problem::Conflict);
    } else if row.paused || row.ended(super::now()) {
        r.dirty = false;
    } else {
        let allowance = &list["allowance"];
        if number(&allowance["used"])? >= number(&allowance["limit"])? {
            return Err(Problem::Allowance);
        }
        let mut body = spec(options, &rule);
        body["anchor"] = json!(anchor);
        let created = s.call(WatchCall::Create(key(r.anchor), body)).await?;
        r.id = Some(text(&created["id"])?.to_owned());
        r.generation = number(&created["generation"])?;
        r.dirty = false;
        more = true;
    }
    if Session::load(store).await?.account != s.account {
        return Err(Problem::Account);
    }
    Ok(Reading::Sync(Box::new(Sync {
        remote: r,
        findings,
        last,
        problem,
        deleted,
        more,
    })))
}

#[test]
fn cloud_evidence_cannot_cross_sites_or_bypass_the_condition() {
    let url = "https://shop.example.com/camera";
    let rule = Rule::Price("USD".into(), 900);
    let mut item = json!({"id":"8","seen_at":null,"evidence":{
        "before_at":"2026-10-12T10:00:00Z","after_at":"2026-10-12T11:00:00Z",
        "before":{"source":url,"value":"999 USD"},"after":{"source":url,"value":"899.99 USD"}
    }});
    assert!(finding(&item, &rule, url).unwrap().is_some());
    item["evidence"]["after"]["value"] = json!("929 USD");
    assert!(finding(&item, &rule, url).unwrap().is_none());
    item["evidence"]["after"]["source"] = json!("https://another.example.com/camera");
    assert!(finding(&item, &rule, url).is_err());
    for bad in [
        "https://example.com/confirm/code",
        "https://example.com/share/ab",
        "https://example.com/camera?member=yes",
        "https://example.com/743c46b0f238bdbc7f5528af",
    ] {
        assert!(!public_address(bad));
    }
}
