//! Downloads: a small line at the sidebar's foot while something comes in,
//! which leaves by itself, and the list of them when the person asks for it.
//! A file that waits for an answer waits under what needs them.

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, Bounds, Context, EventEmitter, InteractiveElement, IntoElement,
    ParentElement, Pixels, SharedString, StatefulInteractiveElement as _, Styled,
};
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::parts::{Button, ButtonSize, DownloadRow, Notice, Tone, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, size as sizes, space, text, ActiveLook as _, Depth};

use super::Shell;

/// Where a download stands, in the person's terms.
#[derive(Clone, Debug, PartialEq)]
pub enum Got {
    Starting,
    Coming,
    Stopping,
    Finishing,
    Paused,
    PausedRestart,
    NeedsLink,
    /// Fully received but of a kind that can harm the computer; it waits.
    Held,
    Done,
    Stopped,
    Failed(SharedString),
}

/// One download as the corner shows it. The host fills it from the
/// download list; byte counts are plain numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Downloading {
    pub id: SharedString,
    pub name: SharedString,
    pub site: SharedString,
    pub received: u64,
    pub total: Option<u64>,
    pub got: Got,
    /// Came over a connection that is not encrypted.
    pub insecure: bool,
    /// When it was begun, in Unix seconds.
    pub at: i64,
}

/// What the person asked of a download.
#[derive(Clone, Debug, PartialEq)]
pub enum DownloadIntent {
    Show(SharedString),
    Open(SharedString),
    Pause(SharedString),
    Restart(SharedString),
    Keep(SharedString),
    Delete(SharedString),
    Resume(SharedString),
    Cancel(SharedString),
    Dismiss(SharedString),
}

impl EventEmitter<DownloadIntent> for Shell {}

pub(super) fn size(bytes: u64) -> String {
    const MB: f64 = 1_000_000.;
    let b = bytes as f64;
    if b >= 1000. * MB {
        format!("{:.1} GB", b / (1000. * MB))
    } else if b >= 10. * MB {
        format!("{:.0} MB", b / MB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.0} KB", (b / 1000.).max(1.))
    }
}

/// The line under a download's name.
pub fn status(d: &Downloading) -> String {
    match &d.got {
        Got::Stopping => "Stopping…".into(),
        Got::Finishing => "Finishing…".into(),
        Got::Starting => format!("Starting · {}", d.site),
        Got::Coming => match d.total {
            Some(t) if t > 0 => format!("{} of {}", size(d.received), size(t)),
            _ => format!("{} so far", size(d.received)),
        },
        Got::Paused => "Paused".into(),
        Got::NeedsLink => "Paused. This download needs a fresh link.".into(),
        Got::PausedRestart if d.received == 0 => "Paused. This file must start over.".into(),
        Got::PausedRestart => format!("Paused at {}. Starts over.", size(d.received)),
        Got::Held => format!(
            "This file can harm your computer. Keep it only if you trust {}.",
            d.site
        ),
        Got::Done if d.insecure => "In Downloads · came over an unencrypted connection".into(),
        Got::Done => match d.total {
            Some(t) => format!("In Downloads · {}", size(t)),
            None => "In Downloads".into(),
        },
        Got::Stopped => "Stopped".into(),
        Got::Failed(why) => why.to_string(),
    }
}

/// How long the line stays once its download has come to an end.
const LINGERS: Duration = Duration::from_secs(6);

/// What of the downloads shows.
#[derive(Default)]
pub struct DownloadsPlace {
    pub(super) open: bool,
    /// Where the person was when the list came up. Elsewhere it is gone.
    pub(super) over: super::layers::Whereabouts,
    /// The one that just ended, until its line leaves.
    ended: Option<(SharedString, gpui::Task<()>)>,
    #[cfg(windows)]
    returning: Vec<String>,
    height: std::rc::Rc<std::cell::Cell<f32>>,
}

impl Downloading {
    pub(super) fn just_ended(&self, before: &Self) -> bool {
        !self.got.comes() && !self.got.paused() && before.got.comes()
    }
}
impl Got {
    pub(super) fn paused(&self) -> bool {
        matches!(self, Self::Paused | Self::PausedRestart | Self::NeedsLink)
    }

    fn comes(&self) -> bool {
        matches!(
            self,
            Self::Starting | Self::Coming | Self::Stopping | Self::Finishing
        )
    }
}

/// How much of it is here, when that is known.
fn part(d: &Downloading) -> Option<f32> {
    let total = d.total.filter(|t| *t > 0)?;
    matches!(d.got, Got::Coming | Got::Paused)
        .then(|| (d.received as f32 / total as f32).clamp(0., 1.))
}

#[cfg(windows)]
fn returned_downloads(ids: &mut Vec<String>, rows: &[Downloading]) -> Vec<SharedString> {
    let mut arrived = Vec::new();
    ids.retain(|id| {
        let Some(row) = rows.iter().find(|row| row.id.as_ref() == id.as_str()) else {
            return true;
        };
        if !row.got.comes() && !row.got.paused() {
            arrived.push(row.id.clone());
        }
        false
    });
    arrived
}

impl Shell {
    #[cfg(windows)]
    pub fn download_notices(&self) -> Vec<String> {
        let mut ids = self.downloads_place.returning.clone();
        for row in &self.downloads {
            if (row.got.comes()
                || self
                    .downloads_place
                    .ended
                    .as_ref()
                    .is_some_and(|(id, _)| id == &row.id))
                && !ids.iter().any(|id| id == row.id.as_ref())
            {
                ids.push(row.id.to_string());
            }
        }
        ids
    }

    #[cfg(windows)]
    pub fn resume_downloads(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        self.downloads_place.returning = ids;
        self.downloads_moved(None, cx);
    }

    /// The downloads, newest first.
    pub fn set_downloads(&mut self, list: Vec<Downloading>, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.downloads, list);
        let ended = before.iter().filter(|r| r.got.comes()).filter_map(|r| {
            let mut now = self.downloads.iter();
            now.find(|d| d.id == r.id && d.just_ended(r))
                .map(|d| d.id.clone())
        });
        let ended: Vec<_> = ended.collect();
        for id in &ended {
            self.came_in(id.clone(), cx);
        }
        self.downloads_moved(ended.into_iter().next(), cx);
    }
    pub fn show_downloads(&mut self, open: bool, cx: &mut Context<Self>) {
        self.downloads_place.open = open;
        self.downloads_place.over = self.whereabouts();
        self.downloads_place.ended = None;
        cx.notify();
    }

    pub(super) fn toggle_downloads(&mut self, cx: &mut Context<Self>) {
        self.show_downloads(!self.downloads_place.open, cx);
    }

    /// One that came in and has ended says so for a moment. What ended before
    /// the window was open says nothing.
    pub(super) fn downloads_moved(&mut self, ended: Option<SharedString>, cx: &mut Context<Self>) {
        #[cfg(windows)]
        let ended = {
            // The profile feed may already have the terminal row, or it may
            // arrive with the first list. Never announce unrelated history.
            let arrived = returned_downloads(&mut self.downloads_place.returning, &self.downloads);
            for id in &arrived {
                self.came_in(id.clone(), cx);
            }
            ended.or_else(|| arrived.into_iter().next())
        };
        if let Some(id) = ended {
            let leave = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LINGERS).await;
                let _ = this.update(cx, |this, cx| {
                    this.downloads_place.ended = None;
                    cx.notify();
                });
            });
            self.downloads_place.ended = Some((id, leave));
        }
        cx.notify();
    }

    pub(super) fn download_intent(&mut self, i: DownloadIntent, cx: &mut Context<Self>) {
        if let DownloadIntent::Show(id)
        | DownloadIntent::Open(id)
        | DownloadIntent::Restart(id)
        | DownloadIntent::Dismiss(id) = &i
        {
            self.got_seen(id, cx);
        }
        if let DownloadIntent::Dismiss(id) = &i {
            self.downloads.retain(|d| &d.id != id);
            cx.notify();
        }
        cx.emit(i);
    }

    /// The list, or the line, at the sidebar's foot. Neither takes the
    /// keyboard, and the line steps aside for anything else that has to be
    /// answered there.
    pub(super) fn render_downloads(
        &mut self,
        cw: f32,
        ch: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        // The list itself says it all while it is open.
        if self.places.open == Some(super::places::Panel::Downloads) {
            return None;
        }
        let busy = self.flow.grab.is_some()
            || self.flow.recorder.is_some()
            || self.flow.review.is_some()
            || self.flow.stop.is_some();
        let (el, guess) = if self.downloads_place.open {
            (self.downloads_list(ch, cx), px(ch) / 2.)
        } else if busy || self.keeps_card() && self.shows_home() {
            // The line stands in Home.
            return None;
        } else {
            (
                self.downloads_line(cx)?.into_any_element(),
                sizes::table_row(),
            )
        };
        let width = sizes::card() + space::s12();
        let gap = space::s12();
        let tall = self.downloads_place.height.clone();
        let height = match tall.get() {
            h if h > 0. => px(h),
            _ => guess,
        };
        let el = div()
            .absolute()
            .left(gap)
            .bottom(gap)
            .w(width.min(px(cw) - gap * 2.))
            .child(el)
            .child(super::ask::measured(tall));
        let at = gpui::point(gap, px(ch) - gap - height);
        Some((
            el.into_any_element(),
            Bounds::new(at, gpui::size(width, height)),
        ))
    }

    /// What comes in now, else what just ended.
    pub(super) fn downloads_line(&self, cx: &mut Context<Self>) -> Option<Notice> {
        let coming: Vec<_> = self.downloads.iter().filter(|d| d.got.comes()).collect();
        let shell = cx.entity().downgrade();
        let open = move |_: &mut gpui::Window, cx: &mut gpui::App| {
            let _ = shell.update(cx, |this, cx| this.show_downloads(true, cx));
        };
        if let [first, rest @ ..] = coming.as_slice() {
            let parts: Option<Vec<f32>> = coming.iter().map(|d| part(d)).collect();
            let mut line = if rest.is_empty() {
                Notice::new("downloading", Sign::Download, first.name.clone()).detail(status(first))
            } else {
                Notice::new(
                    "downloading",
                    Sign::Download,
                    format!("{} downloads", coming.len()),
                )
                .detail(first.name.clone())
            };
            if let Some(parts) = parts {
                line = line.part(parts.iter().sum::<f32>() / parts.len() as f32);
            }
            return Some(line.on_press(open));
        }
        let (id, _) = self.downloads_place.ended.as_ref()?;
        let d = self.downloads.iter().find(|d| &d.id == id)?;
        let (sign, tone) = look_of(&d.got);
        let mut line = Notice::new("downloaded", sign, d.name.clone())
            .tone(tone)
            .detail(match d.got {
                Got::Held => "Waits for your answer".to_owned(),
                _ => status(d),
            })
            .on_press(open);
        if let Some((name, intent)) = match d.got {
            Got::Done => Some(("Open", DownloadIntent::Open(d.id.clone()))),
            Got::Failed(_) => Some(("Try again", DownloadIntent::Restart(d.id.clone()))),
            _ => None,
        } {
            line = line.action(
                Button::new("download-next", name)
                    .size(ButtonSize::Small)
                    .on_press(self.download_press(intent, cx)),
            );
        }
        Some(line)
    }

    fn download_press(
        &self,
        intent: DownloadIntent,
        cx: &Context<Self>,
    ) -> impl Fn(&mut gpui::Window, &mut gpui::App) + 'static {
        let shell = cx.entity().downgrade();
        move |_, cx| {
            let _ = shell.update(cx, |this, cx| this.download_intent(intent.clone(), cx));
        }
    }

    fn downloads_list(&self, ch: f32, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let rows = self
            .downloads
            .iter()
            .enumerate()
            .filter(|(i, d)| *i < 12 || d.got.comes() || d.got.paused() || d.got == Got::Held)
            .map(|(n, d)| {
                let (sign, tone) = look_of(&d.got);
                let mut row = DownloadRow::new(("download", n), sign, tone, d.name.clone())
                    .detail(status(d), matches!(d.got, Got::Held | Got::Failed(_)));
                if let Some(part) = part(d) {
                    row = row.part(part);
                }
                let id = &d.id;
                let tool = |key: &'static str, sign, name: &'static str, intent| {
                    Button::icon((key, n), sign, name)
                        .size(ButtonSize::Small)
                        .on_press(self.download_press(intent, cx))
                };
                let clear = || {
                    tool(
                        "dl-clear",
                        Sign::Close,
                        "Clear",
                        DownloadIntent::Dismiss(id.clone()),
                    )
                };
                match d.got {
                    Got::Stopping | Got::Finishing => row,
                    Got::Starting | Got::Coming => row
                        .when(d.got == Got::Coming, |row| {
                            row.action(tool(
                                "dl-pause",
                                Sign::Pause,
                                "Pause",
                                DownloadIntent::Pause(id.clone()),
                            ))
                        })
                        .action(tool(
                            "dl-cancel",
                            Sign::Close,
                            "Stop downloading",
                            DownloadIntent::Cancel(id.clone()),
                        )),
                    Got::Paused => row
                        .action(tool(
                            "dl-resume",
                            Sign::Play,
                            "Resume",
                            DownloadIntent::Resume(id.clone()),
                        ))
                        .action(tool(
                            "dl-cancel",
                            Sign::Close,
                            "Stop downloading",
                            DownloadIntent::Cancel(id.clone()),
                        )),
                    Got::NeedsLink => row.action(clear()),
                    Got::PausedRestart => row
                        .answer(
                            Button::new(("dl-restart", n), "Start again")
                                .size(ButtonSize::Small)
                                .on_press(
                                    self.download_press(DownloadIntent::Restart(id.clone()), cx),
                                ),
                        )
                        .action(clear()),
                    Got::Held => row
                        .answer(
                            Button::new(("dl-keep", n), "Keep")
                                .size(ButtonSize::Small)
                                .kind(zephium_ui::parts::ButtonKind::Bare)
                                .on_press(
                                    self.download_press(DownloadIntent::Keep(id.clone()), cx),
                                ),
                        )
                        .answer(
                            Button::new(("dl-delete", n), "Delete")
                                .size(ButtonSize::Small)
                                .on_press(
                                    self.download_press(DownloadIntent::Delete(id.clone()), cx),
                                ),
                        ),
                    Got::Done => row
                        .action(tool(
                            "dl-open",
                            Sign::Open,
                            "Open file",
                            DownloadIntent::Open(id.clone()),
                        ))
                        .action(tool(
                            "dl-show",
                            Sign::Folder,
                            "Show in folder",
                            DownloadIntent::Show(id.clone()),
                        ))
                        .action(clear()),
                    Got::Failed(_) => row
                        .action(tool(
                            "dl-again",
                            Sign::Reload,
                            "Try again",
                            DownloadIntent::Restart(id.clone()),
                        ))
                        .action(clear()),
                    Got::Stopped => row.action(clear()),
                }
            });
        let shell = cx.entity().downgrade();
        let all = shell.clone();
        let empty = self.downloads.is_empty().then(|| {
            div()
                .px(space::s12())
                .pb(space::s12())
                .step(text::body())
                .text_color(look.ink.tertiary)
                .child("What you download shows here, and lies in your Downloads folder.")
        });
        div()
            .id("downloads")
            .role(gpui::Role::Group)
            .aria_label("Downloads")
            .occlude()
            .flex()
            .flex_col()
            .max_h(px(ch) * 0.6)
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Overlay))
            .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .px(space::s12())
                    .h(sizes::control_l() + space::s4())
                    .child(
                        div()
                            .flex_1()
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .child("Downloads"),
                    )
                    .child(
                        Button::new("all-downloads", "Show all")
                            .size(ButtonSize::Small)
                            .on_press(move |_, cx| {
                                let _ = all.update(cx, |s, cx| {
                                    s.show_downloads(false, cx);
                                    s.show_panel(Some(super::places::Panel::Downloads), cx)
                                });
                            }),
                    )
                    .child(
                        Button::icon("downloads-close", Sign::Close, "Close downloads")
                            .size(ButtonSize::Small)
                            .on_press(move |_, cx| {
                                let _ = shell.update(cx, |this, cx| this.show_downloads(false, cx));
                            }),
                    ),
            )
            .child(
                div()
                    .id("downloads-rows")
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(space::s4())
                    .pb(space::s4())
                    .children(rows),
            )
            .children(empty)
            .into_any_element()
    }
}

fn look_of(got: &Got) -> (Sign, Tone) {
    match got {
        Got::Done => (Sign::File, Tone::Plain),
        Got::Held => (Sign::Warning, Tone::Wait),
        Got::Failed(_) => (Sign::Wrong, Tone::Bad),
        Got::Starting
        | Got::Coming
        | Got::Paused
        | Got::PausedRestart
        | Got::NeedsLink
        | Got::Stopped
        | Got::Stopping
        | Got::Finishing => (Sign::Download, Tone::Plain),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn a_reopened_window_announces_only_its_missing_completions_once() {
        let row = |id: &'static str, got| Downloading {
            id: id.into(),
            name: "report.pdf".into(),
            site: "files.example".into(),
            received: 0,
            total: None,
            got,
            insecure: false,
            at: 0,
        };
        let mut ids = vec!["running".to_owned(), "late".to_owned()];
        let rows = [row("history", Got::Done), row("running", Got::Coming)];
        assert!(returned_downloads(&mut ids, &rows).is_empty());
        let rows = [row("running", Got::Done), row("late", Got::Stopped)];
        assert_eq!(
            returned_downloads(&mut ids, &rows),
            vec![SharedString::from("late")]
        );
        assert!(returned_downloads(&mut ids, &rows).is_empty());
    }

    #[test]
    fn a_download_says_where_it_stands() {
        let mut d = Downloading {
            id: "1".into(),
            name: "report.pdf".into(),
            site: "files.example".into(),
            received: 4_200_000,
            total: Some(18_000_000),
            got: Got::Coming,
            insecure: false,
            at: 0,
        };
        assert_eq!(status(&d), "4.2 MB of 18 MB");
        d.total = None;
        assert_eq!(status(&d), "4.2 MB so far");
        d.got = Got::Done;
        assert_eq!(status(&d), "In Downloads");
    }
}
