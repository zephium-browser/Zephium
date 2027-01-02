//! Downloads: a small line at the sidebar's foot while something comes in,
//! which leaves by itself. A press on it brings the list into the card.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{
    div, px, AnyElement, Bounds, Context, EventEmitter, IntoElement, ParentElement, Pixels,
    SharedString, Styled,
};
use zephium_ui::movement::Spring;
use zephium_ui::parts::{cut_name, file_name, Button, ButtonKind, ButtonSize, Notice, Tone};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{motion, size as sizes, space};

use super::places::Panel;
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

/// The sign of a file, by what its name ends in.
pub(super) fn sort(name: &str) -> Sign {
    let end = name
        .rsplit_once('.')
        .map(|(_, end)| end.to_ascii_lowercase());
    match end.as_deref().unwrap_or_default() {
        "pdf" => Sign::Pdf,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "svg" | "avif" => Sign::Picture,
        "mp4" | "mov" | "mkv" | "webm" | "avi" => Sign::Film,
        "mp3" | "m4a" | "wav" | "flac" | "ogg" => Sign::Music,
        "csv" | "xls" | "xlsx" | "numbers" => Sign::Table,
        _ => Sign::File,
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

/// A download as it is shown.
pub(super) fn row(d: &zephium_core::downloads::DownloadView) -> Downloading {
    use zephium_core::downloads::DownloadState as D;
    let got = match d.state {
        D::Pending => Got::Starting,
        D::Receiving => Got::Coming,
        D::Cancelling => Got::Stopping,
        D::Finalizing => Got::Finishing,
        D::Paused => Got::Paused,
        D::PausedRestart if d.can_restart => Got::PausedRestart,
        D::PausedRestart => Got::NeedsLink,
        D::Held => Got::Held,
        D::Completed => Got::Done,
        D::Cancelled => Got::Stopped,
        D::Interrupted if cfg!(windows) => Got::Stopped,
        D::Failed | D::Interrupted => Got::Failed(
            d.error
                .map(zephium_host::downloads::message)
                .unwrap_or("Download interrupted")
                .into(),
        ),
    };
    Downloading {
        id: d.id.clone().into(),
        name: file_name(&d.filename).into(),
        site: crate::media::site(&d.source)
            .unwrap_or_else(|| "this site".into())
            .into(),
        received: d.received.parse().unwrap_or_default(),
        total: d.total.as_ref().and_then(|v| v.parse().ok()),
        got,
        insecure: d.insecure,
        at: d.created_at.parse().unwrap_or_default(),
    }
}

/// The same for the launcher.
pub fn found(d: &zephium_core::downloads::DownloadView) -> zephium_find::Found {
    use zephium_find::{Thing, What};
    let row = row(d);
    let about = match row.got {
        Got::Done => match row.total {
            Some(all) => format!("{}, {}", row.site, size(all)),
            None => row.site.to_string(),
        },
        _ => status(&row),
    };
    // The launcher cuts a name at its end, where a held file says what it is.
    let name = match row.got {
        Got::Held => cut_name(&row.name, 48),
        _ => row.name.clone(),
    };
    let thing = Thing::new(What::Download(d.id.clone()), name.to_string(), 0.);
    zephium_find::Found::from(&thing.detail(about))
}

/// How long the line stays once its download has come to an end.
const LINGERS: Duration = Duration::from_secs(6);

/// How fast something comes in, evened out over the last seconds.
#[derive(Clone, Copy)]
struct Pace {
    at: Instant,
    received: u64,
    /// Bytes in a second, once two moments were seen.
    rate: Option<f64>,
}

impl Pace {
    /// Shorter than this, chance says more than the pace.
    const LEAST: Duration = Duration::from_secs(1);

    fn go_on(&mut self, received: u64, now: Instant) {
        let took = now.saturating_duration_since(self.at);
        if took < Self::LEAST {
            return;
        }
        let new = received.saturating_sub(self.received) as f64 / took.as_secs_f64();
        let rate = self.rate.map_or(new, |old| old * 0.7 + new * 0.3);
        (self.at, self.received, self.rate) = (now, received, Some(rate));
    }

    /// What is still to come, in words that don't change with every second.
    fn left(&self, total: u64) -> Option<String> {
        let rate = self.rate.filter(|rate| *rate >= 1.)?;
        let seconds = total.saturating_sub(self.received) as f64 / rate;
        Some(match seconds {
            s if s < 10. => "a few seconds left".into(),
            s if s < 55. => format!("{:.0} sec left", (s / 5.).ceil() * 5.),
            s if s < 3570. => format!("{:.0} min left", (s / 60.).round().max(1.)),
            s if s < 86_400. => format!("{:.0} h left", (s / 3600.).round().max(1.)),
            _ => return None,
        })
    }
}

/// What of the downloads shows.
pub struct DownloadsPlace {
    paces: HashMap<SharedString, Pace>,
    /// The one that just ended, until its line leaves.
    ended: Option<(SharedString, gpui::Task<()>)>,
    /// Those held back that the person has not yet been to answer.
    asked: Vec<SharedString>,
    #[cfg(windows)]
    returning: Vec<String>,
    height: std::rc::Rc<std::cell::Cell<f32>>,
    /// The line is there, and how far it stands over the foot of the canvas.
    stands: bool,
    lift: Spring,
}

impl Default for DownloadsPlace {
    fn default() -> Self {
        Self {
            paces: HashMap::new(),
            ended: None,
            asked: Vec::new(),
            #[cfg(windows)]
            returning: Vec::new(),
            height: std::rc::Rc::default(),
            stands: false,
            lift: Spring::at(0., motion::open()),
        }
    }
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
pub(super) fn part(d: &Downloading) -> Option<f32> {
    let total = d.total.filter(|t| *t > 0)?;
    // What starts over has nothing of it any more.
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
                || self.downloads_place.asked.contains(&row.id)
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
        self.downloads_moved(Vec::new(), cx);
    }

    /// The downloads, newest first.
    pub fn set_downloads(&mut self, list: Vec<Downloading>, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.downloads, list);
        let ended = before.iter().filter(|r| r.got.comes()).filter_map(|r| {
            let mut now = self.downloads.iter();
            now.find(|d| d.id == r.id && d.just_ended(r))
                .map(|d| d.id.clone())
        });
        let mut ended: Vec<_> = ended.collect();
        self.keep_pace(cx.background_executor().now());
        for id in &ended {
            self.came_in(id.clone(), cx);
        }
        ended.reverse();
        self.downloads_moved(ended, cx);
    }

    /// Brings the list of them into the card.
    pub fn show_downloads(&mut self, cx: &mut Context<Self>) {
        self.downloads_place.ended = None;
        // The list asks the same of each.
        self.downloads_place.asked.clear();
        self.bring(Panel::Downloads, cx);
    }

    fn keep_pace(&mut self, now: Instant) {
        let paces = &mut self.downloads_place.paces;
        let comes = |d: &&Downloading| d.got == Got::Coming;
        paces.retain(|id, _| self.downloads.iter().filter(comes).any(|d| d.id == *id));
        for d in self.downloads.iter().filter(comes) {
            let begun = Pace {
                at: now,
                received: d.received,
                rate: None,
            };
            let pace = paces.entry(d.id.clone()).or_insert(begun);
            pace.go_on(d.received, now);
        }
    }

    /// The line under its name, with how long it still takes.
    pub(super) fn download_said(&self, d: &Downloading) -> String {
        let pace = self.downloads_place.paces.get(&d.id);
        let left = pace.zip(d.total).and_then(|(pace, total)| pace.left(total));
        match left.filter(|_| d.got == Got::Coming) {
            Some(left) => format!("{}, {left}", status(d)),
            None => status(d),
        }
    }

    /// One that came in and has ended says so for a moment, and one that was
    /// held back until it is answered. What ended before the window was open
    /// says nothing. The newest of `ended` stands last.
    pub(super) fn downloads_moved(&mut self, ended: Vec<SharedString>, cx: &mut Context<Self>) {
        #[cfg(windows)]
        let ended = {
            // The profile feed may already have the terminal row, or it may
            // arrive with the first list. Never announce unrelated history.
            let arrived = returned_downloads(&mut self.downloads_place.returning, &self.downloads);
            for id in &arrived {
                self.came_in(id.clone(), cx);
            }
            match ended.is_empty() {
                true => arrived.into_iter().rev().collect(),
                false => ended,
            }
        };
        for id in &ended {
            let held = |d: &Downloading| d.id == *id && d.got == Got::Held;
            let asked = &mut self.downloads_place.asked;
            if self.downloads.iter().any(held) && !asked.contains(id) {
                asked.push(id.clone());
            }
        }
        if let Some(id) = ended.last().cloned() {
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
        | DownloadIntent::Keep(id)
        | DownloadIntent::Delete(id)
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

    /// The line at the sidebar's foot. It never takes the keyboard and steps aside for
    /// anything else that has to be answered there.
    pub(super) fn render_downloads(
        &mut self,
        ch: f32,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        // The list itself says it all while it is there.
        let listed = self.places.open == Some(Panel::Downloads);
        if listed || self.card_shows(Panel::Downloads) {
            return None;
        }
        let busy = self.flow.grab.is_some()
            || self.flow.recorder.is_some()
            || self.flow.review.is_some()
            || self.flow.stop.is_some();
        // The line stands in Home.
        if busy || self.keeps_card() && self.shows_home() {
            return None;
        }
        let line = self.downloads_line(cx);
        self.downloads_place.stands &= line.is_some();
        let el = line?;
        let gap = space::s12();
        let (from, to) = self.seen_in_well();
        let width = (sizes::card() + space::s12()).min(to - from - gap * 2.);
        if width < sizes::card() / 2. {
            return None;
        }
        let left = from + gap;
        // The canvas's tools stay free: it stands over them where they are
        // in its way.
        let tools = self
            .island_bounds
            .filter(|_| self.place == super::Place::Canvas);
        let tools = tools.map(|at| at - self.well().origin);
        let is_over = tools.is_some_and(|at| at.left() < left + width + gap);
        let lift = tools
            .filter(|_| is_over)
            .map_or(px(0.), |at| px(ch) - at.top());
        let place = &mut self.downloads_place;
        let fresh = !std::mem::replace(&mut place.stands, true);
        let (to, reduce) = (f32::from(lift), self.reduce());
        let spring = &mut self.downloads_place.lift;
        if fresh {
            *spring = Spring::at(to, motion::open());
        } else if spring.target() != to {
            spring.aim(to, motion::open(), reduce);
        }
        if spring.step(cx.background_executor().now()) {
            window.request_animation_frame();
        }
        let foot = gap + px(self.downloads_place.lift.value());
        let tall = self.downloads_place.height.clone();
        let height = match tall.get() {
            h if h > 0. => px(h),
            _ => sizes::table_row(),
        };
        let el = div()
            .absolute()
            .left(left)
            .bottom(foot)
            .w(width)
            .child(el)
            .child(super::ask::measured(tall));
        let at = gpui::point(left, px(ch) - foot - height);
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
            let _ = shell.update(cx, |this, cx| this.show_downloads(cx));
        };
        // One held back is asked about here, ahead of what still comes, and
        // those of one site together.
        let asked = &self.downloads_place.asked;
        let held = |d: &&Downloading| d.got == Got::Held && asked.contains(&d.id);
        let mut held: Vec<_> = self.downloads.iter().filter(held).collect();
        if let Some(d) = held.first().copied() {
            let (sign, tone) = look_of(&d.got);
            held.retain(|other| other.site == d.site);
            let ids: Vec<_> = held.iter().map(|d| d.id.clone()).collect();
            let answer = |id: &'static str, name: &'static str, intent: Answer| {
                let (shell, ids) = (cx.entity().downgrade(), ids.clone());
                Button::new(id, name)
                    .size(ButtonSize::Small)
                    .on_press(move |_, cx| {
                        let _ = shell.update(cx, |this, cx| {
                            for id in &ids {
                                this.download_intent(intent(id.clone()), cx);
                            }
                        });
                    })
            };
            let words = match held.len() {
                1 => d.name.clone(),
                n => format!("{n} files").into(),
            };
            // A file is kept only by whoever has read its name: several are
            // shown in the list, each with its own answers.
            let first = match held.len() {
                1 => answer("download-keep", "Keep", DownloadIntent::Keep),
                _ => Button::new("download-show", "Show")
                    .size(ButtonSize::Small)
                    .on_press(open.clone()),
            };
            let line = Notice::new("held-download", sign, words)
                .keeps_ending()
                .tone(tone)
                // The sidebar has no room for more than the site beside the
                // two answers; the sign says that it warns.
                .detail(d.site.clone())
                .action(first.kind(ButtonKind::Bare))
                .action(answer("download-delete", "Delete", DownloadIntent::Delete))
                .on_press(open);
            return Some(line);
        }
        if let [first, rest @ ..] = coming.as_slice() {
            let parts: Option<Vec<f32>> = coming.iter().map(|d| part(d)).collect();
            let mut line = if rest.is_empty() {
                Notice::new("downloading", Sign::Download, first.name.clone())
                    .detail(self.download_said(first))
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
        if d.got == Got::Held {
            line = line.keeps_ending();
        }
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
}

/// What is said of one that was held back.
type Answer = fn(SharedString) -> DownloadIntent;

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
    use crate::shell::bench::Bench;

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
    fn a_download_held_back_is_asked_about_until_it_is_answered() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            let row = |got| Downloading {
                id: "one".into(),
                name: "setup.exe".into(),
                site: "files.example".into(),
                received: 0,
                total: None,
                got,
                insecure: false,
                at: 0,
            };
            let line = |b: &mut Bench| b.update(|s, _, cx| s.downloads_line(cx).is_some());
            b.update(|s, _, cx| s.set_downloads(vec![row(Got::Coming)], cx))?;
            b.update(|s, _, cx| s.set_downloads(vec![row(Got::Held)], cx))?;
            b.cx.run_until_parked();
            b.cx.advance_clock(LINGERS * 2);
            b.cx.run_until_parked();
            assert!(line(b)?, "its question left before it was answered");
            b.update(|s, _, cx| s.set_downloads(vec![row(Got::Stopped)], cx))?;
            assert!(!line(b)?);
            Ok(())
        })
    }

    /// A site could put one harmful file among harmless ones.
    #[test]
    fn no_press_on_the_question_of_several_files_keeps_one() -> anyhow::Result<()> {
        use std::cell::RefCell;
        use std::rc::Rc;

        crate::shell::bench::run(|b| {
            let ids: Vec<gpui::SharedString> = (0..5).map(|n| n.to_string().into()).collect();
            let rows = |got: Got| -> Vec<Downloading> {
                let row = |id: &gpui::SharedString| Downloading {
                    id: id.clone(),
                    name: format!("file{id}.exe").into(),
                    site: "files.example".into(),
                    received: 0,
                    total: None,
                    got: got.clone(),
                    insecure: false,
                    at: 0,
                };
                ids.iter().map(row).collect()
            };
            let sent: Rc<RefCell<Vec<DownloadIntent>>> = Rc::default();
            let heard = sent.clone();
            b.update(move |_, _, cx| {
                cx.subscribe_self(move |_, intent: &DownloadIntent, _| {
                    heard.borrow_mut().push(intent.clone())
                })
                .detach();
            })?;
            let pass = |b: &mut Bench| -> anyhow::Result<()> {
                for _ in 0..40 {
                    b.cx.advance_clock(Duration::from_secs(1) / 60);
                    b.cx.run_until_parked();
                    b.cx.update_window(b.window, |_, w, cx| {
                        w.simulate_next_frame(cx);
                        w.draw(cx).clear(cx);
                    })?;
                }
                Ok(())
            };
            b.update(|s, _, cx| s.keep_card(false, cx))?;
            b.update(|s, _, cx| s.set_downloads(rows(Got::Coming), cx))?;
            b.update(|s, _, cx| s.set_downloads(rows(Got::Held), cx))?;
            pass(b)?;
            let at = b.update(|s, w, cx| {
                let well = s.well();
                let line = s.render_downloads(f32::from(well.size.height), w, cx);
                line.map(|(_, at)| at + well.origin)
            })?;
            let at = at.ok_or_else(|| anyhow::anyhow!("no question stands"))?;
            let step = at.size.width / 48.;
            let mut x = at.left() + step / 2.;
            while x < at.right() {
                b.update(|s, _, cx| {
                    s.show_panel(None, cx);
                    s.keep_card(false, cx);
                    s.downloads_place.asked = ids.clone();
                    cx.notify();
                })?;
                pass(b)?;
                let position = gpui::point(x, at.center().y);
                b.cx.update_window(b.window, |_, w, cx| {
                    let down = gpui::MouseDownEvent {
                        position,
                        click_count: 1,
                        ..Default::default()
                    };
                    let up = gpui::MouseUpEvent {
                        position,
                        click_count: 1,
                        ..Default::default()
                    };
                    w.dispatch_event(gpui::PlatformInput::MouseDown(down), cx);
                    w.dispatch_event(gpui::PlatformInput::MouseUp(up), cx);
                })?;
                b.cx.run_until_parked();
                x += step;
            }
            let sent = sent.borrow();
            let deleted = |i: &&DownloadIntent| matches!(i, DownloadIntent::Delete(_));
            assert!(
                sent.iter().any(|i| deleted(&i)),
                "no press reached an answer"
            );
            assert!(
                !sent.iter().any(|i| matches!(i, DownloadIntent::Keep(_))),
                "a press kept a file nobody had seen by name"
            );
            Ok(())
        })
    }

    /// The name a download is shown under, as it comes from the engine.
    fn shown(filename: &str) -> gpui::SharedString {
        use zephium_core::downloads::{DownloadState, DownloadView};

        super::row(&DownloadView {
            id: "one".into(),
            revision: "1".into(),
            created_at: "0".into(),
            filename: filename.into(),
            source: "https://files.example/".into(),
            source_is_context: false,
            can_restart: false,
            state: DownloadState::Held,
            received: "0".into(),
            total: None,
            error: None,
            insecure: false,
        })
        .name
    }

    #[test]
    fn a_long_file_name_keeps_its_real_ending_in_sight() {
        let name = shown("invoice from the accountant for the whole of march .pdf.exe");
        assert_eq!(&name[zephium_ui::parts::ending_at(&name)..], ".pdf.exe");
        let cut = zephium_ui::parts::cut_name(&name, 32);
        assert!(cut.starts_with("invoice from") && cut.ends_with("….pdf.exe"));
        let long = "setup.appinstaller";
        assert!(zephium_ui::parts::ending_at(long) <= long.find('.').unwrap_or(long.len()));
    }

    #[test]
    fn a_file_name_cannot_turn_the_direction_of_writing_round() {
        // Shown as it is sent, this reads "annexe.pdf".
        assert_eq!(shown("annex\u{202e}fdp.exe"), "annexfdp.exe");
        assert_eq!(shown("\u{2067}a\u{200f}b\u{2069}.\u{200b}exe"), "ab.exe");
    }

    #[test]
    fn a_file_name_cannot_push_its_ending_away() {
        let sent = "invoice.pdf          \n\n\u{2800}\u{3000}\u{3164}\u{a0}   .exe ";
        assert_eq!(shown(sent), "invoice.pdf.exe");
        assert_eq!(shown("two   words\r\n.txt"), "two words.txt");
    }

    #[test]
    fn a_download_says_how_long_it_takes() {
        let begun = Instant::now();
        let mut pace = Pace {
            at: begun,
            received: 0,
            rate: None,
        };
        assert_eq!(pace.left(100), None);
        pace.go_on(10, begun + Duration::from_secs(1) / 10);
        assert_eq!(pace.left(100), None, "too early to tell");
        pace.go_on(2_000_000, begun + Duration::from_secs(1));
        assert_eq!(pace.left(122_000_000).as_deref(), Some("1 min left"));
        assert_eq!(pace.left(40_000_000).as_deref(), Some("20 sec left"));
        pace.go_on(2_000_000, begun + Duration::from_secs(2));
        assert!(pace.rate.is_some_and(|rate| rate > 1_000_000.));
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
