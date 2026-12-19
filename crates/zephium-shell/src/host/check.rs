use super::*;
use anyhow::{ensure, Context, Result};
use zephium_core::{ports::engine::NativeDispatch, product::PagePosition};
use zephium_shell::check::{Frame, PixelsReady};

impl zephium_shell::check::Capture for Host {
    fn hold_active(&mut self) {
        Host::hold_active(self)
    }

    fn click(&self, id: CardId, url: &str, y: f64) -> Result<()> {
        let p = self.pages.get(&id).context("missing card")?;
        ensure!(self.presented(id) && p.url == url && !self.covered);
        p.surface
            .as_ref()
            .context("missing surface")?
            .replay_click(100., y)
    }

    fn product(&self) -> zephium_host::product::ProductService {
        self.core.product()
    }

    fn move_page(&self, id: CardId, to: PagePosition) -> Result<()> {
        let p = self.pages.get(&id).context("missing card")?;
        let navigation = p.presented.context("missing navigation")?;
        let zoomed = self.engine.zoom(
            p.item,
            zephium_core::zoom::scale(to.zoom_percent),
            zephium_core::ports::engine::ZoomRequestId(navigation.into_raw()),
        );
        ensure!(zoomed == NativeDispatch::Scheduled);
        self.engine
            .restore_map_scroll(p.item, p.url.clone(), navigation, to.scroll);
        Ok(())
    }

    fn position(&self, id: CardId) -> Result<tokio::sync::oneshot::Receiver<Option<PagePosition>>> {
        let p = self.pages.get(&id).context("missing card")?;
        let (send, receive) = tokio::sync::oneshot::channel();
        self.engine.read_position(
            TabPreviewTarget {
                scroll_y: 0,
                window: p.stage,
                id: p.item,
                url: p.url.clone(),
                navigation: p.presented,
                timing: TabPreviewTiming::Background,
            },
            Box::new(move |at| {
                let _ = send.send(at);
            }),
        );
        Ok(receive)
    }

    fn end_page(&self, id: CardId) -> Result<()> {
        let p = self.pages.get(&id).context("missing card")?;
        ensure!(self.engine.end_unresponsive_page(p.item) == NativeDispatch::Scheduled);
        Ok(())
    }

    fn previews(&self, except: Option<CardId>) -> Result<Vec<PixelsReady>> {
        let mut captures = vec![];
        for (&id, p) in self.pages.iter().filter(|(_, p)| p.shown) {
            if except == Some(id) {
                continue;
            }
            ensure!(self.presented(id) && !self.covered);
            let nav = p.presented.context("missing navigation")?;
            let (send, receive) = tokio::sync::oneshot::channel();
            self.engine.capture_tab_preview(
                TabPreviewTarget {
                    scroll_y: 0,
                    window: p.stage,
                    id: p.item,
                    url: p.url.clone(),
                    navigation: Some(nav),
                    timing: TabPreviewTiming::BeforeLayout,
                },
                Box::new(move |bytes| {
                    let _ = send.send(bytes);
                }),
            );
            captures.push(PixelsReady {
                id,
                navigation: nav,
                receive,
            });
        }
        Ok(captures)
    }

    fn freeze(&mut self, frames: Vec<Frame>) -> Result<()> {
        ensure!(self.pages.values().filter(|p| p.shown).count() == frames.len());
        for frame in &frames {
            ensure!(
                self.presented(frame.id)
                    && self.pages[&frame.id].presented == Some(frame.navigation)
            );
        }
        self.frozen = Some(frames);
        Ok(())
    }

    fn thaw(&mut self, cx: &mut App) -> bool {
        let mut complete = true;
        for frame in self.frozen.take().unwrap_or_default() {
            complete &= frame.painted.get();
            cx.drop_image(frame.pixels, None);
        }
        complete
    }
}
