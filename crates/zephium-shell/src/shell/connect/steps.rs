//! The steps of a search: the page that has them is read when somebody wants
//! them, and one of them by itself has the whole canvas, for full hands.

use super::*;
use gpui::{
    div, px, AnyElement, Bounds, Context, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Styled, Window,
};
use std::time::Duration;
use zephium_host::awake::Awake;

use crate::shell::search::ours::Read;
use crate::shell::search::reads::Ready;
use crate::shell::search::{Brief, Learn, Told, Wonder};

/// Whoever has not gone on for so long is not reading any more.
const READS: Duration = Duration::from_secs(60 * 60);

/// The screen is on for the step that is read.
#[derive(Default)]
pub(in crate::shell) struct Lit {
    step: Option<usize>,
    awake: Option<Awake>,
    ends: Option<Task<()>>,
}

impl Shell {
    /// Reads a page of the search for its steps. The search owns the read, so
    /// it stops with it.
    pub(in crate::shell) fn learn_steps(&mut self, learn: &Learn, cx: &mut Context<Self>) {
        let url = learn.0.clone();
        let Some(host) = self.search_source() else {
            self.search.update(cx, |l, cx| l.learned(None, cx));
            return;
        };
        let search = self.search.downgrade();
        let reads = cx.spawn(async move |_, cx| {
            let (guide, visit) = host.steps(&url).await.unzip();
            let wanted = search.update(cx, |l, cx| l.learned(guide, cx));
            let (Some(mut visit), Ok(wanted)) = (visit, wanted) else {
                return;
            };
            visit.ask(wanted);
            while let Some((url, tile)) = visit.next().await {
                let picture = match tile {
                    Some(tile) => Ready::drawn(tile).await,
                    None => None,
                };
                if search
                    .update(cx, |l, cx| l.step_picture(url, picture, cx))
                    .is_err()
                {
                    return;
                }
            }
        });
        self.search.update(cx, |l, _| l.learning(reads));
    }

    /// Asks open sources for what a search does not tell of a thing.
    pub(in crate::shell) fn know_more(&mut self, wonder: &Wonder, cx: &mut Context<Self>) {
        let asks = wonder.clone();
        let Some(host) = self.search_source() else {
            self.search
                .update(cx, |l, cx| l.know_things(Told::default(), cx));
            return;
        };
        let search = self.search.downgrade();
        let reads = cx.spawn(async move |_, cx| {
            let zone = async { host.zone(asks.town.as_deref()?).await };
            let rows = async {
                let (two, kind) = asks.apart.as_ref()?;
                host.apart(two, *kind).await
            };
            let sums = host.sums(&asks.prices);
            let things = host.things(&asks.things);
            let (things, zone, rows, sums) = futures_util::join!(things, zone, rows, sums);
            let (rows, by) = rows.unwrap_or_default();
            let told = Told {
                things,
                zone,
                rows,
                by,
                sums,
            };
            let _ = search.update(cx, |l, cx| l.know_things(told, cx));
        });
        self.search.update(cx, |l, _| l.wondering(reads));
    }

    /// Two sentences of ours from the pages of a search. They are read first,
    /// and where one of them can't be, what was shown of it has to do.
    pub(in crate::shell) fn tell_in_short(&mut self, brief: &Brief, cx: &mut Context<Self>) {
        /// A page that takes longer is done without.
        const PAGE: Duration = Duration::from_secs(4);
        let (brief, runs) = (brief.clone(), self.runs());
        let reader = self.pages.borrow().search_pictures();
        let search = self.search.downgrade();
        let asks = cx.spawn(async move |_, cx| {
            let text = async |page: &Read| {
                let said = async { reader.as_ref()?.text(page.door.as_ref()?).await.ok() };
                let said = tokio::time::timeout(PAGE, said).await.ok().flatten();
                let said = said.filter(|said| said.len() > page.passage.len());
                (
                    page.title.clone(),
                    said.unwrap_or_else(|| page.passage.clone()),
                )
            };
            let pages = futures_util::future::join_all(brief.pages.iter().map(text)).await;
            let said = match runs {
                Some(runs) => runs.brief(&brief.question, &pages).await,
                None => None,
            };
            let said = said.map(|all| all.into_iter().map(|s| (s.words, s.pages)).collect());
            let _ = search.update(cx, |l, cx| l.briefed(said, cx));
        });
        self.search.update(cx, |l, _| l.briefing(asks));
    }

    /// One step has the canvas to itself. Nothing else of it can be pressed.
    pub(in crate::shell) fn steps_alone(&self, cx: &gpui::App) -> bool {
        self.place == Place::Canvas && self.places.open.is_none() && self.search.read(cx).is_alone()
    }

    /// The keyboard goes where the step is, unless somebody is writing.
    pub(in crate::shell) fn follow_alone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.steps_alone(cx) && !self.field.focused(window, cx) {
            self.search.read(cx).focus().focus(window, cx);
        }
        cx.notify();
    }

    /// Keeps the screen on while a step is looked at, and only then.
    fn light(&mut self, step: Option<usize>, cx: &mut Context<Self>) {
        let lit = &mut self.connected.lit;
        if lit.step == step {
            return;
        }
        *lit = Lit::default();
        if step.is_some() {
            lit.step = step;
            lit.awake = Awake::hold("Showing one step at a time");
            lit.ends = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(READS).await;
                let _ = this.update(cx, |this, _| this.connected.lit.awake = None);
            }));
        }
    }

    #[cfg(any(test, feature = "check-app"))]
    pub(in crate::shell) fn is_lit(&self) -> bool {
        self.connected.lit.awake.is_some()
    }

    pub(in crate::shell) fn render_alone(
        &mut self,
        well: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        let alone = self.steps_alone(cx);
        // The bar of the window lies over the top of it.
        let bar = crate::shell::head::bar();
        let (wide, high) = (well.width.into(), (well.height - bar).into());
        let step = self.search.read(cx).one_step(wide, high);
        let step = step.filter(|_| alone);
        let at = self.search.read(cx).alone_at().filter(|_| alone);
        self.light(at, cx);
        let press = cx.listener(|this, _: &gpui::MouseDownEvent, window, cx| {
            this.search.read(cx).focus().focus(window, cx);
            this.search.update(cx, |l, cx| l.turn(true, cx));
            cx.stop_propagation();
        });
        let el = div()
            .id("one-step")
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w(well.width)
            .h(well.height)
            .occlude()
            .overflow_hidden()
            .cursor_default()
            .pt(bar)
            .on_mouse_down(MouseButton::Left, press)
            .child(step?);
        Some((el.into_any_element(), Bounds::new(Default::default(), well)))
    }
}
