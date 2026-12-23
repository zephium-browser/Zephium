//! Scenes that exist to be looked at: the states a person meets that the
//! journey does not pass through on its own.
use super::*;
use gpui::{point, px, size};
use menu::Subject;
use places::{TaskRow, TaskState, TasksView};

fn task(id: u128, title: &str, state: TaskState, detail: &str, ws: Option<WorkspaceId>) -> TaskRow {
    TaskRow {
        detail: detail.to_owned().into(),
        workspace: ws.map(|w| (w, "Coastal walks".into())),
        run: true,
        agent: true,
        ..TaskRow::new(id.into(), title.to_owned(), state)
    }
}

const NOTES: [&str; 40] = [
    "Frame timing on GPUI",
    "Metal command buffers",
    "Why text shaping is cached",
    "Scene graph versus immediate mode",
    "Damage regions",
    "Retina scale factors",
    "Glyph atlas sizes",
    "Questions for the interview",
    "Intro: what makes an interface feel fast",
    "Shot list",
    "B-roll: scrolling a long list at 120 Hz",
    "Thumbnail ideas",
    "Title options",
    "A very long note title that keeps going to see how the card and the outline cut it",
    "Music",
    "Script, first draft",
    "Script, second pass",
    "Outro",
    "Sponsors",
    "Chapters",
    "Zed's renderer",
    "Blade and wgpu",
    "Vello",
    "Skia in Chrome",
    "Core Animation",
    "Direct Composition on Windows",
    "Measurements to take",
    "Memory at rest",
    "Battery while scrolling",
    "Frame drops on open",
    "Cold start",
    "Warm start",
    "Comments to answer",
    "Ideas from viewers",
    "Follow-up video",
    "Things to cut",
    "Recording setup",
    "Microphone settings",
    "Lighting",
    "Upload checklist",
];

impl<H: Capture> Check<'_, H> {
    /// An empty Today with things waiting for the person.
    pub(super) async fn needs_you(&mut self) -> Result<()> {
        self.update(|s, _, cx| {
            s.set_tasks(
                TasksView {
                    tasks: vec![
                        task(
                            9001,
                            "Book the Lisbon flat",
                            TaskState::Waiting,
                            "Send the booking request to Ana?",
                            None,
                        ),
                        task(
                            9002,
                            "Compare espresso machines",
                            TaskState::Failed,
                            "The shop asked to sign in again",
                            None,
                        ),
                        task(
                            9003,
                            "Summarise the GPUI talk",
                            TaskState::Running,
                            "Reading 3 pages",
                            None,
                        ),
                    ],
                    outside: vec![],
                },
                cx,
            )
        })?;
        self.picture("01-today-needs-you", None).await?;
        self.update(|s, _, cx| s.set_tasks(TasksView::default(), cx))
    }

    pub(super) async fn look(&mut self) -> Result<()> {
        // The field opened over the canvas, with words that can go either way.
        self.update(|s, w, cx| {
            s.escape(w, cx);
            s.new_field(w, cx);
            s.type_in_field("Weekend in Lisbon in March", w, cx);
        })?;
        self.picture("22-field-open", None).await?;
        self.update(|s, w, cx| {
            s.field.close(w, cx);
            s.focus_canvas(w, cx);
        })?;

        // A menu on the canvas.
        self.update(|s, w, cx| s.open_menu(Subject::Canvas, point(px(760.), px(360.)), w, cx))?;
        self.picture("30-menu", None).await?;
        self.update(|s, w, cx| {
            if let Some(menu) = &s.menu {
                menu.flyout.update(cx, |flyout, cx| {
                    flyout.close(w, cx);
                    cx.notify();
                });
            }
        })?;

        // An empty workspace, walked with the keyboard alone.
        let previous = self.update(|s, _, _| s.workspace())?;
        self.update(Shell::create_workspace)?;
        ensure!(
            self.wait("keyboard workspace", |s| s.workspace() != previous
                && s.cards().is_empty())
                .await?
        );
        self.update(|s, w, cx| {
            s.escape(w, cx);
            s.focus_canvas(w, cx);
        })?;
        self.pause(150).await;
        let mut way = vec![];
        for press in [None, Some("down"), Some("down")] {
            if let Some(key) = press {
                self.key(key)?;
            }
            way.push(self.update(|s, w, cx| {
                let there = s.canvas.read(cx).focus_handle(cx);
                (s.field.tile, there.contains_focused(w, cx))
            })?);
        }
        let walked = way.last().is_some_and(|(tile, ..)| *tile == Some(1));
        if !record("keyboard walk", walked) {
            println!("SEEN offer, canvas has the keyboard: {way:?}");
        }
        self.picture("29-keyboard", None).await?;
        self.key("up")?;
        self.key("up")?;

        // Forty cards in five groups, under a long name.
        let long =
            "Research for the GPUI video: rendering, memory and the feel of a fast interface";
        self.update(|s, w, cx| {
            s.field.close(w, cx);
            s.submit(Intent::RenameWorkspace(long.into()), w, cx);
            for text in NOTES {
                s.new_note(text.into());
            }
        })?;
        ensure!(self.wait("forty cards", |s| s.cards().len() >= 40).await?);
        self.update(|s, w, cx| {
            if s.place != Place::Canvas {
                s.go_back(w, cx);
            }
        })?;
        self.wait("back on the canvas", |s| s.place == Place::Canvas)
            .await?;
        // Laid out as a person would: a band per subject, a few loose notes.
        self.update(|s, w, cx| {
            let cards: Vec<_> = s.cards().iter().map(|c| (c.id, c.bounds)).collect();

            let bands = [0..9, 9..20, 20..26, 26..32, 32..40];
            let mut places = Vec::new();
            let mut y = 0;
            for band in bands.clone() {
                let mut tallest = 0;
                for (n, (id, b)) in cards[band].iter().enumerate() {
                    let col = (n % 6) as i32;
                    let row = (n / 6) as i32;
                    let at = m::Bounds {
                        x: col * (i32::from(b.width) + 32),
                        y: y + row * (i32::from(b.height) + 32),
                        ..*b
                    };
                    tallest = tallest.max(at.y + i32::from(b.height));
                    places.push((canvas_id(*id), at.rect()));
                }
                y = tallest + 120;
            }
            s.canvas
                .update(cx, |_, cx| cx.emit(CanvasIntent::Place(places)));
            let ids: Vec<_> = cards.iter().map(|(id, _)| *id).collect();
            for band in &bands[..4] {
                s.group(ids[band.clone()].to_vec());
            }
            s.focus_canvas(w, cx);
        })?;
        self.wait("five groups", |s| {
            let c = &s.store.state.canvas;
            c.canvas_groups()
                .iter()
                .filter(|(_, cards)| cards.len() > 1)
                .count()
                >= 4
        })
        .await?;
        self.update(|s, _, cx| s.show_all(cx))?;
        self.pause(700).await;
        self.picture("26-forty-far", None).await?;
        self.update(|s, _, cx| s.zoom_by(2.2, cx))?;
        self.pause(700).await;
        self.picture("26-forty-near", None).await?;

        #[cfg(feature = "measure")]
        if without_camera() && std::env::var("ZEPHIUM_CHECK_MEMORY").as_deref() == Ok("1") {
            self.measure_cards().await?;
        }

        // A narrow window.
        self.update(|_, w, _| w.resize(size(px(760.), px(560.))))?;
        self.pause(500).await;
        self.update(|s, _, cx| s.show_all(cx))?;
        self.picture("27-narrow", None).await?;
        self.update(|_, w, _| w.resize(size(px(1280.), px(820.))))?;
        self.pause(400).await;

        // More than one space, with the switcher open.
        let (first, count) = self.update(|s, _, _| {
            (
                s.store.state.places.space,
                s.store.state.places.spaces.len(),
            )
        })?;
        self.update(Shell::create_space)?;
        ensure!(self.wait("second space", |s| {
            let places = &s.store.state.places;
            places.spaces.len() == count + 1
                && places.space != first
                && matches!(&s.side.renaming, Some((side::Renaming::Space(id), ..)) if *id == places.space)
        }).await?);
        let created = self.update(|s, w, cx| {
            if let Some((_, input, _)) = &s.side.renaming {
                input.update(cx, |input, cx| {
                    input.replace_all("Making videos".to_owned(), w, cx)
                });
            }
            s.commit_rename(cx);
            s.store.state.places.space
        })?;
        ensure!(
            self.wait("space named", |s| {
                s.store
                    .state
                    .places
                    .spaces
                    .iter()
                    .any(|x| x.id == created && x.name == "Making videos")
            })
            .await?
        );
        self.click(point(px(40.), px(119.))).await?;
        self.picture("24-spaces", None).await?;
        self.update(|s, w, cx| {
            s.select_space(first, w, cx);
        })?;
        self.wait("first space", |s| s.store.state.places.space == first)
            .await?;
        Ok(())
    }
}

#[cfg(feature = "measure")]
impl<H: Capture> Check<'_, H> {
    fn measure_window(&mut self, label: &str) -> Result<()> {
        self.update(|s, w, cx| {
            memory::sample(label, cx.windows().len());
            let (images, glyphs) = w.atlas_texture_bytes();
            let (cards, snapshots) = s.board.borrow().media.picture_bytes();
            let answers = s.answer_layer.read(cx).picture_bytes();
            let map = s.search.read(cx).picture_bytes();
            println!("MEASURE end {label} {images} {glyphs} {cards} {snapshots} {answers} {map}");
        })
    }

    async fn measure_cards(&mut self) -> Result<()> {
        ensure!(self.update(|s, _, _| s.cards().len())? == 40);
        for label in ["forty", "hundred"] {
            if label == "hundred" {
                self.update(|s, _, _| {
                    for i in 40..100 {
                        s.new_note(format!("{} ({i})", NOTES[i % NOTES.len()]));
                    }
                })?;
                ensure!(
                    self.within_seconds("hundred cards", 30, |s| s.cards().len() == 100)
                        .await?
                );
                self.update(|s, w, cx| {
                    if s.place != Place::Canvas {
                        s.go_back(w, cx);
                    }
                })?;
                ensure!(
                    self.wait("hundred on canvas", |s| s.place == Place::Canvas)
                        .await?
                );
                self.update(|s, _, cx| s.show_all(cx))?;
                self.pause(1000).await;
            }
            self.measure_window(label)?;
            let frames = crate::shell::measure::motion(&self.shell, false, self.cx).await?;
            println!("MEASURE pan {label} {frames}");
        }
        self.update(|s, w, cx| s.remove(s.cards().iter().map(|c| c.id).collect(), w, cx))?;
        ensure!(
            self.within_seconds("cards closed", 30, |s| s.cards().is_empty())
                .await?
        );
        self.pause(1500).await;
        self.measure_window("closed")?;
        self.pause(600_000).await;
        self.measure_window("idle")?;
        Ok(())
    }
}
