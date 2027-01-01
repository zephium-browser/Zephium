//! A page that lived in two windows, and is then back in its history: it has
//! to be seen where it stands on the canvas. Without the front or a key.
use super::*;
use crate::shell::actions::NewWindow;
use zephium_page_surface::Hand;

const LINK: (f64, f64) = (0.14, 0.64);

impl Walk<'_> {
    pub(super) async fn across(&mut self) -> Result<()> {
        let pond = format!("{}pond", self.url);
        let page = self.at(0).enter(&pond).await?;
        self.at(0).host()?.borrow().page(page)?.awake()?;
        let shared = self.at(0).update(|s, _, _| s.workspace())?;
        let shared = shared.context("missing workspace")?;
        self.at(0)
            .update(|_, w, cx| w.dispatch_action(Box::new(NewWindow), cx))?;
        self.arrive("second window").await?;
        self.at(1)
            .update(|s, w, cx| s.enter_workspace(shared, w, cx))?;
        let same = |s: &Shell| s.workspace() == Some(shared) && s.cards().len() == 1;
        ensure!(self.at(1).wait("same workspace in both", same).await?);

        let at = self.at(0).rests_at(page, LINK).await?;
        for hand in [Hand::Press, Hand::Release] {
            self.at(0).hand_does(page, hand, at).await?;
        }
        let went = |s: &Shell| {
            s.pages.borrow().presented(page) && s.page_state(page).is_some_and(|p| p.back)
        };
        self.at(0).wait("a page goes on", went).await?;
        for (from, to) in [(0, 1), (1, 0)] {
            ensure!(self.at(to).open(page).await?);
            let left = |s: &Shell| !s.pages.borrow().exists(page);
            self.at(from).wait("page left the other", left).await?;
            self.at(to).host()?.borrow().page(page)?.awake()?;
            let there = |s: &Shell| s.pages.borrow().presented(page);
            self.at(to).wait("page is here", there).await?;
        }
        self.at(0).host()?.borrow_mut().back(page);
        let first = |s: &Shell| s.page_state(page).is_some_and(|p| p.forward);
        self.at(0).wait("back in its history", first).await?;
        self.at(0).back().await?;
        let seen = |s: &Shell| s.pages.borrow().presented(page);
        if !self.at(0).wait("it is seen on the canvas", seen).await? {
            let how = self
                .at(0)
                .update(|s, _, _| s.pages.borrow().presentation_status(page))?;
            println!("SEEN gone back, {how}");
        }
        // Nothing answers there. It is told on the card, and nothing of the
        // page is waited for.
        self.at(0)
            .update(|s, _, _| s.open_page("http://127.0.0.1:59999/".into(), Origin::Field))?;
        let halted = |s: &Shell| s.board.borrow().halted.len() == 1;
        self.at(0).wait("a page that did not come", halted).await?;
        self.at(0).back().await?;
        // And one that is asked and says nothing. Its card is what is seen.
        let never = format!("{}never", self.url);
        self.at(0)
            .update(|s, _, _| s.open_page(never, Origin::Field))?;
        let comes = |s: &Shell| s.pages.borrow().exists_but(page) == 1;
        self.at(0).wait("a page on its way", comes).await?;
        self.at(0).back().await?;
        self.at(0).update(|s, _, cx| {
            if let Some(all) = s.all_of_it() {
                let to = crate::shell::camera::fit(all, s.area(), 0.3, 1.);
                s.canvas.update(cx, |canvas, cx| canvas.glide(to, cx));
            }
        })?;
        self.at(0).pause(900).await;
        self.at(0).picture("32-across", None).await?;
        record("journey complete", true);
        println!("QUITTING");
        self.cx.update(crate::request_quit);
        Ok(())
    }
}
