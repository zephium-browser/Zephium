//! Parts that a program from outside puts up. They are the ones our own agent
//! has, held to the same rules and drawn by the same hand.
use super::arrange::cards;
use super::*;
use serde_json::Value;
use std::time::Duration;
use workspace::blocks::{Got, Want};
use workspace::{guest::Put, Activity, Event};

/// Longer it doesn't wait for a picture or the weather. They come with the
/// next change.
const REST: Duration = Duration::from_secs(4);
/// As much as all parts of one call may say.
const PARTS: usize = 64 * 1024;

/// A line of an answer holds no more.
const LINE: usize = 560;

/// What `look at parts` answers.
pub(super) fn list() -> Reply {
    let mut said = vec![
        "Parts for show. * is needed. A part takes the place of the one with its id.".to_owned(),
        "A price or figure stands on a page you gave, or in own; else a price is left out and a figure is shown as a guess. Sums go over names: \"= boards.price * 2\". Pictures, weather and what is generally known come by themselves.".to_owned(),
    ];
    for line in workspace::blocks::written().lines() {
        let mut rest = line;
        while rest.len() > LINE {
            let cut = rest.floor_char_boundary(LINE);
            let end = rest[..cut].rfind(", ").map_or(cut, |at| at + 1);
            said.push(rest[..end].to_owned());
            rest = rest[end..].trim_start();
        }
        said.push(rest.to_owned());
    }
    Reply {
        said,
        ..Reply::default()
    }
}

/// Without letters nobody sees.
fn cleaned(value: &mut Value) {
    match value {
        Value::String(text) => *text = zephium_control::reply::clean(text),
        Value::Array(all) => all.iter_mut().for_each(cleaned),
        Value::Object(map) => map.values_mut().for_each(cleaned),
        _ => {}
    }
}

impl WorkspaceControl {
    pub(super) async fn show(&self, at: Place, p: catalog::Show) -> Told<Reply> {
        let private =
            || Refusal::say("That holds something like a key or a password. Leave it out.");
        let mut parts = vec![];
        for part in p.parts {
            let mut part = Value::Object(part);
            cleaned(&mut part);
            if !safe(&part.to_string(), PARTS) {
                return Err(private());
            }
            let name = part.as_object_mut().and_then(|part| part.remove("part"));
            let name = name.as_ref().and_then(Value::as_str).unwrap_or_default();
            parts.push((name.to_owned(), part));
        }
        let texts = [&p.words, &p.own];
        if texts.into_iter().flatten().any(|s| !safe(s, PARTS)) {
            return Err(private());
        }
        let words = p.words.map(|s| zephium_control::reply::clean(&s));
        let title = words.as_deref().and_then(|s| s.lines().next());
        let title = line(
            title
                .unwrap_or("Putting something up")
                .trim_start_matches('#'),
            120,
        );
        let visit = self.visit(&at, &title).await?;
        let (reader, session, scope) = (visit.0.clone(), visit.session, at.scope);
        let web = self.web()?.clone();
        let (check, ids) = (web.clone(), p.pages);
        let read = move |w: &mut Worker| {
            let mut pages = Vec::new();
            for card in cards(w, scope, &ids)? {
                let CardKind::Page(id) = card.kind else {
                    return Err(Refusal::say("pages takes ids of pages."));
                };
                let View::Page { url, .. } = w.read(scope, Query::Page(id)).map_err(refusal)?
                else {
                    return Err(Refusal::NotFound);
                };
                if check.address(&url).is_none() {
                    return Err(Refusal::Private);
                }
                pages.push(reader.source(&card, &url)?);
            }
            Ok(pages)
        };
        let pages = visit.unless_stopped(at.step(Right::Look, read)).await?;
        let put = Arc::new(Put {
            parts,
            words,
            pages,
            own: p.own.map(|s| zephium_control::reply::clean(&s)),
            away: p.away,
        });
        let first = put.clone();
        let wants = at.step(Right::Look, move |w| {
            let stood = w.work_out(session, &first, &[]).map_err(Refusal::say)?;
            Ok(stood.wants)
        });
        let wants = visit.unless_stopped(wants).await?;
        let got = visit
            .unless_stopped(async { Ok(self.found_out(visit.key(), wants).await) })
            .await?;
        // The person may have changed something in it meanwhile, so it is
        // worked out again over what stands there now.
        let save = move |w: &mut Worker| {
            let stood = w.work_out(session, &put, &got).map_err(Refusal::say)?;
            let (mut told, pages) = (stood.told.clone(), stood.pages());
            let (card, new) = w.stand(session, stood).map_err(|_| {
                Refusal::say("It could not be put up just now. Try again in a moment.")
            })?;
            let kind = match new {
                true => w.lay_out(&session, card).map_err(refusal)?.kind,
                false => w.card(scope, card).map_err(refusal)?.kind,
            };
            let names = pages.iter().enumerate().map(|(n, page)| {
                let name = match *page == session.card {
                    true => "your own".to_owned(),
                    false => card_name(w, scope, *page).unwrap_or_else(|_| "gone".into()),
                };
                format!("{} {name}", n + 1)
            });
            let names: Vec<_> = names.collect();
            if !names.is_empty() {
                told.push(format!("Pages by now: {}.", names.join(", ")));
            }
            Ok((card, kind, new, card_name(w, scope, card)?, told))
        };
        let saved = visit.unless_stopped(at.step(Right::Change, save)).await?;
        let (card, kind, new, name, told) = saved;
        self.visits.settle(&at.caller.client, visit.key().workspace);
        if new {
            web.tell(session.run, Event::Card(card, kind));
            visit.step(web.as_ref(), Activity::Answer(card));
        }
        web.tell(session.run, Event::Made);
        let mut said = vec![match new {
            true => format!(
                "It stands on the canvas as {name}. Show more or the same ids again to change it."
            ),
            false => format!("Changed {name}."),
        }];
        said.extend(told);
        Ok(Reply {
            said,
            ..Reply::default()
        })
    }

    /// Asks for what the app finds out by itself. A name leaves the browser
    /// only where a search with it might.
    async fn found_out(&self, key: Key, wants: Vec<Want>) -> Vec<(Want, Got)> {
        let may = |want: &Want| {
            let told = want.told();
            safe(&told, 4096)
                && zephium_core::work::search::validate_public_search_query(&told).is_ok()
        };
        let (may, not): (Vec<_>, Vec<_>) = wants.into_iter().partition(may);
        let mut out: Vec<_> = not.into_iter().map(|want| (want, Got::Nothing)).collect();
        if may.is_empty() {
            return out;
        }
        let Ok(web) = self.web() else {
            return out;
        };
        // What is still on its way is asked for again with the next change.
        if let Ok(got) = tokio::time::timeout(REST, web.know(key, may.clone())).await {
            out.extend(may.into_iter().zip(got));
        }
        out
    }
}
