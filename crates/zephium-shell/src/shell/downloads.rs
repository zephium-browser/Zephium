//! Downloads the person started: they no longer ask, so they show as a quiet
//! corner list while they come in, and step aside when done.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, Context, EventEmitter, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, Styled, Window,
};
use zephium_ui::look::{space, text, Elevation};
use zephium_ui::style::TextStyled;
use zephium_ui::{Button, ButtonKind, ButtonSize, Icon, IconName};

use super::Shell;

/// Where a download stands, in the person's terms.
#[derive(Clone, Debug, PartialEq)]
pub enum Got {
    Starting,
    Coming,
    Paused,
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
}

/// What the person asked of a download.
#[derive(Clone, Debug, PartialEq)]
pub enum DownloadIntent {
    Show(SharedString),
    Keep(SharedString),
    Delete(SharedString),
    Resume(SharedString),
    Cancel(SharedString),
    Dismiss(SharedString),
}

impl EventEmitter<DownloadIntent> for Shell {}

fn size(bytes: u64) -> String {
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
        Got::Starting => format!("Starting · {}", d.site),
        Got::Coming => match d.total {
            Some(t) if t > 0 => format!("{} of {}", size(d.received), size(t)),
            _ => format!("{} so far", size(d.received)),
        },
        Got::Paused => "Paused".into(),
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

impl Shell {
    /// The downloads to show, newest first. An empty list hides the corner.
    pub fn set_downloads(&mut self, list: Vec<Downloading>, cx: &mut Context<Self>) {
        self.downloads = list;
        cx.notify();
    }

    fn download_intent(&mut self, i: DownloadIntent, cx: &mut Context<Self>) {
        if let DownloadIntent::Dismiss(id) = &i {
            self.downloads.retain(|d| &d.id != id);
            cx.notify();
        }
        cx.emit(i);
    }

    /// A small corner list, above everything on the canvas and pages, that
    /// never takes focus.
    pub(super) fn render_downloads(
        &mut self,
        cw: f32,
        ch: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, gpui::Bounds<gpui::Pixels>)> {
        if self.downloads.is_empty() {
            return None;
        }
        let look = self.look;
        let p = look.palette;
        let shown: Vec<Downloading> = self.downloads.iter().take(3).cloned().collect();
        let more = self.downloads.len().saturating_sub(shown.len());
        let w = 340.;
        let row = |d: &Downloading| if d.got == Got::Held { 120. } else { 56. };
        let h = shown.iter().map(row).sum::<f32>() + if more > 0 { 28. } else { 0. } + 8.;
        let x = cw - w - 16.;
        let y = ch - h - 16.;
        let shell = cx.entity().downgrade();
        let intent = move |i: DownloadIntent| {
            let shell = shell.clone();
            move |_: &mut Window, cx: &mut gpui::App| {
                let _ = shell.update(cx, |this, cx| this.download_intent(i.clone(), cx));
            }
        };
        let rows = shown.into_iter().enumerate().map(|(n, d)| {
            let (glyph, tint) = match &d.got {
                Got::Done => (IconName::Tick, p.status.positive),
                Got::Held | Got::Failed(_) => (IconName::Alert, p.status.warning),
                Got::Stopped => (IconName::Download, p.text.tertiary),
                _ => (IconName::Download, p.accent),
            };
            let frac = match (&d.got, d.total) {
                (Got::Coming | Got::Paused, Some(t)) if t > 0 => {
                    Some((d.received as f32 / t as f32).clamp(0.02, 1.))
                }
                _ => None,
            };
            let id = d.id.clone();
            let actions = div().flex_none().flex().items_center().gap(px(2.));
            let actions = match &d.got {
                Got::Starting | Got::Coming => actions.child(
                    Button::icon(("dl-cancel", n), IconName::Cancel, "Stop downloading")
                        .size(ButtonSize::Regular)
                        .on_click(intent(DownloadIntent::Cancel(id.clone()))),
                ),
                Got::Paused => actions.child(
                    Button::icon(("dl-resume", n), IconName::Play, "Go on")
                        .size(ButtonSize::Regular)
                        .on_click(intent(DownloadIntent::Resume(id.clone()))),
                ),
                Got::Held => actions
                    .w_full()
                    .justify_end()
                    .gap(space::S4)
                    .child(
                        Button::new(("dl-delete", n), "Delete")
                            .kind(ButtonKind::Ghost)
                            .size(ButtonSize::Regular)
                            .on_click(intent(DownloadIntent::Delete(id.clone()))),
                    )
                    .child(
                        Button::new(("dl-keep", n), "Keep")
                            .size(ButtonSize::Regular)
                            .on_click(intent(DownloadIntent::Keep(id.clone()))),
                    ),
                Got::Done => actions
                    .child(
                        Button::icon(("dl-show", n), IconName::Folder, "Show in folder")
                            .size(ButtonSize::Regular)
                            .on_click(intent(DownloadIntent::Show(id.clone()))),
                    )
                    .child(
                        Button::icon(("dl-dismiss", n), IconName::Cancel, "Clear")
                            .size(ButtonSize::Regular)
                            .on_click(intent(DownloadIntent::Dismiss(id.clone()))),
                    ),
                Got::Stopped | Got::Failed(_) => actions.child(
                    Button::icon(("dl-dismiss", n), IconName::Cancel, "Clear")
                        .size(ButtonSize::Regular)
                        .on_click(intent(DownloadIntent::Dismiss(id.clone()))),
                ),
            };
            let held = d.got == Got::Held;
            let (actions, below) = if held {
                (None, Some(actions))
            } else {
                (Some(actions), None)
            };
            let line = div()
                .flex()
                .items_center()
                .gap(space::S8)
                .child(
                    div()
                        .flex_none()
                        .size(px(32.))
                        .rounded(px(9.))
                        .bg(tint.opacity(if look.is_dark() { 0.16 } else { 0.1 }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(glyph).size(px(16.)).color(tint)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .one_line()
                                .text_step(text::CALLOUT)
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if d.got == Got::Stopped {
                                    p.text.secondary
                                } else {
                                    p.text.primary
                                })
                                .child(d.name.clone()),
                        )
                        .child(match frac {
                            Some(f) => div()
                                .flex()
                                .items_center()
                                .gap(space::S6)
                                .child(
                                    div()
                                        .flex_1()
                                        .h(px(3.))
                                        .rounded(px(2.))
                                        .bg(p.separator)
                                        .child(
                                            div().h_full().w(gpui::relative(f)).rounded(px(2.)).bg(
                                                if d.got == Got::Paused {
                                                    p.text.tertiary
                                                } else {
                                                    p.accent
                                                },
                                            ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_step(text::SUBHEAD)
                                        .text_color(p.text.tertiary)
                                        .child(status(&d)),
                                ),
                            // The sentence that matters wraps; it is never cut.
                            None if held => div()
                                .text_step(text::SUBHEAD)
                                .text_color(p.text.secondary)
                                .child(status(&d)),
                            None => div()
                                .one_line()
                                .text_step(text::SUBHEAD)
                                .text_color(match d.got {
                                    Got::Held | Got::Failed(_) => p.status.warning,
                                    _ => p.text.tertiary,
                                })
                                .child(status(&d)),
                        }),
                )
                .children(actions);
            div()
                .h(px(row(&d)))
                .px(space::S8)
                .flex()
                .flex_col()
                .justify_center()
                .gap(space::S6)
                .when(n > 0, |el| el.border_t_1().border_color(p.separator))
                .child(line)
                .children(below)
        });
        let el = div()
            .id("downloads")
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .py(px(4.))
            .rounded(px(14.))
            .bg(if look.is_dark() {
                p.surface.overlay
            } else {
                p.surface.content
            })
            .border_1()
            .border_color(if look.is_dark() {
                p.separator
            } else {
                p.control.border.opacity(0.6)
            })
            .shadow(look.depth(Elevation::Popover))
            .occlude()
            .flex()
            .flex_col()
            .children(rows)
            .when(more > 0, |el| {
                el.child(
                    div()
                        .h(px(28.))
                        .px(space::S8)
                        .flex()
                        .items_center()
                        .border_t_1()
                        .border_color(p.separator)
                        .text_step(text::SUBHEAD)
                        .text_color(p.text.tertiary)
                        .child(format!("{more} more in Downloads")),
                )
            })
            .into_any_element();
        Some((
            el,
            gpui::Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(w), px(h))),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        };
        assert_eq!(status(&d), "4.2 MB of 18 MB");
        d.total = None;
        assert_eq!(status(&d), "4.2 MB so far");
        d.got = Got::Done;
        assert_eq!(status(&d), "In Downloads");
    }
}
