//! Everything that was downloaded, to find again. The small list at the
//! sidebar's foot shows what comes in now; this is all of it.

use std::rc::Rc;

use gpui::{div, AnyElement, Context, IntoElement, ParentElement, Pixels, Styled, Window};
use zephium_ui::parts::place::{Empty, PlaceHead, PlaceRow};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Tone};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, ActiveLook as _};

use super::act;
use super::everyday::Run;
use crate::shell::downloads::{status, DownloadIntent, Downloading, Got};
use crate::shell::Shell;

impl Shell {
    fn got(&self, cx: &Context<Self>) -> Vec<Downloading> {
        let words = self
            .places
            .line
            .as_ref()
            .map(|(line, _)| line.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        let found = |d: &&Downloading| {
            !self.everyday.cleared.contains(&d.id)
                && (d.name.to_lowercase().contains(&words) || d.site.contains(&words))
        };
        self.downloads.iter().filter(found).cloned().collect()
    }

    pub(super) fn download_rows(&self, cx: &Context<Self>) -> Vec<usize> {
        (0..self.got(cx).len()).collect()
    }

    pub(super) fn open_download(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(d) = self.got(cx).into_iter().nth(row)
            && d.got == Got::Done
        {
            self.download_intent(DownloadIntent::Show(d.id), cx);
        }
    }

    /// Off the list at once; the record goes when it can't be taken back.
    pub(super) fn clear_download(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(d) = self.got(cx).into_iter().nth(row) else {
            return;
        };
        if !matches!(d.got, Got::Done | Got::Failed(_) | Got::Stopped) {
            return;
        }
        self.clear_downloads(vec![d], cx);
    }

    fn clear_downloads(&mut self, gone: Vec<Downloading>, cx: &mut Context<Self>) {
        let words = match gone.as_slice() {
            [] => return,
            [one] => format!("“{}” is off the list. The file stays.", one.name),
            many => format!("{} are off the list. The files stay.", many.len()),
        };
        let undo: Run = Rc::new(|this: &mut Shell, _, cx| {
            this.everyday.cleared.clear();
            this.unsay(cx);
        });
        // What was cleared before this is settled first.
        self.say(Sign::Download, words, Some(("Undo", undo)), cx);
        self.everyday.cleared = gone.into_iter().map(|d| d.id).collect();
    }

    pub(super) fn settle_cleared(&mut self, cx: &mut Context<Self>) {
        for id in std::mem::take(&mut self.everyday.cleared) {
            self.download_intent(DownloadIntent::Dismiss(id), cx);
        }
    }

    pub(super) fn render_downloaded(
        &mut self,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = self.got(cx);
        let (line, words) = self.find_line("Find a download", rows.len(), window, cx);
        if self.everyday.asked.as_deref() != Some(&words) {
            self.everyday.asked = Some(words.clone());
            self.everyday.at = None;
        }
        let none = if !rows.is_empty() {
            None
        } else if words.is_empty() {
            Some(Empty::new(
                "Nothing downloaded yet",
                "What you download shows here and lies in your Downloads folder.",
            ))
        } else {
            Some(Empty::new(
                "No download like that",
                "Try fewer letters, or the site it came from.",
            ))
        };
        let over = |d: &&Downloading| matches!(d.got, Got::Done | Got::Failed(_) | Got::Stopped);
        let ended: Vec<_> = rows.iter().filter(over).cloned().collect();
        let mut title = PlaceHead::new(self.tr("Downloads"));
        if !ended.is_empty() {
            title = title.end(
                Button::new("clear-downloads", "Clear the list")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, _, cx| {
                        this.clear_downloads(ended.clone(), cx)
                    })),
            );
        }
        let head = div()
            .flex()
            .flex_col()
            .gap(space::s16())
            .child(title)
            .child(line)
            .into_any_element();
        let count = rows.len();
        self.list_place(
            super::everyday::ListPlace {
                name: "downloads-place",
                wide,
                head,
                rows: count,
                none,
            },
            move |this, n, window, cx| match rows.get(n) {
                Some(d) => this.download_line(n, d, window, cx),
                None => div().into_any_element(),
            },
            cx,
        )
    }

    fn download_line(
        &mut self,
        n: usize,
        d: &Downloading,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let here = self.everyday.at == Some(n);
        let (sign, ink) = match d.got {
            Got::Done => (Sign::File, look.ink.secondary),
            Got::Held => (Sign::Warning, look.status.wait.text),
            Got::Failed(_) => (Sign::Wrong, look.status.bad.text),
            _ => (Sign::Download, look.ink.secondary),
        };
        let press = |intent: DownloadIntent| {
            act(cx, move |this, _, cx| {
                this.download_intent(intent.clone(), cx)
            })
        };
        let tool = |key: &'static str, sign, name: &'static str, intent| {
            Button::icon((key, n), sign, name)
                .size(ButtonSize::Small)
                .on_press(press(intent))
        };
        let id = d.id.clone();
        let mut row = PlaceRow::new(("got", n), d.name.clone())
            .lead(Glyph::new(sign).size(size::icon_m()).color(ink))
            // Where it came from stands beside it already.
            .detail(match d.got {
                Got::Held => "This file can harm your computer".to_owned(),
                _ => status(d),
            })
            .home(d.site.clone())
            .cursor(here, here && window.last_input_was_keyboard())
            .on_press(act(cx, move |this, _, cx| {
                this.everyday.at = Some(n);
                this.open_download(n, cx);
                cx.notify();
            }));
        let clear = || {
            Button::icon(("got-clear", n), Sign::Close, "Take off the list")
                .size(ButtonSize::Small)
                .on_press(act(cx, move |this, _, cx| this.clear_download(n, cx)))
        };
        row = match &d.got {
            Got::Starting | Got::Coming => {
                let row = row.action(tool(
                    "got-stop",
                    Sign::Close,
                    "Stop downloading",
                    DownloadIntent::Cancel(id),
                ));
                match d.total.filter(|t| *t > 0) {
                    Some(total) => {
                        let part = (d.received as f64 / total as f64 * 100.).min(100.);
                        row.end(format!("{part:.0}%"), Tone::Plain)
                    }
                    None => row,
                }
            }
            Got::Paused => row
                .action(tool(
                    "got-on",
                    Sign::Play,
                    "Go on",
                    DownloadIntent::Resume(id.clone()),
                ))
                .action(tool(
                    "got-stop",
                    Sign::Close,
                    "Stop downloading",
                    DownloadIntent::Cancel(id),
                )),
            Got::Held => row
                .answer(
                    Button::new(("got-keep", n), "Keep")
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on_press(press(DownloadIntent::Keep(id.clone()))),
                )
                .answer(
                    Button::new(("got-delete", n), "Delete")
                        .size(ButtonSize::Small)
                        .on_press(press(DownloadIntent::Delete(id))),
                ),
            Got::Done => row
                .action(tool(
                    "got-show",
                    Sign::Folder,
                    "Show in folder",
                    DownloadIntent::Show(id),
                ))
                .action(clear()),
            Got::Failed(_) => row
                .action(tool(
                    "got-again",
                    Sign::Reload,
                    "Try again",
                    DownloadIntent::Resume(id),
                ))
                .action(clear()),
            Got::Stopped => row.quiet().action(clear()),
        };
        row.into_any_element()
    }
}
