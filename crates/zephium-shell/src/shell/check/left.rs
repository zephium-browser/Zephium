//! How a canvas is found again after the app was closed. Where something in
//! the view could be read, or a page lay in front, it is as it was left. Where
//! nothing could be read, the last thing they used is whole.
use super::*;
use crate::shell::camera;
use zephium_canvas::model::Camera;

type View = [i64; 3];

/// Most of it, cut at the right and below.
const READ: Point = Point { x: 0.8, y: 0.8 };
/// Its name, and nothing of what it says.
const GLIMPSE: Point = Point { x: 0.9, y: 0.1 };

impl<H: Capture> Check<'_, H> {
    /// With a page in front the canvas itself is at the page, and the view
    /// one comes back to is the one that is kept.
    fn view(&mut self) -> Result<View> {
        self.update(|s, _, cx| {
            let (_, _, kept, front) = s.window_state();
            let now = s.canvas.read(cx).camera();
            match front {
                Some(_) => [kept.x.into(), kept.y.into(), kept.zoom_milli.into()],
                None => [now.center.x, now.center.y, now.zoom() * 1000.].map(|v| v.round() as i64),
            }
        })
    }

    /// So much of the page is in sight, at the lower right of the view. It is
    /// written down for the next start.
    async fn leaves(&mut self, page: CardId, seen: Point) -> Result<()> {
        self.update(|s, _, cx| {
            let at = s.rows.laid.things.get(&canvas_id(page)).copied();
            let at = at.unwrap_or_default();
            let (area, zoom) = (s.area(), 1.);
            let corner = at.origin + Point::new(at.size.x * seen.x, at.size.y * seen.y);
            let to = corner - (area.free.end() - area.view.center()).scaled(1. / zoom);
            let to = Camera::new(Point::new(to.x.round(), to.y.round()), zoom);
            s.canvas.update(cx, |c, cx| {
                c.set_camera(to, cx);
                // A hand did it, so nothing else moves it from here.
                c.touch();
            });
        })?;
        self.pause(900).await;
        self.picture("left", None).await?;
        let now = self.view()?;
        std::fs::write(self.noted(), serde_json::to_vec(&now)?)?;
        Ok(())
    }

    fn noted(&self) -> PathBuf {
        self.out.with_file_name("left.json")
    }

    pub(super) async fn left_as_it_was(&mut self) -> Result<()> {
        self.host()?.borrow_mut().hold_active();
        let stage = std::env::var("ZEPHIUM_CHECK_AGAIN").unwrap_or_default();
        if stage == "first" {
            let page = self.enter(&format!("{}pond", self.url)).await?;
            self.back().await?;
            return self.leaves(page, READ).await;
        }
        self.pause(3000).await;
        let was: View = serde_json::from_slice(&std::fs::read(self.noted())?)?;
        let page = self.update(|s, _, _| s.cards().first().map(|card| card.id))?;
        let page = page.context("missing page")?;
        let now = self.view()?;
        println!("SEEN {stage} left at {was:?}, found at {now:?}");
        match &*stage {
            "read" => {
                record("what could be read is as it was left", now == was);
                self.picture("found", None).await?;
                self.leaves(page, GLIMPSE).await?;
                let open = self.open(page).await?;
                ensure!(record("the page is in front", open));
                self.pause(900).await;
            }
            "behind" => {
                let front = self.update(|s, _, _| s.open_page_id() == Some(page))?;
                record("the page is in front again", front);
                record("nothing moved behind the page", now == was);
                self.back().await?;
                self.pause(900).await;
                self.picture("found", None).await?;
                self.leaves(page, GLIMPSE).await?;
            }
            _ => {
                let whole = self.update(|s, _, cx| {
                    let at = s.rows.laid.things.get(&canvas_id(page)).copied();
                    let now = s.canvas.read(cx).camera();
                    at.is_some_and(|at| camera::shows(now, at, s.area()))
                })?;
                record("where nothing could be read a thing is whole", whole);
                self.picture("found", None).await?;
            }
        }
        Ok(())
    }
}
