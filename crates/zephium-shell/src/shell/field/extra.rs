//! What Zephium's own service adds to a free search: chosen at the right of
//! the piece, one at a time and for one search.

use std::time::Duration;

use gpui::{AnyElement, Context, IntoElement as _, SharedString, Window};
use zephium_host::cards::runs::regional;
use zephium_search::{Depth, Extra};
use zephium_ui::parts::field::piece::{gap, Choice};
use zephium_ui::parts::{Body, Menu, MenuItem, Opens};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, ActiveLook as _};

use super::Pick;
use crate::shell::Shell;

/// How long what the service said holds.
const STILL: Duration = Duration::from_secs(60);

const PRICES: &str = "A price is the most it can cost. Finding nothing costs nothing.";

/// Its name, its sign, and what a person gets by it.
fn about(extra: Extra) -> (&'static str, Sign, &'static str) {
    match extra {
        Extra::Products => (
            "Products",
            Sign::Shopping,
            "Prices from the shops, side by side",
        ),
        Extra::Companies => (
            "Companies",
            Sign::Company,
            "What they do, how large, how funded",
        ),
        Extra::People => ("People", Sign::Person, "Where they work and what they did"),
        Extra::Papers => ("Papers", Sign::Study, "Research, and how often it is cited"),
        Extra::Filings => ("Filings", Sign::Bars, "Annual reports and their numbers"),
        Extra::Media => (
            "Media and news",
            Sign::Picture,
            "Pictures, videos, news and discussions",
        ),
    }
}

pub(in crate::shell) fn name(extra: Extra) -> &'static str {
    about(extra).0
}

/// "1 credit", "15 credits".
fn credits(amount: &str) -> String {
    let one = if amount == "1" { "" } else { "s" };
    format!("{amount} credit{one}")
}

impl Shell {
    /// Asks the service what it offers now, as the field opens. What it said
    /// last serves until then, and a minute long, unless something was spent.
    pub(in crate::shell) fn read_offers(&mut self, cx: &mut Context<Self>) {
        if self.store.link.private {
            self.field.offers = None;
            return;
        }
        let now = cx.background_executor().now();
        let still = |at: std::time::Instant| now.duration_since(at) < STILL;
        if self.field.offers.is_some() && self.field.offers_at.is_some_and(still) {
            return;
        }
        let Some(source) = self.pages.borrow().search() else {
            return;
        };
        self.field.offering = Some(cx.spawn(async move |this, cx| {
            let Ok(offers) = tokio::spawn(async move { source.offers().await }).await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.field.offers = offers;
                this.field.offers_at = Some(now);
                gpui::App::notify(cx, this.window_layer.entity_id());
            });
        }));
    }

    /// Whether something can be added to what is typed now.
    fn takes_extra(&self) -> bool {
        !self.store.link.private
            && self.maps_enabled()
            && self.field.site.is_none()
            && self.field.against.is_none()
            && !self.agent_first()
    }

    /// The source that is chosen, while the service offers it.
    pub(in crate::shell) fn extra(&self) -> Option<Extra> {
        let offers = self.field.offers.as_ref()?;
        self.field
            .extra
            .filter(|extra| self.takes_extra() && offers.has(*extra))
    }

    pub(in crate::shell) fn turn_extra(
        &mut self,
        extra: Option<Extra>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.field.extra = extra;
        self.field.typed_for = None;
        self.field.focus(window, cx);
        self.suggest(cx);
        cx.notify();
    }

    /// How deep a search from the field goes: with the source, where the
    /// credits are enough for it.
    pub(in crate::shell) fn field_depth(&self) -> Depth {
        let affords = |extra: &Extra| {
            let offers = self.field.offers.as_ref();
            offers.is_some_and(|offers| offers.affords(*extra))
        };
        self.extra()
            .filter(affords)
            .map_or(Depth::Engine, Depth::With)
    }

    /// The row Return takes is a search.
    fn searches(&self) -> bool {
        let row = self.field.rows.get(self.field.highlight);
        self.field.glance.is_none()
            && row.is_some_and(|row| matches!(row.pick, Pick::Search { .. }))
    }

    /// What Return costs now, and what there is of it.
    pub(in crate::shell) fn price(&self) -> Option<SharedString> {
        let Depth::With(extra) = self.field_depth() else {
            return None;
        };
        let offers = self.field.offers.as_ref()?;
        if offers.is_free(extra) || !self.searches() {
            return None;
        }
        Some(
            format!(
                "Up to {} of {} credits",
                regional(&offers.price(extra)?),
                regional(&offers.left())
            )
            .into(),
        )
    }

    /// Why the chosen source is not in this search.
    pub(in crate::shell) fn short_of(&self) -> Option<SharedString> {
        let (extra, offers) = (self.extra()?, self.field.offers.as_ref()?);
        if offers.affords(extra) {
            return None;
        }
        let needs = credits(&regional(&offers.price(extra)?));
        let left = regional(&offers.left());
        Some(
            format!("This source can cost {needs} and you have {left}. Return searches for free.")
                .into(),
        )
    }

    /// The right side of the piece while searching.
    pub(super) fn extra_choice(&self, short: bool, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.takes_extra() {
            return None;
        }
        let offers = self.field.offers.as_ref()?;
        let look = cx.look();
        let chosen = self.extra();
        let lines = offers.all().map(|extra| {
            let (name, sign, gives) = about(extra);
            let price = match offers.price(extra) {
                Some(price) if !offers.is_free(extra) => credits(&regional(&price)),
                _ => "Free".into(),
            };
            let on = chosen == Some(extra);
            let line = MenuItem::new(("extra", extra as usize), name)
                .sign(sign)
                .about(gives)
                .end(price)
                // Chosen again, it is gone.
                .on_press(self.on_shell(cx, move |this, window, cx| {
                    this.turn_extra((!on).then_some(extra), window, cx)
                }));
            if on {
                line.ticked()
            } else {
                line
            }
        });
        let lines = lines.collect();
        let mut menu = Menu::new("extras", size::field_sources());
        if chosen.is_some() {
            let none = MenuItem::new("no-extra", "Only the free search")
                .sign(Sign::Search)
                .on_press(self.on_shell(cx, |this, window, cx| this.turn_extra(None, window, cx)));
            menu = menu.group(vec![none]);
        }
        let left = format!("{} left", credits(&regional(&offers.left())));
        let menu = menu.titled_end("Added to the free search", left, lines);
        let menu = menu.says(&[PRICES], cx);
        let opens = Opens::new(
            "extra-opens",
            move |open, key| {
                let choice = match chosen {
                    Some(extra) => {
                        let (name, sign, _) = about(extra);
                        let ink = look.ink.primary;
                        Choice::new("extra-choice", "Added", name)
                            .lead(Glyph::new(sign).size(size::icon_s()).color(ink))
                    }
                    None => {
                        let ink = look.ink.secondary;
                        Choice::new("extra-choice", "Source", "Add source")
                            .lead(Glyph::new(Sign::Add).size(size::icon_s()).color(ink))
                            .offers()
                    }
                };
                choice
                    .short(short)
                    .open(open)
                    .on_press(move |window, cx| key(window, cx))
            },
            Body::Menu(menu),
        );
        Some(
            opens
                .anchor(gpui::Anchor::TopRight)
                .gap(gap())
                .into_any_element(),
        )
    }

    /// "products " at the start of the line chooses it, as a site's key does.
    pub(super) fn extra_typed(&mut self, key: &str) -> bool {
        let word = key.to_lowercase();
        let extra = Extra::ALL.into_iter().find(|extra| extra.id() == word);
        let offers = self.field.offers.as_ref();
        let extra = extra.filter(|extra| offers.is_some_and(|offers| offers.has(*extra)));
        if extra.is_none() || !self.takes_extra() || self.field.extra.is_some() {
            return false;
        }
        self.field.extra = extra;
        self.field.typed_for = Some(key.to_owned());
        true
    }

    /// Says so where something was paid for and did not come.
    pub(in crate::shell) fn extra_failed(&mut self, extra: Extra, cx: &mut Context<Self>) {
        let words = format!("{} didn’t come. These are the free results.", name(extra));
        self.say_once(words.into(), Sign::Wrong, cx);
    }
}
