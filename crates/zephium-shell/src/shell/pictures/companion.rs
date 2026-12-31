//! How one meets the agent before anything is said: beside the canvas and
//! beside a page, and who it is that answers. With `ZEPHIUM_LIFE=month` it
//! has something to say about how things stand.

use std::sync::Arc;

use super::window::{fill, tell};
use super::*;
use zephium_host::cards::outside::protocol::Provider;
use zephium_host::page_tools::{About, PageKind};

/// A page is open, and was read.
pub(super) fn on_a_page(shots: &mut Shots, kind: PageKind) -> anyhow::Result<CardId> {
    let pages = shots.bench.read(|s| {
        let pages = s.cards().iter();
        let pages = pages.filter(|c| matches!(c.kind, crate::model::CardKind::Page(_)));
        pages.map(|c| c.id).collect::<Vec<_>>()
    });
    let page = *pages.get(1).ok_or_else(|| anyhow::anyhow!("no page"))?;
    tell(shots, |s, w, cx| s.open_card(page, w, cx))?;
    shots.rest()?;
    tell(shots, |s, _, _| {
        let tools = Arc::make_mut(&mut s.front.tools);
        tools.presented = true;
        tools.epoch = 1;
        tools.about = Some(About {
            readable: true,
            kind: Some(kind),
            ..About::default()
        });
    })?;
    Ok(page)
}

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    let life = std::env::var("ZEPHIUM_LIFE").is_ok();
    if !life {
        fill(shots)?;
        tell(shots, |s, _, cx| {
            s.canvas.update(cx, |c, _| c.selection = Default::default());
        })?;
    }
    tell(shots, |s, w, cx| {
        s.field.models.know(Some(field::models()));
        s.working.installed = vec![Provider::Claude, Provider::Codex];
        s.toggle_talk(w, cx);
        s.dialogue.update(cx, |d, cx| d.forget(cx));
    })?;
    shots.take("01-canvas")?;
    tell(shots, |s, w, cx| s.open_models(true, w, cx))?;
    shots.take("02-models")?;
    tell(shots, |s, w, cx| s.close_models(w, cx))?;
    if life {
        return Ok(());
    }
    on_a_page(shots, PageKind::Repository)?;
    shots.take("03-page")
}

/// The field at rest and in both its ways, where the words need several
/// lines, and on its way from one to the other.
pub(super) fn field(shots: &mut Shots) -> anyhow::Result<()> {
    const LONG: &str = "Find me three quiet headphones that sit well on a small head,\nunder 300 euros, and put what matters side by side. I wear glasses and fly twice a month.";
    fill(shots)?;
    tell(shots, |s, _, cx| {
        s.canvas.update(cx, |c, _| c.selection = Default::default());
        s.field.models.know(Some(field::models()));
    })?;
    shots.take("01-rest")?;
    // Somebody comes to it, and goes again.
    let line = shots.bench.read(|s| s.field_bounds.center());
    shots.point(line)?;
    shots.film_every("01-comes", 12, super::frame() * 2)?;
    shots.take("01-near")?;
    shots.point(gpui::Point::default())?;
    shots.film_every("01-goes", 14, super::frame() * 2)?;
    tell(shots, |s, w, cx| s.new_field(w, cx))?;
    shots.film_every("02-opens", 9, super::frame() * 2)?;
    shots.take("03-search")?;
    tell(shots, |s, w, cx| s.turn_agent(true, w, cx))?;
    shots.take("04-agent")?;
    tell(shots, |s, w, cx| s.write_in_field(LONG, w, cx))?;
    shots.take("05-lines")?;
    tell(shots, |s, w, cx| s.turn_agent(false, w, cx))?;
    shots.take("06-back")?;
    tell(shots, |s, w, cx| {
        s.field.clear(w, cx);
        s.field.close(w, cx)
    })?;
    shots.take("07-rest")
}

/// Who could answer, for one with keys of their own: from the services that
/// are known here, and from one that said its models itself.
pub(super) fn own_keys(shots: &mut Shots) -> anyhow::Result<()> {
    use zephium_core::preferences::{Preference as P, PreferenceValue as V};
    use zephium_core::work::model::WorkModelProvider as Service;
    use zephium_host::settings::services::Offer;
    fill(shots)?;
    let offer = |id: &str| Offer {
        id: format!(":own/openrouter/{id}"),
        name: id.into(),
        recommended: false,
    };
    let told = ["maker/coder-3-large", "maker/writer-2", "other/small-4b"];
    let chosen = offer(told[1]).id;
    let held = || {
        vec![
            (Service::OpenAi, None),
            (Service::OpenRouter, Some(Ok(told.map(offer).to_vec()))),
        ]
    };
    tell(shots, |s, w, cx| {
        s.canvas.update(cx, |c, _| c.selection = Default::default());
        s.field.models.know(Some(field::models()));
        s.pretend_services(held(), false, w, cx);
        s.set(P::AnswerModel, V::Text(chosen), cx);
        s.new_field(w, cx);
        s.turn_agent(true, w, cx);
        s.open_models(false, w, cx);
    })?;
    shots.take("01-list")?;
    tell(shots, |s, w, cx| {
        s.field.models.know(None);
        s.close_models(w, cx);
        s.open_models(false, w, cx);
    })?;
    shots.take("02-without-an-account")
}

/// Somebody speaks with the chat closed: on the canvas and on a page, in the
/// same corner.
pub(super) fn voice(shots: &mut Shots) -> anyhow::Result<()> {
    use super::voice::sounds;
    use crate::shell::voice::live::tests::{happen, moments, unanswered};
    fill(shots)?;
    tell(shots, |s, _, cx| {
        s.canvas.update(cx, |c, _| c.selection = Default::default());
    })?;
    let play = |shots: &mut Shots, on: &str| -> anyhow::Result<()> {
        let _events = unanswered(shots.bench)?;
        for (name, events) in moments() {
            let wanted = ["03", "04-heard", "06", "08"];
            if !wanted.iter().any(|w| name.starts_with(w)) {
                continue;
            }
            let own = !name.starts_with("06");
            let quiet = name.starts_with("08");
            shots.bench.update(|s, w, cx| {
                happen(s, events, w, cx);
                if !quiet {
                    happen(s, sounds(own).collect(), w, cx);
                }
            })?;
            shots.take(&format!("{on}-{name}"))?;
        }
        Ok(())
    };
    play(shots, "01-canvas")?;
    tell(shots, |s, _, cx| s.cancel_voice(cx))?;
    on_a_page(shots, PageKind::Repository)?;
    play(shots, "02-page")
}
