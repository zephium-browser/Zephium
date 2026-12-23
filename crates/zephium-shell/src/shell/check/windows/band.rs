//! Probe each control in the actual Windows frame.
use super::*;
use crate::shell::captions::band::Band;

impl<H: Capture> Check<'_, H> {
    pub(super) async fn check_band(&mut self, state: &str) -> Result<()> {
        self.next_frame().await?;
        let band = self.cx.update(|w, _| Band::read(w))?;
        let handle = self.cx.window_handle();
        let hits = band.check(|at| system::caption_hit(handle, at, self.cx));
        observed(&format!("band {state}"), hits.is_ok(), &hits);
        hits
    }
}

impl Walk<'_> {
    pub(super) async fn band(&mut self) -> Result<()> {
        let url = format!("{}services", self.url);
        let mut main = self.at(0);
        for (shown, state) in [(true, "sidebar shown"), (false, "sidebar hidden")] {
            if main.update(|s, _, _| s.keeps_card())? != shown {
                main.update(|s, w, cx| s.command(Command::Sidebar, w, cx))?;
            }
            ensure!(
                main.wait("sidebar settled", |s| {
                    s.keeps_card() == shown && !s.tools.kept.moving() && !s.tools.out.moving()
                })
                .await?
            );
            main.check_band(state).await?;
        }
        let page = main.enter(&url).await?;
        main.check_band("page").await?;
        main.cx.update(|w, _| w.zoom_window())?;
        let start = Instant::now();
        while !main.cx.update(|w, _| w.is_maximized())? {
            ensure!(
                start.elapsed() < Duration::from_secs(4),
                "maximize timed out"
            );
            main.pause(35).await;
        }
        main.check_band("maximized").await?;
        main.update(Shell::toggle_talk)?;
        ensure!(
            main.wait("agent beside page", |s| {
                s.open_page_id() == Some(page) && s.aside_part() == 1. && !s.tools.aside.moving()
            })
            .await?
        );
        main.check_band("page beside agent").await?;
        main.key(key!("shift-n"))?;
        let private = self.arrive("private window").await?;
        self.front(private).await?;
        let mut window = self.at(private);
        ensure!(window.update(|s, _, _| s.store.link.private)?);
        window.check_band("private").await
    }
}
