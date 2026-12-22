//! Everything that was downloaded, to find again. The small list at the
//! sidebar's foot shows what comes in now; this is all of it.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{div, AnyElement, Context, IntoElement, ParentElement, Pixels, Styled, Window};
use zephium_core::downloads::DownloadCall;
use zephium_host::contract::Ask;
use zephium_ui::parts::place::{Empty, PlaceHead, PlaceRow};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Tone};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, ActiveLook as _};

use super::act;
use super::everyday::Run;
use crate::shell::downloads::{status, DownloadIntent, Downloading, Got};
use crate::shell::Shell;

impl Shell {
    fn got(&self, cx: &Context<Self>) -> Vec<usize> {
        let words = self
            .places
            .hands
            .middle
            .line
            .as_ref()
            .filter(|_| !self.everyday.address)
            .map(|(line, _)| line.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        let found = |d: &Downloading| {
            !self.everyday.cleared.contains(&d.id)
                && (words.is_empty()
                    || d.name.to_lowercase().contains(&words)
                    || d.site.contains(&words))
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
        if !matches!(d.got, Got::Done | Got::Failed(_) | Got::Stopped) {
            return;
        }
        self.clear_downloads(vec![d.clone()], cx);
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
        let over = |d: &Downloading| matches!(d.got, Got::Done | Got::Failed(_) | Got::Stopped);
        let mut title = PlaceHead::new(self.tr("Downloads"));
        if rows.iter().any(|&i| over(&self.downloads[i])) {
            title = title.end(
                Button::new("clear-downloads", "Clear the list")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, _, cx| {
                        let ended = this
                            .got(cx)
                            .into_iter()
                            .map(|i| &this.downloads[i])
                            .filter(|d| over(d))
                            .cloned()
                            .collect();
                        this.clear_downloads(ended, cx)
                    })),
            );
        }
        let owner = &self.store.state.downloads.value;
        let next = owner.next.clone();
        let cleanup = owner
            .cleanup
            .as_ref()
            .and_then(|v| v.error.map(|err| (v.running, err)));
        let head = div()
            .flex()
            .flex_col()
            .gap(space::s16())
            .child(title)
            .when_some(cleanup, |head, (running, error)| {
                head.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::s8())
                        .child(div().flex_1().child(format!(
                            "Cleanup incomplete. {}",
                            zephium_host::downloads::message(error)
                        )))
                        .child(
                            Button::new(
                                "retry-cleanup",
                                if running {
                                    "Cleaning up…"
                                } else {
                                    "Retry cleanup"
                                },
                            )
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |s, _, cx| {
                                if !running {
                                    s.browse(Ask::Download(DownloadCall::RetryCleanup), cx)
                                }
                            })),
                        ),
                )
            })
            .when(
                owner.rows.iter().any(|r| {
                    matches!(
                        r.error,
                        Some(
                            zephium_core::downloads::DownloadError::Permission
                                | zephium_core::downloads::DownloadError::Destination
                        )
                    )
                }),
                |head| {
                    head.child(
                        Button::new("folder", "Choose another download folder")
                            .size(ButtonSize::Small)
                            .on_press(act(cx, |s, _, cx| {
                                s.browse(Ask::Download(DownloadCall::ChooseDirectory), cx)
                            })),
                    )
                },
            )
            .when(
                next.is_some() && (rows.is_empty() || self.everyday.older == next),
                |head| {
                    head.child(
                        Button::new("older", "Load older downloads")
                            .size(ButtonSize::Small)
                            .on_press(act(cx, |s, _, cx| {
                                s.everyday.older = None;
                                s.older_downloads(cx)
                            })),
                    )
                },
            )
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
            move |this, n, window, cx| {
                if n + 12 >= count {
                    this.older_downloads(cx)
                }
                match rows.get(n).and_then(|&i| this.downloads.get(i)) {
                    Some(d) => this.download_line(n, d, window, cx),
                    None => div().into_any_element(),
                }
            },
            cx,
        )
    }

    fn older_downloads(&mut self, cx: &mut Context<Self>) {
        let Some(cursor) = self.store.state.downloads.value.next.clone() else {
            return;
        };
        if self.everyday.older.as_ref() == Some(&cursor) || self.everyday.more {
            return;
        }
        self.everyday.older = Some(cursor.clone());
        self.everyday.more = true;
        self.browse_then(
            Ask::Download(DownloadCall::List {
                before: Some(cursor),
                limit: 100,
            }),
            |s, result, cx| {
                s.everyday.more = false;
                if let Err(why) = result {
                    s.notice(why, cx)
                }
            },
            cx,
        )
    }
    fn download_line(
        &self,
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
                    "got-open",
                    Sign::Open,
                    "Open file",
                    DownloadIntent::Open(id.clone()),
                ))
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
