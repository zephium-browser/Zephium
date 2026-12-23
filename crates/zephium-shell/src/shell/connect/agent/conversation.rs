//! Restore previous turns from the answer cards the person continued.
use super::*;

impl Shell {
    pub(super) fn earlier_turns(
        &mut self,
        key: runs::Key,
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
        let kept = self.answer_layer.read(cx).history.len();
        if older.len() <= kept {
            return;
        }
        // What was asked of each is what the one after it answers.
        let asked = std::iter::once(self.connected.agent.words.clone())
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
        self.answer_layer.update(cx, |l, cx| {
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
        let blocks =
            doc.answer
                .blocks()
                .iter()
                .filter_map(|b| {
                    let mut block = answer::read::shown(b, doc.outputs.get(&b.id)?)?;
                    if matches!(
                        block.part,
                        answer::Part::Chart { .. } | answer::Part::Table { .. }
                    ) {
                        let latest = block
                            .citations()
                            .into_iter()
                            .filter_map(|n| {
                                doc.sources.get(usize::from(n).checked_sub(1)?)?.read_ms
                            })
                            .max();
                        if let Some(t) =
                            latest.and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
                            && let answer::Part::Chart { title, .. }
                            | answer::Part::Table { title, .. } = &mut block.part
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
                    if let answer::Part::Image {
                        picture, source, ..
                    } = &mut block.part
                    {
                        *picture = sources
                            .get(usize::from(*source).checked_sub(1)?)
                            .and_then(|s| self.board.borrow().media.picture(s.card?));
                    }
                    Some(block)
                })
                .collect();
        answer::AnswerView {
            card,
            asked: doc.request().to_owned().into(),
            blocks,
            sources,
            next: None,
            said: None,
            stands: answer::stands_as(doc.layout()),
            road: None,
        }
    }
}
