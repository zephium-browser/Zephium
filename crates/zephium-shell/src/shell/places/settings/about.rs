//! This copy of Zephium, and whom it is built on.

use super::*;

/// Where else Zephium is.
const LINKS: [(&str, &str); 5] = [
    ("Website", "https://zephium.app"),
    ("Help", "https://zephium.app/docs"),
    ("GitHub", "https://github.com/zephium-browser/Zephium"),
    ("Discord", "https://discord.gg/tyveTUyEp7"),
    ("YouTube", "https://www.youtube.com/@crynta"),
];

impl Shell {
    /// None where this copy doesn't update itself.
    fn update_state(&self) -> Option<Update> {
        let view = self.everyday.view.as_ref()?;
        Some(*view.updates).filter(|s| *s != Update::Unavailable)
    }

    /// What the updater says, as a sentence and the one thing to do.
    pub(in crate::shell::places) fn update_words(&self) -> (&'static str, Option<&'static str>) {
        match self.update_state() {
            None | Some(Update::Unavailable) => ("Updates are off in this version.", None),
            Some(Update::Idle) if !self.is_on(P::Updates, true) => {
                ("Automatic updates are off.", Some("Look now"))
            }
            Some(Update::Idle | Update::Checking) => ("Checking for updates…", None),
            Some(Update::Available) => ("Downloading update…", None),
            Some(Update::Current) => ("You have the newest version.", Some("Check again")),
            Some(Update::Ready) => ("A newer version is ready.", Some("Quit and update")),
            Some(Update::Failed) => ("Couldn’t check. Are you online?", Some("Try again")),
        }
    }

    pub(in crate::shell::places) fn update_pressed(&mut self, cx: &mut Context<Self>) {
        match self.update_state() {
            // A clean quit puts the new version in place.
            Some(Update::Ready) => crate::request_quit(cx),
            Some(Update::Idle | Update::Current | Update::Failed) => {
                self.browse(Ask::CheckUpdates, cx);
            }
            _ => {}
        }
    }

    pub(super) fn about_parts(&mut self, cx: &mut Context<Self>) -> Vec<Part> {
        let (words, action) = self.update_words();
        let update = self.update_state();
        let turns = action.is_none() && update.is_some();
        let look = cx.look();
        let mark = self.everyday.settings.mark.get_or_insert_with(|| {
            let mark = include_bytes!("../../../../../../packaging/icons/128x128@2x.png");
            crate::media::decode(mark, 256).map(std::sync::Arc::new)
        });
        let links = LINKS.iter().enumerate().map(|(n, (name, url))| {
            Button::new(("elsewhere", n), *name)
                .size(ButtonSize::Small)
                .on_press(act(cx, move |this, window, cx| {
                    this.open_from_place((*url).into(), (*name).into(), window, cx)
                }))
        });
        let who = div()
            .flex()
            .items_center()
            .gap(space::s16())
            .px(space::s12())
            .children(
                mark.clone()
                    .map(|mark| gpui::img(mark).size(size::greeting() / 2.)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::s12())
                    .child(
                        div()
                            .child(
                                div()
                                    .step(text::heading())
                                    .text_color(look.ink.primary)
                                    .child("Zephium"),
                            )
                            .child(
                                div()
                                    .step(text::body())
                                    .text_color(look.ink.tertiary)
                                    .child("A browser and a workspace, for you and your agents."),
                            ),
                    )
                    .child(div().flex().flex_wrap().gap(space::s6()).children(links)),
            );
        let who = vec![(
            "zephium website help docs github discord youtube community".into(),
            who.into_any_element(),
        )];
        let mut version =
            SettingRow::new("version", concat!("Version ", env!("CARGO_PKG_VERSION"))).about(words);
        if turns {
            version = version.control(zephium_ui::parts::RunMark::new(
                zephium_ui::parts::RunState::Working(Turning::Going),
            ));
        } else if let Some(action) = action {
            version = version.control(
                Button::new("update", action)
                    .kind(if action == "Quit and update" {
                        ButtonKind::Main
                    } else {
                        ButtonKind::Usual
                    })
                    .on_press(act(cx, |this, _, cx| this.update_pressed(cx))),
            );
        }
        let mut rows = vec![("version update new".into(), version.into_any_element())];
        if update.is_some() {
            rows.push((
                "look for updates by itself automatic".into(),
                self.switch(
                    P::Updates,
                    "Look for updates",
                    self.is_on(P::Updates, true),
                    "Checks at launch, installs when you quit.",
                    cx,
                ),
            ));
        }
        rows.extend(self.system_row(cx));
        rows.push(self.diagnostics_row(cx));
        let credit = |n: usize, name: &'static str, about: &'static str, url: &'static str| {
            (
                "credits licence license open source thanks".to_owned(),
                SettingRow::new(("credit", n), name)
                    .about(about)
                    .control(
                        Button::icon(("credit-open", n), Sign::Link, format!("Open {name}"))
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |this, window, cx| {
                                this.open_from_place(url.into(), name.into(), window, cx)
                            })),
                    )
                    .into_any_element(),
            )
        };
        let mut thanks = vec![self.licences_row(cx)];
        thanks.push(credit(
            0,
            "Icons by 480 Design",
            "Solar, linear style, with changes. Creative Commons Attribution 4.0.",
            "https://creativecommons.org/licenses/by/4.0/",
        ));
        thanks.push(credit(
            1,
            "Geist by Vercel",
            "The typeface of Zephium. SIL Open Font License 1.1.",
            "https://openfontlicense.org/",
        ));
        thanks.push(credit(
            2,
            "GPUI by Zed Industries",
            "Draws every part of this window. Apache License 2.0.",
            "https://www.gpui.rs/",
        ));
        thanks.push(credit(
            3,
            "Filter lists by EasyList and uBlock Origin",
            "What blocks ads and trackers. Creative Commons BY-SA 3.0 and GPL 3.0.",
            "https://easylist.to/",
        ));
        thanks.push(credit(
            4,
            "Towns by GeoNames",
            "Where a town lies and what time it is there. Creative Commons Attribution 4.0.",
            "https://www.geonames.org/",
        ));
        vec![
            Part::new("", who).bare(),
            Part::new("", rows),
            Part::new("Built on the work of others", thanks),
        ]
    }
}
