//! What a person takes out of a page with the hand and lets go on the canvas:
//! a picture, a link or marked words. It lies where it was let go, and keeps
//! the way back to the page it was taken from.

use std::sync::Arc;

use gpui::{Context, Window};
use zephium_page_surface::{catch_drags, Catch, Drag, Dragged, What};

use super::{m, CardId, CardKind, Place, Shell};
use zephium_core::geometry::Rect;

/// As much as a note holds.
const WORDS: usize = 64 * 1024;
const NAME: usize = 80;
const LOST: &str = "That picture couldn’t be taken out of its page";

#[derive(Default)]
pub(super) struct Pulls {
    catch: Option<Catch>,
    /// It was asked for once, and is there or can't be.
    asked: bool,
    told: Option<Rect>,
    /// Something is held over the canvas.
    pub over: bool,
}

impl Shell {
    /// Says where in the window things may be let go: on the canvas, where
    /// nothing lies over all of it.
    pub(super) fn follow_pulls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        if !std::mem::replace(&mut self.pulls.asked, true) {
            let shell = cx.weak_entity();
            let catch = catch_drags(window, cx, move |drag, window, cx| {
                let _ = shell.update(cx, |s, cx| s.pulled(drag, window, cx));
            });
            self.pulls.catch = catch.ok();
            self.pulls.told = Some(Rect::default());
        }
        let Some(catch) = &self.pulls.catch else {
            return;
        };
        let at = self.area().view;
        let at = Rect::new(
            at.origin.x.into(),
            at.origin.y.into(),
            at.size.x.into(),
            at.size.y.into(),
        );
        let at = self.takes_pulls(cx).then_some(at);
        if at != self.pulls.told {
            catch.canvas(at.as_slice());
            self.pulls.told = at;
        }
    }

    fn takes_pulls(&self, cx: &gpui::App) -> bool {
        self.place == Place::Canvas && self.places.open.is_none() && !self.whole.read(cx).is_open()
    }

    pub(super) fn pulled(&mut self, drag: Drag, window: &mut Window, cx: &mut Context<Self>) {
        let over = matches!(drag, Drag::Over(_));
        if over != std::mem::replace(&mut self.pulls.over, over) {
            cx.notify();
        }
        if let Drag::Dropped(dragged) = drag
            && self.takes_pulls(cx)
        {
            self.lay_pulled(dragged, window, cx);
        }
    }

    fn lay_pulled(&mut self, dragged: Dragged, window: &mut Window, cx: &mut Context<Self>) {
        // The press that took hold of it was in this one.
        let from = self.board.borrow().in_use;
        let from = from.filter(|id| {
            self.card(*id)
                .is_some_and(|card| matches!(card.kind, CardKind::Page(_)))
        });
        match dragged.what {
            What::Text(words) => {
                let words = self.with_way_back(words, from);
                let bounds = self.drop_bounds(dragged.at, false, cx);
                self.enqueue(m::Ask::DropText(words, bounds, from));
            }
            What::Link { url, .. } => {
                let bounds = self.drop_bounds(dragged.at, true, cx);
                self.enqueue(m::Ask::DropText(url, bounds, from));
            }
            What::Picture { url, bytes, .. } => {
                let at = self.drop_world(dragged.at, cx);
                let at = (at.x.round() as i32, at.y.round() as i32);
                self.lay_picture(url, bytes, at, from, window, cx);
            }
        }
        self.field.close(window, cx);
        self.focus_canvas(window, cx);
        cx.notify();
    }

    /// Words say themselves where they are from, wherever they are read.
    fn with_way_back(&self, words: String, from: Option<CardId>) -> String {
        let way = from.and_then(|id| {
            let url = self.store.address(id)?.to_owned();
            let board = self.board.borrow();
            let name = board.faces.get(&id).map(|face| face.title.to_string());
            Some(link_to(&name.unwrap_or_default(), &url))
        });
        let words = words.trim_end();
        match way.filter(|way| words.len() + way.len() + 2 <= WORDS) {
            Some(way) => format!("{words}\n\n{way}"),
            None => words.to_owned(),
        }
    }

    /// The picture itself where the page gave it. Otherwise it is asked for as
    /// anybody would, without an account.
    fn lay_picture(
        &mut self,
        url: Option<String>,
        bytes: Option<Arc<[u8]>>,
        at: (i32, i32),
        from: Option<CardId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = self.store.scope().0;
        let name = url.as_deref().map_or_else(|| "Picture".into(), name_in);
        let reader = self.pages.borrow().search_pictures();
        let pages = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            let bytes = match bytes {
                Some(bytes) => Some(pages.spawn(async move { kept_as(&bytes) }).await),
                None => match (reader, url.and_then(|url| url.parse().ok())) {
                    (Some(reader), Some(url)) => {
                        let picture = zephium_search::Picture {
                            url,
                            width: None,
                            height: None,
                            shape: None,
                        };
                        let got = reader.fetch(&picture).await.ok();
                        got.map(|got| Some(got.image().bytes.to_vec()))
                    }
                    _ => None,
                },
            };
            let _ = this.update(cx, |this, cx| {
                // They went elsewhere in the meantime.
                if this.store.scope().0 != scope {
                    return;
                }
                match bytes.flatten() {
                    Some(bytes) => {
                        this.enqueue(m::Ask::Media(name, bytes, at, from));
                    }
                    None => this.notice(LOST, cx),
                }
            });
        })
        .detach();
    }
}

/// A bitmap is made small. Every other kind is kept as it came.
fn kept_as(bytes: &[u8]) -> Option<Vec<u8>> {
    if !bytes.starts_with(b"BM") {
        return Some(bytes.to_vec());
    }
    let mut out = std::io::Cursor::new(Vec::new());
    let picture = crate::media::pixels(bytes, 4096)?;
    picture.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// What the picture is called where it lay.
fn name_in(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let last = path.rsplit('/').next().unwrap_or_default();
    let name: String = last.chars().filter(|c| !c.is_control()).collect();
    match name.is_empty() || name.len() > NAME || !url.starts_with("http") {
        true => "Picture".into(),
        false => name,
    }
}

/// A link as it is written in a note.
fn link_to(name: &str, url: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| match c {
            '[' => '(',
            ']' => ')',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(200)
        .collect();
    let name = match name.trim() {
        "" => crate::media::site_name(url).unwrap_or_else(|| "The page".into()),
        name => name.to_owned(),
    };
    let url = url.replace('(', "%28").replace(')', "%29");
    format!("[{name}]({url})")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::bench::run;
    use gpui::{point, px};

    #[test]
    fn what_is_taken_out_of_a_page_keeps_the_way_back() -> anyhow::Result<()> {
        run(|b| {
            b.update(|s, _, _| {
                let at = m::Bounds {
                    x: 0,
                    y: 0,
                    width: 512,
                    height: 400,
                };
                s.enqueue(m::Ask::DropText("https://a.example/story".into(), at, None))
            })?;
            b.settle(|_| true, |s| s.cards().len() == 1)?;
            let page = b.read(|s| s.cards()[0].id);
            let drop = |what| {
                Drag::Dropped(Dragged {
                    what,
                    at: point(px(700.), px(500.)),
                })
            };
            b.update(|s, w, cx| {
                s.board.borrow_mut().in_use = Some(page);
                s.pulled(Drag::Over(point(px(1.), px(1.))), w, cx);
                assert!(s.pulls.over);
                s.pulled(drop(What::Text("Two marked words ".into())), w, cx);
                assert!(!s.pulls.over);
            })?;
            b.settle(|_| true, |s| s.cards().len() == 2)?;
            b.update(|s, w, cx| {
                let note = s.cards().iter().find(|card| card.id != page);
                let note = note.unwrap_or_else(|| panic!("no note"));
                assert!(matches!(note.kind, CardKind::Note(_)));
                assert_eq!(note.origin, m::Origin::Card(page));
                assert_eq!(note.title, "Two marked words");
                s.board.borrow_mut().in_use = Some(page);
                let link = What::Link {
                    url: "https://b.example/next".into(),
                    title: None,
                };
                s.pulled(drop(link), w, cx);
            })?;
            b.settle(|_| true, |s| s.cards().len() == 3)?;
            b.read(|s| {
                let canvas = &s.store.state.canvas;
                let next = canvas
                    .cards
                    .iter()
                    .find(|card| s.store.address(card.id) == Some("https://b.example/next"));
                let next = next.unwrap_or_else(|| panic!("no page"));
                assert_eq!(next.origin, m::Origin::Card(page));
                let asks = canvas.bindings.anonymous.contains(&next.id);
                assert!(!asks, "they mean to go there");
            });
            Ok(())
        })
    }

    #[test]
    fn a_link_in_a_note_is_whole() {
        assert_eq!(
            link_to("A [draft]\nof it", "https://a.example/x_(y)"),
            "[A (draft) of it](https://a.example/x_%28y%29)"
        );
        assert_eq!(name_in("https://a.example/i/kiln.jpg?w=2"), "kiln.jpg");
        assert_eq!(name_in("data:image/png;base64,AAAA"), "Picture");
    }
}
