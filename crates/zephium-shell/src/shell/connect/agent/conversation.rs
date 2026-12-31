//! Restore previous turns from the answer cards the person continued.
use super::*;

impl Shell {
    pub(super) fn earlier_turns(
        &mut self,
        layer: &gpui::Entity<answer::AnswerLayer>,
        (key, words): (runs::Key, &str),
        mut origin: p::Origin,
        cx: &mut Context<Self>,
    ) {
        let state = self.store.state.clone();
        let cards = &state.canvas.run_cards;
        let mut older = vec![];
        while older.len() < answer::HISTORY {
            let p::Origin::Card(id) = origin else { break };
            let Some(card) = cards
                .get(&id)
                .filter(|c| matches!(c.kind, p::CardKind::Answer(_)))
            else {
                break;
            };
            let p::Origin::Agent(session) = card.origin else {
                break;
            };
            let Some(parent) = cards.get(&session) else {
                break;
            };
            let p::CardKind::AgentSession(run) = parent.kind else {
                break;
            };
            let previous = runs::Key { run, ..key };
            if previous == key || older.iter().any(|(c, _)| *c == id) {
                break;
            }
            let Some(doc) = state
                .runs
                .entries
                .get(&run)
                .filter(|r| r.key == previous && r.answer == Some(id))
                .and_then(|r| r.document.as_ref())
            else {
                if self.connected.agent.requested.insert(run) {
                    self.enqueue(m::Ask::Run(RunAsk::Inspect(previous)));
                }
                break;
            };
            older.push((id, doc));
            origin = parent.origin;
        }
        let kept = layer.read(cx).history.len();
        if older.len() <= kept {
            return;
        }
        // What was asked of each is what the one after it answers.
        let asked = std::iter::once(words.to_owned())
            .chain(older.iter().map(|(_, doc)| doc.request().to_owned()));
        let previous = older
            .iter()
            .zip(asked)
            .skip(kept)
            .map(|((card, doc), asked)| (self.answer_view(*card, doc), asked))
            .collect::<Vec<_>>();
        let icons = previous
            .iter()
            .flat_map(|(v, _)| v.sources.iter())
            .filter(|s| s.icon.is_none())
            .filter_map(|s| s.url.as_ref().map(ToString::to_string))
            .collect();
        self.ask_icons(icons);
        layer.update(cx, |l, cx| {
            for (doc, asked) in previous {
                l.prepend_answer(doc, asked.into(), cx);
            }
        });
    }

    pub(in crate::shell) fn answer_view(
        &self,
        card: CardId,
        doc: &runs::Document,
    ) -> answer::AnswerView {
        let sources: Vec<_> = doc
            .sources
            .iter()
            .map(|s| {
                let card = self
                    .store
                    .state
                    .canvas
                    .bindings
                    .cards
                    .contains_key(&s.card)
                    .then_some(s.card);
                let url = s.page.as_ref().map(|(url, _)| url.as_str());
                let host = url.and_then(media::site);
                let site = url
                    .and_then(media::site_name)
                    .unwrap_or_else(|| s.summary());
                let site = match &s.page {
                    Some((_, title)) => answer::spelled(&site, title),
                    None => site.into(),
                };
                // The layer tunes the icon to the appearance it draws on.
                let board = self.board.borrow();
                let media = &board.media;
                let live = matches!(s.kind, p::CardKind::Page(_));
                let icon = card
                    .filter(|_| live)
                    .and_then(|id| media.icon(id, host.as_deref()))
                    .or_else(|| {
                        host.as_deref()
                            .and_then(|h| media.site_icon(h).or_else(|| board.icons.bundled(h)))
                    });
                answer::Source {
                    card,
                    site,
                    icon,
                    title: s
                        .page
                        .as_ref()
                        .map(|(_, t)| t.clone())
                        .unwrap_or_else(|| s.summary())
                        .into(),
                    url: s.page.as_ref().map(|(u, _)| u.clone().into()),
                    picture: card.filter(|_| live).and_then(|id| media.picture(id)),
                    live,
                    entered: s.entered,
                }
            })
            .collect();
        let mut blocks = blocks_of(doc);
        for block in &mut blocks {
            if let answer::Part::Image {
                picture, source, ..
            } = &mut block.part
            {
                let source = usize::from(*source).checked_sub(1);
                let card = source.and_then(|n| sources.get(n)?.card);
                *picture = card.and_then(|card| self.board.borrow().media.picture(card));
            }
        }
        answer::AnswerView {
            card,
            asked: doc.request().to_owned().into(),
            blocks,
            sources,
            next: None,
            said: None,
            stands: answer::stands_as(doc.layout()),
            made: answer::Blocks::of(doc),
            road: None,
        }
    }
}

/// What of an answer is shown. Its pictures are the window's.
fn blocks_of(doc: &runs::Document) -> Vec<answer::Block> {
    let mut blocks: Vec<_> = (doc.answer.blocks().iter())
        .filter_map(|b| answer::read::shown(b, doc.outputs.get(&b.id)?))
        .collect();
    for block in &mut blocks {
        if !matches!(
            block.part,
            answer::Part::Chart { .. } | answer::Part::Table { .. }
        ) {
            continue;
        }
        let read = |n| doc.sources.get(usize::from(n).checked_sub(1)?)?.read_ms;
        let latest = block.citations().into_iter().filter_map(read).max();
        if let Some(t) = latest.and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
            && let answer::Part::Chart { title, .. } | answer::Part::Table { title, .. } =
                &mut block.part
        {
            let at = t
                .to_zoned(jiff::tz::TimeZone::system())
                .strftime("%-d %b %Y at %H:%M")
                .to_string();
            *title = if title.is_empty() {
                format!("Last read {at}")
            } else {
                format!("{title} · Last read {at}")
            }
            .into();
        }
    }
    blocks
}

/// The whole answer in words, for a note or where no window is.
pub(in crate::shell) fn words_of(doc: &runs::Document) -> String {
    answer::in_words(&blocks_of(doc))
}
