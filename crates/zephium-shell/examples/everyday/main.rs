//! Pictures of settings, history, bookmarks, downloads, the profile menu, the
//! first start and stopped pages, from a made-up browser and a profile that is
//! thrown away. Every list is read through the real owners.
//! `cargo run -p zephium-shell --example everyday -- <dir> [name] [light|dark|both] [narrow]`

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{ensure, Context as _};
use gpui::*;
use zephium_core::permissions::{
    PageOrigin, RememberedPagePermission, SitePermission, SitePermissionKind,
};
use zephium_core::ports::engine::{NavigationBlockReason, NavigationFailureReason as Why};
use zephium_core::preferences::{Preference, PreferenceValue};
use zephium_core::profiles::{ProfileAvatar, ProfileAvatarStyle};
use zephium_host::bookmarks::{BookmarkAsk, Browser};
use zephium_host::cards::Profile;
use zephium_host::contract::{Ask, Outcome, PageState};
use zephium_host::history::HistoryAsk;
use zephium_host::page_tools::{PagePassage, PageRole, PageState as Tools, Reading};
use zephium_host::product::{App, CardId, Intent, Open, Origin, ResourceId};
use zephium_host::profiles::ProfileAsk;
use zephium_host::settings::SettingChange;
use zephium_shell::ask::Question;
use zephium_shell::downloads::{Downloading, Got};
use zephium_shell::model::Product;
use zephium_shell::pages::{PageEvent, StandIn};
use zephium_shell::places::{Panel, SettingsGroup as Group, StartStep as Step};
use zephium_shell::{Chrome, Shell};
use zephium_ui::Appearance;

const MADE_UP: &str = "ZEPHIUM_MADE_UP_BROWSERS";

const SITES: [(&str, &str, u32); 12] = [
    ("https://news.example/", "The morning briefing", 0xC8553D),
    (
        "https://maps.example/lisbon",
        "Lisbon to Sintra by train",
        0x3C7A57,
    ),
    (
        "https://shop.example/desk/walnut",
        "Walnut desk, 160 cm",
        0x8A5A2B,
    ),
    (
        "https://docs.example/gpui/layout",
        "Elements and layout",
        0x2F5D8C,
    ),
    ("https://mail.example/inbox", "Inbox (3)", 0x4A6FA5),
    (
        "https://recipes.example/caldo-verde",
        "Caldo verde, the way my aunt makes it",
        0x5C7F3A,
    ),
    (
        "https://video.example/watch?v=12",
        "Building fast native apps",
        0xB23A48,
    ),
    ("https://code.example/pulls", "Pull requests", 0x24292F),
    ("https://calendar.example/week", "This week", 0x2B6CB0),
    ("https://bank.example/accounts", "Accounts", 0x27474E),
    (
        "https://music.example/album/fado",
        "Fado em Si Bemol",
        0x6B4E71,
    ),
    (
        "https://travel.example/hotels?city=lisbon",
        "Quiet hotels in Alfama with a view of the river and breakfast included",
        0xD08C2E,
    ),
];

/// More pages that begin with the same two letters: two the person was on, and
/// one opened on the canvas. Their front page is an app.
const MORE: [(&str, &str, u32); 4] = [
    (
        "https://walks.example/murals",
        "Murals of Lisbon, a walk",
        0x9C4A2F,
    ),
    (
        "https://news.example/museums-free-on-sunday",
        "Museums that are free on Sunday",
        0xC8553D,
    ),
    (
        "https://museum.example/tickets",
        "Museum of Fado, tickets",
        0x2E6F73,
    ),
    ("https://music.example/", "Music", 0x6B4E71),
];

/// A Chrome folder with two profiles, written as Chrome writes it.
fn make_up(home: &Path) -> anyhow::Result<()> {
    let root = home.join("Library/Application Support/Google/Chrome");
    let default = root.join("Default");
    std::fs::create_dir_all(&default)?;
    std::fs::create_dir_all(root.join("Profile 1"))?;
    std::fs::write(
        root.join("Local State"),
        r#"{"profile":{"info_cache":{"Default":{"name":"Anna"},"Profile 1":{"name":"Work"}}}}"#,
    )?;
    let link = |n: usize| {
        let (url, name, _) = SITES[n % SITES.len()];
        format!(r#"{{"type":"url","name":"{name}","url":"{url}"}}"#)
    };
    let folder = |name: &str, inside: &[usize]| {
        let inside: Vec<_> = inside.iter().map(|n| link(*n)).collect();
        format!(
            r#"{{"type":"folder","name":"{name}","children":[{}]}}"#,
            inside.join(",")
        )
    };
    let bar = [
        folder("Lisbon in May", &[1, 11, 5]),
        folder("The new flat", &[2, 9]),
        link(0),
        link(3),
        link(8),
        link(10),
    ];
    let bookmarks = format!(
        r#"{{"roots":{{"bookmark_bar":{{"type":"folder","name":"Bar","children":[{}]}}}},"version":1}}"#,
        bar.join(",")
    );
    std::fs::write(default.join("Bookmarks"), &bookmarks)?;
    std::fs::write(root.join("Profile 1/Bookmarks"), &bookmarks)?;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs() as i64;
    let mut sql = String::from(
        "CREATE TABLE urls(id INTEGER PRIMARY KEY, url TEXT, title TEXT);\
         CREATE TABLE visits(id INTEGER PRIMARY KEY, url INTEGER, visit_time INTEGER);",
    );
    for (n, (url, name, _)) in SITES.iter().enumerate() {
        sql += &format!("INSERT INTO urls VALUES({}, '{url}', '{name}');", n + 1);
    }
    for (n, (url, name, _)) in MORE[..2].iter().enumerate() {
        let id = SITES.len() + n + 1;
        let chrome = (now - 20 * 86_400 - n as i64 * 5_000 + 11_644_473_600) * 1_000_000;
        sql += &format!(
            "INSERT INTO urls VALUES({id}, '{url}', '{name}');\
             INSERT INTO visits(url, visit_time) VALUES({id}, {chrome});"
        );
    }
    for n in 0..260i64 {
        // A morning, an afternoon and an evening, for about three weeks.
        let at = now - n * 6_300 - (n * n % 17) * 160;
        let chrome = (at + 11_644_473_600) * 1_000_000;
        let url = (n * 7 + n / 4) % SITES.len() as i64 + 1;
        sql += &format!("INSERT INTO visits(url, visit_time) VALUES({url}, {chrome});");
    }
    let made = std::process::Command::new("sqlite3")
        .arg(default.join("History"))
        .arg(sql)
        .status()
        .context("sqlite3 is needed to make up a history")?;
    ensure!(made.success(), "the made-up history was refused");
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Shot {
    Settings(Group),
    SettingsFind(&'static str),
    /// With an extension that waits to be added.
    ExtensionReview,
    KeysListen,
    KeysClash,
    History,
    HistoryFind(&'static str),
    HistoryForgot,
    HistoryTimes,
    HistoryClear,
    HistoryNone,
    Bookmarks,
    BookmarksFolder,
    BookmarksRename,
    BookmarksNone,
    Downloads,
    DownloadsNone,
    Person,
    PersonSpaces,
    Start(Step),
    StartBrought,
    StartApps,
    /// An example written in the field.
    StartTyped,
    /// Between two steps, part of the way in hundredths.
    StartBetween,
    /// The mark it opens with, and on its way.
    StartOpens,
    Stopped(&'static str),
    /// A page open in front, and what is done with it.
    Page(&'static str),
    /// Words in the field, over the canvas.
    Field(&'static str),
    /// Several profiles, and what is done with them.
    Profiles(&'static str),
    /// A window that keeps nothing.
    Private(&'static str),
    /// The saved passwords, and the questions about them on a page.
    Passwords(&'static str),
}

impl Shot {
    fn name(self) -> String {
        match self {
            Self::Settings(g) => format!("settings-{g:?}").to_lowercase(),
            Self::SettingsFind(w) => format!("settings-find-{w}"),
            Self::ExtensionReview => "settings-extensions-review".into(),
            Self::HistoryTimes => "history-times".into(),
            Self::StartTyped => "start-try-typed".into(),
            Self::StartBetween => "start-between".into(),
            Self::StartOpens => "start-opens".into(),
            Self::KeysListen => "settings-keys-listening".into(),
            Self::KeysClash => "settings-keys-clash".into(),
            Self::History => "history".into(),
            Self::HistoryFind(w) => format!("history-find-{w}"),
            Self::HistoryForgot => "history-forgot".into(),
            Self::HistoryClear => "history-clear".into(),
            Self::HistoryNone => "history-none".into(),
            Self::Bookmarks => "bookmarks".into(),
            Self::BookmarksFolder => "bookmarks-folder".into(),
            Self::BookmarksRename => "bookmarks-rename".into(),
            Self::BookmarksNone => "bookmarks-none".into(),
            Self::Downloads => "downloads-place".into(),
            Self::DownloadsNone => "downloads-none".into(),
            Self::Person => "person".into(),
            Self::PersonSpaces => "person-spaces".into(),
            Self::Start(s) => format!("start-{s:?}").to_lowercase(),
            Self::StartBrought => "start-brought".into(),
            Self::StartApps => "start-apps-brought".into(),
            Self::Stopped(w) => format!("stopped-{w}"),
            Self::Page(w) => format!("page-{w}"),
            Self::Field(w) => format!("field-{}", w.replace(['.', ' '], "-")),
            Self::Profiles(w) => format!("profiles-{w}"),
            Self::Private(w) => format!("private-{w}"),
            Self::Passwords(w) => format!("passwords-{w}"),
        }
    }
    /// Shown as on the first day, with nothing brought over yet.
    fn bare(self) -> bool {
        matches!(
            self,
            Self::HistoryNone
                | Self::BookmarksNone
                | Self::DownloadsNone
                | Self::Start(_)
                | Self::StartBrought
                | Self::StartApps
                | Self::StartTyped
                | Self::StartBetween
                | Self::StartOpens
                | Self::Profiles(_)
                | Self::Private(_)
                | Self::Passwords(_)
        )
    }
    fn private(self) -> bool {
        matches!(self, Self::Private(_))
    }
}

const ALL: &[Shot] = &[
    Shot::Settings(Group::General),
    Shot::Settings(Group::Look),
    Shot::Settings(Group::Search),
    Shot::Settings(Group::Privacy),
    Shot::Settings(Group::Agent),
    Shot::Settings(Group::Extensions),
    Shot::ExtensionReview,
    Shot::Settings(Group::Keys),
    Shot::Settings(Group::About),
    Shot::SettingsFind("memory"),
    Shot::SettingsFind("zzz"),
    Shot::KeysListen,
    Shot::KeysClash,
    Shot::History,
    Shot::HistoryFind("lisbon"),
    Shot::HistoryFind("zzz"),
    Shot::HistoryTimes,
    Shot::HistoryForgot,
    Shot::HistoryClear,
    Shot::HistoryNone,
    Shot::Bookmarks,
    Shot::BookmarksFolder,
    Shot::BookmarksRename,
    Shot::BookmarksNone,
    Shot::Downloads,
    Shot::DownloadsNone,
    Shot::Person,
    Shot::PersonSpaces,
    Shot::Start(Step::Bring),
    Shot::Start(Step::Apps),
    Shot::Start(Step::Try),
    Shot::StartBrought,
    Shot::StartApps,
    Shot::StartTyped,
    Shot::StartBetween,
    Shot::StartOpens,
    Shot::Stopped("offline"),
    Shot::Stopped("no-site"),
    Shot::Stopped("silent"),
    Shot::Stopped("slow"),
    Shot::Stopped("insecure"),
    Shot::Stopped("harmful"),
    Shot::Stopped("tracker"),
    Shot::Stopped("other"),
    Shot::Stopped("crashed"),
    Shot::Stopped("certificate"),
    Shot::Page("open"),
    Shot::Page("hover"),
    Shot::Page("loading"),
    Shot::Page("sound"),
    Shot::Page("insecure"),
    Shot::Page("site"),
    Shot::Page("site-clear"),
    Shot::Page("menu"),
    Shot::Page("find"),
    Shot::Page("find-none"),
    Shot::Page("reader"),
    Shot::Page("source"),
    Shot::Page("beside"),
    Shot::Page("address"),
    Shot::Field("mu"),
    Shot::Field("lisbon"),
    Shot::Field("travel.example"),
    Shot::Profiles("one"),
    Shot::Profiles("list"),
    Shot::Profiles("new"),
    Shot::Profiles("change"),
    Shot::Profiles("remove"),
    Shot::Profiles("menu"),
    Shot::Private("canvas"),
    Shot::Private("page"),
    Shot::Private("menu"),
    Shot::Private("field"),
    Shot::Private("settings"),
    Shot::Passwords("none"),
    Shot::Passwords("list"),
    Shot::Passwords("shown"),
    Shot::Passwords("removed"),
    Shot::Passwords("save"),
    Shot::Passwords("change"),
    Shot::Passwords("choose"),
];

fn main() -> anyhow::Result<()> {
    if std::env::var_os(MADE_UP).is_none() {
        // The folder is named before anything reads it.
        let home = tempfile::tempdir()?;
        make_up(home.path())?;
        let run = std::process::Command::new(std::env::current_exe()?)
            .args(std::env::args_os().skip(1))
            .env(MADE_UP, home.path())
            .status()?;
        ensure!(run.success(), "the pictures were not made");
        return Ok(());
    }
    let args: Vec<String> = std::env::args().collect();
    let dir = PathBuf::from(args.get(1).context("say where the pictures go")?);
    let only = args.get(2).cloned().unwrap_or_else(|| "all".into());
    let looks = match args.get(3).map(String::as_str) {
        Some("light") => vec![Appearance::Light],
        Some("dark") => vec![Appearance::Dark],
        _ => vec![Appearance::Light, Appearance::Dark],
    };
    let narrow = args.get(4).is_some_and(|a| a == "narrow");
    std::fs::create_dir_all(&dir)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let _guard = runtime.enter();
    for &shot in ALL {
        if only != "all" && !shot.name().starts_with(&only) {
            continue;
        }
        for &look in &looks {
            // An ordinary profile in a folder that is thrown away: a private
            // one would keep no history to look at.
            let (private, temp) = zephium_host::ProfileDirectory::throwaway()?;
            drop(private);
            let home = zephium_host::ProfileDirectory::open(temp.path().to_owned())?;
            let profile = runtime.block_on(Profile::prepare(home))?;
            let (inside, _gone) = zephium_host::ProfileDirectory::throwaway()?;
            let private = match shot.private() {
                true => Some(runtime.block_on(profile.private(inside))?),
                false => None,
            };
            let shown = private.as_ref().unwrap_or(&profile);
            let made = runtime.block_on(prepare(shown, &profile, shot, look));
            let drawn = made.and_then(|(product, writer, page)| {
                let drawn = render(&dir, shot, look, narrow, product, page);
                ensure!(runtime.block_on(writer.finish()), "could not save");
                drawn
            });
            let closed = runtime.block_on(async {
                let inside = match private {
                    Some(private) => private.close().await,
                    None => true,
                };
                profile.close().await && inside
            });
            drawn.with_context(|| shot.name())?;
            ensure!(closed, "could not close the profile");
        }
    }
    Ok(())
}

async fn settle<T>(
    receipt: Result<tokio::sync::oneshot::Receiver<Result<T, &'static str>>, &'static str>,
) -> anyhow::Result<T> {
    receipt
        .map_err(anyhow::Error::msg)?
        .await?
        .map_err(anyhow::Error::msg)
}

/// Two more profiles, one of them with a face of its own.
async fn others(profile: &Profile) -> anyhow::Result<()> {
    for name in ["Studio Norte", "Teaching"] {
        settle(profile.profiles.ask(ProfileAsk::Create(name.into()))).await?;
    }
    let rows = profile.profiles.latest().value.profiles.clone();
    for (n, p) in rows.iter().enumerate().skip(1) {
        let face = ProfileAvatar {
            style: if n == 1 {
                ProfileAvatarStyle::Initials
            } else {
                ProfileAvatarStyle::Symbol
            },
            color: if n == 1 { 6 } else { 9 },
            symbol: 9,
            revision: 0,
        };
        settle(profile.profiles.ask(ProfileAsk::Avatar(p.id, face, None))).await?;
    }
    Ok(())
}

/// Passwords of made-up people, in the made-up store of a throwaway profile.
async fn passwords(profile: &Profile) -> anyhow::Result<()> {
    use zephium_core::sign_in::{SignIn, SignInSite};
    use zephium_host::passwords::PasswordAsk;
    let site = |name: &str| {
        SignInSite::parse(&format!("https://{name}")).context("a site that can't be signed in to")
    };
    for (at, name) in [
        ("calls.example", "ana.moura"),
        ("travel.example", "studio"),
        ("music.example", "ana@alfama.example"),
        ("travel.example", "ana@alfama.example"),
    ] {
        let typed = SignIn::new(site(at)?, name.into(), "Tiles-under-39-lamps".into());
        let typed = typed.context("no password")?;
        settle(profile.passwords.ask(PasswordAsk::Keep(typed))).await?;
    }
    let never = PasswordAsk::Never(site("bank.example")?);
    settle(profile.passwords.ask(never)).await?;
    Ok(())
}

async fn prepare(
    profile: &Profile,
    owner: &Profile,
    shot: Shot,
    look: Appearance,
) -> anyhow::Result<(Product, zephium_shell::model::Writer, CardId)> {
    let connect = async || {
        let made = Product::connect(profile).await;
        made.map_err(|e| anyhow::anyhow!("no workspace: {e:?}"))
    };
    let (product, writer) = connect().await?;
    // Opened as a person opens it.
    let asked = product.link.ask(Ask::Edit(Intent::Open {
        content: Open::Page {
            url: "https://travel.example/hotels".into(),
            title: "Quiet hotels in Alfama".into(),
        },
        origin: Origin::Field,
    }));
    let page = match asked.settled.await? {
        Outcome::Done(done) => done.card,
        refused => anyhow::bail!("no page: {refused:?}"),
    };
    if shot == Shot::Field("mu") {
        let (url, title, _) = MORE[2];
        let opened = product.link.ask(Ask::Edit(Intent::Open {
            content: Open::Page {
                url: url.into(),
                title: title.into(),
            },
            origin: Origin::Field,
        }));
        let (url, title, _) = MORE[3];
        let app = product.link.ask(Ask::Edit(Intent::SaveApp(App {
            id: ResourceId::generate(),
            title: title.into(),
            url: url.into(),
            order: 0,
        })));
        for asked in [opened, app] {
            ensure!(matches!(asked.settled.await?, Outcome::Done(_)));
        }
    }
    drop(product);
    ensure!(writer.finish().await, "could not finish setup");
    if let (Shot::Private("canvas" | "field"), Some(page)) = (shot, page) {
        let (product, writer) = connect().await?;
        let gone = product.link.ask(Ask::Remove(vec![page]));
        ensure!(matches!(gone.settled.await?, Outcome::Done(_)));
        drop(product);
        ensure!(writer.finish().await, "could not finish setup");
    }
    let set = async |what, to| settle(owner.settings.ask(SettingChange::Set(what, to))).await;
    if !matches!(
        shot,
        Shot::Start(_)
            | Shot::StartBrought
            | Shot::StartApps
            | Shot::StartTyped
            | Shot::StartBetween
            | Shot::StartOpens
    ) {
        set(Preference::FirstStart, PreferenceValue::Text("done".into())).await?;
    }
    let word = match look {
        Appearance::Light => "light",
        Appearance::Dark => "dark",
    };
    set(Preference::Appearance, PreferenceValue::Text(word.into())).await?;
    set(
        Preference::Exceptions,
        PreferenceValue::Text("music.example\ncalls.example".into()),
    )
    .await?;
    if matches!(shot, Shot::Profiles(which) if which != "one") {
        others(profile).await?;
    }
    if matches!(shot, Shot::Passwords(which) if which != "none") {
        passwords(profile).await?;
    }
    if !shot.bare() {
        let chrome = || (Browser::Chrome, "Default".to_owned());
        let (browser, id) = chrome();
        settle(profile.bookmarks.ask(BookmarkAsk::Browser {
            browser,
            profile: id,
        }))
        .await?;
        let (browser, id) = chrome();
        settle(profile.history.ask(HistoryAsk::Browser {
            browser,
            profile: id,
        }))
        .await?;
    }
    let (product, writer) = connect().await?;
    Ok((product, writer, page.context("no page was made")?))
}

fn icon(colour: u32) -> image::RgbaImage {
    let [_, r, g, b] = colour.to_be_bytes();
    let side = 64u32;
    image::RgbaImage::from_fn(side, side, |x, y| {
        let centre = side as f32 / 2.;
        let (dx, dy) = (x as f32 - centre, y as f32 - centre);
        let away = (dx * dx + dy * dy).sqrt();
        // A disc with a ring in it: enough to tell sites apart.
        let ring = (away - 15.).abs() < 4.;
        let seen = ((31. - away).clamp(0., 1.) * 255.) as u8;
        if ring {
            image::Rgba([255, 255, 255, seen])
        } else {
            image::Rgba([r, g, b, seen])
        }
    })
}

fn downloads() -> Vec<Downloading> {
    let one = |id: &'static str, name: &'static str, site: &'static str, got, total| Downloading {
        id: id.into(),
        name: name.into(),
        site: site.into(),
        received: total * 2 / 5,
        total: Some(total),
        got,
        insecure: false,
    };
    vec![
        one(
            "1",
            "floor-plan-v3.pdf",
            "flat.example",
            Got::Coming,
            18_400_000,
        ),
        one(
            "2",
            "driver-setup.dmg",
            "tools.example",
            Got::Held,
            4_200_000,
        ),
        one(
            "3",
            "Lisbon photos.zip",
            "photos.example",
            Got::Done,
            1_240_000_000,
        ),
        one(
            "4",
            "invoice-2026-12.pdf",
            "shop.example",
            Got::Done,
            212_000,
        ),
        one(
            "5",
            "talk.mp4",
            "video.example",
            Got::Failed("The connection broke. Nothing is lost, it can go on.".into()),
            720_000_000,
        ),
        one("6", "contract.docx", "mail.example", Got::Done, 88_000),
    ]
}

/// What a person has decided for a few sites, and two extensions.
fn decided(view: &mut zephium_host::contract::Frame) {
    use zephium_core::permissions::{
        PageOrigin, RememberedPagePermission as Said, SitePermission, SitePermissionKind as Kind,
    };
    let one = |site: &str, kind, decision| SitePermission {
        origin: PageOrigin::parse_exact(site).expect("a made-up site"),
        kind,
        decision,
        scheme: None,
    };
    view.sites = said(zephium_host::sites::SiteState {
        enabled: true,
        grants: vec![
            one("https://calendar.example", Kind::Notifications, Said::Allow),
            one("https://mail.example", Kind::Camera, Said::Allow),
            one("https://mail.example", Kind::Microphone, Said::Allow),
            one("https://maps.example", Kind::Geolocation, Said::Allow),
            one("https://news.example", Kind::Notifications, Said::Deny),
            one("https://video.example", Kind::Popups, Said::Allow),
        ]
        .into(),
        exceptions: zephium_core::blocker::BlockerSite::from_url("https://news.example/")
            .into_iter()
            .collect(),
        ..Default::default()
    });
    view.extensions = said(extensions());
    view.updates = Arc::new(zephium_host::updates::Status::Ready);
    view.downloads = said(zephium_host::downloads::Downloads {
        preferences: Some(zephium_core::downloads::DownloadPreferences {
            ask_destination: false,
            directory: None,
            directory_identity: None,
        }),
        ..Default::default()
    });
}

fn said<T>(value: T) -> Arc<zephium_host::owner::State<T>> {
    Arc::new(zephium_host::owner::State {
        revision: 1,
        value: Arc::new(value),
        error: None,
    })
}

fn extensions() -> zephium_host::extensions::Extensions {
    use zephium_host::extensions::{Extension, Extensions, SiteAccess};
    let one = |name: &str, version: &str, enabled, hosts: &[&str], update: bool| Extension {
        id: name.to_owned(),
        options: Some("chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/options.html".into()),
        install: zephium_core::ids::ExtensionInstallId::generate(),
        name: name.into(),
        version: version.into(),
        enabled,
        pinned: false,
        access: SiteAccess::All,
        hosts: hosts.iter().map(|h| (*h).to_owned()).collect(),
        permissions: Vec::new(),
        held: update.then(|| "1.1.0".into()),
        warnings: Vec::new(),
        limitations: Vec::new(),
        shortcuts: Vec::new(),
        icon: None,
        description: String::new(),
        sideloaded: false,
        running: enabled,
        failure: None,
    };
    Extensions {
        installed: vec![
            one("Reader type", "2.4.1", true, &["<all_urls>"], false),
            one(
                "Prices over time",
                "1.0.9",
                true,
                &["*://*.shop.example/*", "*://*.market.example/*"],
                true,
            ),
            one("Old tab names", "0.3.0", false, &["<all_urls>"], false),
        ],
        ..Default::default()
    }
}

fn review() -> zephium_host::extensions::Review {
    zephium_host::extensions::Review {
        ticket: zephium_core::ids::ExtensionInstallId::generate(),
        name: "Quiet video".into(),
        version: "3.1.0".into(),
        signed: false,
        replaces: false,
        warnings: vec!["Read your browsing history".into()],
        limitations: Vec::new(),
        hosts: vec!["*://*.video.example/*".into()],
        permissions: Vec::new(),
        added: Vec::new(),
        id: "quiet".into(),
        icon: None,
    }
}

fn of_site(site: &mut zephium_host::sites::SiteState) {
    let Ok(url) = url::Url::parse("https://travel.example/") else {
        return;
    };
    site.origin = PageOrigin::from_url(&url).ok();
    site.blocking = Some(true);
    site.blocked = Some(23);
    if let Some(origin) = site.origin.clone() {
        site.permissions = [
            SitePermissionKind::Geolocation,
            SitePermissionKind::Notifications,
        ]
        .into_iter()
        .map(|kind| SitePermission {
            origin: origin.clone(),
            kind,
            decision: RememberedPagePermission::Allow,
            scheme: None,
        })
        .collect();
    }
}

fn article() -> Vec<PagePassage> {
    let part = |role, text: &str| PagePassage {
        id: 0,
        role,
        text: text.into(),
        verbatim: true,
        value: None,
        region: 0,
        href: None,
    };
    use PageRole::{Heading, ListItem, Text};
    vec![
        part(Heading(1), "Quiet hotels in Alfama"),
        part(Text, "Alfama wakes early. The first tram grinds up from the river a little after six, and by seven the bakeries on Rua dos Remédios have their doors open. If you want to sleep through it, what matters is less the hotel than the street it stands on."),
        part(Text, "We spent nine nights in nine places between the cathedral and the pantheon, and kept a note of what could be heard at midnight and at six in the morning with the window open."),
        part(Heading(2), "What to look for"),
        part(Text, "A room on an inner courtyard is worth more than a view. The houses here share walls, and the sound that carries is the sound of the lane in front."),
        part(ListItem, "Ask for the side away from the tram line."),
        part(ListItem, "Streets that end in stairs have no cars at all."),
        part(ListItem, "Fado houses close at two, and not all of them are quiet about it."),
        part(Heading(2), "Three we would go back to"),
        part(Text, "The smallest of them has five rooms around a lemon tree and no sign on the door. Breakfast is whatever the owner’s sister has baked, and it is on the table until you come down for it."),
    ]
}

fn word(look: Appearance) -> &'static str {
    match look {
        Appearance::Light => "light",
        Appearance::Dark => "dark",
    }
}

type Act<'a> = dyn Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'a;

fn render(
    dir: &Path,
    shot: Shot,
    look: Appearance,
    narrow: bool,
    product: Product,
    page: CardId,
) -> anyhow::Result<()> {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_text_system(),
        Arc::new(zephium_ui::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        zephium_ui::theme::install(look, cx);
        zephium_shell::bind_keys(cx);
    });
    let pages = Rc::new(RefCell::new(StandIn::new()));
    let mut made = None;
    let width = if narrow { 760. } else { 1440. };
    let handle = cx.open_window(size(px(width), px(900.)), |window, cx| {
        let shell = cx.new(|cx| Shell::new(product, pages, Chrome::Mac, window, cx));
        made = Some(shell.clone());
        cx.new(|cx| gpui_component::Root::new(shell, window, cx))
    })?;
    let shell = made.context("no shell")?;
    let any: AnyWindowHandle = handle.into();
    let draw = |cx: &mut HeadlessAppContext| -> anyhow::Result<()> {
        cx.run_until_parked();
        cx.update_window(any, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx)
        })?;
        Ok(())
    };
    // The owners answer on threads of their own, so time really passes.
    let pass = |cx: &mut HeadlessAppContext, frames: usize| -> anyhow::Result<()> {
        for _ in 0..frames {
            std::thread::sleep(Duration::from_millis(25));
            cx.advance_clock(Duration::from_millis(60));
            cx.run_until_parked();
            cx.update_window(any, |_, window, cx| {
                shell.update(cx, |s, cx| s.take_news(window, cx))
            })?;
            draw(cx)?;
        }
        Ok(())
    };
    let act = |cx: &mut HeadlessAppContext, f: &Act| -> anyhow::Result<()> {
        cx.update_window(any, |_, window, cx| {
            shell.update(cx, |s, cx| f(s, window, cx))
        })
    };
    let press = |cx: &mut HeadlessAppContext, keys: &'static str| -> anyhow::Result<()> {
        let keystroke = Keystroke::parse(keys)?;
        cx.update_window(any, |_, window, cx| {
            window.dispatch_keystroke(keystroke, cx);
        })?;
        Ok(())
    };
    act(&mut cx, &|s, w, cx| {
        for (url, _, colour) in SITES.into_iter().chain(MORE) {
            s.page_event(
                PageEvent::SiteIcon {
                    url: url.into(),
                    icon: icon(colour),
                },
                w,
                cx,
            );
        }
        if matches!(shot, Shot::Downloads) {
            s.set_downloads(downloads(), cx);
        }
    })?;
    pass(&mut cx, 8)?;
    match shot {
        Shot::Settings(group) => {
            act(&mut cx, &|s, _, cx| s.show_settings(group, cx))?;
            pass(&mut cx, 6)?;
            act(&mut cx, &|s, _, cx| s.pretend(decided, cx))?;
        }
        Shot::ExtensionReview => {
            act(&mut cx, &|s, _, cx| s.show_settings(Group::Extensions, cx))?;
            pass(&mut cx, 6)?;
            act(&mut cx, &|s, _, cx| {
                s.pretend(
                    |view| {
                        decided(view);
                        let mut state = extensions();
                        state.review = Some(review());
                        view.extensions = said(state);
                    },
                    cx,
                )
            })?;
        }
        Shot::HistoryTimes => {
            act(&mut cx, &|s, _, cx| s.show_panel(Some(Panel::History), cx))?;
            pass(&mut cx, 10)?;
            act(&mut cx, &|s, _, cx| s.unfold_in_history(cx))?;
        }
        Shot::StartTyped => {
            act(&mut cx, &|s, w, cx| s.show_start(Step::Try, w, cx))?;
            pass(&mut cx, 3)?;
            act(&mut cx, &|s, w, cx| s.try_example(1, w, cx))?;
            pass(&mut cx, 40)?;
        }
        Shot::Page(which) => {
            act(&mut cx, &|s, w, cx| s.open(page, w, cx))?;
            pass(&mut cx, 14)?;
            let state = PageState {
                url: match which {
                    "insecure" => "http://travel.example/hotels/alfama?guests=2".into(),
                    _ => "https://travel.example/hotels/alfama?guests=2".into(),
                },
                title: "Quiet hotels in Alfama".into(),
                loading: which == "loading",
                back: true,
                audible: which == "sound",
                ..Default::default()
            };
            let mut tools = Tools::default();
            tools.zoom = Some(if which == "sound" { 125 } else { 100 });
            match which {
                "find" => tools.matches = Some((14, Some(3))),
                "find-none" => tools.matches = Some((0, None)),
                "reader" => tools.reading = Some(Reading::Reader(article().into())),
                "source" => {
                    tools.reading = Some(Reading::Source {
                        html: include_str!("page.html").into(),
                        truncated: false,
                    })
                }
                _ => {}
            }
            if which == "beside" {
                act(&mut cx, &|s, _, cx| {
                    s.command_open("https://maps.example/lisbon", cx)
                })?;
                pass(&mut cx, 16)?;
                act(&mut cx, &|s, w, cx| s.open_first_two(w, cx))?;
                pass(&mut cx, 14)?;
            }
            let (state, tools) = (&state, &tools);
            act(&mut cx, &|s, _, cx| {
                s.pretend_page(page, state.clone(), tools.clone(), cx)
            })?;
            match which {
                "find" | "find-none" => act(&mut cx, &|s, w, cx| s.find_in_page("river", w, cx))?,
                "address" => act(&mut cx, &|s, w, cx| {
                    s.command(zephium_shell::Command::Field, w, cx)
                })?,
                "hover" => {
                    cx.update_window(any, |_, window, cx| {
                        let at = PlatformInput::MouseMove(MouseMoveEvent {
                            position: point(px(820.), px(28.)),
                            ..Default::default()
                        });
                        window.dispatch_event(at, cx);
                    })?;
                }
                "site" | "site-clear" | "menu" => {
                    draw(&mut cx)?;
                    let at = match (which, narrow) {
                        ("menu", false) => 1408.,
                        ("menu", true) => 728.,
                        (_, false) => 1042.,
                        (_, true) => 486.,
                    };
                    let press = |cx: &mut HeadlessAppContext, at: f32, y: f32| {
                        let (position, button) = (point(px(at), px(y)), MouseButton::Left);
                        cx.update_window(any, |_, window, cx| {
                            let down = MouseDownEvent {
                                button,
                                position,
                                click_count: 1,
                                ..Default::default()
                            };
                            window.dispatch_event(PlatformInput::MouseDown(down), cx);
                            let up = MouseUpEvent {
                                button,
                                position,
                                click_count: 1,
                                ..Default::default()
                            };
                            window.dispatch_event(PlatformInput::MouseUp(up), cx);
                        })
                    };
                    press(&mut cx, at, 28.)?;
                    pass(&mut cx, 8)?;
                    act(&mut cx, &|s, _, cx| s.pretend_site(of_site, cx))?;
                    act(&mut cx, &|s, _, cx| {
                        s.pretend_page(page, state.clone(), tools.clone(), cx)
                    })?;
                    if which == "site-clear" {
                        pass(&mut cx, 2)?;
                        press(&mut cx, at - 33., 226.)?;
                        pass(&mut cx, 4)?;
                    }
                }
                _ => {}
            }
            if which == "loading" {
                for _ in 0..12 {
                    cx.advance_clock(Duration::from_millis(60));
                    draw(&mut cx)?;
                }
            }
        }
        Shot::Field(words) => {
            act(&mut cx, &|s, w, cx| s.type_in_field("", w, cx))?;
            pass(&mut cx, 8)?;
            act(&mut cx, &|s, w, cx| s.type_in_field(words, w, cx))?;
        }
        Shot::StartOpens => {
            act(&mut cx, &|s, w, cx| s.open_start(w, cx))?;
            for part in 0..5 {
                draw(&mut cx)?;
                let image = cx.capture_screenshot(any)?;
                image.save(dir.join(format!("start-opens-{part}-{}.png", word(look))))?;
                let on = if part == 0 { 1060 } else { 90 };
                cx.advance_clock(Duration::from_millis(on));
            }
            return Ok(());
        }
        Shot::StartBetween => {
            act(&mut cx, &|s, w, cx| s.show_start(Step::Bring, w, cx))?;
            pass(&mut cx, 8)?;
            act(&mut cx, &|s, w, cx| s.turn_start(Step::Apps, w, cx))?;
            for part in ["a", "b", "c", "d"] {
                cx.advance_clock(Duration::from_millis(50));
                draw(&mut cx)?;
                let image = cx.capture_screenshot(any)?;
                image.save(dir.join(format!("start-between-{part}.png")))?;
            }
            return Ok(());
        }
        Shot::SettingsFind(words) => {
            act(&mut cx, &|s, _, cx| s.show_settings(Group::General, cx))?;
            pass(&mut cx, 3)?;
            act(&mut cx, &|s, w, cx| s.find_setting(words, w, cx))?;
        }
        Shot::KeysListen | Shot::KeysClash => {
            act(&mut cx, &|s, _, cx| s.show_settings(Group::Keys, cx))?;
            pass(&mut cx, 3)?;
            act(&mut cx, &|s, w, cx| s.change_keys("nav.reload", w, cx))?;
            pass(&mut cx, 2)?;
            if shot == Shot::KeysClash {
                press(
                    &mut cx,
                    if cfg!(target_os = "macos") {
                        "cmd-t"
                    } else {
                        "ctrl-t"
                    },
                )?;
            }
        }
        Shot::History | Shot::HistoryNone => {
            act(&mut cx, &|s, _, cx| s.show_panel(Some(Panel::History), cx))?
        }
        Shot::HistoryFind(words) => {
            act(&mut cx, &|s, _, cx| s.show_panel(Some(Panel::History), cx))?;
            pass(&mut cx, 6)?;
            act(&mut cx, &|s, w, cx| s.write_in_place(words, w, cx))?;
        }
        Shot::HistoryForgot | Shot::HistoryClear => {
            act(&mut cx, &|s, _, cx| s.show_panel(Some(Panel::History), cx))?;
            pass(&mut cx, 10)?;
            act(&mut cx, &|s, _, cx| {
                s.forget_in_history(shot == Shot::HistoryClear, cx)
            })?;
        }
        Shot::Bookmarks | Shot::BookmarksNone => act(&mut cx, &|s, _, cx| {
            s.show_panel(Some(Panel::Bookmarks), cx)
        })?,
        Shot::BookmarksFolder | Shot::BookmarksRename => {
            act(&mut cx, &|s, _, cx| {
                s.show_panel(Some(Panel::Bookmarks), cx)
            })?;
            pass(&mut cx, 10)?;
            press(&mut cx, "down")?;
            press(&mut cx, "enter")?;
            pass(&mut cx, 8)?;
            if shot == Shot::BookmarksRename {
                act(&mut cx, &|s, w, cx| s.rename_bookmark_at(1, w, cx))?;
            }
        }
        Shot::Downloads | Shot::DownloadsNone => act(&mut cx, &|s, _, cx| {
            s.show_panel(Some(Panel::Downloads), cx)
        })?,
        Shot::Profiles(which @ ("new" | "change" | "remove" | "list" | "one")) => {
            act(&mut cx, &|s, _, cx| s.show_settings(Group::Account, cx))?;
            pass(&mut cx, 6)?;
            act(&mut cx, &|s, w, cx| match which {
                "new" => s.new_profile(w, cx),
                "change" => s.ask_about_profile(1, false, w, cx),
                "remove" => s.ask_about_profile(2, true, w, cx),
                _ => {}
            })?;
        }
        Shot::Private("canvas") => {}
        Shot::Passwords(which @ ("none" | "list" | "shown" | "removed")) => {
            act(&mut cx, &|s, _, cx| s.show_settings(Group::Passwords, cx))?;
            pass(&mut cx, 6)?;
            match which {
                "shown" => act(&mut cx, &|s, _, cx| s.show_password(1, cx))?,
                "removed" => act(&mut cx, &|s, _, cx| s.drop_password(1, cx))?,
                _ => {}
            }
        }
        Shot::Passwords(which) => {
            act(&mut cx, &|s, w, cx| s.open(page, w, cx))?;
            pass(&mut cx, 14)?;
            let state = PageState {
                url: "https://travel.example/hotels/alfama?guests=2".into(),
                title: "Quiet hotels in Alfama".into(),
                back: true,
                ..Default::default()
            };
            act(&mut cx, &|s, _, cx| {
                s.pretend_page(page, state.clone(), Tools::default(), cx)
            })?;
            let name = "ana@alfama.example".to_owned();
            let question = match which {
                "choose" => Question::SignIn {
                    accounts: vec![name, "studio".into()],
                },
                _ => Question::Keep {
                    name,
                    change: which == "change",
                },
            };
            act(&mut cx, &|s, w, cx| {
                s.ask(page, 1, "travel.example".into(), question.clone(), w, cx)
            })?;
        }
        Shot::Private("settings") => {
            act(&mut cx, &|s, _, cx| s.show_panel(Some(Panel::Settings), cx))?
        }
        Shot::Private("field") => {
            act(&mut cx, &|s, w, cx| s.type_in_field("", w, cx))?;
            pass(&mut cx, 8)?;
            act(&mut cx, &|s, w, cx| {
                s.type_in_field("quiet hotels in lisbon", w, cx)
            })?;
        }
        Shot::Private("page") => {
            act(&mut cx, &|s, w, cx| s.open(page, w, cx))?;
            pass(&mut cx, 14)?;
            let state = PageState {
                url: "https://travel.example/hotels/alfama?guests=2".into(),
                title: "Quiet hotels in Alfama".into(),
                back: true,
                ..Default::default()
            };
            act(&mut cx, &|s, _, cx| {
                s.pretend_page(page, state.clone(), Tools::default(), cx)
            })?;
        }
        Shot::Person | Shot::PersonSpaces | Shot::Profiles(_) | Shot::Private(_) => {
            // The person's row, at the foot of the sidebar.
            let (position, button) = (point(px(70.), px(874.)), MouseButton::Left);
            for down in [true, false] {
                let event = if down {
                    PlatformInput::MouseDown(MouseDownEvent {
                        button,
                        position,
                        click_count: 1,
                        ..Default::default()
                    })
                } else {
                    PlatformInput::MouseUp(MouseUpEvent {
                        button,
                        position,
                        click_count: 1,
                        ..Default::default()
                    })
                };
                cx.update_window(any, |_, window, cx| {
                    window.dispatch_event(event, cx);
                })?;
                pass(&mut cx, 1)?;
            }
            if shot == Shot::PersonSpaces {
                pass(&mut cx, 6)?;
                press(&mut cx, "down")?;
                press(&mut cx, "right")?;
            }
            if shot == Shot::Profiles("menu") {
                pass(&mut cx, 6)?;
                for key in ["down", "down", "right"] {
                    press(&mut cx, key)?;
                }
            }
        }
        Shot::Start(step) => act(&mut cx, &|s, w, cx| s.show_start(step, w, cx))?,
        Shot::StartBrought | Shot::StartApps => {
            act(&mut cx, &|s, w, cx| s.show_start(Step::Bring, w, cx))?;
            pass(&mut cx, 8)?;
            act(&mut cx, &|s, _, cx| {
                s.bring_from(Browser::Chrome, "Default".into(), cx)
            })?;
            pass(&mut cx, 40)?;
            if shot == Shot::StartApps {
                act(&mut cx, &|s, w, cx| s.turn_start(Step::Apps, w, cx))?;
                act(&mut cx, &|s, _, cx| s.keep_known(3, cx))?;
            }
        }
        Shot::Stopped(which) => {
            act(&mut cx, &|s, w, cx| s.open(page, w, cx))?;
            pass(&mut cx, 16)?;
            let at = |url: &str| Some(url.to_owned());
            let (why, refused) = match which {
                "offline" => (Some(Why::Offline), at("https://travel.example/hotels")),
                "no-site" => (Some(Why::HostNotFound), at("https://travle.example/hotels")),
                "silent" => (Some(Why::Unreachable), at("https://travel.example/hotels")),
                "slow" => (Some(Why::TimedOut), at("https://travel.example/hotels")),
                "insecure" => (Some(Why::Insecure), at("http://travel.example/hotels")),
                "harmful" => (
                    Some(Why::Blocked(NavigationBlockReason::Badware)),
                    at("https://free-prizes.example/claim"),
                ),
                "tracker" => (
                    Some(Why::Blocked(NavigationBlockReason::FilterLists)),
                    at("https://click.ads.example/r?to=travel"),
                ),
                _ => (None, at("https://travel.example/hotels")),
            };
            act(&mut cx, &|s, w, cx| match which {
                "crashed" => s.crash_page(page, cx),
                "certificate" => s.ask(
                    page,
                    1,
                    "travel.example".into(),
                    Question::Certificate {
                        problem: "Its certificate has expired.".into(),
                        can_continue: true,
                    },
                    w,
                    cx,
                ),
                _ => s.stop_page(page, why, refused.clone(), cx),
            })?;
        }
    }
    pass(&mut cx, 14)?;
    let image = cx.capture_screenshot(any)?;
    let mode = match look {
        Appearance::Light => "light",
        Appearance::Dark => "dark",
    };
    let width = if narrow { "-narrow" } else { "" };
    let path = dir.join(format!("{}{width}-{mode}.png", shot.name()));
    image.save(&path)?;
    println!("{}", path.display());
    Ok(())
}
