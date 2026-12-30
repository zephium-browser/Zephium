//! Everything that was downloaded, as the files themselves. The small list at
//! the sidebar's foot shows what comes in now; this is all of it.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, Context, IntoElement, ParentElement, Pixels, Styled, StyledImage as _,
    Window,
};
use zephium_core::downloads::DownloadCall;
use zephium_host::contract::Ask;
use zephium_ui::material::{edge_layer, Reach, Relief};
use zephium_ui::parts::place::{self, column, Empty, PlaceRow};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Tone};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, ActiveLook as _};

use super::act;
use super::everyday::Run;
use super::library::{Looked, Seen};
use super::words::{clock, say_past};
use crate::shell::downloads::{size as amount, status, DownloadIntent, Downloading, Got};
use crate::shell::Shell;

fn over(d: &Downloading) -> bool {
    matches!(
        d.got,
        Got::Done | Got::Failed(_) | Got::Stopped | Got::PausedRestart | Got::NeedsLink
    )
}

impl Shell {
    fn got(&self, cx: &Context<Self>) -> Vec<usize> {
        let line = self
            .places
            .hands
            .middle
            .line
            .as_ref()
            .filter(|_| !self.everyday.address);
        let line = line.map(|(line, _)| line.read(cx).value().trim().to_owned());
        self.got_of(&self.looked_for(&line.unwrap_or_default()))
    }

    fn got_of(&self, looked: &Looked) -> Vec<usize> {
        let span = looked.span();
        let found = |d: &Downloading| {
            !self.everyday.cleared.contains(&d.id)
                && looked.in_words(&[&d.name, &d.site])
                && looked.of_site(&d.site)
                && span.is_none_or(|(start, end)| (start..end).contains(&d.at))
        };
        self.downloads
            .iter()
            .enumerate()
            .filter_map(|(i, d)| found(d).then_some(i))
            .collect()
    }

    pub(super) fn download_rows(&self, cx: &Context<Self>) -> Vec<usize> {
        (0..self.got(cx).len()).collect()
    }

    pub(super) fn open_download(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(d) = self.got(cx).get(row).and_then(|&i| self.downloads.get(i))
            && d.got == Got::Done
        {
            self.download_intent(DownloadIntent::Open(d.id.clone()), cx);
        }
    }

    /// Off the list at once; the record goes when it can't be taken back.
    pub(super) fn clear_download(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(d) = self.got(cx).get(row).and_then(|&i| self.downloads.get(i)) else {
            return;
        };
        if !over(d) {
            return;
        }
        self.clear_downloads(vec![d.clone()], cx);
    }

    fn clear_downloads(&mut self, mut gone: Vec<Downloading>, cx: &mut Context<Self>) {
        // A released pause may own a request address. Don't retain it for Undo.
        gone.retain(|d| {
            if d.got.paused() {
                self.download_intent(DownloadIntent::Dismiss(d.id.clone()), cx);
                false
            } else {
                true
            }
        });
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
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = self.got(cx).len();
        let (line, words) = self.find_line(count, window, cx);
        let looked = self.looked_for(&words);
        let rows = self.got_of(&looked);
        if self.everyday.asked.as_deref() != Some(&words) {
            self.everyday.asked = Some(words.clone());
            self.everyday.at = None;
        }
        let owner = &self.store.state.downloads.value;
        let more = owner.next.is_some();
        let cleanup = owner.cleanup.as_ref();
        let cleanup = cleanup.and_then(|v| v.error.map(|err| (v.running, err)));
        let refused = owner.rows.iter().any(|r| {
            use zephium_core::downloads::DownloadError::{Destination, Permission};
            matches!(r.error, Some(Permission | Destination))
        });
        let failed = self.everyday.library.failed;
        // What is looked for may be among those that were not read yet.
        if more && rows.len() < 30 {
            self.older_downloads(cx);
        }
        let none = if !rows.is_empty() || more && !failed {
            None
        } else if failed {
            Some(
                Empty::new(
                    "Couldn’t read your downloads",
                    "Your files are where you saved them.",
                )
                .action(Button::new("read-again", "Try again").on_press(act(
                    cx,
                    |s, _, cx| {
                        s.everyday.library.failed = false;
                        cx.notify();
                    },
                ))),
            )
        } else if looked.is_empty() {
            Some(Empty::new(
                "Nothing downloaded yet",
                "What you download shows here and lies in your Downloads folder.",
            ))
        } else {
            let how = "Try fewer letters, or the site it came from.";
            let none = Empty::new("No download like that", how);
            Some(if self.store.link.private {
                none
            } else {
                none.action(self.elsewhere(cx))
            })
        };
        let mut tools = Vec::new();
        if rows.iter().any(|&i| over(&self.downloads[i])) {
            tools.push(
                Button::new("clear-downloads", "Clear")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, _, cx| {
                        let shown = this.got(cx);
                        let ended = shown.into_iter().map(|i| &this.downloads[i]);
                        let ended = ended.filter(|d| over(d)).cloned().collect();
                        this.clear_downloads(ended, cx)
                    }))
                    .into_any_element(),
            );
        }
        let mut chips = self.library_chips(&words, &looked, cx);
        let sites = rows
            .iter()
            .take(40)
            .map(|&i| self.downloads[i].site.clone());
        let sites: Vec<_> = sites.map(|site| format!("https://{site}/")).collect();
        chips.extend(self.site_offer(&looked, sites.iter().map(String::as_str), cx));
        if let Some((running, error)) = cleanup {
            let why = zephium_host::downloads::message(error);
            let name = if running {
                "Cleaning up…"
            } else {
                "Clean up again"
            };
            chips.push(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .px(space::s8())
                    .child(
                        div()
                            .flex_1()
                            .child(format!("A part of a file is left. {why}")),
                    )
                    .child(
                        Button::new("retry-cleanup", name)
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |s, _, cx| {
                                if !running {
                                    s.browse(Ask::Download(DownloadCall::RetryCleanup), cx)
                                }
                            })),
                    )
                    .into_any_element(),
            );
        }
        if refused {
            chips.push(
                Button::new("folder", "Choose another download folder")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, |s, _, cx| {
                        s.browse(Ask::Download(DownloadCall::ChooseDirectory), cx)
                    }))
                    .into_any_element(),
            );
        }
        let head = self.library_head(None, tools, line, chips, cx);
        let found = rows.len();
        let below = failed || !more && !looked.is_empty() && found > 0 && !self.store.link.private;
        self.list_place(
            super::everyday::ListPlace {
                name: "downloads-place",
                wide: column(width),
                head,
                rows: found + usize::from(below),
                none,
            },
            move |this, n, window, cx| {
                if n + 12 >= found {
                    this.older_downloads(cx)
                }
                let row = match rows.get(n).and_then(|&i| this.downloads.get(i)).cloned() {
                    Some(d) => this.download_line(n, &d, window, cx),
                    None if this.everyday.library.failed => this.not_read(
                        "Couldn’t read the earlier ones",
                        |s, cx| s.older_downloads(cx),
                        cx,
                    ),
                    None => this.elsewhere(cx),
                };
                div().h(place::tall_row()).child(row).into_any_element()
            },
            cx,
        )
    }

    fn older_downloads(&mut self, cx: &mut Context<Self>) {
        let Some(cursor) = self.store.state.downloads.value.next.clone() else {
            return;
        };
        if self.everyday.library.failed || self.everyday.more {
            return;
        }
        self.everyday.more = true;
        self.browse_then(
            Ask::Download(DownloadCall::List {
                before: Some(cursor),
                limit: 100,
            }),
            |s, done, _| {
                s.everyday.more = false;
                s.everyday.library.failed = done.is_err();
            },
            cx,
        )
    }

    /// The file as the system shows it, or what became of it.
    fn download_face(&mut self, d: &Downloading, cx: &mut Context<Self>) -> (AnyElement, bool) {
        let look = cx.look();
        let seen = if d.got == Got::Done {
            self.file_face(&d.id, cx)
        } else {
            Seen::None
        };
        let side = size::control_l();
        let slot = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(side);
        let gone = matches!(seen, Seen::Gone);
        let face = match seen {
            Seen::Picture(picture) => slot
                .child(
                    img(picture)
                        .size_full()
                        .object_fit(gpui::ObjectFit::Cover)
                        .rounded(radius::row()),
                )
                .child(edge_layer(
                    radius::row(),
                    look.edge(Relief::Level, Reach::Control),
                )),
            Seen::Icon(icon) => slot.child(img(icon).size_full()),
            _ => {
                let (sign, ink) = match d.got {
                    Got::Done if gone => (Sign::File, look.ink.faint),
                    Got::Done | Got::Stopped => (Sign::File, look.ink.secondary),
                    Got::Held => (Sign::Warning, look.status.wait.text),
                    Got::Failed(_) => (Sign::Wrong, look.status.bad.text),
                    _ => (Sign::Download, look.ink.secondary),
                };
                slot.rounded(radius::row())
                    .bg(look.fill.quiet)
                    .child(Glyph::new(sign).size(size::icon_m()).color(ink))
            }
        };
        (face.into_any_element(), gone)
    }

    fn download_line(
        &mut self,
        n: usize,
        d: &Downloading,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (face, gone) = self.download_face(d, cx);
        let here = self.everyday.at == Some(n);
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
        let today = self.today();
        let when = crate::pages::workflows::Clock::local_at(d.at);
        let when = when.map(|(date, minute)| match date == today {
            true => clock(minute),
            false => say_past(date, date, today),
        });
        let mut said = match d.got {
            Got::Done if gone => vec!["Moved or deleted".to_owned()],
            Got::Done => d.total.map(amount).into_iter().collect(),
            Got::Held => vec!["This file can harm your computer".to_owned()],
            _ => vec![status(d)],
        };
        if d.got == Got::Done && d.insecure && !gone {
            said.push("came unencrypted".into());
        }
        if matches!(d.got, Got::Done | Got::Stopped | Got::Held) {
            said.push(d.site.to_string());
        }
        let id = d.id.clone();
        let mut row = PlaceRow::new(("got", n), d.name.clone())
            .face(face)
            .cursor(here, here && window.last_input_was_keyboard())
            .on_press(act(cx, move |this, _, cx| {
                this.everyday.at = Some(n);
                this.open_download(n, cx);
                cx.notify();
            }));
        if let Some(when) = when.filter(|_| over(d)) {
            row = row.end(when, Tone::Plain);
        }
        row = row.under(said.join(" · "));
        let clear = || {
            Button::icon(("got-clear", n), Sign::Close, "Take off the list")
                .size(ButtonSize::Small)
                .on_press(act(cx, move |this, _, cx| this.clear_download(n, cx)))
        };
        row = match &d.got {
            Got::Stopping | Got::Finishing => row,
            Got::Starting | Got::Coming => {
                let row = row
                    .when(d.got == Got::Coming, |row| {
                        row.action(tool(
                            "got-pause",
                            Sign::Pause,
                            "Pause",
                            DownloadIntent::Pause(id.clone()),
                        ))
                    })
                    .action(tool(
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
                    "Resume",
                    DownloadIntent::Resume(id.clone()),
                ))
                .action(tool(
                    "got-stop",
                    Sign::Close,
                    "Stop downloading",
                    DownloadIntent::Cancel(id),
                )),
            Got::NeedsLink => row.action(clear()),
            Got::PausedRestart => row
                .answer(
                    Button::new(("got-restart", n), "Start again")
                        .size(ButtonSize::Small)
                        .on_press(press(DownloadIntent::Restart(id))),
                )
                .action(clear()),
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
            Got::Done if gone => row.quiet().action(clear()),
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
                    DownloadIntent::Restart(id),
                ))
                .action(clear()),
            Got::Stopped => row.quiet().action(clear()),
        };
        row.into_any_element()
    }
}
