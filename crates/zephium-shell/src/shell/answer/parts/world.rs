//! A time, an amount, a journey, what can be had, a day and words to send.

use gpui::ClipboardItem;
use zephium_ui::parts::answer::{Agenda, Letter, Listed, Listings, Pair};
use zephium_ui::parts::found::Still;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, text as step};

use super::super::world::{Listing, Twofold};
use super::*;

impl AnswerLayer {
    pub(super) fn pair(
        &self,
        id: u16,
        pair: &Twofold,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Drawn {
        let (s, ink) = (sight.scale, sight.look.ink.primary);
        let drawn = Pair {
            from: pair.from.clone(),
            to: pair.to.clone(),
            about: pair.about.clone(),
            sign: pair.sign,
            alike: pair.alike,
            scale: s,
        };
        let spoken = format!(
            "{} {}, {} {}",
            pair.from.large, pair.from.name, pair.to.large, pair.to.name
        );
        let corner = s.of(radius::mark());
        let el = div().id(("pair", id as usize)).child(drawn);
        let el = self
            .trace(cx)
            .wire(el, pair.source, spoken.into(), corner, &sight.look);
        let mut drawn = Drawn::new(pair.name.clone(), el).from(pair.source.into_iter().collect());
        if !pair.price.is_empty() {
            let price = look::words(pair.price.clone(), step::title(), 1, ink, s);
            drawn.act = Some(price.flex_none().into_any_element());
        }
        drawn
    }

    /// What can be had, as far as it stands together in the answer.
    pub(in crate::shell::answer) fn listings(
        &mut self,
        doc: &AnswerView,
        list: &[(u16, Listing)],
        width: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let of = |n: Cite| doc.source(n).cloned();
        // Several from one page share its picture.
        let one = list
            .windows(2)
            .all(|pair| pair[0].1.source == pair[1].1.source);
        let first = list.first().and_then(|l| of(l.1.source));
        let cover = match one {
            true => self.page_look(first.as_ref(), cx),
            false => Still::None,
        };
        let mut items = Vec::with_capacity(list.len());
        for (id, item) in list {
            let source = of(item.source);
            items.push(Listed {
                id: *id,
                name: item.name.clone(),
                about: item.about.clone(),
                price: item.price.clone(),
                source: Some(item.source),
                site: source.as_ref().map(|s| s.site.clone()).unwrap_or_default(),
                icon: source
                    .as_ref()
                    .and_then(|s| self.tuned(&s.icon, &sight.look)),
                picture: match one {
                    true => Still::None,
                    false => self.page_look(source.as_ref(), cx),
                },
            });
        }
        Listings {
            items,
            cover,
            width,
            trace: self.trace(cx),
            scale: sight.scale,
        }
        .into_any_element()
    }

    pub(super) fn day(
        &self,
        id: u16,
        date: &SharedString,
        events: &[look::DayEvent],
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Drawn {
        let agenda = Agenda {
            id,
            events: events.to_vec(),
            trace: self.trace(cx),
            scale: sight.scale,
        };
        Drawn::new(date.clone(), agenda)
    }

    pub(super) fn letter(
        &self,
        id: u16,
        (to, subject, body): (&SharedString, &SharedString, &SharedString),
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Drawn {
        let act = if self.made.contains(&id) {
            Act::done("Copied")
        } else {
            let (layer, words) = (cx.weak_entity(), body.to_string());
            Act::new(
                "Copy",
                std::rc::Rc::new(move |_, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(words.clone()));
                    let _ = layer.update(cx, |this, cx| {
                        this.made.insert(id);
                        cx.notify();
                    });
                }),
            )
            .sign(Sign::Copy)
        };
        let letter = Letter {
            to: to.clone(),
            subject: subject.clone(),
            body: body.clone(),
            act: act
                .draw(("letter-copy", id as usize), &sight.look, sight.scale)
                .into_any_element(),
            trace: self.trace(cx),
            scale: sight.scale,
        };
        Drawn::new("", letter)
    }
}
