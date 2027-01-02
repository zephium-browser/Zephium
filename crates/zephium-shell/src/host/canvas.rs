use super::*;
use crate::shell::board::spoken;
use crate::shell::side::NO_TITLE;
use std::rc::Rc;
use std::sync::Arc;
use zephium_host::contract::{CanvasView, Content, PAGE_WIDE};

impl Shell {
    #[cfg(all(windows, debug_assertions, feature = "check-app", feature = "measure"))]
    pub fn measured_canvas_storage(&self, cx: &gpui::App) -> [(&'static str, usize); 9] {
        let (cards, snapshots) = self.board.borrow().media.picture_bytes();
        [
            ("card_image_bytes", cards),
            ("snapshot_bytes", snapshots),
            (
                "answer_image_bytes",
                self.answer_layer.read(cx).picture_bytes(),
            ),
            ("search_image_bytes", self.search.read(cx).picture_bytes()),
            ("picture_reads", self.reads.len()),
            ("picture_captures", self.captures.len()),
            ("picture_decodes", self.decoding.len()),
            ("waiting_edits", self.waiting_edits.borrow().len()),
            (
                "workspace_previews",
                self.store.previews.values().flatten().count(),
            ),
        ]
    }

    pub(super) fn sync(
        &mut self,
        old: Option<&CanvasView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settle_rows(cx);
        let view = self.store.state.canvas.clone();
        let unlaid = view.cards.iter().filter(|c| !self.laid(c));
        let unlaid: std::collections::HashSet<CardId> = unlaid.map(|c| c.id).collect();
        if old.is_some_and(|o| {
            unlaid == self.unlaid
                && Arc::ptr_eq(&o.cards, &view.cards)
                && Arc::ptr_eq(&o.outline, &view.outline)
                && Arc::ptr_eq(&o.app_pages, &view.app_pages)
                && Arc::ptr_eq(&o.documents, &view.documents)
                && Arc::ptr_eq(&o.files, &view.files)
                && Arc::ptr_eq(&o.pins, &view.pins)
                && Arc::ptr_eq(&o.pieces, &view.pieces)
                && Arc::ptr_eq(&o.groups, &view.groups)
                && Arc::ptr_eq(&o.run_cards, &view.run_cards)
        }) {
            return;
        }
        self.prune_notices(cx);
        self.link_search(cx);
        let mut removed = Vec::new();
        let mut changed = Vec::new();
        let mut refresh = Vec::new();
        let mut changed_notes = Vec::new();
        let mut shapes = old.is_none_or(|o| {
            !Arc::ptr_eq(&o.groups, &view.groups) || o.connections != view.connections
        });
        let switched = old.is_some_and(|o| o.scope != view.scope);
        let hidden = std::mem::replace(&mut self.unlaid, unlaid);
        let mut board = self.board.borrow_mut();
        if let Some(old) = old {
            for (i, c) in old.cards.iter().enumerate() {
                if switched
                    || (view.cards.get(i).is_none_or(|next| next.id != c.id)
                        && !view.bindings.cards.contains_key(&c.id))
                {
                    removed.push(canvas_id(c.id));
                    self.reads.remove(&c.id);
                    self.captures.remove(&c.id);
                    self.decoding.remove(&c.id);
                    board.reveals.remove(&c.id);
                    board.stood.remove(&c.id);
                    board.in_use.take_if(|id| *id == c.id);
                    self.notes.remove(&c.id);
                    board.notes.remove(&c.id);
                    board.crashed.remove(&c.id);
                    board.faces.remove(&c.id);
                    board.spoken.remove(&c.id);
                    // What a workspace looked like is still shown elsewhere.
                    if !switched {
                        board.media.forget(c.id, cx);
                    }
                    if self.focus_note == Some(c.id) {
                        self.focus_note = None
                    }
                }
            }
        }
        let before = old
            .filter(|_| !switched)
            .map_or(&[][..], |v| v.cards.as_ref());
        let details = |id: &CardId| {
            old.is_some_and(|old| {
                old.pins.get(id) != view.pins.get(id)
                    || old.documents.get(id) != view.documents.get(id)
                    || old.files.get(id) != view.files.get(id)
                    || old.pieces.get(id) != view.pieces.get(id)
            })
        };
        for (previous, c) in changed_cards(before, &view.cards, details) {
            if previous.is_none_or(|p| p.bounds != c.bounds) {
                changed.push((canvas_id(c.id), c.bounds.rect()))
            }
            if previous.is_some_and(|p| p.changed == c.changed) && !details(&c.id) {
                continue;
            }
            shapes |= previous.is_none_or(|p| p.group != c.group || p.title != c.title);
            if old.is_some_and(|o| o.documents.get(&c.id) != view.documents.get(&c.id))
                || old.and_then(|v| v.pieces.get(&c.id)).map(|p| p.picture)
                    != view.pieces.get(&c.id).map(|p| p.picture)
            {
                board.media.forget(c.id, cx);
            }
            let kind = match c.kind {
                CardKind::Calendar => Kind::Calendar,
                CardKind::Page(_) => Kind::Page,
                CardKind::Note(id) => {
                    if previous.is_some() {
                        changed_notes.push(id);
                    }
                    Kind::Note
                }
                CardKind::Task(id) => Kind::Task(
                    id,
                    view.pins.get(&c.id).cloned().map(Box::new),
                    cx.weak_entity(),
                ),
                CardKind::Image(_) | CardKind::Piece(_) => Kind::Image,
                CardKind::File(_) => Kind::File {
                    size: view
                        .files
                        .get(&c.id)
                        .map(|n| human_size(*n))
                        .unwrap_or_default()
                        .into(),
                },
                CardKind::Search(_)
                | CardKind::Answer(_)
                | CardKind::Table(_)
                | CardKind::AgentSession(_)
                | CardKind::WorkflowBoard(_)
                | CardKind::Objective(_)
                | CardKind::Artifact { .. } => {
                    let kind = match c.kind {
                        CardKind::Search(_) => "search",
                        CardKind::Answer(_) => "answer",
                        CardKind::Table(_) => "table",
                        CardKind::AgentSession(_) => "coding session",
                        CardKind::WorkflowBoard(_) => "automation",
                        CardKind::Objective(_) => "work",
                        _ => "result",
                    };
                    let title = if c.title == NO_TITLE { "" } else { &c.title };
                    board.spoken.insert(c.id, spoken(title, kind));
                    continue;
                }
            };
            let url = view.addresses.get(&c.id).cloned();
            let site = url.as_deref().and_then(media::site);
            let body = board.faces.get(&c.id).and_then(|f| f.body.clone());
            // A page without a title goes by its site.
            let unnamed = c.title.trim().is_empty() || c.title == NO_TITLE;
            let title = match site.clone().filter(|_| unnamed) {
                Some(site) => board.site_words(&site),
                None => c.title.clone().into(),
            };
            board.faces.insert(
                c.id,
                Face {
                    pdf: view.documents.contains_key(&c.id)
                        || url.as_deref().is_some_and(zephium_host::documents::web_pdf),
                    title,
                    kind,
                    body,
                    url,
                    site,
                },
            );
            self.reads.remove(&c.id);
            if self.visible.contains(&c.id) || self.focus_note == Some(c.id) {
                refresh.push(c.id)
            }
        }
        drop(board);
        if !switched {
            let stood = |id: &CardId| before.iter().any(|c| c.id == *id);
            let gone = self.unlaid.difference(&hidden).filter(|id| stood(id));
            removed.extend(gone.map(|id| canvas_id(*id)));
            let back = view.cards.iter().filter(|c| hidden.contains(&c.id));
            changed.extend(back.map(|c| (canvas_id(c.id), c.bounds.rect())));
        }
        changed.retain(|(id, _)| !self.unlaid.contains(&CardId::from(*id)));
        self.refresh_calendar_cards();
        self.recent
            .retain(|id| view.bindings.cards.contains_key(id));
        if self.place.card().is_some_and(|id| view.card(id).is_none()) {
            self.place = Place::Canvas;
            self.board.borrow_mut().open = None;
            self.top.set(0., true);
        }
        let empty = view.cards.is_empty();
        self.settle_dock(empty, cx);
        if shapes || !changed.is_empty() || !removed.is_empty() {
            self.update_shapes(&changed, &removed, cx)
        } else {
            self.canvas.update(cx, |_, cx| cx.notify())
        }
        self.tell_beside(cx);
        self.open_without_way(window, cx);
        for note in changed_notes {
            self.canvas_note_changed(note, window, cx)
        }
        for id in refresh {
            self.read_card(id, window, cx)
        }
        cx.notify();
    }

    pub(super) fn ask_visible(&mut self, cx: &gpui::App) {
        if self.store.link.sealed() {
            return;
        }
        let v = &self.store.state.canvas;
        // The searches the view is at or comes near to. Run boards have no
        // ordinary placement there.
        let here = self.canvas.read(cx).camera().center;
        let off = |c: &m::Card| {
            let at = c.bounds.rect().center();
            (at.x - here.x).hypot(at.y - here.y)
        };
        let searches = v.cards.iter();
        let searches = searches.filter(|c| matches!(c.kind, CardKind::Search(_)));
        let mut searches: Vec<_> = searches.map(|c| (off(c), c.id)).collect();
        searches.sort_by(|a, b| a.0.total_cmp(&b.0));
        let maps = searches.into_iter().take(40).map(|(_, id)| id);
        let boards = v
            .run_cards
            .values()
            .filter(|c| matches!(c.kind, CardKind::WorkflowBoard(_) | CardKind::Search(_)))
            .map(|c| c.id);
        let shown = self.visible.iter().copied().filter(|id| {
            v.row(*id).is_some_and(|c| {
                matches!(
                    c.kind,
                    CardKind::File(_) | CardKind::Piece(_) | CardKind::Task(_)
                )
            })
        });
        let mut ids = maps
            .chain(boards)
            .chain(shown)
            .take(128)
            .collect::<Vec<_>>();
        ids.sort_unstable();
        ids.dedup();
        if self.details != ids {
            self.details = ids.clone();
            self.enqueue(m::Ask::Visible(ids));
        }
    }

    fn details_when_still(&mut self, cx: &mut Context<Self>) {
        let canvas = self.canvas.read(cx);
        if !canvas.manipulating() && !canvas.travelling() {
            self.details_at_rest = None;
            self.ask_visible(cx);
        } else if self.details_at_rest.is_none() {
            self.details_at_rest =
                Some(cx.observe(&self.canvas, |s, _, cx| s.details_when_still(cx)));
        }
    }

    pub(super) fn visible_cards(
        &mut self,
        _: &Entity<Canvas>,
        shown: &zephium_canvas::Visible,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = std::mem::replace(
            &mut self.visible,
            shown.0.iter().copied().map(CardId::from).collect(),
        );
        if self.visible != previous {
            self.board
                .borrow_mut()
                .media
                .trim_snapshots(&self.visible, cx);
            self.details_when_still(cx);
        }
        let previous: std::collections::HashSet<_> = previous.into_iter().collect();
        self.reads
            .retain(|id, _| self.visible.contains(id) || self.focus_note == Some(*id));
        // An editor owns its subscriptions. Keep drafts until the writer confirms them.
        let mut board = self.board.borrow_mut();
        for id in &previous {
            if !self.visible.contains(id) && self.place.card() != Some(*id) {
                board.media.out_of_view(*id, window, cx);
            }
        }
        self.notes.retain(|id, _| {
            if self.visible.contains(id)
                || self.focus_note == Some(*id)
                || self.place.card() == Some(*id)
                || self
                    .store
                    .state
                    .canvas
                    .card(*id)
                    .is_some_and(|c| self.store.unsaved(c))
            {
                return true;
            }
            board.notes.remove(id);
            if let Some(face) = board.faces.get_mut(id) {
                face.body = None;
            }
            false
        });
        drop(board);
        for id in self.visible.clone() {
            if !previous.contains(&id) {
                self.read_card(id, window, cx)
            }
        }
    }

    fn picture_side(&self, card: &m::Card, window: &Window, cx: &gpui::App) -> u32 {
        if self.place.card() == Some(card.id) {
            return 1600;
        }
        let edge = f32::from(card.bounds.width.max(card.bounds.height));
        let pixels = edge * self.canvas.read(cx).camera().zoom() * window.scale_factor();
        (pixels.ceil() as u32)
            .min(1600)
            .next_multiple_of(64)
            .max(media::PREVIEW)
    }

    /// What is pressed in a note that lies on the canvas.
    fn note_wants(&mut self, wants: &note::Wants, window: &mut Window, cx: &mut Context<Self>) {
        use crate::shell::places::books::Desk;
        match wants {
            note::Wants::Follow(target) => Desk::follow(self, target, window, cx),
            note::Wants::Tick(id, done) => Desk::tick(self, *id, *done, cx),
            note::Wants::Say(words) => self.notice(words, cx),
        }
    }

    /// The card of a note that is written in keeps up with the words.
    fn grow_note(
        &mut self,
        id: CardId,
        high: gpui::Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let zoom = self.canvas.read(cx).camera().zoom();
        let old = self.store.state.canvas.clone();
        let Some(card) = old.card(id) else { return };
        // A document is a page, and stays one.
        if card.bounds.width == zephium_core::product::DOCUMENT.0 {
            return;
        }
        // Longer than this it scrolls, and is read in the notes.
        let most = f32::from(card.bounds.width) * 1.6;
        let height = (f32::from(high) / zoom).ceil().min(most) as u16;
        if height <= card.bounds.height {
            return;
        }
        let bounds = m::Bounds {
            height,
            ..card.bounds
        };
        self.grow_card(id, bounds, window, cx);
    }

    /// The card of a table is as large as the table. One somebody placed only
    /// grows, and only where the table had room in it before.
    fn fit_table(
        &mut self,
        id: CardId,
        needs: &note::table::Needs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        const MOST: (f32, f32) = (1120., 760.);
        let old = self.store.state.canvas.clone();
        let Some(card) = old.card(id) else { return };
        let (wide, high) = (f32::from(card.bounds.width), f32::from(card.bounds.height));
        let least = f32::from(zephium_core::product::NOTE_WIDEST) + 12.;
        let size = needs.size;
        let (mut to_wide, mut to_high) = (size.width.clamp(least, MOST.0), size.height.min(MOST.1));
        if self.put_by_hand(card).is_some() {
            let was = needs.was;
            let grows = |had: fn(&gpui::Size<f32>) -> f32, now: f32, to: f32| match was {
                Some(was) if had(&was) <= now => to.max(now),
                _ => now,
            };
            to_wide = grows(|s| s.width, wide, to_wide);
            to_high = grows(|s| s.height, high, to_high);
        }
        if (to_wide, to_high) == (wide, high) {
            return;
        }
        let bounds = m::Bounds {
            width: to_wide as u16,
            height: to_high as u16,
            ..card.bounds
        };
        self.grow_card(id, bounds, window, cx);
    }

    /// It has this size from now on, wherever it stands.
    pub(crate) fn grow_card(
        &mut self,
        id: CardId,
        bounds: m::Bounds,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let old = self.store.state.canvas.clone();
        let ticket = self.enqueue(m::Ask::Grow(id, (bounds.width, bounds.height)));
        self.store.grows.insert(id, ticket);
        self.store
            .placing
            .insert((old.workspace.id, id), (ticket, bounds));
        self.store.show_placing();
        self.sync(Some(&old), window, cx);
    }

    /// A page that comes back shows what was seen of it last, until it has
    /// drawn itself.
    fn remember_page(&mut self, id: CardId, side: u32, cx: &mut Context<Self>) {
        if let Some(source) = self.store.state.canvas.documents.get(&id).cloned() {
            if !self.board.borrow().media.needs_cover(id, side) {
                return;
            }

            let limit = self.read_limit.clone();
            let expected = source.clone();
            let read = cx.background_executor().spawn(async move {
                let _permit = limit.acquire().await.ok()?;
                zephium_host::documents::cover(source, side)
                    .map(|image| media::sized(image, media::PREVIEW))
            });
            self.reads.insert(
                id,
                cx.spawn(async move |this, cx| {
                    let picture = read.await;
                    let _ = this.update(cx, |s, cx| {
                        s.reads.remove(&id);
                        if s.store.state.canvas.documents.get(&id) != Some(&expected) {
                            return;
                        }
                        let Some(picture) = picture else {
                            #[cfg(windows)]
                            s.board.borrow_mut().media.cover_failed(id);
                            return;
                        };
                        s.board.borrow_mut().media.card_ready(id, picture, side, cx);
                        s.canvas.update(cx, |_, cx| cx.notify());
                        cx.notify();
                    });
                }),
            );
            return;
        }
        if self.board.borrow().media.picture(id).is_some() {
            return;
        }
        let Some(url) = self.store.address(id).map(str::to_owned) else {
            return;
        };
        let read = self.store.link.page_picture(url.clone(), PAGE_WIDE);
        let read = cx.background_executor().spawn(async move {
            // One kept blank before those were refused shows nothing.
            read.await.and_then(media::page_sizes)
        });
        let task = cx.spawn(async move |this, cx| {
            let picture = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reads.remove(&id);
                let mut board = this.board.borrow_mut();
                let still = this.store.address(id) == Some(&*url);
                if let Some(picture) = picture
                    && still
                    && board.media.picture(id).is_none()
                {
                    board.media.set_snapshot(id, picture, &this.visible, cx);
                    // One with a question of its site over it is never kept.
                    board.media.set_clear(id, true);
                    cx.notify();
                }
            });
        });
        self.reads.insert(id, task);
    }

    pub(super) fn read_card(&mut self, id: CardId, window: &mut Window, cx: &mut Context<Self>) {
        if self.reads.contains_key(&id) {
            return;
        }
        let Some(card) = self.card(id) else { return };
        let revision = card.changed;
        let mut side = media::PREVIEW;
        let note =
            match card.kind {
                CardKind::Note(n) => Some(n),
                CardKind::Image(_) | CardKind::Piece(_) => {
                    side = self.picture_side(card, window, cx);
                    if !self.board.borrow().media.needs_picture(id, side) {
                        return;
                    }
                    None
                }
                CardKind::Page(_) => {
                    if self.local_pdf(id) {
                        // The system sizes the long side. A portrait page needs
                        // enough pixels on its short side to fill the card.
                        side = (self.picture_side(card, window, cx) * 3 / 2)
                            .min(if cfg!(windows) { 1024 } else { 1600 });
                    }
                    return self.remember_page(id, side, cx);
                }
                _ => return,
            };
        let read = self.store.link.content(id);
        enum Loaded {
            Note(Arc<str>),
            Picture(media::Snapshot),
        }
        let limit = self.read_limit.clone();
        let task = cx.background_executor().spawn(async move {
            let _permit = limit.acquire().await.ok()?;
            match read.await {
                Ok(Content::Note(text)) => Some(Loaded::Note(text)),
                Ok(Content::Media(bytes)) => media::card_image(&bytes, side).map(Loaded::Picture),
                Ok(Content::Run(_)) | Err(_) => None,
            }
        });
        self.reads.insert(
            id,
            cx.spawn_in(window, async move |this, cx| {
                let value = task.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.reads.remove(&id);
                    let now = this.card(id).map(|c| c.changed);
                    if now != Some(revision) {
                        // It was moved or written to while it was read.
                        if now.is_some() && this.visible.contains(&id) {
                            this.read_card(id, window, cx);
                        }
                        return;
                    }
                    match value {
                        Some(Loaded::Picture(picture)) => {
                            this.board
                                .borrow_mut()
                                .media
                                .card_ready(id, picture, side, cx);
                            this.project_pieces(cx);
                            // The camera may have settled while this decode held the slot.
                            if this
                                .card(id)
                                .is_some_and(|c| this.picture_side(c, window, cx) != side)
                            {
                                this.read_card(id, window, cx);
                            }
                            cx.notify()
                        }
                        Some(Loaded::Note(text)) => {
                            let Some(note) = note else { return };
                            let body = gpui::SharedString::from(text);
                            if let Some(face) = this.board.borrow_mut().faces.get_mut(&id) {
                                if face.title.is_empty() {
                                    face.title = note_title(&body).into();
                                }
                                face.body = Some((&body).into());
                            }
                            let replace = this.notes.get(&id).is_none_or(|(view, _)| {
                                !this.store.state.pending.entries.iter().any(|entry| {
                                    entry.target == zephium_host::contract::Target::Note(note)
                                }) && view.read(cx).text().to_string().trim_end() != body.trim_end()
                            });
                            let view = this.notes.get(&id).map(|(view, _)| view.clone());
                            let took = replace
                                && view.is_some_and(|view| {
                                    view.update(cx, |view, cx| view.take(&body, window, cx))
                                });
                            if replace && !took {
                                let board = Rc::downgrade(&this.board);
                                let view = cx.new(|cx| NoteView::new(body, board, cx));
                                let sub =
                                    cx.subscribe(&view, move |this, view, e: &note::Edited, cx| {
                                        this.reads.remove(&id);
                                        let blank = view.read(cx).is_empty();
                                        if this.fresh_note == Some(id) && !blank {
                                            this.fresh_note = None;
                                        }
                                        this.enqueue(m::Ask::Note {
                                            note: Some(note),
                                            text: e.0.clone(),
                                        });
                                        cx.notify();
                                    });
                                let grown = cx.subscribe_in(
                                    &view,
                                    window,
                                    move |this, _, e: &note::Grown, window, cx| {
                                        this.grow_note(id, e.0, window, cx)
                                    },
                                );
                                let wants = cx.subscribe_in(
                                    &view,
                                    window,
                                    |this, _, wants: &note::Wants, window, cx| {
                                        this.note_wants(wants, window, cx)
                                    },
                                );
                                let fits = cx.subscribe_in(
                                    &view,
                                    window,
                                    move |this, _, needs: &note::table::Needs, window, cx| {
                                        this.fit_table(id, needs, window, cx)
                                    },
                                );
                                let sub = gpui::Subscription::join(sub, fits);
                                let sub = gpui::Subscription::join(sub, grown);
                                let sub = gpui::Subscription::join(sub, wants);
                                this.board
                                    .borrow_mut()
                                    .notes
                                    .insert(id, view.clone().into());
                                this.notes.insert(id, (view, sub));
                            }
                            if this.focus_note == Some(id) {
                                this.take_note(window, cx);
                            }
                            this.canvas
                                .update(cx, |v, cx| v.refresh_view(canvas_id(id), cx));
                            cx.notify();
                        }
                        None => {
                            if this.focus_note == Some(id) {
                                this.focus_note = None;
                                this.notice("Couldn’t open this item. Try again.", cx);
                            }
                        }
                    }
                });
            }),
        );
    }
}

// Match in place on the common path. Only a removal or reorder needs a lookup.
fn changed_cards<'a>(
    previous: &'a [Arc<m::Card>],
    current: &'a [Arc<m::Card>],
    details: impl Fn(&CardId) -> bool + 'a,
) -> impl Iterator<Item = (Option<&'a m::Card>, &'a m::Card)> {
    let mut by_id = None;
    current.iter().enumerate().filter_map(move |(i, card)| {
        let old = match previous.get(i) {
            Some(c) if c.id == card.id => Some(c.as_ref()),
            None if previous.len() <= i && by_id.is_none() => None,
            _ => by_id
                .get_or_insert_with(|| {
                    previous
                        .iter()
                        .map(|c| (c.id, c.as_ref()))
                        .collect::<HashMap<_, _>>()
                })
                .get(&card.id)
                .copied(),
        };
        old.is_none_or(|p| {
            p.changed != card.changed
                || p.bounds != card.bounds
                || matches!(
                    card.kind,
                    CardKind::File(_) | CardKind::Piece(_) | CardKind::Task(_)
                ) && details(&card.id)
        })
        .then_some((old, card.as_ref()))
    })
}

#[test]
fn one_move_cost() {
    use std::time::Instant;
    use zephium_canvas_model::SpatialIndex;
    for count in [500, 5000] {
        let mut cards: Vec<_> = (0..count)
            .map(|i| {
                Arc::new(m::Card {
                    id: CardId::generate(),
                    kind: CardKind::Note(m::ResourceId::generate()),
                    title: "A sample note".into(),
                    origin: Origin::Field,
                    group: m::GroupId::generate(),
                    bounds: Bounds {
                        x: i % 100 * 400,
                        y: i / 100 * 300,
                        width: 320,
                        height: 240,
                    },
                    placed_by: m::PlacedBy::System,
                    open: false,
                    changed: 1,
                })
            })
            .collect();
        let rebuild = |cards: &[Arc<m::Card>]| {
            let mut index = SpatialIndex::default();
            for c in cards {
                index.set(canvas_id(c.id), c.bounds.rect());
            }
            index
        };
        let mut index = rebuild(&cards);
        let mut before = Vec::new();
        let mut after = Vec::new();
        for x in 1..=21 {
            let previous = cards.clone();
            let c = Arc::make_mut(&mut cards[0]);
            c.bounds.x = x;
            c.changed += 1;
            let start = Instant::now();
            for (old, c) in changed_cards(&previous, &cards, |_| false) {
                if old.is_none_or(|o| o.bounds != c.bounds) {
                    index.set(canvas_id(c.id), c.bounds.rect());
                }
            }
            drop(previous);
            after.push(start.elapsed());
            let start = Instant::now();
            let full = rebuild(&cards);
            std::hint::black_box(&full);
            drop(full);
            before.push(start.elapsed());
            assert_eq!(
                index.rect(canvas_id(cards[0].id)),
                Some(cards[0].bounds.rect())
            );
        }
        before.sort();
        after.sort();
        eprintln!(
            "{count} cards, median index rebuild {:?}, incremental {:?}",
            before[10], after[10]
        );
    }
}
