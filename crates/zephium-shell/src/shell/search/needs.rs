//! What the results are chosen by. A press acts at once: what does not fit
//! steps back, and what does comes first.

use super::*;
use gpui::App;
use zephium_canvas::model::search::SUBJECT;
use zephium_search::{Entry, Money};
use zephium_ui::parts::found::{Budget, Choice, Needs, Scale};
use zephium_ui::parts::Handler;

/// What may be spent, in steps that read well on a price tag.
struct Range {
    from: f32,
    to: f32,
    step: f32,
    currency: String,
}

impl SearchLayer {
    fn range(&self) -> Option<Range> {
        let (low, high, currency) = self.now.as_ref()?.story.prices()?;
        let step = 10f32.powf(((high - low) / 20.).log10().ceil().max(0.));
        Some(Range {
            from: (low / step).ceil() * step,
            to: (high / step).ceil() * step,
            step,
            currency,
        })
    }

    fn budget(&self) -> Option<Budget> {
        let range = self.range()?;
        let Range { from, to, .. } = range;
        let most = self.budget.unwrap_or(to).clamp(from, to);
        let words = if self.budget.is_none() {
            "Any price".to_owned()
        } else {
            let money = Money {
                amount: format!("{most:.0}"),
                currency: range.currency,
            };
            format!("Up to {}", zephium_search::price(&money))
        };
        Some(Budget {
            words: words.into(),
            part: (most - from) / (to - from).max(f32::EPSILON),
        })
    }

    fn choices(&self) -> Vec<Choice> {
        let goods = |b: &&zephium_search::Branch| b.topic == Topic::Products;
        let branches = self.now.iter().flat_map(|n| &n.story.branches);
        let mut goods = branches.filter(goods);
        if !goods.any(|b| self.worth_choosing(&b.entries)) {
            return Vec::new();
        }
        let needs = self.now.iter().flat_map(|n| &n.story.needs);
        needs
            .map(|need| Choice {
                name: need.name.clone().into(),
                values: need
                    .values
                    .iter()
                    .map(|v| {
                        let on = self.wanted.get(&need.name);
                        (v.clone().into(), on.is_some_and(|w| w.contains(v)))
                    })
                    .collect(),
            })
            .collect()
    }

    /// How high the choices are, or nothing where there is nothing to choose.
    pub(super) fn needs_height(&self, cx: &App) -> f32 {
        let shops = self.now.as_ref().map(|n| n.search.mode) == Some(Mode::Shopping);
        let (budget, choices) = (self.range().is_some(), self.choices());
        if !shops || !budget && choices.is_empty() {
            return 0.;
        }
        Needs::height(budget, &choices, SUBJECT, cx)
    }

    /// It is what was chosen, as far as it says.
    pub(super) fn is_wanted(&self, e: &Entry) -> bool {
        self.wanted.iter().all(|(name, values)| {
            values.is_empty()
                || e.traits.is_empty() && e.asks.is_none() && e.price.is_none()
                || e.traits
                    .iter()
                    .any(|(n, v)| n == name && values.contains(v))
        })
    }

    /// Whether it costs no more than may be spent.
    pub(super) fn affordable(&self, e: &Entry) -> bool {
        let price = e.price.as_ref().and_then(|p| p.amount.parse::<f32>().ok());
        self.budget.zip(price).is_none_or(|(most, p)| p <= most)
    }

    pub(super) fn fits(&self, topic: Topic, e: &Entry) -> bool {
        match topic {
            Topic::Products => self.is_wanted(e) && self.affordable(e),
            Topic::Picks | Topic::Shops => self.affordable(e),
            _ => true,
        }
    }

    pub(super) fn needs(&self, scale: Scale, cx: &mut Context<Self>) -> Needs {
        let weak = cx.weak_entity();
        let budget = self.budget().map(|budget| {
            let weak = weak.clone();
            let change = move |part: f32, _: &mut gpui::Window, cx: &mut App| {
                let _ = weak.update(cx, |this, cx| this.spend(part, cx));
            };
            let change: zephium_ui::parts::Changed<f32> = std::rc::Rc::new(change);
            (budget, change)
        });
        let sold = |b: &&zephium_search::Branch| matches!(b.topic, Topic::Products | Topic::Picks);
        let branches = self.now.iter().flat_map(|n| &n.story.branches).filter(sold);
        let (mut all, mut left) = (0, 0);
        for (topic, e) in branches.flat_map(|b| b.entries.iter().map(|e| (b.topic, e))) {
            all += 1;
            left += usize::from(self.fits(topic, e));
        }
        let chosen = self.wanted.values().any(|v| !v.is_empty());
        let press = weak.clone();
        Needs {
            width: SUBJECT,
            budget,
            choices: self.choices(),
            press: std::rc::Rc::new(move |(need, value), _, cx| {
                let _ = press.update(cx, |this, cx| this.want(need, value, cx));
            }),
            said: if left == all {
                format!("{all} to choose from")
            } else {
                format!("{left} of {all} fit")
            }
            .into(),
            clear: (chosen || left < all).then(|| -> Handler {
                std::rc::Rc::new(move |_, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.wanted.clear();
                        this.budget = None;
                        this.lay(cx);
                    });
                })
            }),
            scale,
        }
    }

    fn spend(&mut self, part: f32, cx: &mut Context<Self>) {
        let Some(Range { from, to, step, .. }) = self.range() else {
            return;
        };
        let most = ((from + (to - from) * part) / step).round() * step;
        self.budget = (most < to).then_some(most);
        cx.notify();
    }

    fn want(&mut self, need: usize, value: usize, cx: &mut Context<Self>) {
        let needs = self.now.as_ref().map(|n| &n.story.needs);
        let Some(need) = needs.and_then(|n| n.get(need)) else {
            return;
        };
        let Some(value) = need.values.get(value) else {
            return;
        };
        let wanted = self.wanted.entry(need.name.clone()).or_default();
        if !wanted.remove(value) {
            wanted.insert(value.clone());
        }
        self.lay(cx);
    }
}
