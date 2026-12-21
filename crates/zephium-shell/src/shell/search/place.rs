//! Puts what is known on the map: which things are shown, how high each is
//! and where it stands. Anything that has to move glides there.

use super::reads::Seen;
use super::*;
use gpui::App;
use zephium_canvas::model::search::{self, Arm, Body, SearchMap, SearchPlan};
use zephium_search::{Entry, Part};
use zephium_ui::movement::arrival;
use zephium_ui::parts::card::Hold;
use zephium_ui::parts::found::{
    Film, Line, Offer, Paper, PartRow, Product, Remark, Scale, Series, Source, Still, SubjectCard,
    View, ViewKind,
};
use zephium_ui::parts::Handler;
use zephium_ui::tokens::{motion, ActiveLook};

/// Adapt engine answers here. Both layout and painting use this card.
/// A local result must never acquire the web results’ photo or attribution.
fn fill_answer(now: &Now, card: &mut SubjectCard) {
    if let Some(answer) = &now.answer {
        card.name = if answer.label.is_empty() {
            now.search.query.clone()
        } else {
            answer.label.clone().into()
        };
        card.value = Some(answer.value.clone().into());
        card.words = SharedString::default();
        card.facts = answer
            .from
            .iter()
            .map(|(label, value)| (label.clone().into(), value.clone().into()))
            .collect();
        card.source = Source {
            icon: None,
            name: SharedString::default(),
            end: SharedString::default(),
        };
        card.picture = Still::None;
        return;
    }
    // Story has already chosen the entity description, picture and supporting
    // facts. Promote only an explicitly labelled, unit-bearing observation.
    let Some(entity) = now.subject.as_ref().and_then(|s| s.entity()) else {
        return;
    };
    if !entity.kind.eq_ignore_ascii_case("weather") {
        return;
    }
    let Some((fact, value, unit)) = entity.facts.iter().find_map(|f| {
        if !f.name.eq_ignore_ascii_case("temperature") {
            return None;
        }
        let zephium_search::Value::Number(n) = &f.value else {
            return None;
        };
        Some((f, n, f.unit.as_deref().filter(|u| !u.is_empty())?))
    }) else {
        return;
    };
    card.value = Some(format!("{value} {unit}").into());
    card.facts
        .retain(|(label, _)| !label.eq_ignore_ascii_case(&fact.name));
    card.source = Source {
        icon: None,
        name: fact
            .source
            .as_ref()
            .and_then(|url| url.host_str())
            .unwrap_or_default()
            .to_owned()
            .into(),
        end: fact.as_of.clone().unwrap_or_default().into(),
    };
}

/// How high a row of pictures may be, the least first.
const ROWS: [f32; 5] = [104., 132., 168., 208., 250.];
/// The most of one topic that is ever drawn.
const MOST: usize = 40;

pub(super) struct LaidArm {
    pub topic: Topic,
    /// Which of the branch's entries are shown.
    pub slots: Vec<usize>,
    pub hidden: usize,
    pub open: bool,
}

struct Glide {
    at: Instant,
    from: HashMap<u64, Rect>,
}

// Persistence keys identify saved pages. Interaction identities distinguish
// their occurrences, including the same address in several roles.
#[derive(Hash, Eq, PartialEq)]
enum Target {
    Subject(Option<url::Url>),
    Part(bool, url::Url),
    Entry(Topic, String, Option<url::Url>),
    More(Topic),
    Earlier,
    Past(usize),
}

#[derive(Default)]
pub(super) struct Laid {
    /// Around the subject, whose top left corner is the origin.
    pub map: Arc<SearchMap>,
    pub spots: Arc<[(Spot, u64)]>,
    names: HashMap<(Target, usize), u64>,
    pub arms: Vec<LaidArm>,
    pub query_step: Option<zephium_ui::tokens::Step>,
    glide: Option<Glide>,
}

impl Laid {
    pub(super) fn moving(&self) -> bool {
        self.glide
            .as_ref()
            .is_some_and(|g| g.at.elapsed() < motion::lead())
    }
}

/// A date's last word is its year.
pub(super) fn year(when: &str) -> SharedString {
    let last = when.rsplit(' ').next().unwrap_or_default();
    if last.len() == 4 && last.bytes().all(|b| b.is_ascii_digit()) {
        last.to_owned().into()
    } else {
        when.to_owned().into()
    }
}

fn height(topic: Topic, first: bool, bare: bool, e: &Entry, width: f32, cx: &App) -> f32 {
    match topic {
        Topic::Views if first && bare => {
            View::told(&e.title, e.text.as_deref().unwrap_or_default(), width, cx)
        }
        Topic::Views if first => View::height(ViewKind::Lead, &e.title, width, cx),
        Topic::Views => View::height(ViewKind::Row, &e.title, width, cx),
        Topic::Discussions => Remark::height(e.text.as_deref().unwrap_or(&e.title), width, cx),
        Topic::News | Topic::Filings => {
            Line::height(&e.title, e.when.is_some(), e.source.is_some(), width, cx)
        }
        Topic::Money => Line::height(&e.title, e.when.is_some(), e.source.is_some(), width, cx),
        Topic::Papers => Paper::height(&e.title, e.text.as_deref().unwrap_or(""), width, cx),
        Topic::Videos if first && !bare => Film::height(width),
        Topic::Shops | Topic::Picks | Topic::Leaders => Offer::HEIGHT,
        Topic::Figures => Series::height(!first),
        Topic::Videos | Topic::People | Topic::Companies | Topic::Related | Topic::Other
            if bare =>
        {
            View::bare(&e.title, e.text.is_some(), width, cx)
        }
        Topic::Videos
        | Topic::People
        | Topic::Companies
        | Topic::Related
        | Topic::Other
        | Topic::Products
        | Topic::Pictures => View::height(ViewKind::Row, &e.title, width, cx),
    }
}

impl SearchLayer {
    pub(super) fn subject_key(&self) -> u64 {
        let about = self.now.as_ref().map(|n| &n.story.about);
        match about {
            Some(a) => match (&a.id, &a.url) {
                (Some(id), _) => key(id),
                (None, Some(url)) => key(url.as_str()),
                _ => key("subject"),
            },
            None => key("subject"),
        }
    }

    pub(super) fn parts(&self) -> impl Iterator<Item = &Part> {
        let about = self.now.iter().map(|n| &n.story.about);
        about.flat_map(|a| a.parts.iter().chain(&a.places))
    }

    pub(super) fn entry(&self, arm: usize, i: usize) -> Option<&Entry> {
        let laid = self.laid.arms.get(arm)?;
        let branch = self.now.as_ref()?.story.branch(laid.topic)?;
        branch.entries.get(*laid.slots.get(i)?)
    }

    /// What stands for the thing at `spot` wherever it moves to.
    pub(super) fn spot_key(&self, spot: Spot) -> Option<u64> {
        Some(match spot {
            Spot::Subject => key("subject"),
            Spot::Part(i) => key(self.parts().nth(i)?.url.as_str()),
            Spot::Cell(arm, i) => key(&self.entry(arm, i)?.id),
            Spot::More(arm) => key("more") ^ self.laid.arms.get(arm)?.topic as u64,
            Spot::Past(i) => key("past") ^ i as u64,
        })
    }

    pub(super) fn wall(&self) -> Option<&'static str> {
        use zephium_search::Wall;
        let State::Failed(Error::Wall(wall)) = self.now.as_ref()?.state else {
            return None;
        };
        Some(match wall {
            Wall::Challenge => "Your search engine needs to check that you’re human.",
            Wall::Consent => "Your search engine needs your consent before showing results.",
            Wall::LoginRequired => "Your search engine asks you to sign in.",
            Wall::Denied => "Your search engine blocked this search.",
            Wall::Unreadable => "Zephium couldn’t read the results. You can open them directly.",
            Wall::NoResults => return None,
        })
    }

    /// What the subject has to say for itself while there is nothing to see,
    /// and what can be done about it.
    fn state(&self) -> Option<(&'static str, bool)> {
        let now = self.now.as_ref()?;
        if let Some(wall) = self.wall() {
            return Some((wall, false));
        }
        let found = now.subject.as_ref().map_or(0, |s| s.hits().len());
        let answered =
            now.answer.is_some() || now.subject.as_ref().is_some_and(|s| s.entity().is_some());
        if answered && !matches!(now.state, State::Failed(_)) {
            return None;
        }
        let says = now.story.about.text.is_some()
            || found > 0 && self.subject().is_some_and(|s| s.engine().is_some());
        Some(match now.state {
            State::Queued => ("Waiting for another search to finish…", false),
            State::Looking if !says => ("Looking…", false),
            State::Slow if !says => (
                "This takes longer than usual. What is here already can be opened.",
                false,
            ),
            State::Failed(Error::Offline) if found == 0 => {
                ("You’re offline. Connect and search again.", true)
            }
            State::Failed(Error::Invalid) if found == 0 => {
                ("These words can’t be searched. Try fewer.", false)
            }
            State::Failed(_) if found == 0 => ("The search didn’t go through.", true),
            State::Done if found == 0 => (
                "Nothing found for these words. Try fewer, or other ones.",
                false,
            ),
            _ => return None,
        })
    }

    pub(super) fn query_only(&self) -> bool {
        self.now.as_ref().is_some_and(|n| {
            let about = &n.story.about;
            n.answer.is_none()
                && !n.subject.as_ref().is_some_and(|s| s.entity().is_some())
                && about.facts.is_empty()
                && about.pictures.is_empty()
                && about.text.is_none()
                && n.subject.as_ref().is_some_and(|s| {
                    !s.hits().is_empty()
                        && (s.engine().is_some() && about.url.is_none()
                            || n.search.mode == Mode::Everything
                                && !about.official
                                && about.id.is_none()
                                && about.url.is_some()
                                && n.story
                                    .branch(Topic::Views)
                                    .is_some_and(|b| b.entries.iter().any(|e| e.url == about.url)))
                })
        })
    }

    /// The subject as it is shown, at any scale.
    pub(super) fn subject_card(
        &self,
        picture: Still,
        press: Handler,
        scale: Scale,
        hold: Hold,
        dark: bool,
    ) -> Option<SubjectCard> {
        let now = self.now.as_ref()?;
        let about = &now.story.about;
        let state = self.state();
        let open = match (&state, &about.url) {
            _ if self.wall().is_some() => Some(("Open search page".into(), press)),
            (Some((_, true)), _) => Some(("Try again".into(), press)),
            _ => None,
        };
        let found = now.subject.as_ref();
        let end = match now.state {
            State::Looking | State::Slow
                if about.text.is_some() && !found.is_some_and(|s| s.engine().is_some()) =>
            {
                "still looking"
            }
            State::Failed(_) if found.is_some_and(|s| !s.hits().is_empty()) => "not complete",
            _ => about.end.as_deref().unwrap_or_default(),
        };
        let mut card = SubjectCard {
            name: about.name.clone().into(),
            value: None,
            source: Source {
                icon: about
                    .url
                    .as_ref()
                    .and_then(|u| self.site_icon(u, about.icon.as_ref(), dark)),
                name: about
                    .url
                    .as_ref()
                    .and_then(|u| u.host_str())
                    .map(|host| host.strip_prefix("www.").unwrap_or(host))
                    .map(|host| match about.kind {
                        Some(kind) if !kind.is_empty() => format!("{kind} · {host}"),
                        _ => host.to_owned(),
                    })
                    .or_else(|| about.source.clone())
                    .unwrap_or_default()
                    .into(),
                end: end.to_owned().into(),
            },
            words: about.text.clone().unwrap_or_default().into(),
            facts: about
                .facts
                .iter()
                .map(|(n, v)| (n.clone().into(), v.clone().into()))
                .chain(
                    self.reads
                        .credit
                        .iter()
                        .filter(|_| matches!(self.subject_seen(), Seen::Ready(_)))
                        .map(|(name, site)| ((*name).into(), site.clone().into())),
                )
                .collect(),
            picture,
            state: state.map(|(words, _)| words.into()),
            open,
            hold,
            scale,
        };
        fill_answer(now, &mut card);
        Some(card)
    }

    pub(super) fn subject_seen(&self) -> Seen {
        let Some(now) = &self.now else {
            return Seen::None;
        };
        let about = &now.story.about;
        if now.answer.is_some() {
            return Seen::None;
        }
        // Until the subject is known, no picture is its picture.
        if about.url.is_none() && now.looking() {
            return Seen::None;
        }
        self.reads
            .look(key("subject"), about.waiting || now.media_pending)
    }

    pub(super) fn cover(&self) -> Option<Arc<RenderImage>> {
        self.subject_picture().or_else(|| {
            self.now
                .as_ref()?
                .story
                .branches
                .iter()
                .flat_map(|b| &b.entries)
                .find_map(|e| {
                    let Seen::Ready(url) = self.entry_seen(e) else {
                        return None;
                    };
                    Some(self.reads.ready(&url)?.0.clone())
                })
        })
    }

    pub(super) fn subject_picture(&self) -> Option<Arc<RenderImage>> {
        match self.subject_seen() {
            Seen::Ready(url) => Some(self.reads.ready(&url)?.0.clone()),
            _ => None,
        }
    }

    pub(super) fn entry_seen(&self, e: &Entry) -> Seen {
        self.reads.look(key(&e.id), e.waiting)
    }

    /// Things without a price or a picture say no more than the shops do.
    pub(super) fn worth_choosing(&self, goods: &[Entry]) -> bool {
        goods.iter().any(|e| e.price.is_some()) || self.pictured(goods.iter())
    }

    /// Whether enough of these have a picture to keep room for one in each.
    pub(super) fn pictured<'a>(&self, all: impl Iterator<Item = &'a Entry>) -> bool {
        let (mut with, mut without) = (0, 0);
        for e in all {
            match self.entry_seen(e) {
                Seen::None => without += 1,
                _ => with += 1,
            }
        }
        with > 0 && with >= without
    }

    fn ratio(&self, e: &Entry) -> f32 {
        // The visible cut can have different proportions from the full-size original.
        if let Seen::Ready(url) = self.entry_seen(e)
            && self.reads.captured(&url)
            && let Some((image, ..)) = self.reads.ready(&url)
        {
            return crate::media::aspect(image);
        }
        let said = e
            .pictures
            .first()
            .and_then(|p| Some(p.width? as f32 / p.height.filter(|h| *h > 0)? as f32));
        said.or_else(|| match self.entry_seen(e) {
            Seen::Ready(url) => Some(crate::media::aspect(self.reads.ready(&url)?.0)),
            _ => None,
        })
        .unwrap_or(1.5)
    }

    /// Works out where everything stands now.
    pub(super) fn lay(&mut self, cx: &mut Context<Self>) {
        let Some(now) = &self.now else { return };
        let mut before = self.here();
        let mode = now.search.mode;
        let subject_seen = self.subject_seen();
        let mut arms = Vec::new();
        let mut expanded = None;
        let mut plans: Vec<Arm> = Vec::new();
        let mut sides = now.sides.clone();
        let mut ends = [0f32; 2];
        let engine = self.subject().is_some_and(|s| s.engine().is_some());
        let looking = now.looking() && !engine;
        let needs = self.needs_height(cx);
        let compact = self.query_only()
            && !now.looking()
            && !now.media_pending
            && !now.pinned
            && needs == 0.
            && self.parts().next().is_none()
            && !now
                .story
                .branch(Topic::Pictures)
                .is_some_and(|b| b.entries.iter().any(|e| self.entry_seen(e) != Seen::None));
        let column = search::column_width(compact, self.narrow);
        // Pictures stand under what there is to read, so they wait for it.
        let early = looking
            && mode != Mode::Pictures
            && !now
                .story
                .branches
                .iter()
                .any(|b| !b.topic.far() && !matches!(b.topic, Topic::Pictures | Topic::Other));
        let viewport = self.canvas.read(cx).viewport().size;
        let roomy = viewport.y > search::SUBJECT * 2.;
        for branch in &now.story.branches {
            let topic = branch.topic;
            let sold = matches!(topic, Topic::Products | Topic::Picks | Topic::Shops);
            // What the mode is for stands over the rest, so that waits for it.
            let waits = match mode {
                Mode::Shopping => looking && !sold,
                Mode::Companies => !engine && now.story.about.waiting && topic != Topic::Leaders,
                _ => topic == Topic::Pictures && early,
            };
            if waits {
                continue;
            }
            let grid =
                topic == Topic::Products || topic == Topic::Pictures && mode == Mode::Pictures;
            // A picture that can't be had is not there at all.
            let mut there: Vec<usize> = (0..branch.entries.len())
                .filter(|i| {
                    if topic != Topic::Pictures {
                        return true;
                    }
                    self.entry_seen(&branch.entries[*i]) != Seen::None
                })
                .take(MOST)
                .collect();
            if there.is_empty() {
                continue;
            }
            if topic == Topic::Products && !self.worth_choosing(&branch.entries) {
                continue;
            }
            if sold {
                there.sort_by_key(|i| !self.is_wanted(&branch.entries[*i]));
            }
            let open = now.unfolded.contains(&topic);
            let first = match (mode, topic) {
                (Mode::Everything, Topic::Pictures) => 4,
                (Mode::Pictures, Topic::Pictures) => 18,
                (_, Topic::Videos) if roomy => topic.first() + 1,
                (_, Topic::Views) if roomy => topic.first() + 1,
                _ => topic.first(),
            };
            // One more takes the room of the line that would hide it.
            let shown = if topic == Topic::Other {
                0
            } else if there.len() <= first + usize::from(topic != Topic::Pictures) {
                there.len()
            } else {
                first
            };
            let hidden = there.len() - shown;
            let slots = if open {
                there
            } else {
                there.into_iter().take(shown).collect()
            };
            let entries = slots.iter().map(|i| &branch.entries[*i]);
            let mut body = match topic {
                Topic::Pictures if !grid => Body::Tiles {
                    across: slots.len().clamp(1, 4),
                    height: ROWS[0],
                    count: slots.len(),
                },
                Topic::Pictures => Body::Mosaic {
                    ratios: entries.map(|e| self.ratio(e)).collect(),
                    wish: if grid {
                        ROWS[2]
                    } else if roomy {
                        ROWS[1]
                    } else {
                        ROWS[0]
                    },
                },
                Topic::Products => Body::Tiles {
                    across: match shown {
                        _ if self.narrow => 2,
                        n @ 2..=3 => n,
                        5 | 6 | 9 => 3,
                        _ => 4,
                    },
                    height: Product::height(
                        self.pictured(slots.iter().take(shown).map(|i| &branch.entries[*i])),
                        !self.narrow
                            && slots
                                .iter()
                                .take(shown)
                                .all(|i| branch.entries[*i].short.is_some()),
                    ),
                    count: slots.len(),
                },
                Topic::Leaders if !self.narrow => Body::Tiles {
                    across: 2,
                    height: Offer::HEIGHT,
                    count: slots.len(),
                },
                _ => Body::Rows(
                    entries
                        .enumerate()
                        .map(|(i, e)| {
                            let bare = topic != Topic::Videos && self.entry_seen(e) == Seen::None;
                            height(topic, i == 0, bare, e, column, cx)
                        })
                        .collect(),
                ),
            };
            // While another tab is loading, keep the space a photograph
            // already had. Close all the gaps together when reads settle.
            if now.media_pending
                && let Body::Rows(rows) = &mut body
                && let Some(i) = self.laid.arms.iter().position(|a| a.topic == topic)
            {
                for (height, old) in rows.iter_mut().zip(&self.laid.map.arms[i].cells) {
                    *height = height.max(old.size.y);
                }
            }
            if open {
                expanded = Some((plans.len(), body.clone()));
                match &mut body {
                    Body::Rows(rows) => rows.truncate(shown),
                    Body::Tiles { count, .. } => *count = shown,
                    Body::Mosaic { ratios, .. } => ratios.truncate(shown),
                }
            }
            let mut arm = Arm {
                media: matches!(topic, Topic::Videos | Topic::Pictures),
                far: topic.far() || mode == Mode::Shopping && topic == Topic::Views,
                wide: grid,
                body,
                more: hidden > 0,
            };
            let tall = search::arm_height(&arm);
            if grid {
                ends = [ends[0].max(ends[1]) + tall; 2];
            } else if !self.narrow {
                // Fit the gallery after the other branches. Keep the second
                // column free for videos while their tab is on its way.
                if topic == Topic::Pictures {
                    arm.far = false;
                }
                if engine || topic != Topic::Pictures {
                    arm.far = *sides.entry(topic).or_insert(arm.far);
                }
                if mode == Mode::Everything && !now.centered.unwrap_or(false) {
                    arm.far = false;
                }
                ends[usize::from(arm.far)] += tall;
            }
            plans.push(arm);
            arms.push(LaidArm {
                topic,
                slots,
                hidden: if open { 0 } else { hidden },
                open,
            });
        }
        // A far branch is only far when something stands beside it.
        if ends[0] == 0. && ends[1] > 0. {
            for (arm, plan) in arms.iter().zip(&mut plans) {
                plan.far = false;
                sides.insert(arm.topic, false);
            }
            ends.swap(0, 1);
        }
        let still = match subject_seen {
            Seen::None if now.media_pending && now.story.about.url.is_some() => Still::Coming,
            Seen::None => Still::None,
            _ => Still::Coming,
        };
        let idle: Handler = std::rc::Rc::new(|_, _| ());
        self.laid.query_step = None;
        let subject = if self.query_only() {
            let width = if compact {
                search::QUESTION
            } else {
                search::SUBJECT
            };
            use zephium_ui::tokens::text;
            let step = if zephium_ui::parts::found::lines(
                &now.search.query,
                text::heading(),
                width,
                2,
                cx,
            ) == 1
            {
                text::heading()
            } else {
                text::title()
            };
            self.laid.query_step = Some(step);
            let lines = zephium_ui::parts::found::lines(&now.search.query, step, width, 3, cx);
            f32::from(step.line) * lines as f32
        } else {
            self.subject_card(still, idle, Scale(1.), Hold::default(), true)
                .map_or(1., |card| card.height(search::SUBJECT, cx))
        };
        let past = if self.spine.rows.is_empty() {
            self.trail.len()
        } else {
            0
        };
        let shown = past.min(self.past_shown() + 1);
        let centered = now.centered.unwrap_or(false);
        let bottom = if mode == Mode::Everything && self.room.y > 0. {
            let columns = if !self.narrow && (centered || plans.iter().any(|a| a.far || a.wide)) {
                2.
            } else {
                1.
            };
            let width = if compact {
                search::QUESTION
            } else {
                search::SUBJECT
            };
            let zoom = (self.room.x / (width + columns * (column + search::GUTTER))).clamp(0.6, 1.);
            let trail = self.overhead();
            Some((self.room.y / zoom - trail - 24.).max(0.))
        } else {
            None
        };
        let plan = SearchPlan {
            bottom,
            arriving: now.media_pending || (engine && mode == Mode::Everything),
            subject: if now.media_pending && !self.query_only() {
                subject.max(self.laid.map.subject.size.y)
            } else {
                subject
            },
            compact,
            centered,
            local: now.story.about.parts.len(),
            needs: needs + self.search_actions_height(),
            parts: self.parts().count(),
            part: PartRow::HEIGHT,
            arms: plans,
            narrow: self.narrow,
            past: shown,
            listed: if self.listed && past > self.past_shown() + 1 {
                past - self.past_shown()
            } else {
                0
            },
        };
        let Some(mut map) = self.now.as_ref().and_then(|n| n.places.place(plan)) else {
            return;
        };
        if let Some((index, body)) = expanded {
            Arc::make_mut(&mut map).expand(index, &body);
        }
        for (arm, place) in arms.iter_mut().zip(&map.arms) {
            arm.hidden += arm.slots.len() - place.cells.len();
            arm.slots.truncate(place.cells.len());
        }
        let changed = self.laid.map.bounds() != map.bounds() || self.laid.map.past != map.past;

        // The looking card and the first result have different frames.
        // Do not interpolate the result from the old camera's coordinates.
        if engine && self.laid.arms.is_empty() && !arms.is_empty() {
            before.remove(&key("subject"));
        }
        self.laid.map = map;
        if changed {
            cx.emit(LaidOut);
        }
        self.laid.arms = arms;
        self.name_spots();
        self.laid.glide = None;
        let after = self.here();
        let moves = after
            .iter()
            .any(|(k, r)| before.get(k).is_some_and(|b| b != r));
        if moves && !cx.look().reduce_motion {
            self.laid.glide = Some(Glide {
                at: Instant::now(),
                from: before,
            });
        }
        let seen = Instant::now();
        let keys: Vec<u64> = after.into_keys().collect();
        if let Some(now) = &mut self.now {
            now.sides = sides;
            for key in keys {
                now.born.entry(key).or_insert(seen);
            }
        }
        cx.notify();
    }

    pub(super) fn spots(&self) -> impl Iterator<Item = Spot> + use<> {
        let spots = self.laid.spots.clone();
        (0..spots.len()).map(move |i| spots[i].0)
    }

    fn target(&self, spot: Spot) -> Option<Target> {
        let about = &self.now.as_ref()?.story.about;
        Some(match spot {
            Spot::Subject => Target::Subject(about.url.clone()),
            Spot::Part(i) => Target::Part(i >= about.parts.len(), self.parts().nth(i)?.url.clone()),
            Spot::Cell(a, i) => {
                let entry = self.entry(a, i)?;
                Target::Entry(self.laid.arms[a].topic, entry.id.clone(), entry.url.clone())
            }
            Spot::More(a) => Target::More(self.laid.arms.get(a)?.topic),
            Spot::Past(i) => {
                let shown = self.past_shown();
                if self.trail.len() > shown + 1 && i == shown {
                    Target::Earlier
                } else {
                    Target::Past(if i > shown { i - 1 } else { i })
                }
            }
        })
    }

    fn name_spots(&mut self) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mut previous = std::mem::take(&mut self.laid.names);
        let mut spots = Vec::new();
        for spot in Self::map_spots(&self.laid.map) {
            let Some(target) = self.target(spot) else {
                continue;
            };
            let mut occurrence = (target, 0);
            while self.laid.names.contains_key(&occurrence) {
                occurrence.1 += 1;
            }
            let id = previous
                .remove(&occurrence)
                .unwrap_or_else(|| NEXT.fetch_add(1, Ordering::Relaxed));
            self.laid.names.insert(occurrence, id);
            spots.push((spot, id));
        }
        self.laid.spots = spots.into();
    }

    fn map_spots(map: &SearchMap) -> Vec<Spot> {
        let mut out = vec![Spot::Subject];
        out.extend((0..map.parts.len()).map(Spot::Part));
        out.extend((0..map.past.len()).map(Spot::Past));
        for (a, arm) in map.arms.iter().enumerate() {
            out.extend((0..arm.cells.len()).map(|i| Spot::Cell(a, i)));
            out.extend(arm.more.map(|_| Spot::More(a)));
        }
        out
    }

    fn here(&self) -> HashMap<u64, Rect> {
        self.spots()
            .filter_map(|spot| Some((self.spot_key(spot)?, self.rect(spot)?)))
            // Nothing comes from where nothing was.
            .filter(|(_, rect)| rect.size.x > 0.)
            .chain(
                (0..self.laid.arms.len()).filter_map(|a| Some((self.head_key(a)?, self.head(a)?))),
            )
            .collect()
    }

    fn head_key(&self, arm: usize) -> Option<u64> {
        Some(key("head") ^ self.laid.arms.get(arm)?.topic as u64)
    }

    /// Where a heading is now.
    pub(super) fn head(&self, arm: usize) -> Option<Rect> {
        let to = self.laid.map.arms.get(arm)?.head;
        Some(self.gliding(self.head_key(arm)?, to))
    }

    /// Where something is now, around the subject.
    pub(super) fn rect(&self, spot: Spot) -> Option<Rect> {
        let to = self.laid.map.rect(spot)?;
        Some(self.gliding(self.spot_key(spot)?, to))
    }

    fn gliding(&self, key: u64, to: Rect) -> Rect {
        let Some((glide, from)) = self
            .laid
            .glide
            .as_ref()
            .and_then(|g| Some((g, g.from.get(&key)?)))
        else {
            return to;
        };
        let t = arrival(
            glide.at.elapsed().as_secs_f32() / motion::lead().as_secs_f32(),
            0.,
        );
        Rect {
            origin: from.origin.lerp(to.origin, t),
            size: from.size.lerp(to.size, t),
        }
    }

    /// Whether something still glides. Forgets where it came from once it is
    /// there.
    pub(super) fn glides(&mut self) -> bool {
        let moving = self.laid.moving();
        if !moving {
            self.laid.glide = None;
        }
        moving
    }

    /// The same place on the canvas.
    pub(super) fn world(&self, rect: Rect) -> Rect {
        let origin = self.now.as_ref().map_or(Point::default(), |n| n.origin);
        rect.translated(origin)
    }

    /// The part of the canvas the search covers, without what came before.
    pub fn bounds(&self) -> Option<Rect> {
        self.now.as_ref()?;
        Some(self.world(self.laid.map.bounds()))
    }

    /// Every part of the canvas something of the map stands on.
    pub fn taken(&self) -> Vec<Rect> {
        if self.now.is_none() {
            return Vec::new();
        }
        let map = &self.laid.map;
        let mut all = vec![map.subject];
        all.extend(map.needs);
        all.extend(&map.parts);
        all.extend(map.arms.iter().map(|a| a.bounds()));
        all.extend(map.past.iter().map(|p| p.0));
        all.into_iter()
            .map(|r| self.world(r))
            .chain(self.spine.bounds())
            .collect()
    }

    /// An arrival only counts once the result has actually been drawn.
    pub(in crate::shell) fn unseen(&self) -> bool {
        self.now.is_some() && self.card().is_none_or(|id| !self.presented.contains(&id))
    }

    pub(super) fn subject_in(&self, view: Rect) -> bool {
        self.subject_bounds()
            .is_some_and(|r| view.overlaps(Rect::between(r.center(), r.center())))
    }

    pub(in crate::shell) fn subject_bounds(&self) -> Option<Rect> {
        self.now.as_ref()?;
        Some(self.world(self.laid.map.subject))
    }

    fn overhead(&self) -> f32 {
        if !self.spine.rows.is_empty() {
            timeline::REACH
        } else if self.trail.is_empty() {
            0.
        } else {
            search::PAST_REACH
        }
    }

    pub fn first_view(&self) -> Option<Rect> {
        self.now.as_ref()?;
        let map = &self.laid.map;
        // A two-sided map may still be waiting for either side.
        let width = map.bounds().size.x.max(map.subject.center().x * 2.);
        let over = self.overhead();
        let height = map.bounds().end().y;
        // The active card stays directly above its work. Show the previous
        // run too when it fits without reducing the reading size.
        let previous = if self.now.as_ref()?.origin.x >= timeline::STEP
            && self.room.x >= width + timeline::STEP
            && !self.spine.rows.is_empty()
        {
            timeline::STEP
        } else {
            0.
        };
        Some(self.world(Rect::new(
            -previous,
            -24. - over,
            width + previous,
            height + 24. + over,
        )))
    }

    /// Takes every earlier search from where it stood to where it stands now,
    /// and what was open with them.
    pub(super) fn fold_from(&mut self, before: Vec<Rect>, cx: &mut Context<Self>) {
        if before.is_empty() || cx.look().reduce_motion {
            return;
        }
        let from = before.into_iter().enumerate();
        self.laid.glide = Some(Glide {
            at: Instant::now(),
            from: from.map(|(i, r)| (key("past") ^ i as u64, r)).collect(),
        });
    }

    pub fn slot_of(&self, wanted: u64) -> Option<Rect> {
        if wanted == self.subject_key() {
            return Some(self.world(self.laid.map.subject));
        }
        let spot = self.spots().find(|s| self.spot_key(*s) == Some(wanted))?;
        Some(self.world(self.laid.map.rect(spot)?))
    }
}
