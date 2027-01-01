use super::*;
use crate::check::{Frame, PixelsReady, Press};
use anyhow::{ensure, Context, Result};
use zephium_core::ports::engine::{Engine, TabPreviewTarget, TabPreviewTiming};
use zephium_core::{
    ports::engine::{NativeDispatch, NavigationPresentationId},
    product::PagePosition,
};

// Never print a prompt's text, file name or address.
pub(crate) fn prompt_name(prompt: Option<&Prompt>) -> &'static str {
    match prompt.map(|p| &p.question) {
        Some(Question::Download(_)) => "download permission",
        Some(Question::Permission(_)) => "site permission",
        Some(Question::SignIn(_)) => "sign in",
        Some(Question::KeepPassword { .. }) => "save password",
        Some(Question::Certificate { .. }) => "certificate",
        Some(Question::Unresponsive) => "unresponsive page",
        Some(Question::Panel(Panel::Dialog { .. })) => "script dialog",
        Some(Question::Panel(Panel::Files { .. })) => "file picker",
        #[cfg(windows)]
        Some(Question::Panel(Panel::Device { .. })) => "site permission",
        #[cfg(windows)]
        Some(Question::Panel(Panel::Location { .. })) => "location",
        #[cfg(windows)]
        Some(Question::Panel(Panel::Notifications { .. })) => "notifications",
        None => "none",
    }
}

pub(super) fn allow_answer(
    main: &MainThread,
    link: &Link,
    ticket: Ticket,
    answer: &Answer,
) -> bool {
    let prompt = link
        .current()
        .prompts
        .entries
        .iter()
        .find(|p| p.ticket == ticket);
    let local = |site: &str| {
        main.core.fixture().is_some()
            && std::env::var("ZEPHIUM_CHECK_PORT")
                .is_ok_and(|port| site == format!("http://127.0.0.1:{port}"))
    };
    let allowed = prompt.is_some_and(|p| match &p.question {
        Question::Panel(Panel::Dialog { .. }) => true,
        #[cfg(windows)]
        Question::Panel(Panel::Notifications { origin }) => {
            matches!(answer, Answer::AllowOnce)
                && std::env::var("ZEPHIUM_CHECK_PART").as_deref() == Ok("notices")
                && local(origin.as_str())
                && main
                    .resident(p.card)
                    .is_some_and(|page| page.url == format!("{}/workflow", origin.as_str()))
        }
        Question::KeepPassword { site, .. } => local(site.as_str()),
        // Only this one-file grant has a destination inside the quit fixture.
        Question::Download(download) => {
            matches!(answer, Answer::AllowOnce)
                && std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("quit")
                && matches!(
                    std::env::var("ZEPHIUM_QUIT_WITH").as_deref(),
                    Ok("download" | "all")
                )
                && download.filename == "journal.txt"
                && local(download.site.as_str())
                && main
                    .resident(p.card)
                    .is_some_and(|page| page.url == format!("{}/workflow", download.site.as_str()))
        }
        _ => false,
    });
    if !allowed {
        println!("FAIL unexpected native prompt - {}", prompt_name(prompt));
    }
    allowed
}

impl Surfaces {
    #[cfg(windows)]
    pub(crate) fn voice_item(&self, id: CardId) -> Option<zephium_core::ids::ItemId> {
        self.main.as_ref()?.borrow().resident(id).map(|p| p.item)
    }

    pub(crate) fn presentation_status(&self, id: CardId) -> String {
        let Some(main) = &self.main else {
            return "no host".into();
        };
        let main = main.borrow();
        let state = main
            .resident(id)
            .map(|p| p.presentation_status())
            .unwrap_or_default();
        let surface = self.surfaces.get(&id);
        #[cfg(windows)]
        let showing = surface.is_some_and(|(_, surface)| surface.showing());
        #[cfg(not(windows))]
        let showing = surface.is_some_and(|(_, surface)| surface.ready_for_input());
        format!(
            "{state} covered={} surface={} showing={} fault={:?}",
            main.covered,
            self.surfaces.contains_key(&id),
            showing,
            self.faults.get(&id),
        )
    }
}

impl Surfaces {
    pub(crate) fn native_keyboard(&self, id: CardId) -> bool {
        self.surfaces
            .get(&id)
            .is_some_and(|(_, surface)| surface.native_keyboard())
    }

    pub(crate) fn ready_for_input(&self, id: CardId) -> bool {
        self.presented(id)
            && self.surfaces.get(&id).is_some_and(|(stage, surface)| {
                self.main.as_ref().is_some_and(|main| {
                    let main = main.borrow();
                    !main.covered && main.holds(id, *stage)
                }) && surface.ready_for_input()
            })
    }

    fn check_click_target(&self, id: CardId, url: &str) -> Result<()> {
        let main = self.main.as_ref().context("missing host")?.borrow();
        let p = main.resident(id).context("missing card")?;
        ensure!(self.presented(id) && p.url == url && !main.covered);
        Ok(())
    }

    pub(crate) fn page_stage(&self, id: CardId) -> Option<zephium_core::ids::WindowId> {
        self.main.as_ref()?.borrow().resident(id).map(|p| p.stage)
    }

    pub(crate) fn anonymous(&self, id: CardId) -> bool {
        self.main
            .as_ref()
            .is_some_and(|m| m.borrow().core.anonymous(id))
    }
}

impl crate::check::Capture for Surfaces {
    fn hold_active(&mut self) {
        if let Some(main) = &self.main {
            main.borrow_mut().hold_active()
        }
    }

    fn click(&self, id: CardId, url: &str, y: f64) -> Result<()> {
        self.check_click_target(id, url)?;
        self.surfaces
            .get(&id)
            .map(|(_, s)| s)
            .context("missing surface")?
            .replay_click(100., y)
    }

    fn click_at(&self, id: CardId, x: f64, y: f64) -> Result<()> {
        ensure!(self.presented(id));
        let (_, surface) = self.surfaces.get(&id).context("missing surface")?;
        surface.replay_click(x, y)
    }

    fn press(&self, id: CardId, url: Option<&str>, y: f64) -> Result<Option<Press>> {
        if let Some(url) = url {
            self.check_click_target(id, url)?;
        }
        let (_stage, surface) = self.surfaces.get(&id).context("missing surface")?;
        let Some(press) = surface.replay_press(100., y)? else {
            return Ok(None);
        };
        #[cfg(target_os = "macos")]
        {
            let main = self.main.as_ref().context("missing host")?.borrow();
            println!(
                "SEEN press current={} covered={} placed={} shown={} presented={}",
                main.holds(id, *_stage),
                main.covered,
                self.frame.contains(&id),
                main.shown_pages().count(),
                self.presented(id)
            );
            Ok(Some(Box::new(move || {
                press.send();
                Ok(())
            })))
        }
        #[cfg(target_os = "windows")]
        {
            Ok(Some(Box::new(move || press.send())))
        }
    }

    fn press_at(&self, id: CardId, x: f64, y: f64) -> Result<Option<Press>> {
        let (_, surface) = self.surfaces.get(&id).context("missing surface")?;
        let Some(press) = surface.replay_press_at(x, y)? else {
            return Ok(None);
        };
        #[cfg(target_os = "macos")]
        {
            Ok(Some(Box::new(move || {
                press.send();
                Ok(())
            })))
        }
        #[cfg(target_os = "windows")]
        {
            Ok(Some(Box::new(move || press.send())))
        }
    }

    #[cfg(target_os = "macos")]
    fn page(&self, id: CardId) -> Result<&zephium_page_surface::Surface> {
        let (_, surface) = self.surfaces.get(&id).context("missing surface")?;
        Ok(surface)
    }

    fn product(&self) -> Result<zephium_host::product::Fixture> {
        self.main
            .as_ref()
            .context("missing host")?
            .borrow()
            .core
            .fixture()
            .context("throwaway profile required")
    }

    fn move_page(&self, id: CardId, to: PagePosition) -> Result<()> {
        let main = self.main.as_ref().context("missing host")?.borrow();
        let p = main.resident(id).context("missing card")?;
        let navigation = p.presented.context("missing navigation")?;
        let zoomed = main.engine.zoom(
            p.item,
            zephium_core::zoom::scale(to.zoom_percent),
            zephium_core::ports::engine::ZoomRequestId(navigation.into_raw()),
        );
        ensure!(zoomed == NativeDispatch::Scheduled);
        main.engine
            .restore_map_scroll(p.item, p.url.clone(), navigation, to.scroll);
        Ok(())
    }

    fn position(&self, id: CardId) -> Result<tokio::sync::oneshot::Receiver<Option<PagePosition>>> {
        let main = self.main.as_ref().context("missing host")?.borrow();
        let p = main.resident(id).context("missing card")?;
        let (send, receive) = tokio::sync::oneshot::channel();
        main.engine.read_position(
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
        let main = self.main.as_ref().context("missing host")?.borrow();
        let p = main.resident(id).context("missing card")?;
        ensure!(main.engine.end_unresponsive_page(p.item) == NativeDispatch::Scheduled);
        Ok(())
    }

    fn access(&self, id: CardId) -> Result<[tokio::sync::oneshot::Receiver<bool>; 2]> {
        let main = self.main.as_ref().context("missing host")?.borrow();
        let p = main.resident(id).context("missing card")?;
        let epoch = p.presented.context("missing navigation")?.into_raw();
        let (reader, read) = tokio::sync::oneshot::channel();
        let (workflow, chosen) = tokio::sync::oneshot::channel();
        main.engine.page_read(p.item, epoch, move |result| {
            // Whether it was let in. Once inside, the reader may still find
            // nothing to read; a filled page is turned away at the door.
            let let_in = !matches!(
                result,
                Err(zephium_page_surface::PageReadFailure::PageChanged)
            );
            let _ = reader.send(let_in);
        });
        main.engine
            .chosen_document(main.scope().profile, p.item, move |doc| {
                let _ = workflow.send(doc.is_some());
            });
        Ok([read, chosen])
    }

    fn previews(&self, except: Option<CardId>) -> Result<Vec<PixelsReady>> {
        let mut captures = vec![];
        let main = self.main.as_ref().context("missing host")?.borrow();
        for (id, p) in main.shown_pages() {
            if except == Some(id) || !p.has_come() {
                continue;
            }
            ensure!(!main.covered, "nothing of the window is seen");
            ensure!(self.presented(id), "{}", p.presentation_status());
            let nav = p.presented.context("missing navigation")?;
            let (send, receive) = tokio::sync::oneshot::channel();
            main.engine.capture_screen_page(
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

    fn still_comes(&self, except: Option<CardId>) -> Option<String> {
        let main = self.main.as_ref()?.borrow();
        let mut pages = main.shown_pages();
        let (_, p) = pages.find(|(id, p)| except != Some(*id) && !p.has_come())?;
        Some(p.presentation_status())
    }

    fn shown(&self, except: Option<CardId>) -> Vec<(CardId, Option<NavigationPresentationId>)> {
        let Some(main) = self.main.as_ref() else {
            return vec![];
        };
        let main = main.borrow();
        let pages = main.shown_pages();
        let pages = pages.filter(|(id, p)| except != Some(*id) && p.has_come());
        pages.map(|(id, p)| (id, p.presented)).collect()
    }

    fn freeze(&mut self, frames: Vec<Frame>) -> Result<()> {
        let main = self.main.as_ref().context("missing host")?.borrow();
        let there = main.shown_pages().filter(|(_, p)| p.has_come());
        ensure!(there.count() == frames.len());
        for frame in &frames {
            ensure!(
                self.presented(frame.id)
                    && main.resident(frame.id).and_then(|p| p.presented) == Some(frame.navigation)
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

impl Surfaces {
    /// How many pages there are besides this one.
    #[cfg(target_os = "macos")]
    pub(crate) fn exists_but(&self, id: CardId) -> usize {
        let main = self.main.as_ref().map(|main| main.borrow());
        main.map_or(0, |main| {
            let pages = main.shown_pages();
            pages.filter(|(page, _)| *page != id).count()
        })
    }

    pub(crate) fn retains_page(&self, id: CardId) -> bool {
        self.main.as_ref().is_some_and(|m| m.borrow().has_page(id))
    }

    pub(crate) fn policy_ready(&self) -> bool {
        self.main.as_ref().is_some_and(|m| m.borrow().core.ready())
    }

    /// A letter typed while this page is in front of its window.
    pub(crate) fn letter(&self, id: CardId, letter: char) -> Result<Box<dyn FnOnce()>> {
        let surface = self.surfaces.get(&id).map(|(_, s)| s);
        let surface = surface.context("missing surface")?;
        #[cfg(target_os = "macos")]
        {
            let letter = surface.replay_letter(letter)?;
            Ok(Box::new(move || letter.send()))
        }
        #[cfg(target_os = "windows")]
        {
            surface.replay_letter(letter)?;
            Ok(Box::new(|| ()))
        }
    }
}
