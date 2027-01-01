//! What a search alone does not tell of a thing: open sources are asked what it
//! is and how it looks. Once for a search, and never from a private window.

use super::*;
use zephium_core::thing::{Kind, Thing};
use zephium_search::form::{Computer, Form};

/// How long a place is kept for what they say.
const HELD: Duration = Duration::from_secs(3);

/// These are not known here, nor what time it is in that town.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::shell) struct Wonder {
    pub things: Vec<(String, Kind)>,
    pub town: Option<String>,
    /// Nor what tells these two apart.
    pub apart: Option<([String; 2], Kind)>,
    /// What these come to in the money the person pays with.
    pub prices: Vec<String>,
}

/// What they say, as far as they know.
#[derive(Clone, Default)]
pub(in crate::shell) struct Told {
    pub things: Vec<Thing>,
    pub zone: Option<String>,
    pub rows: Vec<zephium_search::Row>,
    pub by: Vec<zephium_search::form::By>,
    pub sums: Vec<(String, String)>,
}

impl EventEmitter<Wonder> for SearchLayer {}

impl Wonder {
    /// All of that was asked for with this. A page may have told some of it
    /// in the meantime.
    fn covers(&self, other: &Self) -> bool {
        (other.things.is_empty() || other.things == self.things)
            && (other.town.is_none() || other.town == self.town)
            && (other.apart.is_none() || other.apart == self.apart)
            && other.prices.iter().all(|price| self.prices.contains(price))
    }
}

#[derive(Default)]
pub(super) struct Wonders {
    asked: Wonder,
    told: Option<Told>,
    /// What they said stands on the sheet.
    taken: bool,
    since: Option<Instant>,
    /// Dropping it stops asking.
    _asks: Option<Task<()>>,
}

impl Wonders {
    pub(super) fn stop(&mut self) {
        *self = Self::default();
    }
}

impl SearchLayer {
    pub(in crate::shell) fn wonder(&mut self, cx: &mut Context<Self>) {
        self.keep_time(cx);
        let asks = self.wondered();
        if self.wonders.asked.covers(&asks) {
            return;
        }
        self.wonders = Wonders {
            asked: asks.clone(),
            since: Some(Instant::now()),
            ..Wonders::default()
        };
        cx.emit(asks);
        // Nothing is waited for without an end.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HELD).await;
            let _ = this.update(cx, |this, cx| {
                if !this.wonders.taken && this.laid.form.is_some() {
                    this.lay(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Whoever asks for it.
    pub(in crate::shell) fn wondering(&mut self, asks: Task<()>) {
        self.wonders._asks = Some(asks);
    }

    /// They are still asked.
    pub(super) fn wonders_still(&self) -> bool {
        let is_asked = self.wonders.asked != Wonder::default()
            && self.wonders.told.is_none()
            && !self.wonders.taken;
        let since = self.wonders.since.filter(|_| is_asked);
        since.is_some_and(|since| since.elapsed() < HELD)
    }

    pub(in crate::shell) fn know_things(&mut self, told: Told, cx: &mut Context<Self>) {
        if self.wonders.taken {
            return;
        }
        self.wonders.told = Some(told);
        if self.laid.form.is_some() {
            self.lay(cx);
        }
        self.ask_for_pictures(cx);
        cx.notify();
    }

    fn wondered(&self) -> Wonder {
        let Some(sheet) = self.sheet() else {
            return Wonder::default();
        };
        let form = Form::of(sheet, Computer::here());
        let home = zephium_search::Home::get();
        let prices = sheet.picks.iter().filter_map(|pick| pick.price.as_ref());
        let is_told = |price: &str| sheet.sums.iter().any(|(of, _)| of == price);
        let is_foreign = |price: &&String| {
            let home = home.as_ref();
            home.is_some_and(|home| zephium_search::foreign(price, &home.currency).is_some())
        };
        Wonder {
            prices: prices
                .filter(|price| !is_told(price))
                .filter(is_foreign)
                .cloned()
                .collect(),
            things: match sheet.things.is_empty() {
                true => form.wonders(sheet),
                false => Vec::new(),
            },
            town: form.clock(sheet),
            apart: form.parts(sheet),
        }
    }

    /// Puts what they said on the sheet they were asked for.
    pub(super) fn take_things(&mut self) {
        if self.wonders.told.is_none() || !self.wonders.asked.covers(&self.wondered()) {
            return;
        }
        if let Some(told) = self.wonders.told.take()
            && let Some(now) = self.now.as_mut()
        {
            let sheet = Arc::make_mut(&mut now.row.sheet);
            sheet.zone = told.zone.or(sheet.zone.take());
            sheet.sums.extend(told.sums);
            if !told.things.is_empty() || !told.rows.is_empty() {
                sheet.take_known(told.things, told.rows, told.by);
            }
            self.wonders.taken = true;
        }
    }

    /// The time of a town goes on while it stands there.
    fn keep_time(&mut self, cx: &mut Context<Self>) {
        let is_told = |this: &Self| this.sheet().is_some_and(|sheet| sheet.zone.is_some());
        if !is_told(self) || self.ticks.is_some() {
            return;
        }
        self.ticks = Some(cx.spawn(async move |this, cx| loop {
            let second = jiff::Zoned::now().second().cast_unsigned();
            let left = Duration::from_secs(60_u64.saturating_sub(second.into()).max(1));
            cx.background_executor().timer(left).await;
            let goes_on = this.update(cx, |this, cx| {
                if !is_told(this) {
                    this.ticks = None;
                    return false;
                }
                cx.notify();
                true
            });
            if !goes_on.is_ok_and(|goes_on| goes_on) {
                return;
            }
        }));
    }
}

/// What time it is where the clocks are set like that.
pub(super) fn time_in(zone: &str) -> Option<SharedString> {
    let there = jiff::Timestamp::now().in_tz(zone).ok()?;
    Some(there.strftime("%-H:%M").to_string().into())
}
