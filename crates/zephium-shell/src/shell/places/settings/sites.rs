//! Every site that has something of its own: what it may do, what it keeps
//! here, and whether the agent reads it. One place for each.

use super::*;
use std::collections::BTreeMap;
use zephium_core::blocker::BlockerSite;
use zephium_core::browsing_data::EngineSite;
use zephium_core::permissions::{
    PageOrigin, RememberedPagePermission as Decision, SitePermission, SitePermissionKind as Kind,
};
use zephium_host::settings::rules::Access;
use zephium_host::sites::SiteAsk;
use zephium_ui::parts::ListRow;

/// How many sites are drawn at once; the line above finds the rest.
const SHOWN: usize = 40;

/// What a site can be let do, in words, and what stands for undecided.
const KINDS: &[(Kind, &str, &str)] = &[
    (Kind::Camera, "Camera", "Ask"),
    (Kind::Microphone, "Microphone", "Ask"),
    (Kind::Geolocation, "Location", "Ask"),
    (Kind::Downloads, "Downloads", "When you start them"),
    (Kind::Popups, "Pop-up windows", "Not allowed"),
    (Kind::Notifications, "Notifications", "Ask"),
    #[cfg(windows)]
    (Kind::ClipboardRead, "Read the clipboard", "Ask"),
    #[cfg(windows)]
    (Kind::Midi, "MIDI devices", "Ask"),
    #[cfg(windows)]
    (Kind::Sensors, "Motion sensors", "Ask"),
    #[cfg(windows)]
    (Kind::LocalFonts, "Fonts on this computer", "Ask"),
];

#[derive(Default)]
pub(super) struct State {
    line: Option<(Entity<InputState>, gpui::Subscription)>,
    /// The site that is unfolded.
    open: Option<String>,
    /// Those that only keep cookies are listed too.
    cookies: bool,
    /// Whose cookies are here, as last told, and whether that was all.
    stored: Option<(std::sync::Arc<[EngineSite]>, bool)>,
    /// What is decided for sites could not be read.
    unread: bool,
}

impl State {
    /// Folds the open site. False when none was.
    pub(super) fn fold(&mut self) -> bool {
        self.open.take().is_some()
    }
}

/// What is known of one site.
#[derive(Default)]
struct Site {
    given: Vec<SitePermission>,
    ads: bool,
    agent: Option<Access>,
}

impl Site {
    fn decided(&self, kind: Kind) -> Option<Decision> {
        let of = self.given.iter().find(|given| given.kind == kind);
        of.map(|given| given.decision)
    }

    /// The little there is to say, each part a phrase of its own.
    fn phrases(&self) -> Vec<String> {
        let mut said: Vec<String> = Vec::new();
        for given in &self.given {
            let what = super::super::settings_owned::what(given);
            if !said.contains(&what) {
                said.push(what);
            }
        }
        if self.ads {
            said.push("Shows ads".into());
        }
        match self.agent {
            Some(Access::Never) => said.push("Agent blocked".into()),
            Some(_) => said.push("Agent allowed".into()),
            None => {}
        }
        said
    }
}

/// The addresses a decision about a site is kept for: a site is asked about
/// by its exact address, and people write it without the www.
fn origins(site: &str, given: &[SitePermission], kind: Kind, allows: bool) -> Vec<PageOrigin> {
    let mut all: Vec<_> = given
        .iter()
        .filter(|given| given.kind == kind)
        .map(|given| given.origin.clone())
        .collect();
    if allows {
        for name in [site.to_owned(), format!("www.{site}")] {
            all.extend(PageOrigin::parse_exact(&format!("https://{name}")).ok());
        }
    }
    all.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    all.dedup();
    all
}

impl Shell {
    /// Asks for what is decided for sites.
    pub(in crate::shell::places) fn read_sites(&mut self, cx: &mut Context<Self>) {
        self.browse_then(
            Ask::Site(SiteAsk::List),
            |this, done, _| this.everyday.settings.sites.unread = done.is_err(),
            cx,
        );
    }

    fn known_sites(&self) -> BTreeMap<String, Site> {
        let mut sites = BTreeMap::<String, Site>::new();
        let Some(view) = &self.everyday.view else {
            return sites;
        };
        for given in view.sites.value.grants.iter() {
            let name = crate::media::site(given.origin.as_str())
                .unwrap_or_else(|| given.origin.as_str().to_owned());
            sites.entry(name).or_default().given.push(given.clone());
        }
        for site in view.sites.value.exceptions.iter() {
            let name = site.as_str();
            let name = name.strip_prefix("www.").unwrap_or(name);
            sites.entry(name.to_owned()).or_default().ads = true;
        }
        for (site, access) in &self.rules().sites {
            sites.entry(site.clone()).or_default().agent = Some(*access);
        }
        sites
    }

    pub(super) fn site_parts(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Part> {
        let mut sites = self.known_sites();
        let find = self.site_line(window, cx);
        let written = find.read(cx).value().trim().to_lowercase();
        let place = &self.everyday.settings.sites;
        let (open, unread) = (place.open.clone(), place.unread);
        if let Some(open) = &open {
            sites.entry(open.clone()).or_default();
        }
        let line = SettingRow::new("a-site", "Find a site").control(TextField::new(
            &find,
            "Find or add a site",
            size::kept() * 1.7,
        ));
        let mut top: Vec<Row> = vec![(
            "sites permissions camera microphone location notifications pop-up windows downloads \
             clipboard sensors fonts ads cookies agent access allow block"
                .into(),
            line.into_any_element(),
        )];
        let rules = self.rules();
        top.push(self.other_sites_row(&rules, cx));

        let fits = |name: &str| written.is_empty() || name.contains(&written);
        let mut rows: Vec<Row> = Vec::new();
        let count = sites.keys().filter(|name| fits(name)).count();
        for (n, (name, site)) in sites
            .iter()
            .filter(|(n, _)| fits(n))
            .take(SHOWN)
            .enumerate()
        {
            let said = site.phrases();
            let words = format!("sites {name} {}", said.join(" "));
            rows.push((
                words,
                self.site_row(n, name, site, open.as_ref() == Some(name), cx),
            ));
        }
        if count > SHOWN {
            rows.push(note(
                "more-sites",
                format!("{} more. Write a name to find one.", count - SHOWN),
            ));
        }
        if rows.is_empty() && !written.is_empty() {
            rows.push(note(
                "no-such-site",
                "Not listed. Press Return to add it.".into(),
            ));
        } else if rows.is_empty() && !unread {
            rows.push((
                "sites decided".into(),
                SettingRow::new("no-sites", "No custom site settings")
                    .about("Sites appear here when you allow or block something.")
                    .into_any_element(),
            ));
        }
        if unread {
            // None listed is then not the same as none decided.
            let again = Button::new("sites-again", "Try again")
                .size(ButtonSize::Small)
                .on_press(act(cx, |this, _, cx| this.read_sites(cx)));
            let said = SettingRow::new("sites-unread", "Couldn’t read your site settings");
            let words = "sites decided permissions try again".into();
            rows.insert(0, (words, said.control(again).into_any_element()));
        }
        // It says nothing is wrong, for nothing is: only not everything is known.
        let partly = (self.everyday.view.as_ref()).is_some_and(|v| v.sites.value.grants_partly);
        if partly && written.is_empty() {
            rows.push(note(
                "sites-later",
                "Some sites are listed only once a page has been open.".into(),
            ));
        }
        let mut parts = vec![
            Part::new("", top),
            Part::new("Sites with custom settings", rows).close(),
        ];
        parts.push(self.cookie_part(&sites, &written, cx));
        parts
    }

    /// Narrows the list as it is written in. Only Return adds a site: leaving
    /// the line for a row must not move that row.
    fn site_line(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some((line, _)) = &self.everyday.settings.sites.line {
            return line.clone();
        }
        let line = cx.new(|cx| InputState::new(window, cx).placeholder("example.com"));
        let sub = cx.subscribe_in(&line, window, |this, line, e: &InputEvent, w, cx| match e {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => {
                let words = line.read(cx).value().trim().to_owned();
                if this.open_site(&words, cx) {
                    line.update(cx, |line, cx| line.set_value("", w, cx));
                }
            }
            _ => {}
        });
        self.everyday.settings.sites.line = Some((line.clone(), sub));
        line
    }

    /// Return in the line: the site it names is unfolded, known or not.
    fn open_site(&mut self, words: &str, cx: &mut Context<Self>) -> bool {
        if words.is_empty() {
            return false;
        }
        let words = words.to_lowercase();
        let known = self.known_sites();
        let mut near = known.keys().filter(|name| name.contains(&words));
        let site = match (near.next(), near.next()) {
            (Some(one), None) if !words.contains('.') => Some(one.clone()),
            _ => self.written_site(&words, cx),
        };
        let found = site.is_some();
        if found {
            self.everyday.settings.sites.open = site;
        }
        cx.notify();
        found
    }

    fn site_row(
        &self,
        n: usize,
        name: &str,
        site: &Site,
        open: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let url = format!("https://{name}/");
        let here = name.to_owned();
        let head = ListRow::new(("site", n), name.to_owned())
            .lead(self.site_lead(&url, name).draw(look.ink.secondary, &look))
            .detail(if open {
                String::new()
            } else {
                site.phrases().join(" · ")
            })
            .end(
                Glyph::new(if open { Sign::Down } else { Sign::Next })
                    .size(size::icon_s())
                    .color(look.ink.tertiary),
            )
            .on_press(act(cx, move |this, _, cx| {
                let open = &mut this.everyday.settings.sites.open;
                *open = (open.as_ref() != Some(&here)).then(|| here.clone());
                cx.notify();
            }));
        let head = div().px(space::s2()).child(head);
        if !open {
            return head.into_any_element();
        }
        div()
            .flex()
            .flex_col()
            .child(head)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::s4())
                    .pb(space::s8())
                    // Under the name, not under the mark before it.
                    .pl(space::s24())
                    .children(self.site_controls(name, site, cx)),
            )
            .into_any_element()
    }

    /// Everything one site is asked about, each with what it is now.
    fn site_controls(&self, name: &str, site: &Site, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        for (i, (kind, label, usual)) in KINDS.iter().enumerate() {
            let now = site.decided(*kind);
            let choices: &[(&'static str, Option<Decision>)] = if *kind == Kind::Popups {
                &[("Not allowed", None), ("Allowed", Some(Decision::Allow))]
            } else if *kind == Kind::Downloads {
                // A file nobody asked for is always asked about, so there is
                // nothing more to allow.
                &[
                    ("When you start them", None),
                    ("Never", Some(Decision::Deny)),
                ]
            } else {
                &[
                    ("Ask", None),
                    ("Allowed", Some(Decision::Allow)),
                    ("Not allowed", Some(Decision::Deny)),
                ]
            };
            let now = now.filter(|now| *kind != Kind::Downloads || *now == Decision::Deny);
            let word = match now {
                Some(Decision::Deny) if *kind == Kind::Downloads => "Never",
                Some(Decision::Allow) => "Allowed",
                Some(Decision::Deny) => "Not allowed",
                None => usual,
            };
            let choices = choices.iter().map(|(word, decision)| {
                let (name, given) = (name.to_owned(), site.given.clone());
                let (kind, decision) = (*kind, *decision);
                (
                    *word,
                    decision == now,
                    act(cx, move |this, _, cx| {
                        let to = origins(&name, &given, kind, decision.is_some());
                        this.let_site(to, kind, decision, cx)
                    }),
                )
            });
            rows.push(plain(
                ("site-may", i),
                *label,
                choice(("site-may-menu", i), word, choices.collect::<Vec<_>>()),
            ));
        }
        for (i, link) in site.given.iter().filter(|g| g.scheme.is_some()).enumerate() {
            let back = link.clone();
            rows.push(plain(
                ("site-link", i),
                super::super::settings_owned::what(link),
                Button::new(("site-link-forget", i), "Ask again")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, _, cx| {
                        this.browse(Ask::Site(SiteAsk::Revoke(back.clone())), cx)
                    })),
            ));
        }
        let all = self
            .everyday
            .view
            .as_ref()
            .is_some_and(|v| v.sites.value.enabled);
        let blocks = "Block ads and trackers";
        let (weak, ads) = (cx.weak_entity(), name.to_owned());
        rows.push(plain(
            "site-ads",
            if all {
                blocks
            } else {
                "Block ads and trackers (off everywhere)"
            },
            Switch::new("site-ads-switch", blocks, all && !site.ads)
                .disabled(!all)
                .on_change(move |on, _, cx| {
                    let _ = weak.update(cx, |this, cx| this.site_ads(&ads, !on, cx));
                }),
        ));
        rows.push(plain(
            "site-agent",
            "The agent",
            self.reading_picker(name, site.agent, cx),
        ));
        let gone = name.to_owned();
        rows.push(plain(
            "site-data",
            "Cookies and data",
            Button::new("site-data-clear", "Remove…")
                .on_press(act(cx, move |this, w, cx| this.remove_site(&gone, w, cx))),
        ));
        rows
    }

    /// Keeps one decision for every address of a site, one after another:
    /// each is looked at before it is changed.
    pub(in crate::shell) fn let_site(
        &mut self,
        mut to: Vec<PageOrigin>,
        kind: Kind,
        decision: Option<Decision>,
        cx: &mut Context<Self>,
    ) {
        let Some(origin) = to.pop() else { return };
        let profile = self.store.scope().0.profile;
        self.browse_then(
            Ask::Site(SiteAsk::Inspect(origin.clone())),
            move |this, done, cx| {
                if this.store.scope().0.profile != profile {
                    return;
                }
                if let Err(words) = done {
                    this.notice(words, cx);
                    return;
                }
                this.browse_then(
                    Ask::Site(SiteAsk::Permission {
                        origin,
                        kind,
                        decision,
                    }),
                    move |this, done, cx| match done {
                        _ if this.store.scope().0.profile != profile => {}
                        Ok(()) => this.let_site(to, kind, decision, cx),
                        Err(words) => this.notice(words, cx),
                    },
                    cx,
                );
            },
            cx,
        );
    }

    fn site_ads(&mut self, name: &str, show: bool, cx: &mut Context<Self>) {
        let Some(view) = &self.everyday.view else {
            return;
        };
        let paused = view.sites.value.exceptions.clone();
        for host in [name.to_owned(), format!("www.{name}")] {
            let Some(site) = BlockerSite::from_url(&format!("https://{host}/")) else {
                continue;
            };
            if paused.contains(&site) != show {
                let ask = if show {
                    SiteAsk::Pause(site)
                } else {
                    SiteAsk::Resume(site)
                };
                self.browse(Ask::Site(ask), cx);
            }
        }
    }

    /// Those who only left cookies: many, and nothing was decided about them,
    /// so they are listed when asked for.
    fn cookie_part(
        &self,
        known: &BTreeMap<String, Site>,
        written: &str,
        cx: &Context<Self>,
    ) -> Part {
        let place = &self.everyday.settings.sites;
        let shows = place.cookies && place.stored.is_some();
        let words = "cookies storage site data stored sign out";
        let about = match (&place.stored, shows) {
            (Some((_, true)), true) => "This list may be incomplete.",
            _ => "Removing them signs you out.",
        };
        let mut rows = vec![(
            words.to_owned(),
            SettingRow::new("cookie-sites", "Cookies from other sites")
                .about(about)
                .control(
                    Button::new("cookie-sites-show", if shows { "Hide" } else { "Show" })
                        .on_press(act(cx, move |this, _, cx| this.show_cookies(!shows, cx))),
                )
                .into_any_element(),
        )];
        let Some((stored, _)) = place.stored.as_ref().filter(|_| shows) else {
            return Part::new("Cookies", rows);
        };
        let others = stored
            .iter()
            .filter(|s| !known.contains_key(&s.name) && s.name.contains(written));
        let count = others.clone().count();
        let look = cx.look();
        for (n, site) in others.take(SHOWN).enumerate() {
            let url = format!("https://{}/", site.name);
            let gone = site.name.clone();
            let row = SettingRow::new(("cookie-site", n), site.name.clone())
                .lead(
                    self.site_lead(&url, &site.name)
                        .draw(look.ink.secondary, &look),
                )
                .control(
                    Button::new(("cookie-site-clear", n), "Remove…")
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |this, w, cx| this.remove_site(&gone, w, cx))),
                );
            rows.push((format!("{words} {}", site.name), row.into_any_element()));
        }
        if count == 0 {
            rows.push(note("no-cookies", "No other site has cookies here.".into()));
        } else if count > SHOWN {
            let left = count - SHOWN;
            rows.push(note(
                "more-cookies",
                format!("{left} more. Write a name to find one."),
            ));
        }
        Part::new("Cookies", rows)
    }

    fn show_cookies(&mut self, show: bool, cx: &mut Context<Self>) {
        self.everyday.settings.sites.cookies = show;
        cx.notify();
        if !show {
            return;
        }
        self.browse_then(
            Ask::Site(SiteAsk::StoredSites),
            |this, done, cx| {
                if let Err(words) = done {
                    this.everyday.settings.sites.cookies = false;
                    this.notice(words, cx);
                    return;
                }
                let told = this.everyday.view.as_ref();
                this.everyday.settings.sites.stored =
                    told.and_then(|v| v.sites.value.stored.clone());
            },
            cx,
        );
    }

    pub(super) fn forget_cookies_of(&mut self, site: &str) {
        if let Some((stored, _)) = &mut self.everyday.settings.sites.stored {
            *stored = stored.iter().filter(|s| s.name != site).cloned().collect();
        }
    }
}

#[cfg(debug_assertions)]
impl Shell {
    /// Unfolds a site and lists the rest, as presses would.
    pub fn look_at_one_site(&mut self, site: &str, cx: &mut Context<Self>) {
        let told = self.everyday.view.as_ref();
        let stored = told.and_then(|v| v.sites.value.stored.clone());
        let place = &mut self.everyday.settings.sites;
        (place.open, place.cookies, place.stored) = (Some(site.into()), true, stored);
        cx.notify();
    }
}

/// One line under a site: a word and what it is.
fn plain(
    id: impl Into<gpui::ElementId>,
    name: impl Into<SharedString>,
    control: impl IntoElement,
) -> AnyElement {
    SettingRow::new(id, name)
        .control(control)
        .into_any_element()
}

pub(super) fn note(id: &'static str, words: String) -> Row {
    (String::new(), SettingRow::new(id, words).into_any_element())
}

#[test]
fn a_decision_reaches_the_address_a_site_really_has() {
    let of = |url: &str| PageOrigin::parse_exact(url).unwrap();
    let given = [SitePermission {
        origin: of("http://example.com:8080"),
        kind: Kind::Camera,
        decision: Decision::Deny,
        scheme: None,
    }];
    let names = |all: Vec<PageOrigin>| {
        all.iter()
            .map(|o| o.as_str().trim_end_matches('/').to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(origins("example.com", &given, Kind::Camera, true)),
        [
            "http://example.com:8080",
            "https://example.com",
            "https://www.example.com"
        ]
    );
    // Taking it back touches only what was kept.
    assert_eq!(
        names(origins("example.com", &given, Kind::Camera, false)),
        ["http://example.com:8080"]
    );
    assert!(origins("example.com", &given, Kind::Microphone, false).is_empty());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_that_could_not_be_read_are_not_said_to_be_none() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            b.update(|s, w, cx| {
                let said = |s: &mut Shell, w: &mut Window, cx: &mut Context<Shell>| {
                    let parts = s.site_parts(w, cx);
                    let rows = parts.iter().flat_map(|part| part.rows.iter());
                    rows.map(|(words, _)| words.clone()).collect::<Vec<_>>()
                };
                let none = "sites decided";
                assert!(said(s, w, cx).iter().any(|words| words == none));
                s.everyday.settings.sites.unread = true;
                let said = said(s, w, cx);
                assert!(!said.iter().any(|words| words == none));
                assert!(said.iter().any(|words| words.ends_with("try again")));
            })
        })
    }
}
