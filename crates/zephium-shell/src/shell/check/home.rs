//! One profile, two spaces, and a page which never occupies a canvas.
use super::*;
use zephium_ui::parts::sidebar::{Carry, Target as Drop};

impl<H: Capture> Check<'_, H> {
    pub(super) async fn home(&mut self) -> Result<()> {
        self.fresh().await?;
        let original = self.update(|s, _, _| s.store.state.places.space)?;
        let url = format!("{}long", self.url);
        let page = self.enter(&url).await?;
        self.back().await?;
        self.update(|s, w, cx| {
            s.drop_side(
                Carry::Row {
                    id: canvas_id(page),
                    page: true,
                },
                Drop::Apps,
                w,
                cx,
            )
        })?;
        ensure!(
            self.wait("app fills the window outside the canvas", |s| {
                let v = &s.store.state.canvas;
                v.front_app.is_some()
                    && v.front() == s.place.card()
                    && matches!(s.place, Place::Open(_))
                    && v.cards.is_empty()
                    && v.outline.is_empty()
            })
            .await?
        );
        let (app, view) =
            self.update(|s, _, _| (s.store.state.canvas.front_app, s.place.card()))?;
        let app = app.context("missing app")?;
        let view = view.context("missing page")?;
        ensure!(self.wait_open(view).await?);
        self.picture("home-app", Some(view)).await?;
        self.update(Shell::create_space)?;
        ensure!(
            self.wait("new space starts without the old page", |s| s
                .store
                .state
                .places
                .space
                != original
                && s.place == Place::Canvas
                && !s.pages.borrow().presented(view))
                .await?
        );
        self.update(|s, w, cx| {
            s.escape(w, cx);
            s.select_space(original, w, cx);
        })?;
        ensure!(self.wait_open(view).await?);
        self.update(|s, w, cx| s.command(Command::Close, w, cx))?;
        ensure!(
            self.wait("closing the app keeps its tile", |s| s.place
                == Place::Canvas
                && s.cards().is_empty()
                && s.store.state.places.apps.iter().any(|a| a.id == app)
                && !s.store.state.canvas.bindings.pages.contains(&view))
                .await?
        );
        self.update(|s, w, cx| s.open_app(app, w, cx))?;
        ensure!(self.wait_open(view).await?);
        self.back().await?;
        self.update(|s, _, _| {
            s.enqueue(m::Ask::Undo);
        })?;
        ensure!(
            self.wait("undo restores the workspace page", |s| s
                .store
                .state
                .canvas
                .outline
                .contains(&page))
                .await?
        );
        // Where nothing stands it lies under the pointer. Let go on the page it
        // comes to lie under it, and covers nothing.
        let stands = self.update(|s, _, _| s.card(page).map(|c| c.bounds.rect()))?;
        let stands = stands.context("the page is gone")?;
        for free in [true, false] {
            let at = self.update(|s, w, cx| {
                let mut cursor = s.well().center();
                if free {
                    cursor.y = s.well().bottom() - s.well().size.height / 7.;
                }
                let at = s.drop_world(cursor, cx);
                s.drop_text("Trail notes", cursor, w, cx);
                at
            })?;
            let on_it = (stands.origin.x..stands.end().x).contains(&at.x)
                && (stands.origin.y..stands.end().y).contains(&at.y);
            ensure!(on_it != free, "{at:?} beside {stands:?}");
            let lies = |s: &Shell| {
                let notes = s.cards().iter();
                let mut notes = notes.filter(|c| matches!(c.kind, CardKind::Note(_)));
                notes.next().map(|c| c.bounds.rect())
            };
            let label = match free {
                true => "drop at the pointer",
                false => "drop on a page lies under it",
            };
            ensure!(
                self.wait(label, |s| lies(s).is_some_and(|lies| {
                    let off = lies.center() - at;
                    let near = lies.origin.y - stands.end().y;
                    let level = lies.origin.x < stands.end().x && lies.end().x > stands.origin.x;
                    match free {
                        true => off.x.abs() <= 1. && off.y.abs() <= 1.,
                        false => level && (0. ..=40.).contains(&near),
                    }
                }))
                .await?
            );
            self.update(|s, _, _| {
                s.enqueue(m::Ask::Undo);
            })?;
            ensure!(
                self.wait("undo removes just the drop", |s| s.cards().len() == 1
                    && s.card(page).is_some())
                    .await?
            );
        }
        Ok(())
    }
}
