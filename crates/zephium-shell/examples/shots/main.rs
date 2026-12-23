//! Renders the shell with made-up pages to PNG files, light and dark.
//! `cargo run -p zephium-shell --example shots -- <dir> [only]`
//! Set SHOTS_FIELD for field text, or SHOTS_SEARCHES for a saved search.
//! SHOTS_TIMING measures a field edit and optional immediate replay on an
//! empty canvas, without a GPU, page reads or PNG output.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::*;
use image::{Rgba, RgbaImage};
use zephium_canvas_model::Rect;
use zephium_host::cards::Profile;
use zephium_host::product::{
    CanvasEdit, CardId, Change, Fixture, Intent, Open, Origin, Scope, WorkspaceId,
};
use zephium_shell::ask::{Access, Question};
use zephium_shell::model::Product;
use zephium_shell::pages::{PageEvent, StandIn};
use zephium_shell::search::{Mode, Picture, Search};
use zephium_shell::{answer, flow, places};
use zephium_shell::{Chrome, Command, Shell};
use zephium_ui::Appearance;

mod facts;
mod notebook;
mod planner;
mod runs;
mod searches;
mod sites;
mod watches;

thread_local! {
    static PAGES: RefCell<Vec<(Site, RgbaImage)>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shot {
    Start,
    Canvas,
    Narrow,
    Drag,
    Swipe,
    Field,
    Open,
    Talk(u8),
    Watch(&'static str),
    Hidden,
    /// A private window: empty, without its sidebar, and with a page open.
    Private(u8),
    HiddenOpen,
    Peek,
    Switcher,
    Opening(u8),
    Return(u8),
    Count(usize),
    Search(Mode),
    /// Many searches in one workspace.
    Trail,
    Offline,
    Nothing,
    Modes,
    Ask(u8),
    Windows,
    /// The first card arriving on an empty canvas, at a few moments.
    First(u8),
    /// A page with no picture yet.
    Loading,
    /// An empty Today whose other workspaces have no pictures yet.
    StartBare,
    /// Today for someone who has used it for a month: whole, crowded, quiet,
    /// with its first card beside it, and with the arrow keys on it.
    Day(u8),
    Morning(u8),
    Grab(u8),
    Pieces,
    Recorder,
    Review,
    Run,
    /// The stop before a step: pay, send, delete, publish.
    Stop(u8),
    Board,
    /// An answer: arriving, whole, after the budget moved.
    Answer(u8),
    /// An answer with a shape of its own, near or from far off.
    Fact(u8, bool),
    /// The island in one of its shapes.
    Island(u8),
    RunFailed,
    RunSetUp,
    /// A recorded run, at one of its moments.
    Replay(Moment),
    /// Full, writing one, two hundred, none.
    Notebook(u8),
    Tasks(u8),
    Needs(u8),
    Knows(u8),
    FirstRun,
    EmptySpace,
    Command,
    Downloads,
    DownloadLine,
}

/// Where a recorded run is when its picture is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Moment {
    Asked,
    Working,
    Arriving,
    Answer,
    Set,
    Whole,
    Work,
    Crowd,
    Needs,
    Stopped,
    Failed,
    Offline,
}

impl Moment {
    const ALL: [Self; 12] = [
        Self::Asked,
        Self::Working,
        Self::Arriving,
        Self::Answer,
        Self::Set,
        Self::Whole,
        Self::Work,
        Self::Crowd,
        Self::Needs,
        Self::Stopped,
        Self::Failed,
        Self::Offline,
    ];
}

impl Shot {
    fn name(self) -> String {
        match self {
            Shot::Start => "start".into(),
            Shot::Canvas => "canvas".into(),
            Shot::Watch(name) => format!("watch-{name}"),
            Shot::Narrow => "narrow".into(),
            Shot::Drag => "drag".into(),
            Shot::Swipe => "swipe".into(),
            Shot::Field => "field".into(),
            Shot::Talk(n) => format!(
                "talk-{}",
                ["open", "answer", "marked", "narrow"][n as usize]
            ),
            Shot::Open => "open".into(),
            Shot::Hidden => "hidden".into(),
            Shot::Private(n) => ["private", "private-hidden", "private-page"][n as usize].into(),
            Shot::HiddenOpen => "hidden-open".into(),
            Shot::Peek => "peek".into(),
            Shot::Switcher => "switcher".into(),
            Shot::Opening(i) => format!("opening-{i}"),
            Shot::Return(i) => format!("return-{i}"),
            Shot::Count(n) => format!("count-{n:02}"),
            Shot::Search(m) => format!("search-{}", m.name().to_lowercase()),
            Shot::Trail => "trail".into(),
            Shot::Offline => "offline".into(),
            Shot::Nothing => "nothing".into(),
            Shot::Modes => "field-modes".into(),
            Shot::Ask(k) => format!(
                "ask-{}",
                [
                    "access",
                    "signin",
                    "certificate",
                    "download",
                    "files",
                    "dialog",
                    "credentials",
                    "prompt"
                ][k as usize]
            ),
            Shot::Windows => "windows".into(),
            Shot::First(i) => format!("first-card-{i}"),
            Shot::Loading => "loading".into(),
            Shot::StartBare => "start-bare".into(),
            Shot::Morning(i) => [
                "morning",
                "morning-empty",
                "calendar-day",
                "calendar-week",
                "table-living",
                "chart-living",
            ][i as usize]
                .into(),
            Shot::Day(k) => format!(
                "day-{}",
                ["whole", "crowded", "quiet", "card", "keys"][k.min(4) as usize]
            ),
            Shot::Grab(k) => format!("grab-{}", ["item", "list"][k as usize]),
            Shot::Pieces => "pieces".into(),
            Shot::Recorder => "recorder".into(),
            Shot::Review => "review".into(),
            Shot::Run => "run".into(),
            Shot::Stop(k) => format!(
                "permit-{}",
                ["pay", "send", "delete", "publish"][k.min(3) as usize]
            ),
            Shot::Answer(k) => format!(
                "answer-{}",
                ["arriving", "whole", "budget", "source"][k.min(3) as usize]
            ),
            Shot::Fact(k, far) => {
                let far = if far { "-far" } else { "" };
                format!("fact-{}{far}", facts::NAMES[k as usize])
            }
            Shot::Island(k) => format!("island-{}", ISLANDS[k as usize]),
            Shot::RunFailed => "run-failed".into(),
            Shot::Replay(m) => format!("replay-{m:?}").to_lowercase(),
            Shot::Notebook(n) => [
                "notes-full",
                "notes-beside",
                "time-full",
                "time-beside",
                "focus-paused",
                "time-week",
                "focus-run",
                "notes-canvas",
            ][n as usize]
                .into(),
            Shot::Tasks(n) => [
                "tasks-today",
                "tasks-writing",
                "tasks-upcoming",
                "tasks-empty",
                "tasks-open",
                "tasks-project",
                "tasks-selection",
                "tasks-narrow",
                "tasks-canvas",
            ][n as usize]
                .into(),
            Shot::Needs(n) => ["needs", "needs-none"][n as usize].into(),
            Shot::Knows(n) => ["knows", "knows-correcting", "knows-none"][n as usize].into(),
            Shot::FirstRun => "first-run".into(),
            Shot::EmptySpace => "empty-space".into(),
            Shot::RunSetUp => "run-not-set-up".into(),
            Shot::Downloads => "downloads".into(),
            Shot::DownloadLine => "download-line".into(),
            Shot::Board => "run-board".into(),
            Shot::Command => "field-command".into(),
        }
    }
}

const ALL: &[Shot] = &[
    Shot::Start,
    Shot::Canvas,
    Shot::Narrow,
    Shot::Drag,
    Shot::Swipe,
    Shot::Field,
    Shot::Open,
    Shot::Watch("sheet"),
    Shot::Watch("found"),
    Shot::Watch("many"),
    Shot::Watch("card"),
    Shot::Talk(0),
    Shot::Talk(1),
    Shot::Talk(2),
    Shot::Talk(3),
    Shot::Hidden,
    Shot::Private(0),
    Shot::Private(1),
    Shot::Private(2),
    Shot::HiddenOpen,
    Shot::Peek,
    Shot::Switcher,
    Shot::Opening(1),
    Shot::Opening(2),
    Shot::Opening(3),
    Shot::Return(1),
    Shot::Return(2),
    Shot::Return(3),
    Shot::Return(4),
    Shot::Count(1),
    Shot::Count(3),
    Shot::Count(8),
    Shot::Count(20),
    Shot::Count(60),
    Shot::Search(Mode::Shopping),
    Shot::Search(Mode::Companies),
    Shot::Search(Mode::People),
    Shot::Search(Mode::Finance),
    Shot::Search(Mode::Research),
    Shot::Search(Mode::Pictures),
    Shot::Search(Mode::Everything),
    Shot::Trail,
    Shot::Offline,
    Shot::Nothing,
    Shot::Modes,
    Shot::Ask(0),
    Shot::Ask(1),
    Shot::Ask(2),
    Shot::Ask(3),
    Shot::Ask(4),
    Shot::Ask(5),
    Shot::Ask(6),
    Shot::Ask(7),
    Shot::Windows,
    Shot::First(1),
    Shot::First(2),
    Shot::First(3),
    Shot::Loading,
    Shot::StartBare,
    Shot::Morning(0),
    Shot::Morning(1),
    Shot::Morning(2),
    Shot::Morning(3),
    Shot::Morning(4),
    Shot::Morning(5),
    Shot::Day(0),
    Shot::Day(1),
    Shot::Day(2),
    Shot::Day(3),
    Shot::Day(4),
    Shot::Grab(0),
    Shot::Grab(1),
    Shot::Pieces,
    Shot::Recorder,
    Shot::Review,
    Shot::Run,
    Shot::Stop(0),
    Shot::Stop(1),
    Shot::Stop(2),
    Shot::Stop(3),
    Shot::Board,
    Shot::Answer(0),
    Shot::Answer(1),
    Shot::Answer(2),
    Shot::Answer(3),
    Shot::RunFailed,
    Shot::RunSetUp,
    Shot::Notebook(0),
    Shot::Notebook(1),
    Shot::Notebook(2),
    Shot::Notebook(3),
    Shot::Notebook(4),
    Shot::Notebook(5),
    Shot::Notebook(6),
    Shot::Notebook(7),
    Shot::Tasks(0),
    Shot::Tasks(1),
    Shot::Tasks(2),
    Shot::Tasks(3),
    Shot::Tasks(4),
    Shot::Tasks(5),
    Shot::Tasks(6),
    Shot::Tasks(7),
    Shot::Tasks(8),
    Shot::Needs(0),
    Shot::Needs(1),
    Shot::Knows(0),
    Shot::Knows(1),
    Shot::Knows(2),
    Shot::FirstRun,
    Shot::EmptySpace,
    Shot::Command,
    Shot::Downloads,
    Shot::DownloadLine,
];

fn flow_shot(shot: Shot) -> bool {
    matches!(
        shot,
        Shot::Grab(_)
            | Shot::Pieces
            | Shot::Recorder
            | Shot::Review
            | Shot::Run
            | Shot::Stop(_)
            | Shot::Board
            | Shot::Command
            | Shot::Downloads
            | Shot::DownloadLine
    )
}

const ISLANDS: [&str; 10] = [
    "rest", "works", "opened", "asks", "page", "done", "failed", "hears", "says", "hover",
];

thread_local! {
    static WIDTH: std::cell::Cell<f32> = const { std::cell::Cell::new(1440.) };
}

/// Lets time pass for what moves by the window's clock and by the real one.
fn wait(cx: &HeadlessAppContext, time: Duration) {
    std::thread::sleep(time);
    cx.advance_clock(time);
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let dir = PathBuf::from(args.get(1).cloned().unwrap_or_else(|| "shots".into()));
    let only = args.get(2).cloned();
    let appearances = match args.get(3).map(String::as_str) {
        Some("light") => vec![Appearance::Light],
        Some("dark") => vec![Appearance::Dark],
        _ => vec![Appearance::Light, Appearance::Dark],
    };
    match args.get(4).map(String::as_str) {
        Some("compact") => WIDTH.with(|w| {
            w.set(if only.as_deref() == Some("field") {
                460.
            } else {
                720.
            })
        }),
        Some("narrow") => WIDTH.with(|w| w.set(1000.)),
        Some("small") => WIDTH.with(|w| w.set(1280.)),
        _ => {}
    }
    std::fs::create_dir_all(&dir)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let _guard = runtime.enter();
    let timing = std::env::var_os("SHOTS_TIMING").is_some();
    if matches!(only.as_deref(), Some("settings-rest" | "account")) {
        return settings(&runtime, &dir);
    }
    let drawn = if timing {
        anyhow::ensure!(
            std::env::var_os("SHOTS_READ").is_none(),
            "timing is offline"
        );
        Vec::new()
    } else {
        sites::draw_all()?
    };
    PAGES.with(|p| *p.borrow_mut() = drawn);
    let replays = std::env::var_os("SHOTS_RUNS").into_iter();
    let replays = replays.flat_map(|_| Moment::ALL.map(Shot::Replay));
    if matches!(only.as_deref(), Some("settings" | "morning-set")) {
        return settings(&runtime, &dir);
    }
    let facts =
        (0..facts::NAMES.len() as u8).flat_map(|k| [false, true].map(|far| Shot::Fact(k, far)));
    let islands = (0..ISLANDS.len() as u8).map(Shot::Island);
    for shot in ALL
        .iter()
        .copied()
        .chain(facts)
        .chain(islands)
        .chain(replays)
    {
        if timing && !matches!(shot, Shot::Field | Shot::Search(_)) {
            continue;
        }
        if std::env::var_os("SHOTS_FIELD").is_some()
            && only.as_deref() == Some("field")
            && shot != Shot::Field
        {
            continue;
        }
        if only
            .as_deref()
            .is_some_and(|o| o != "all" && !shot.name().starts_with(o))
        {
            continue;
        }
        for &appearance in &appearances {
            let (directory, temp) = zephium_host::ProfileDirectory::throwaway()?;
            let profile = runtime.block_on(zephium_host::cards::Profile::prepare(directory))?;
            if matches!(shot, Shot::Watch(_)) && appearance == Appearance::Dark {
                runtime.block_on(watches::carbon(&profile))?;
            }
            let result = match runtime.block_on(prepare(&profile, shot)) {
                Ok((product, writer, sample)) => {
                    let result = render(shot, appearance, product, sample, None).and_then(
                        |image| match image {
                            Some(image) => save(&dir, shot, appearance, image),
                            None => Ok(()),
                        },
                    );
                    let saved = runtime.block_on(writer.finish());
                    result.and_then(|()| {
                        anyhow::ensure!(saved, "could not finish saves");
                        Ok(())
                    })
                }
                Err(error) => Err(error),
            };
            let closed = runtime.block_on(profile.close());
            temp.close()?;
            result?;
            anyhow::ensure!(closed, "could not close profile");
        }
    }
    Ok(())
}

#[derive(Default)]
struct Sample {
    pages: Vec<(CardId, Site)>,
    other: Option<WorkspaceId>,
    home: Option<WorkspaceId>,
    replay: Option<Replay>,
}

/// A recorded run with the cards it has here.
struct Replay {
    run: runs::Run,
    cards: std::collections::HashMap<String, CardId>,
    from: zephium_canvas_model::Point,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Site {
    Video,
    Code,
    Wiki,
    Docs,
    Shop,
    Mail,
    Product,
    News,
}

const SITES: [(Site, &str, &str); 8] = [
    (
        Site::Video,
        "Building fast native apps with GPUI",
        "https://video.example/watch?v=",
    ),
    (
        Site::Code,
        "zed-industries/zed: the editor",
        "https://code.example/zed/",
    ),
    (
        Site::Docs,
        "Elements and layout · GPUI docs",
        "https://docs.example/gpui/",
    ),
    (
        Site::Wiki,
        "Immediate mode GUI",
        "https://wiki.example/wiki/",
    ),
    (
        Site::Shop,
        "Walnut desk, 160 cm",
        "https://shop.example/desk/",
    ),
    (Site::Mail, "Inbox", "https://mail.example/inbox/"),
    (Site::Wiki, "Lisbon", "https://wiki.example/wiki/Lisbon"),
    (
        Site::Docs,
        "Text layout in practice",
        "https://docs.example/text/",
    ),
];

async fn prepare(
    profile: &Profile,
    shot: Shot,
) -> anyhow::Result<(Product, zephium_shell::model::Writer, Sample)> {
    let connect = async || {
        Product::connect(profile)
            .await
            .map_err(|e| anyhow::anyhow!("could not prepare workspace: {e:?}"))
    };
    if shot == Shot::Narrow {
        use zephium_core::preferences::{Preference, PreferenceValue};
        use zephium_host::settings::SettingChange;
        profile
            .settings
            .ask(SettingChange::Set(
                Preference::Sidebar,
                PreferenceValue::Text("hidden".into()),
            ))
            .map_err(anyhow::Error::msg)?
            .await?
            .map_err(anyhow::Error::msg)?;
    }
    let (mut product, writer) = connect().await?;
    if shot == Shot::FirstRun {
        return Ok((product, writer, Sample::default()));
    }
    if shot == Shot::Swipe {
        use zephium_host::contract::{Ask, Outcome};
        let home = product.scope().0.space;
        for ask in [
            Ask::NewSpace("Studio".into()),
            Ask::Edit(Intent::CreateWorkspace("Letterpress".into())),
            Ask::Edit(Intent::CreateWorkspace("Spring catalogue".into())),
            Ask::Today(home),
        ] {
            let reply = product.link.ask(ask);
            anyhow::ensure!(
                matches!(reply.settled.await?, Outcome::Done(_)),
                "could not prepare spaces"
            );
            product.link.advance();
        }
    }
    let frame = product.link.current();
    let (scope, revision) = (frame.canvas.scope, frame.revision);
    drop(product);
    anyhow::ensure!(writer.finish().await, "could not finish setup");
    let mut seed = Seed {
        service: profile
            .fixture()
            .ok_or_else(|| anyhow::anyhow!("throwaway profile required"))?,
        scope,
        revision,
        sample: Sample::default(),
    };
    seed.populate(shot).await?;
    let (product, writer) = connect().await?;
    if matches!(shot, Shot::Notebook(0 | 1 | 7)) {
        notebook::seed(&product, shot == Shot::Notebook(7)).await?;
    }
    Ok((product, writer, seed.sample))
}

struct Seed {
    service: Fixture,
    scope: Scope,
    revision: i64,
    sample: Sample,
}
impl Seed {
    async fn edit(&mut self, edit: CanvasEdit) -> anyhow::Result<Option<CardId>> {
        let op = tokio::time::timeout(
            Duration::from_secs(10),
            self.service.edit(self.scope, self.revision, edit),
        )
        .await?
        .map_err(|e| anyhow::anyhow!("sample edit failed: {e:?}"))?;
        self.revision = op.revision;
        if let Some(w) = op.workspace {
            self.scope.workspace = Some(w);
        }
        Ok(op.changes.into_iter().find_map(|c| {
            if let Change::Card(_, id) = c {
                Some(id)
            } else {
                None
            }
        }))
    }

    async fn page(
        &mut self,
        site: Site,
        title: &str,
        url: &str,
        parent: Option<CardId>,
    ) -> anyhow::Result<CardId> {
        let url = url.into();
        let title = title.into();
        let edit = match parent {
            Some(parent) => CanvasEdit::BrowseChild { parent, url, title },
            None => CanvasEdit::Intent(Intent::Open {
                content: Open::Page { url, title },
                origin: Origin::Field,
            }),
        };
        let id = self
            .edit(edit)
            .await?
            .ok_or_else(|| anyhow::anyhow!("missing sample page"))?;
        self.sample.pages.push((id, site));
        Ok(id)
    }

    async fn workspace(&mut self, name: &str) -> anyhow::Result<WorkspaceId> {
        self.scope.workspace = None;
        self.edit(CanvasEdit::Intent(Intent::CreateWorkspace(name.into())))
            .await?;
        self.scope
            .workspace
            .ok_or_else(|| anyhow::anyhow!("missing sample workspace"))
    }
    async fn crowd(&mut self, n: usize) -> anyhow::Result<()> {
        const SIZES: [usize; 12] = [3, 1, 2, 1, 1, 4, 1, 2, 1, 1, 3, 1];
        let mut made = 0;
        for (g, size) in SIZES.into_iter().cycle().enumerate() {
            if made >= n {
                break;
            }
            let size = size.min(n - made);
            let mut opener = None;
            for k in 0..size {
                if size == 1 && g % 5 == 3 {
                    self.edit(CanvasEdit::Note {
 note: None,
 text: "Questions for Thursday\nHow does the layout engine cache text?\nCompare frame times".into(),
 }).await?;
                    continue;
                }
                let i = made + k;
                let (site, title, base) = SITES[i % SITES.len()];
                let id = self
                    .page(site, title, &format!("{base}{i}"), opener)
                    .await?;
                opener.get_or_insert(id);
            }
            made += size;
        }
        Ok(())
    }

    async fn replay(&mut self, moment: Moment) -> anyhow::Result<()> {
        let dir = std::env::var_os("SHOTS_RUNS").unwrap_or_default();
        let run = runs::Run::read(Path::new(&dir))?;
        let mut from = zephium_canvas_model::Point::default();
        if moment == Moment::Crowd {
            self.crowd(40).await?;
            from = zephium_canvas_model::Point::new(1100., 1400.);
        } else {
            self.workspace(&answer::short(&run.asked, 25)).await?;
        }
        let most = match moment {
            Moment::Asked | Moment::Offline => 0,
            _ => 2,
        };
        let mut cards = std::collections::HashMap::new();
        for (i, page) in run.opened(most).into_iter().enumerate() {
            let id = self.page(Site::Docs, &page.title, &page.url, None).await?;
            let (x, y) = runs::Run::page_place(from, i);
            self.edit(CanvasEdit::Intent(Intent::Place {
                card: id,
                bounds: zephium_host::product::Bounds {
                    x,
                    y,
                    width: 480,
                    height: 360,
                },
                by: zephium_host::product::PlacedBy::Person,
            }))
            .await?;
            cards.insert(page.url.clone(), id);
        }
        self.edit(CanvasEdit::Enter {
            sidebar: self.scope.space,
            leaving: None,
        })
        .await?;
        self.sample.replay = Some(Replay { run, cards, from });
        Ok(())
    }

    async fn populate(&mut self, shot: Shot) -> anyhow::Result<()> {
        if std::env::var_os("SHOTS_TIMING").is_some() {
            return Ok(());
        }
        if matches!(shot, Shot::Morning(1..)) {
            return Ok(());
        }
        let today = self.scope.workspace;
        if let Shot::Watch(name) = shot {
            return watches::pages(self, name).await;
        }
        if matches!(shot, Shot::Talk(_)) {
            self.page(
                Site::Wiki,
                "Lisbon",
                "https://wiki.example/wiki/Lisbon",
                None,
            )
            .await?;
            return Ok(());
        }
        if matches!(shot, Shot::Notebook(6 | 7)) {
            return Ok(());
        }
        if shot == Shot::Tasks(8) {
            return planner::pins(self).await;
        }
        if matches!(shot, Shot::Tasks(_) | Shot::Notebook(_)) {
            let topic = if shot == Shot::Tasks(7) {
                "Lisbon"
            } else {
                "Printmaking"
            };
            self.page(
                Site::Wiki,
                topic,
                &format!("https://wiki.example/wiki/{topic}"),
                None,
            )
            .await?;
            self.page(Site::Mail, "Inbox", "https://mail.example/inbox", None)
                .await?;
            return Ok(());
        }
        if matches!(shot, Shot::Narrow | Shot::Drag | Shot::Swipe) {
            return self.crowd(8).await;
        }
        if let Shot::Count(n) = shot {
            return self.crowd(n).await;
        }
        if let Shot::Replay(moment) = shot {
            return self.replay(moment).await;
        }
        if !matches!(
            shot,
            Shot::Start | Shot::StartBare | Shot::Morning(_) | Shot::Day(_) | Shot::First(_)
        ) {
            let parent = self
                .page(
                    Site::Video,
                    SITES[0].1,
                    "https://video.example/watch?v=gpui",
                    None,
                )
                .await?;
            self.page(
                Site::Code,
                SITES[1].1,
                "https://code.example/zed-industries/zed",
                Some(parent),
            )
            .await?;
            self.page(
                Site::Docs,
                SITES[2].1,
                "https://docs.example/gpui/elements",
                Some(parent),
            )
            .await?;
            self.page(
                Site::Wiki,
                SITES[3].1,
                "https://wiki.example/wiki/Immediate_mode_GUI",
                None,
            )
            .await?;
            if flow_shot(shot) {
                self.page(
                    Site::Product,
                    "Bambino espresso machine, brushed steel",
                    "https://shop.example/espresso/bambino",
                    None,
                )
                .await?;
                self.page(
                    Site::News,
                    "The Morning Ledger",
                    "https://news.example/latest",
                    None,
                )
                .await?;
                self.page(Site::Mail, "Inbox (3)", "https://mail.example/inbox", None)
                    .await?;
            }
            self.edit(CanvasEdit::Note {
 note: None,
 text: "Questions for Thursday\nHow does the layout engine cache text?\nCompare frame times with the old build\nAsk about the Windows renderer".into(),
 }).await?;
        }
        self.sample.other = Some(self.workspace("Trip to Lisbon").await?);
        self.page(
            Site::Shop,
            "Flights to Lisbon",
            "https://shop.example/flights/lis",
            None,
        )
        .await?;
        self.page(Site::Mail, "Inbox", "https://mail.example/inbox", None)
            .await?;
        self.page(
            Site::Wiki,
            "Lisbon",
            "https://wiki.example/wiki/Lisbon",
            None,
        )
        .await?;
        self.workspace("Reading").await?;
        self.page(
            Site::Docs,
            "Text layout in practice",
            "https://docs.example/text/shaping",
            None,
        )
        .await?;
        self.page(
            Site::Wiki,
            "Typography",
            "https://wiki.example/wiki/Typography",
            None,
        )
        .await?;
        self.sample.home = Some(self.workspace("Home renovation").await?);
        if matches!(shot, Shot::Answer(_) | Shot::RunFailed) {
            self.sample.other = Some(self.workspace("Espresso machine").await?);
            self.page(
                Site::Product,
                "Bambino espresso machine, brushed steel",
                "https://shop.example/espresso/bambino",
                None,
            )
            .await?;
            self.page(
                Site::Shop,
                "Espresso machines",
                "https://shop.example/espresso",
                None,
            )
            .await?;
        } else if !matches!(shot, Shot::EmptySpace | Shot::Private(0 | 1)) {
            self.scope.workspace = today;
        }
        self.edit(CanvasEdit::Enter {
            leaving: None,
            sidebar: self.scope.space,
        })
        .await?;
        Ok(())
    }
}

fn render(
    shot: Shot,
    appearance: Appearance,
    mut product: Product,
    sample: Sample,
    group: Option<(places::SettingsGroup, bool)>,
) -> anyhow::Result<Option<RgbaImage>> {
    #[cfg(debug_assertions)]
    let scope = product.scope().0;
    let restored = product.restore.is_some();
    let task_day = product
        .link
        .current()
        .canvas
        .workspace
        .day
        .unwrap_or_else(|| TODAY.parse().unwrap());
    product.link.private = matches!(shot, Shot::Private(_));
    let timing = std::env::var_os("SHOTS_TIMING").is_some();
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_text_system(),
        Arc::new(zephium_ui::Assets),
        || {
            if std::env::var_os("SHOTS_TIMING").is_some() {
                Ok(None)
            } else {
                gpui_platform::current_headless_renderer()
            }
        },
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        zephium_ui::theme::install(appearance, cx);
        zephium_shell::bind_keys(cx);
    });
    let Sample {
        pages: made,
        other,
        home,
        replay,
    } = sample;
    let stand_in = Rc::new(RefCell::new(StandIn::new()));
    let dark = false;
    for (i, (id, site)) in made.iter().enumerate() {
        if shot == Shot::StartBare || shot == Shot::Loading && i == 3 {
            continue;
        }
        let picture = kept_picture(&replay, *id).unwrap_or_else(|| page_picture(*site, dark));
        stand_in
            .borrow_mut()
            .pictures
            .insert(*id, Arc::new(zephium_shell::media::render(picture)));
    }
    let chrome = if shot == Shot::Windows {
        Chrome::Windows
    } else {
        Chrome::Mac
    };
    let pages: Rc<RefCell<StandIn>> = stand_in.clone();
    let mut shell_entity = None;
    let width = if shot == Shot::Talk(3) {
        360.
    } else {
        WIDTH.with(|w| w.get())
    };
    let handle = cx.open_window(size(px(width), px(900.)), |window, cx| {
        let shell = cx.new(|cx| Shell::new(product, pages, chrome, window, cx));
        shell_entity = Some(shell.clone());
        cx.new(|cx| gpui_component::Root::new(shell, window, cx))
    })?;
    let Some(shell) = shell_entity else {
        anyhow::bail!("no shell");
    };
    let any: AnyWindowHandle = handle.into();
    let frame = |cx: &mut HeadlessAppContext| -> anyhow::Result<()> {
        cx.run_until_parked();
        cx.update_window(any, |_, window, cx| {
            shell.update(cx, |shell, cx| shell.take_answers(window, cx));
            window.refresh();
            window.draw(cx).clear(cx)
        })?;
        Ok(())
    };
    let draw = |cx: &mut HeadlessAppContext| -> anyhow::Result<()> {
        for _ in 0..3 {
            frame(cx)?;
        }
        Ok(())
    };
    // Pages report what they are, as a real engine would.
    cx.update_window(any, |_, window, cx| {
        shell.update(cx, |s, cx| {
            for (id, site) in &made {
                s.page_event(
                    PageEvent::Icon {
                        url: String::new(),
                        id: *id,
                        icon: kept_icon(&replay, *id).unwrap_or_else(|| site_icon(*site)),
                    },
                    window,
                    cx,
                );
                let bare = (shot == Shot::Loading && Some(*id) == made.get(3).map(|m| m.0))
                    || shot == Shot::StartBare;
                if bare {
                    continue;
                }
                let mut png = Vec::new();
                let _ = image::DynamicImage::ImageRgba8(
                    kept_picture(&replay, *id).unwrap_or_else(|| page_picture(*site, dark)),
                )
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
                s.page_event(
                    PageEvent::Picture {
                        stage: 0,
                        navigation: zephium_core::ports::engine::NavigationPresentationId::from_raw(
                            0,
                        ),
                        id: *id,
                        bytes: png.into(),
                    },
                    window,
                    cx,
                );
            }
            for (url, site) in [
                ("https://www.youtube.com/", Site::Video),
                ("https://github.com/", Site::Code),
                ("https://www.wikipedia.org/", Site::Wiki),
                ("https://mail.google.com/", Site::Mail),
            ] {
                s.page_event(
                    PageEvent::SiteIcon {
                        url: url.into(),
                        icon: site_icon(site),
                    },
                    window,
                    cx,
                );
            }
        });
    })?;
    draw(&mut cx)?;
    let first = made.first().map(|m| m.0);
    let wiki = made.get(3).map(|m| m.0);
    let act = |cx: &mut HeadlessAppContext,
               f: &dyn Fn(&mut Shell, &mut Window, &mut Context<Shell>)| {
        cx.update_window(any, |_, window, cx| {
            shell.update(cx, |s, cx| f(s, window, cx))
        })
    };
    let edit = |cx: &mut HeadlessAppContext, input: &str| -> anyhow::Result<std::time::Instant> {
        let mut prefix = input.to_owned();
        prefix.pop();
        act(cx, &|s, w, cx| s.type_in_field(&prefix, w, cx))?;
        draw(cx)?;
        wait(cx, Duration::from_millis(210));
        draw(cx)?;
        let started = std::time::Instant::now();
        act(cx, &|s, w, cx| s.type_in_field(input, w, cx))?;
        frame(cx)?;
        eprintln!("last edit to draw {:?}", started.elapsed());
        Ok(started)
    };
    match shot {
        Shot::Start | Shot::Windows => {}
        #[cfg(debug_assertions)]
        Shot::Watch(name) => {
            let rows = watches::rows(scope, &made, name)?;
            act(&mut cx, &|s, w, cx| {
                s.pretend_watch(rows.clone(), name == "sheet", w, cx);
                if matches!(name, "found" | "many") {
                    s.show_panel(Some(places::Panel::Needs), cx);
                }
            })?;
        }
        #[cfg(not(debug_assertions))]
        Shot::Watch(_) => anyhow::bail!("Watch shots require a debug build"),
        Shot::Canvas => {
            if let Some(id) = made.get(1).map(|m| m.0) {
                act(&mut cx, &|s, _, cx| s.select(id, cx))?;
            }
        }
        Shot::Field => {
            let input = std::env::var("SHOTS_FIELD").unwrap_or_else(|_| "gpui".into());
            edit(&mut cx, &input)?;
            if timing {
                return Ok(None);
            }
            if zephium_search::currency_query(&input) {
                let rates = zephium_search::Rates::parse(include_bytes!(
                    "../../../zephium-search/tests/fixtures/rates.json"
                ));
                let now = "2026-12-19T12:00:00+01:00[Europe/Warsaw]".parse()?;
                if let Some(answer) = zephium_search::answer_at(&input, rates.as_ref(), &now) {
                    act(&mut cx, &|s, _, cx| s.show_rate(&input, answer.clone(), cx))?;
                }
            }
        }
        #[cfg(debug_assertions)]
        Shot::Talk(n) => {
            let id = first.ok_or_else(|| anyhow::anyhow!("missing article"))?;
            act(&mut cx, &|s, w, cx| s.show_page(id, w, cx))?;
            for _ in 0..10 {
                wait(&cx, Duration::from_millis(80));
                draw(&mut cx)?;
            }
            act(&mut cx, &|s, w, cx| {
                const QUOTE: &str = "After the great earthquake of 1755 much of the lower town was rebuilt on a regular grid, which still shapes its streets today.";
                let mut about = zephium_host::page_tools::About::default();
                if n == 2 {
                    about.marked = Some(QUOTE.into());
                    about.questions = &[
                        "What does this passage mean?",
                        "How does it fit the rest of the page?",
                    ];
                } else {
                    about.questions = &[
                        "What’s the main point?",
                        "What evidence supports it?",
                        "What’s left unanswered?",
                    ];
                }
                let answer = matches!(n, 1 | 3).then(|| {
                    let part = answer::Part::Text {
                        title: "".into(),
                        text: "After the 1755 earthquake, Lisbon rebuilt much of the lower town on a regular grid. That layout still shapes its streets today.".into(),
                        sources: vec![1],
                        live: false,
                    };
                    let source = answer::Source {
                        card: Some(id),
                        site: "Openpedia".into(),
                        title: "Lisbon".into(),
                        entered: false,
                        url: Some("https://wiki.example/wiki/Lisbon".into()),
                        live: true,
                        icon: None,
                        picture: None,
                    };
                    let view = answer::AnswerView {
                        said: None,
                        stands: None,
                        road: None,
                        card: id,
                        asked: "Why does the lower town have such straight streets?".into(),
                        next: None,
                        blocks: vec![answer::Block { id: 1, part }],
                        sources: vec![source],
                    };
                    (view, QUOTE.to_owned())
                });
                s.pretend_talk(about, answer, w, cx);
            })?;
        }
        #[cfg(not(debug_assertions))]
        Shot::Talk(_) => anyhow::bail!("Talk shots require a debug build"),
        Shot::Open if restored => {}
        Shot::Open | Shot::HiddenOpen => {
            if shot == Shot::HiddenOpen {
                act(&mut cx, &|s, w, cx| s.command(Command::Sidebar, w, cx))?;
            }
            if let Some(id) = first {
                act(&mut cx, &|s, w, cx| s.open(id, w, cx))?;
                for _ in 0..12 {
                    wait(&cx, Duration::from_millis(80));
                    draw(&mut cx)?;
                }
            }
        }
        Shot::Hidden => act(&mut cx, &|s, w, cx| s.command(Command::Sidebar, w, cx))?,
        Shot::Peek => act(&mut cx, &|s, _, cx| s.peek_at(other, cx))?,
        Shot::Switcher => {
            for id in [wiki, first].into_iter().flatten() {
                act(&mut cx, &|s, w, cx| s.open(id, w, cx))?;
                for _ in 0..10 {
                    wait(&cx, Duration::from_millis(80));
                    draw(&mut cx)?;
                }
            }
            act(&mut cx, &|s, w, cx| s.command(Command::Recent, w, cx))?;
        }
        Shot::Return(i) => {
            act(&mut cx, &|s, w, cx| s.open_app_at(0, w, cx))?;
            for _ in 0..10 {
                wait(&cx, Duration::from_millis(80));
                draw(&mut cx)?;
            }
            act(&mut cx, &|s, w, cx| {
                s.set_travel(Duration::from_secs(4), cx);
                s.command(Command::Escape, w, cx);
            })?;
            draw(&mut cx)?;
            let at = [0., 0.3, 0.8, 1.5, 4.5][i as usize];
            wait(&cx, Duration::from_secs_f32(at));
        }
        Shot::Search(_) | Shot::Trail | Shot::Offline | Shot::Nothing => {
            let started = if timing {
                let named = std::env::var("SHOTS_SEARCHES")?;
                let words = named
                    .split('|')
                    .nth(1)
                    .ok_or_else(|| anyhow::anyhow!("missing query"))?;
                let started = edit(&mut cx, words)?;
                act(&mut cx, &|s, w, cx| s.command(Command::Escape, w, cx))?;
                started
            } else {
                std::time::Instant::now()
            };
            let searches = match shot {
                Shot::Search(mode) => searches::one(mode)?,
                Shot::Trail => searches::many()?,
                Shot::Nothing => searches::nothing()?,
                _ => searches::failed(),
            };
            let layer = cx.update_window(any, |_, _, cx| shell.read(cx).search())?;
            let reads = std::env::var_os("SHOTS_READ").is_some();
            for search in searches {
                let asked = Search {
                    query: search.words.clone().into(),
                    mode: search.mode,
                };
                act(&mut cx, &|s, _, cx| {
                    s.set_travel(Duration::ZERO, cx);
                    s.begin_search(asked.clone(), cx);
                })?;
                cx.update(|cx| {
                    layer.update(cx, |l, cx| {
                        l.set_reader(searches::reader());
                        let failed = match search.found {
                            Ok(found) => {
                                l.fill(None, found, cx);
                                None
                            }
                            Err(error) => Some(error),
                        };
                        l.finish(failed, cx);
                    })
                });
                frame(&mut cx)?;
                if timing {
                    eprintln!("last edit to map draw {:?}", started.elapsed());
                    return Ok(None);
                }
                if matches!(shot, Shot::Search(_)) {
                    eprintln!("replay to first draw {:?}", started.elapsed());
                }
                // Pages and pictures come over the network.
                let mut still = 0;
                for _ in 0..if reads { 150 } else { 4 } {
                    wait(&cx, Duration::from_millis(100));
                    draw(&mut cx)?;
                    let reading = cx.update(|cx| layer.read(cx).reading());
                    still = if reading { 0 } else { still + 1 };
                    if still == 4 {
                        break;
                    }
                }
            }
            for key in searches::keys() {
                if let Some((from, to)) = searches::drag(&key) {
                    for event in searches::carry(from, to) {
                        cx.update_window(any, |_, window, cx| {
                            window.dispatch_event(event, cx);
                        })?;
                        draw(&mut cx)?;
                    }
                    continue;
                }
                let map = layer.clone();
                let enters = key == "f6";
                let stroke = Keystroke::parse(key.leak()).ok();
                cx.update_window(any, move |_, window, cx| {
                    if enters {
                        let focus = map.read(cx).focus();
                        focus.focus(window, cx);
                    } else if let Some(stroke) = stroke {
                        window.dispatch_keystroke(stroke, cx);
                    }
                })?;
                for _ in 0..5 {
                    wait(&cx, Duration::from_millis(80));
                    draw(&mut cx)?;
                }
                if std::env::var_os("SHOTS_FOCUS").is_some() {
                    let held = cx.update_window(any, |_, window, cx| {
                        let map = layer.read(cx).focus();
                        (map.is_focused(window), window.focused(cx).is_some())
                    })?;
                    println!("map has focus, anything has focus: {held:?}");
                }
            }
        }
        Shot::Modes => act(&mut cx, &|s, w, cx| {
            s.draw_searches(true);
            s.type_in_field("espresso machine under 300", w, cx);
        })?,
        Shot::Ask(k) => {
            if let Some(id) = first {
                act(&mut cx, &|s, w, cx| s.open(id, w, cx))?;
                for _ in 0..12 {
                    wait(&cx, Duration::from_millis(80));
                    draw(&mut cx)?;
                }
                let question = match k {
                    0 => Question::Access(Access::Camera),
                    1 => Question::SignIn {
                        accounts: vec!["ana.lima@example.com".into(), "ana@studio.example".into()],
                    },
                    2 => Question::Certificate {
                        problem: "The certificate for video.example expired 12 days ago.".into(),
                        can_continue: true,
                    },
                    3 => Question::Download {
                        name: "gpui-talk-slides.pdf".into(),
                        size: Some(4_812_000),
                    },
                    4 => Question::Files {
                        multiple: true,
                        kinds: vec!["Images".into(), "PDF".into()],
                    },
                    5 => Question::Dialog {
                        text: String::new(),
                        confirm: true,
                        leaving: true,
                    },
                    6 => Question::Credentials {
                        proxy: false,
                        insecure: false,
                        retry: true,
                    },
                    _ => Question::Prompt {
                        text: "Name this playlist".into(),
                        default: "Watch later".into(),
                    },
                };
                act(&mut cx, &|s, w, cx| {
                    s.ask(id, 1, "video.example".into(), question.clone(), w, cx);
                    if k == 0 {
                        s.ask(
                            id,
                            2,
                            "video.example".into(),
                            Question::Access(Access::Microphone),
                            w,
                            cx,
                        );
                    }
                })?;
            }
        }
        Shot::First(i) => {
            act(&mut cx, &|s, w, cx| {
                s.type_in_field("https://video.example/watch?v=gpui", w, cx);
                s.accept_field(w, cx);
            })?;
            let at = [0., 0.08, 0.22, 0.45][i as usize];
            let start = std::time::Instant::now();
            while start.elapsed().as_secs_f32() < at {
                draw(&mut cx)?;
            }
        }
        Shot::Loading | Shot::StartBare => {}
        Shot::Morning(0) => {
            act(&mut cx, &|s, _, cx| {
                s.set_travel(Duration::ZERO, cx);
                s.set_today(task_day, cx);
                let mut tasks = day_tasks(other, home, 0);
                let sample: zephium_core::tasks::Date = TODAY.parse().expect("sample date");
                for t in &mut tasks.tasks {
                    t.due = t
                        .due
                        .and_then(|d| d.add_days(task_day.epoch_days() - sample.epoch_days()));
                    if t.title == "/morning" {
                        t.by = Some("/morning".into());
                    }
                    if let Some(result) = &mut t.outcome {
                        result.picture = None;
                    }
                }
                s.set_tasks(tasks, cx);
                s.show_everything(cx);
                s.set_visits(
                    other.map(|w| (w, "Yesterday".into())).into_iter().collect(),
                    cx,
                );
            })?;
        }
        Shot::Morning(1) => {}
        Shot::Morning(i @ 2..=3) => {
            use zephium_core::product::{Agenda, Event, Planned};
            let day: zephium_core::tasks::Date =
                "2026-12-16".parse().map_err(anyhow::Error::msg)?;
            act(&mut cx, &|s, w, cx| {
                s.set_today(task_day, cx);
                s.open_calendar_on(day, i == 3, w, cx);
                let tasks = [
                    ("Call the printer", 0, None),
                    ("Book the studio", 0, None),
                    ("Review proofs", 0, Some("09:00")),
                    ("Check invoice", 0, Some("09:15")),
                    ("Ship samples", 0, Some("11:30")),
                    ("Layout review", -1, Some("10:00")),
                    ("Print run", 1, Some("09:30")),
                    ("Sign off", 2, Some("12:30")),
                    ("Check stock", -2, Some("08:00")),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (title, d, time))| Planned {
                    id: (i as u128 + 1).into(),
                    title: title.into(),
                    date: day.add_days(d),
                    time: time.map(String::from),
                    minutes: Some(if i == 2 { 45 } else { 30 }),
                    done: false,
                })
                .collect();
                s.present_calendar(
                    Agenda {
                        revision: 0,
                        tasks,
                        events: vec![
                            Event {
                                date: day,
                                minute: 505,
                                minutes: Some(25),
                                title: "Focus".into(),
                            },
                            Event {
                                date: day,
                                minute: 610,
                                minutes: None,
                                title: "Paper is back in stock".into(),
                            },
                        ],
                        more: false,
                    },
                    cx,
                );
            })?;
        }
        Shot::Morning(i) => {
            let spot = cx.update_window(any, |_, _, cx| shell.read(cx).free_spot())?;
            let layer = cx.update_window(any, |_, _, cx| shell.read(cx).flow_layer())?;
            let mut item = pieces().remove(3);
            item.name = "Orders shipped".into();
            item.site = "studio.example".into();
            item.icon = None;
            let mut rows = vec![vec![s("Day"), s("Orders"), s("Returns")]];
            for (n, (count, returns)) in [(32, 1), (56, 3), (44, 1), (68, 0), (84, 2)]
                .into_iter()
                .enumerate()
            {
                rows.push(vec![
                    if i == 5 {
                        format!("2026-12-{}", n + 14).into()
                    } else {
                        s(["Monday", "Tuesday", "Wednesday", "Thursday", "Friday"][n])
                    },
                    count.to_string().into(),
                    returns.to_string().into(),
                ]);
            }
            item.reading = flow::Reading::Table(rows);
            let area = Rect::new(spot.x, spot.y, 460., flow::piece_height(&item, 460.));
            cx.update(|cx| layer.update(cx, |l, cx| l.set_pieces(vec![(item, area)], cx)));
            act(&mut cx, &|s, _, cx| {
                s.set_travel(Duration::ZERO, cx);
                s.look_at(area, cx);
            })?;
        }
        Shot::Day(k) => {
            act(&mut cx, &|s, _, cx| {
                s.set_today(TODAY.parse().expect("a day"), cx);
                s.set_tasks(day_tasks(other, home, k), cx);
                let seen = [(other, "Yesterday"), (home, "Tuesday")];
                let seen = seen
                    .into_iter()
                    .filter_map(|(w, day)| Some((w?, day.into())));
                s.set_visits(seen.collect(), cx);
            })?;
            for _ in 0..4 {
                wait(&cx, Duration::from_millis(80));
                draw(&mut cx)?;
            }
            if k == 3 {
                act(&mut cx, &|s, w, cx| {
                    s.type_in_field("https://video.example/watch?v=gpui", w, cx);
                    s.accept_field(w, cx);
                })?;
                for _ in 0..14 {
                    wait(&cx, Duration::from_millis(80));
                    draw(&mut cx)?;
                }
            }
            if k == 4 {
                for key in ["down", "down", "right", "down"] {
                    let key = Keystroke::parse(key)?;
                    cx.update_window(any, |_, window, cx| window.dispatch_keystroke(key, cx))?;
                    draw(&mut cx)?;
                }
            }
        }
        Shot::Grab(k) => {
            let target = made
                .iter()
                .find(|m| m.1 == if k == 0 { Site::Product } else { Site::News });
            if let Some(&(id, ..)) = target {
                act(&mut cx, &|s, w, cx| s.open(id, w, cx))?;
                for _ in 0..12 {
                    wait(&cx, Duration::from_millis(80));
                    draw(&mut cx)?;
                }
                let grab = if k == 0 {
                    flow::GrabView {
                        card: id,
                        at: (0.54, 0.266, 0.085, 0.06),
                        name: "Price".into(),
                        preview: "$279".into(),
                        list: None,
                        follow: flow::Follow::Item,
                    }
                } else {
                    flow::GrabView {
                        card: id,
                        at: (0.512, 0.172, 0.484, 0.415),
                        name: "Latest".into(),
                        preview: "5 headlines".into(),
                        list: Some(7),
                        follow: flow::Follow::Top(5),
                    }
                };
                act(&mut cx, &|s, _, cx| s.point(Some(grab.clone()), cx))?;
            }
        }
        Shot::Pieces | Shot::Board => {
            let spot = cx.update_window(any, |_, _, cx| shell.read(cx).free_spot())?;
            let layer = cx.update_window(any, |_, _, cx| shell.read(cx).flow_layer())?;
            let list = pieces();
            let area = if shot == Shot::Pieces {
                let mut cols = [spot.y, spot.y];
                let mut placed = Vec::new();
                for p in list {
                    let c = if cols[0] <= cols[1] { 0 } else { 1 };
                    let h = flow::piece_height(&p, flow::PIECE_W);
                    let r = Rect::new(
                        spot.x + c as f32 * (flow::PIECE_W + 24.),
                        cols[c],
                        flow::PIECE_W,
                        h,
                    );
                    cols[c] += h + 24.;
                    placed.push((p, r));
                }
                let all = Rect::new(
                    spot.x,
                    spot.y,
                    flow::PIECE_W * 2. + 24.,
                    cols[0].max(cols[1]) - spot.y,
                );
                cx.update(|cx| layer.update(cx, |l, cx| l.set_pieces(placed, cx)));
                all
            } else {
                let board = flow::BoardView {
                    command: "/morning".into(),
                    when: "Today at 8:30 · took 41 s".into(),
                    summary: "The espresso machine dropped to $279, three emails wait, and the tram line made the news.".into(),
                    pieces: pieces().into_iter().take(4).collect(),
                    problems: vec![("Read the weather".into(), flow::Why::Unclear)],
                };
                let (_, h) = flow::board_places(&board, 940.);
                let r = Rect::new(spot.x, spot.y, 940., h);
                cx.update(|cx| layer.update(cx, |l, cx| l.set_board(Some((board, r)), cx)));
                r
            };
            act(&mut cx, &|s, _, cx| {
                s.set_travel(Duration::ZERO, cx);
                s.set_workflows(workflows(), cx);
                s.look_at(area, cx);
            })?;
            for _ in 0..6 {
                wait(&cx, Duration::from_millis(100));
                draw(&mut cx)?;
            }
        }
        Shot::Recorder | Shot::Stop(_) | Shot::Downloads | Shot::DownloadLine => {
            if let Some(&(id, ..)) = made.iter().find(|m| m.1 == Site::Product) {
                act(&mut cx, &|s, w, cx| s.open(id, w, cx))?;
                for _ in 0..12 {
                    wait(&cx, Duration::from_millis(80));
                    draw(&mut cx)?;
                }
                act(&mut cx, &|s, _, cx| {
                    s.set_workflows(workflows(), cx);
                    if matches!(shot, Shot::Downloads | Shot::DownloadLine) {
                        use zephium_shell::downloads::{Downloading, Got};
                        let d =
                            |id: &str, name: &str, received: u64, total: Option<u64>, got: Got| {
                                Downloading {
                                    id: id.to_string().into(),
                                    name: name.to_string().into(),
                                    site: "shop.example".into(),
                                    received,
                                    total,
                                    got,
                                    insecure: false,
                                    at: 0,
                                }
                            };
                        s.set_downloads(
                            vec![
                                d(
                                    "1",
                                    "Bambino-manual.pdf",
                                    4_200_000,
                                    Some(18_000_000),
                                    Got::Coming,
                                ),
                                d(
                                    "2",
                                    "descaling-guide.pdf",
                                    2_400_000,
                                    Some(2_400_000),
                                    Got::Done,
                                ),
                                d(
                                    "3",
                                    "warranty-setup.exe",
                                    6_100_000,
                                    Some(6_100_000),
                                    Got::Held,
                                ),
                                d("4", "receipt.pdf", 90_000, Some(90_000), Got::Done),
                            ],
                            cx,
                        );
                        s.show_downloads(shot == Shot::Downloads, cx);
                    } else if shot == Shot::Recorder {
                        s.recording(
                            Some(flow::RecorderView {
                                command: "/morning".into(),
                                steps: vec![
                                    "Open shop.example".into(),
                                    "Search for “espresso machine”".into(),
                                    "Open “Bambino espresso machine”".into(),
                                    "Read the price: $279".into(),
                                ],
                                paused: false,
                                started: std::time::Instant::now() - Duration::from_secs(74),
                            }),
                            cx,
                        );
                    } else {
                        let k = match shot {
                            Shot::Stop(k) => k,
                            _ => 0,
                        };
                        s.stop_before(Some(stop_view(k)), cx);
                    }
                })?;
            }
        }
        Shot::Review => act(&mut cx, &|s, w, cx| {
            s.set_workflows(workflows(), cx);
            s.review(
                "Morning check",
                "/morning",
                vec![
                    review_step(0, "Open shop.example", flow::StepKind::Visit, None),
                    review_step(
                        1,
                        "Read the price of the Bambino espresso machine",
                        flow::StepKind::Read,
                        Some(true),
                    ),
                    review_step(2, "Open news.example", flow::StepKind::Visit, None),
                    review_step(
                        3,
                        "Read the top 5 latest headlines",
                        flow::StepKind::Read,
                        Some(true),
                    ),
                    review_step(
                        4,
                        "Read how many emails are unread",
                        flow::StepKind::Read,
                        Some(true),
                    ),
                    review_step(
                        5,
                        "Read the weather for Lisbon",
                        flow::StepKind::Read,
                        Some(false),
                    ),
                    review_step(
                        6,
                        "Press “Archive” on read newsletters",
                        flow::StepKind::Changes,
                        None,
                    ),
                ],
                w,
                cx,
            );
        })?,
        Shot::Run => {
            let marks = [
                (Site::Product, flow::RunState::Done, "Read the price: $279"),
                (
                    Site::News,
                    flow::RunState::Working,
                    "Reading the top 5 headlines",
                ),
                (
                    Site::Mail,
                    flow::RunState::Waiting,
                    "Next: count unread email",
                ),
            ];
            act(&mut cx, &|s, _, cx| {
                s.set_workflows(workflows(), cx);
                for (site, state, label) in marks {
                    if let Some(&(id, ..)) = made.iter().find(|m| m.1 == site) {
                        s.mark_run(id, Some((state, label.into())), cx);
                    }
                }
                s.show_everything(cx);
            })?;
            for _ in 0..6 {
                wait(&cx, Duration::from_millis(100));
                draw(&mut cx)?;
            }
        }
        Shot::Fact(kind, far) => {
            act(&mut cx, &|s, _, cx| {
                s.set_travel(Duration::ZERO, cx);
                s.show_answer(Some(facts::view(kind)), cx);
            })?;
            for step in 0..2 {
                for _ in 0..5 {
                    wait(&cx, Duration::from_millis(100));
                    draw(&mut cx)?;
                }
                act(&mut cx, &|s, _, cx| {
                    s.face_answer(cx);
                    if far && step == 1 {
                        s.show_everything(cx);
                    }
                })?;
            }
            for _ in 0..5 {
                wait(&cx, Duration::from_millis(100));
                draw(&mut cx)?;
            }
        }
        Shot::Island(kind) => {
            let page = made.first().map(|m| m.0);
            let run = |now| answer::RunView {
                id: 1,
                asked: "Which espresso machine should I get for under $300?".into(),
                now,
                pages: Vec::new(),
            };
            act(&mut cx, &|s, w, cx| {
                use answer::{Now, Remedy};
                use zephium_shell::island::Voice;
                let works = Now::Working("Reading 3 pages about espresso machines".into());
                let now = match ISLANDS[kind as usize] {
                    "works" | "opened" | "asks" => Some(works),
                    "page" => page.map(Now::NeedsPage),
                    "done" => Some(Now::Done("An answer from 6 pages".into())),
                    "failed" => Some(Now::Failed {
                        what: "The answer service is busy. Try again shortly.".into(),
                        remedies: vec![Remedy::TryAgain],
                    }),
                    _ => None,
                };
                s.set_run(now.map(run), w, cx);
                match ISLANDS[kind as usize] {
                    "opened" => s.open_run(true, cx),
                    "asks" => s.stop_before(Some(stop_view(0)), cx),
                    "hears" => s.show_voice(
                        Some(Voice::Hears(
                            "Find us a quiet place to stay in".into(),
                            [0.3, 0.8, 0.5, 1., 0.4],
                        )),
                        cx,
                    ),
                    "says" => s.show_voice(
                        Some(Voice::Says(
                            "The Memmo Alfama is the quietest of the three.".into(),
                            [0.2, 0.5, 0.9, 0.6, 0.3],
                        )),
                        cx,
                    ),
                    _ => {}
                }
            })?;
            if ISLANDS[kind as usize] == "hover" {
                // On the second page of the first row.
                let over = gpui::MouseMoveEvent {
                    position: gpui::point(px(841.), px(200.)),
                    pressed_button: None,
                    modifiers: Default::default(),
                };
                cx.update_window(any, |_, window, cx| {
                    window.dispatch_event(gpui::PlatformInput::MouseMove(over), cx);
                })?;
            }
            for _ in 0..10 {
                wait(&cx, Duration::from_millis(100));
                draw(&mut cx)?;
            }
        }
        Shot::Answer(_) | Shot::RunFailed | Shot::RunSetUp => {
            let product = made
                .iter()
                .rev()
                .find(|m| m.1 == Site::Product)
                .map(|m| m.0);
            let shop = made.iter().rev().find(|m| m.1 == Site::Shop).map(|m| m.0);
            let (stage, budget) = match shot {
                Shot::Answer(0) => (0, 300),
                Shot::Answer(2) => (2, 200),
                Shot::Answer(k) => (k, 300),
                Shot::RunFailed => (0, 300),
                _ => (9, 300),
            };
            act(&mut cx, &|s, w, cx| {
                s.set_travel(Duration::ZERO, cx);
                if shot == Shot::RunSetUp {
                    s.set_run(
                        Some(answer::RunView {
                            id: 1,
                            asked: "Which espresso machine should I get for under $300?".into(),
                            now: answer::Now::NotSetUp,
                            pages: Vec::new(),
                        }),
                        w,
                        cx,
                    );
                    return;
                }
                let failed = shot == Shot::RunFailed;
                let mut view = espresso_answer(product, shop, if failed { 0 } else { stage }, 300);
                if failed {
                    view.next = None;
                }
                s.show_answer(Some(view), cx);
                let now = if failed {
                    answer::Now::Failed {
                        what: "shop.example wants you to sign in before it shows prices.".into(),
                        remedies: [answer::Remedy::TryAgain]
                            .into_iter()
                            .chain(product.map(|c| answer::Remedy::Open(c, "Sign in".into())))
                            .collect(),
                    }
                } else {
                    answer::Now::Working(
                        "Reading 5 machines on shop.example · price and rating".into(),
                    )
                };
                if stage == 0 {
                    s.set_run(
                        Some(answer::RunView {
                            id: 1,
                            asked: "Which espresso machine should I get for under $300?".into(),
                            now,
                            pages: vec!["https://shop.example/espresso".into()],
                        }),
                        w,
                        cx,
                    );
                    if let Some(p) = product {
                        s.mark_run(
                            p,
                            Some(if failed {
                                (flow::RunState::NeedsYou, "Asks you to sign in".into())
                            } else {
                                (flow::RunState::Done, "Read price and rating".into())
                            }),
                            cx,
                        );
                    }
                    if let Some(c) = shop.filter(|_| !failed) {
                        s.mark_run(
                            c,
                            Some((flow::RunState::Working, "Reading 5 machines".into())),
                            cx,
                        );
                    }
                }
            })?;
            draw(&mut cx)?;
            if budget != 0 && stage == 2 {
                act(&mut cx, &|s, _, cx| {
                    let written = std::collections::HashMap::from([(2, 300)]);
                    s.answers()
                        .update(cx, |l, _| l.set_choices(written, Default::default()));
                    s.show_answer(Some(espresso_answer(product, shop, 2, budget)), cx)
                })?;
            }
            if stage == 3 {
                act(&mut cx, &|s, _, cx| s.point_at_source(Some(1), cx))?;
            }
            act(&mut cx, &|s, _, cx| {
                let mut all = s.answer_bounds(cx).unwrap_or(Rect::new(0., 0., 680., 600.));
                // While it works, every card it reads; after, the answer and
                // the card beside it.
                let cards = s.card_rects();
                let near = cards
                    .iter()
                    .copied()
                    .max_by(|a, b| (a.origin.x + a.size.x).total_cmp(&(b.origin.x + b.size.x)));
                if stage == 0 {
                    for r in cards {
                        all = join(all, r);
                    }
                } else if let Some(r) = near.filter(|_| stage == 3) {
                    all = join(all, r);
                }
                // The answer keeps a readable size; cards beside it may be cut.
                s.look_near(all, 0.5, cx);
            })?;
            for _ in 0..8 {
                wait(&cx, Duration::from_millis(100));
                draw(&mut cx)?;
            }
        }
        Shot::Replay(moment) => {
            let Some(replay) = &replay else {
                anyhow::bail!("no run was recorded");
            };
            replay.show(moment, &mut cx, any, &shell, &draw)?;
        }
        Shot::FirstRun => {}
        Shot::EmptySpace | Shot::Private(0) => {}
        Shot::Private(n) => {
            if let Some(id) = first.filter(|_| n == 2) {
                act(&mut cx, &|s, w, cx| s.open(id, w, cx))?;
            }
            act(&mut cx, &|s, w, cx| s.command(Command::Sidebar, w, cx))?;
            for _ in 0..12 {
                wait(&cx, Duration::from_millis(80));
                draw(&mut cx)?;
            }
        }
        Shot::Notebook(n) => {
            if let Some(id) = first.filter(|_| matches!(n, 1 | 3 | 4)) {
                act(&mut cx, &|s, w, cx| s.show_page(id, w, cx))?;
                draw(&mut cx)?;
            }
            act(&mut cx, &|s, w, cx| {
                notebook::show(s, n, cx);
                if n == 7
                    && let Some(&note) = s.card_rects().first()
                {
                    s.set_travel(Duration::ZERO, cx);
                    s.look_at(note, cx);
                }
                if n == 6 {
                    s.set_run(
                        Some(answer::RunView {
                            id: 1,
                            asked: "Find a printer".into(),
                            now: answer::Now::Working("Checking paper sizes".into()),
                            pages: vec![],
                        }),
                        w,
                        cx,
                    );
                }
            })?;
            for _ in 0..8 {
                wait(&cx, Duration::from_millis(80));
                draw(&mut cx)?;
            }
        }
        Shot::Tasks(8) => {
            act(&mut cx, &|s, _, cx| s.set_today(TODAY.parse().unwrap(), cx))?;
        }
        Shot::Tasks(n) => {
            if let Some(id) = first.filter(|_| n == 7) {
                act(&mut cx, &|s, w, cx| s.show_page(id, w, cx))?;
                draw(&mut cx)?;
            }
            act(&mut cx, &|s, _, cx| {
                s.set_today(task_day, cx);
                s.show_panel(Some(places::Panel::Tasks), cx);
                planner::day(s, n, task_day, cx);
            })?;
            draw(&mut cx)?;
            draw(&mut cx)?;
            act(&mut cx, &|s, w, cx| {
                planner::interact(s, n, task_day, w, cx)
            })?;
            // The mark in the sidebar glides to its row first.
            for _ in 0..6 {
                wait(&cx, Duration::from_millis(80));
                draw(&mut cx)?;
            }
        }
        Shot::Needs(_) | Shot::Knows(_) => {
            act(&mut cx, &|s, w, cx| {
                s.set_today(TODAY.parse().expect("a day"), cx);
                s.set_workflows(workflows(), cx);
                let much = match shot {
                    Shot::Needs(1) | Shot::Knows(2) => Much::Nothing,
                    _ => Much::Some,
                };
                let mut list = tasks(other, home, much);
                if shot == Shot::Needs(0) {
                    // Its question is the one at the top.
                    list.tasks.retain(|t| t.title != "Plan the Lisbon weekend");
                }
                s.set_tasks(list, cx);
                if much != Much::Nothing {
                    s.set_known(known(other, home), cx);
                    s.set_suggestions(suggestions(), cx);
                }
                if shot == Shot::Needs(0) {
                    s.stop_before(Some(stop_view(1)), cx);
                }
                s.show_panel(
                    Some(match shot {
                        Shot::Needs(_) => places::Panel::Needs,
                        _ => places::Panel::Knows,
                    }),
                    cx,
                );
                if shot == Shot::Knows(1) {
                    s.correct_fact(1.into(), w, cx);
                }
            })?;
            draw(&mut cx)?;
            draw(&mut cx)?;
        }
        Shot::Command => act(&mut cx, &|s, w, cx| {
            s.set_workflows(workflows(), cx);
            s.type_in_field("/", w, cx);
        })?,
        Shot::Count(_) | Shot::Narrow | Shot::Drag | Shot::Swipe => {
            act(&mut cx, &|s, _, cx| s.show_everything(cx))?;
            for _ in 0..6 {
                wait(&cx, Duration::from_millis(100));
                draw(&mut cx)?;
            }
        }
        Shot::Opening(i) => {
            if let Some(id) = first {
                act(&mut cx, &|s, w, cx| {
                    s.set_travel(Duration::from_secs(4), cx);
                    s.open(id, w, cx);
                })?;
                draw(&mut cx)?;
                let at = [0., 0.35, 0.8, 1.5][i as usize];
                wait(&cx, Duration::from_secs_f32(at));
            }
        }
    }
    for _ in 0..if matches!(shot, Shot::Morning(_)) {
        12
    } else {
        4
    } {
        wait(&cx, Duration::from_millis(60));
        draw(&mut cx)?;
    }
    if matches!(shot, Shot::Drag | Shot::Swipe) {
        use zephium_ui::tokens::{size, space};
        // The first page below the app tiles, space name and Today.
        let position = point(
            size::tools() + size::card() / 2.,
            size::rim() + size::field_bar() + size::control_l() + space::s12() + size::row() * 2.5,
        );
        let send = |cx: &mut HeadlessAppContext, event| -> anyhow::Result<()> {
            cx.update_window(any, |_, w, cx| w.dispatch_event(event, cx))?;
            frame(cx)
        };
        if shot == Shot::Drag {
            send(
                &mut cx,
                PlatformInput::MouseDown(MouseDownEvent {
                    position,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }),
            )?;
            send(
                &mut cx,
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: position + point(space::s12(), size::row() * 3.),
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                }),
            )?;
        } else {
            send(
                &mut cx,
                PlatformInput::Scroll(ScrollEvent {
                    position,
                    delta: ScrollDelta::Pixels(point(-size::card() * 0.56, px(0.))),
                    touch_phase: TouchPhase::Started,
                    ..Default::default()
                }),
            )?;
        }
    }
    anyhow::ensure!(!timing, "missing sample");
    if let Some((group, adjust)) = group {
        act(&mut cx, &|s, w, cx| {
            s.show_settings(group, cx);
            if adjust && group == places::SettingsGroup::Look {
                s.name_theme(w, cx);
            }
        })?;
        if adjust && group == places::SettingsGroup::Account {
            draw(&mut cx)?;
            act(&mut cx, &|s, w, cx| s.show_sign_in(w, cx))?;
        } else if adjust && group != places::SettingsGroup::Look {
            draw(&mut cx)?;
            act(&mut cx, &|s, w, cx| {
                s.find_setting(
                    if group == places::SettingsGroup::Agent
                        && std::env::args().nth(2).as_deref() == Some("account")
                    {
                        "memory"
                    } else if group == places::SettingsGroup::Agent {
                        "agent permissions"
                    } else {
                        "subscription"
                    },
                    w,
                    cx,
                )
            })?;
        }
        for _ in 0..4 {
            wait(&cx, Duration::from_millis(70));
            draw(&mut cx)?;
        }
    }
    Ok(Some(cx.capture_screenshot(any)?))
}

fn settings(runtime: &tokio::runtime::Runtime, dir: &Path) -> anyhow::Result<()> {
    use places::SettingsGroup as G;
    use zephium_core::preferences::{Preference, PreferenceValue};
    use zephium_host::settings::SettingChange;
    use zephium_ui::recipe::{Density, Light, Type, THEMES};
    let draw = |shot,
                group,
                appearance,
                recipe: zephium_ui::recipe::Recipe|
     -> anyhow::Result<RgbaImage> {
        let (directory, temp) = zephium_host::ProfileDirectory::throwaway()?;
        let profile = runtime.block_on(Profile::prepare(directory))?;
        let mut book = zephium_ui::recipe::Library::new(recipe);
        if matches!(group, Some((G::Look, true))) {
            book.default.name = Some("Slate".into());
            book.saved
                .insert("Garden after the rain".into(), THEMES[3].1);
        }
        let raw = book
            .encode()
            .ok_or_else(|| anyhow::anyhow!("Invalid theme"))?;
        let reply = profile
            .settings
            .ask(SettingChange::Set(
                Preference::Styles,
                PreferenceValue::Text(raw),
            ))
            .map_err(anyhow::Error::msg)?;
        runtime.block_on(reply)?.map_err(anyhow::Error::msg)?;
        let (mut product, writer, sample) = runtime.block_on(prepare(&profile, shot))?;
        if matches!(group, Some((G::Agent, _))) {
            use zephium_host::contract::{Ask, Outcome};
            for fact in [
                "I prefer trains for short trips.",
                "For furniture, show measurements in centimetres.",
            ] {
                let added = product.link.ask(Ask::Remember(fact.into()));
                anyhow::ensure!(matches!(runtime.block_on(added.settled)?, Outcome::Done(_)));
                product.link.advance();
            }
        }
        let result = render(shot, appearance, product, sample, group);
        anyhow::ensure!(runtime.block_on(writer.finish()));
        anyhow::ensure!(runtime.block_on(profile.close()));
        temp.close()?;
        result?.ok_or_else(|| anyhow::anyhow!("no picture"))
    };
    if std::env::args().nth(2).as_deref() == Some("account") {
        for (mode, label, mut recipe) in [
            (Appearance::Light, "light", THEMES[0].1),
            (Appearance::Dark, "carbon", THEMES[4].1),
        ] {
            if label == "carbon" {
                recipe.text = Type::Large;
                recipe.density = Density::Spacious;
                WIDTH.with(|w| w.set(900.));
            }
            for (name, group, adjust) in [
                ("agent", G::Agent, false),
                ("memory", G::Agent, true),
                ("connections", G::Connections, false),
                ("sign-in", G::Account, true),
            ] {
                draw(Shot::Start, Some((group, adjust)), mode, recipe)?
                    .save(dir.join(format!("{name}-{label}.png")))?;
            }
        }
        return Ok(());
    }
    if std::env::args().nth(2).as_deref() == Some("settings-rest") {
        for (mode, label, mut recipe) in [
            (Appearance::Light, "light", THEMES[0].1),
            (Appearance::Dark, "carbon", THEMES[4].1),
        ] {
            if label == "carbon" {
                recipe.text = Type::Large;
                recipe.density = Density::Spacious;
            }
            for (name, group, find) in [
                ("agent", G::Agent, false),
                ("account", G::Account, false),
                ("connections", G::Connections, false),
                ("languages", G::General, false),
                ("rules", G::Agent, true),
                ("subscription", G::General, true),
            ] {
                draw(Shot::Start, Some((group, find)), mode, recipe)?
                    .save(dir.join(format!("{name}-{label}.png")))?;
            }
        }
        WIDTH.with(|w| w.set(900.));
        for group in [G::Agent, G::General] {
            draw(
                Shot::Start,
                Some((group, false)),
                Appearance::Light,
                zephium_ui::recipe::Recipe {
                    text: Type::Large,
                    density: Density::Spacious,
                    ..THEMES[0].1
                },
            )?
            .save(dir.join(format!("{group:?}-narrow.png")))?;
        }
        return Ok(());
    }
    if std::env::args().nth(2).as_deref() == Some("morning-set") {
        for (appearance, name) in [(Appearance::Light, "Light"), (Appearance::Dark, "Carbon")] {
            let mut recipe = THEMES.iter().find(|t| t.0 == name).unwrap_or(&THEMES[0]).1;
            if name == "Carbon" {
                recipe.text = Type::Large;
                recipe.density = Density::Spacious;
                WIDTH.with(|w| w.set(860.));
            }
            for i in 0..6 {
                let shot = Shot::Morning(i);
                if std::env::var("SHOTS_ONLY")
                    .is_ok_and(|list| !list.split(',').any(|n| n == shot.name()))
                {
                    continue;
                }
                draw(shot, None, appearance, recipe)?
                    .save(dir.join(format!("{name}-{}.png", shot.name())))?;
            }
        }
        return Ok(());
    }
    if let Ok(name) = std::env::var("SHOTS_NOTEBOOK_THEME") {
        let (_, mut recipe) = THEMES
            .into_iter()
            .find(|(label, _)| *label == name)
            .ok_or_else(|| anyhow::anyhow!("Unknown theme"))?;
        recipe.text = Type::Large;
        recipe.density = Density::Spacious;
        for i in 0..8 {
            let shot = Shot::Notebook(i);
            draw(shot, None, Appearance::Dark, recipe)?
                .save(dir.join(format!("{name}-{}.png", shot.name())))?;
        }
        return Ok(());
    }
    for (name, recipe) in THEMES {
        let mode = if recipe.appearance == Light::Light {
            Appearance::Light
        } else {
            Appearance::Dark
        };
        draw(Shot::Day(0), None, mode, recipe)?.save(dir.join(format!("{name}-today.png")))?;
    }
    let large = zephium_ui::recipe::Recipe {
        text: Type::Large,
        density: Density::Spacious,
        ..THEMES[0].1
    };
    for (mode, label) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
        draw(Shot::Day(0), None, mode, large)?.save(dir.join(format!("large-{label}.png")))?;
        draw(Shot::Start, Some((G::Look, false)), mode, THEMES[0].1)?
            .save(dir.join(format!("look-{label}.png")))?;
        draw(Shot::Start, Some((G::Look, true)), mode, large)?
            .save(dir.join(format!("adjust-{label}.png")))?;
    }
    for group in [G::Agent, G::Privacy, G::About] {
        draw(Shot::Start, Some((group, false)), Appearance::Dark, large)?
            .save(dir.join(format!("settings-{group:?}.png")))?;
    }
    WIDTH.with(|w| w.set(900.));
    draw(Shot::Start, Some((G::Look, true)), Appearance::Light, large)?
        .save(dir.join("adjust-narrow.png"))?;
    Ok(())
}

fn save(dir: &Path, shot: Shot, appearance: Appearance, image: RgbaImage) -> anyhow::Result<()> {
    let suffix = if appearance == Appearance::Dark {
        "dark"
    } else {
        "light"
    };
    let narrow = match WIDTH.with(|w| w.get()) {
        w if w < 1200. => "-narrow",
        w if w < 1440. => "-small",
        _ => "",
    };
    let path = dir.join(format!("{}-{}{narrow}.png", shot.name(), suffix));
    image.save(&path)?;
    println!("{}", path.display());
    Ok(())
}

/// What a page of a recorded run looked like.
fn kept_picture(replay: &Option<Replay>, id: CardId) -> Option<RgbaImage> {
    let replay = replay.as_ref()?;
    let url = replay.cards.iter().find(|c| *c.1 == id)?.0;
    let pages = replay.run.opened(usize::MAX);
    let file = pages.into_iter().find(|p| p.url == *url)?.picture.clone()?;
    Some(image::open(file).ok()?.to_rgba8())
}

fn kept_icon(replay: &Option<Replay>, id: CardId) -> Option<RgbaImage> {
    let replay = replay.as_ref()?;
    let url = replay.cards.iter().find(|c| *c.1 == id)?.0;
    Some(image::open(replay.run.icon_file(url)?).ok()?.to_rgba8())
}

type Draw<'a> = dyn Fn(&mut HeadlessAppContext) -> anyhow::Result<()> + 'a;

impl Replay {
    fn show(
        &self,
        moment: Moment,
        cx: &mut HeadlessAppContext,
        any: AnyWindowHandle,
        shell: &Entity<Shell>,
        draw: &Draw,
    ) -> anyhow::Result<()> {
        use answer::{Now, Remedy};
        let run = &self.run;
        let layer = cx.update(|cx| shell.read(cx).answers());
        let (read, parts, now) = match moment {
            Moment::Asked => (0, 0, Now::Working("Looking at the first results".into())),
            Moment::Working => (3, 0, Now::Working("Reading 3 pages".into())),
            Moment::Arriving => (6, 2, Now::Working("Comparing what the pages say".into())),
            Moment::Needs => {
                let card = self.cards.values().next().copied().unwrap_or(1.into());
                (3, 0, Now::NeedsPage(card))
            }
            Moment::Stopped => (
                4,
                0,
                Now::Stopped("Read 4 pages; nothing written yet".into()),
            ),
            Moment::Failed => (
                5,
                0,
                Now::Failed {
                    what: "The answer service is busy. Try again shortly.".into(),
                    remedies: vec![Remedy::TryAgain],
                },
            ),
            Moment::Offline => (
                0,
                0,
                Now::Failed {
                    what: "Can’t reach the answer service. Check your connection.".into(),
                    remedies: vec![Remedy::TryAgain],
                },
            ),
            _ => {
                let pages = run.view(0, &Default::default(), &self.cards).pages();
                let words = format!("An answer from {pages} pages");
                (99, usize::MAX, Now::Done(words.into()))
            }
        };
        let done = parts == usize::MAX;
        let previous = std::env::var_os("SHOTS_PREVIOUS")
            .map(|dir| runs::Run::read(Path::new(&dir)))
            .transpose()?;
        let mut question = run.question(self.from, read, &self.cards, done);
        if moment == Moment::Offline {
            question.hits.clear();
            question.plan.clear();
        }
        let unset = std::collections::HashMap::new();
        let set = match run.lower().filter(|_| moment == Moment::Set) {
            Some(control) => [control].into(),
            None => Default::default(),
        };
        let view = |set: &std::collections::HashMap<u16, i64>| {
            let mut view = run.view(parts, set, &self.cards);
            view.next = (!done).then(|| "Comparing what the pages say".into());
            view
        };
        cx.update_window(any, |_, window, cx| {
            shell.update(cx, |s, cx| {
                s.set_travel(Duration::ZERO, cx);
                s.set_run(
                    Some(answer::RunView {
                        id: 1,
                        asked: run.asked.clone().into(),
                        now,
                        pages: vec![],
                    }),
                    window,
                    cx,
                );
                layer.update(cx, |l, cx| {
                    l.set_reader(searches::reader());
                    l.hold_still(0.7);
                    if let Some(prior) = &previous {
                        let mut view = prior.view(usize::MAX, &Default::default(), &self.cards);
                        view.card = 3.into();
                        l.set_answer(Some((view, self.from)), cx);
                        l.extend_answer(run.asked.clone().into(), self.from, cx);
                    }
                    l.set_choices(run.written(), Default::default());
                    if parts > 0 {
                        let at = runs::Run::answer_place(self.from);
                        l.set_answer(Some((view(&unset), at)), cx);
                    }
                    l.set_question(Some(question), cx);
                });
                // The shell knows where the pages are.
                s.show_answer((parts > 0).then(|| view(&unset)), cx);
                for (i, id) in self.cards.values().enumerate() {
                    if !done {
                        let state = match moment {
                            Moment::Needs if i == 0 => {
                                (flow::RunState::NeedsYou, "Waiting for you".into())
                            }
                            Moment::Stopped | Moment::Failed if i == 1 => continue,
                            _ if i == 1 => (flow::RunState::Working, "Reading".into()),
                            _ => (flow::RunState::Done, "Done".into()),
                        };
                        s.mark_run(*id, Some(state), cx);
                    }
                }
            })
        })?;
        for _ in 0..3 {
            wait(cx, Duration::from_millis(100));
            draw(cx)?;
        }
        cx.update_window(any, |_, _, cx| {
            shell.update(cx, |s, cx| {
                let q = Rect::new(self.from.x, self.from.y, 360., 300.);
                let (seen, least) = match moment {
                    Moment::Answer | Moment::Set | Moment::Arriving => {
                        s.face_answer(cx);
                        return;
                    }
                    Moment::Working => (Rect::new(self.from.x, self.from.y, 780., 760.), 0.65),
                    Moment::Whole => {
                        s.show_everything(cx);
                        return;
                    }
                    Moment::Crowd => {
                        // The answer with what stands beside it.
                        let answer = s.answer_bounds(cx).unwrap_or(q);
                        (
                            Rect::new(self.from.x - 600., answer.origin.y, 3600., 2000.),
                            0.2,
                        )
                    }
                    _ => {
                        let work = Rect::new(self.from.x, self.from.y, 1520., 1000.);
                        (work, 0.3)
                    }
                };
                if moment == Moment::Work {
                    layer.update(cx, |l, cx| l.show_work(true, cx));
                }
                s.look_near(seen, least, cx)
            })
        })?;
        // Pictures of the pages come over the network.
        let mut still = 0;
        let reads = std::env::var_os("SHOTS_READ").is_some();
        for _ in 0..if reads { 200 } else { 6 } {
            wait(cx, Duration::from_millis(100));
            draw(cx)?;
            let reading = cx.update(|cx| layer.read(cx).reading());
            still = if reading { 0 } else { still + 1 };
            if still == 6 {
                break;
            }
        }
        if moment == Moment::Set {
            cx.update(|cx| {
                shell.update(cx, |s, cx| s.show_answer(Some(view(&set)), cx));
            });
            wait(cx, Duration::from_millis(220));
            draw(cx)?;
        }
        Ok(())
    }
}

// Made-up pages ------------------------------------------------------------------

fn fill(img: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32, c: [u8; 3]) {
    let (iw, ih) = img.dimensions();
    for yy in y.min(ih)..(y + h).min(ih) {
        for xx in x.min(iw)..(x + w).min(iw) {
            img.put_pixel(xx, yy, Rgba([c[0], c[1], c[2], 255]));
        }
    }
}

fn round(img: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32, r: u32, c: [u8; 3]) {
    let (iw, ih) = img.dimensions();
    for yy in y..(y + h).min(ih) {
        for xx in x..(x + w).min(iw) {
            let dx = if xx < x + r {
                x + r - xx
            } else if xx >= x + w - r {
                xx + r + 1 - x - w
            } else {
                0
            };
            let dy = if yy < y + r {
                y + r - yy
            } else if yy >= y + h - r {
                yy + r + 1 - y - h
            } else {
                0
            };
            if dx * dx + dy * dy <= r * r {
                img.put_pixel(xx, yy, Rgba([c[0], c[1], c[2], 255]));
            }
        }
    }
}

fn page_picture(site: Site, _dark: bool) -> RgbaImage {
    PAGES.with(|p| {
        p.borrow()
            .iter()
            .find(|(k, _)| *k == site)
            .map(|(_, img)| img.clone())
            .unwrap_or_else(|| RgbaImage::from_pixel(1200, 900, Rgba([255, 255, 255, 255])))
    })
}

fn site_icon(site: Site) -> RgbaImage {
    let mut img = RgbaImage::from_pixel(64, 64, Rgba([0, 0, 0, 0]));
    match site {
        Site::Video => {
            round(&mut img, 2, 12, 60, 42, 12, [255, 0, 0]);
            for y in 22..44u32 {
                let span = (11 - (y as i32 - 33).unsigned_abs().min(11)) * 16 / 11;
                fill(&mut img, 26, y, span + 1, 1, [255, 255, 255]);
            }
        }
        Site::Code => round(&mut img, 2, 2, 60, 60, 30, [36, 41, 47]),
        Site::Wiki => {
            round(&mut img, 2, 2, 60, 60, 30, [234, 236, 240]);
            round(&mut img, 14, 22, 36, 6, 3, [32, 33, 34]);
            round(&mut img, 18, 34, 28, 6, 3, [32, 33, 34]);
        }
        Site::Docs => round(&mut img, 4, 4, 56, 56, 14, [92, 84, 230]),
        Site::Shop | Site::Product => round(&mut img, 4, 4, 56, 56, 14, [11, 61, 145]),
        Site::News => {
            round(&mut img, 4, 4, 56, 56, 12, [17, 17, 17]);
            round(&mut img, 16, 18, 32, 6, 3, [255, 255, 255]);
            round(&mut img, 16, 30, 32, 4, 2, [180, 180, 180]);
            round(&mut img, 16, 40, 22, 4, 2, [180, 180, 180]);
        }
        Site::Mail => {
            round(&mut img, 4, 12, 56, 40, 8, [234, 67, 53]);
            round(&mut img, 12, 18, 40, 28, 4, [255, 255, 255]);
        }
    }
    img
}

// Made-up search results -------------------------------------------------------------

fn hue(seed: u32) -> [u8; 3] {
    const H: [[u8; 3]; 8] = [
        [214, 118, 84],
        [86, 132, 196],
        [104, 160, 120],
        [196, 160, 92],
        [148, 112, 186],
        [80, 152, 160],
        [200, 98, 120],
        [120, 128, 140],
    ];
    H[seed as usize % H.len()]
}

fn shade(c: [u8; 3], f: f32) -> [u8; 3] {
    c.map(|v| (v as f32 * f).clamp(0., 255.) as u8)
}

/// A landscape-like picture of `w` by `h`.
fn scene(w: u32, h: u32, seed: u32) -> Picture {
    let sky = hue(seed);
    let land = hue(seed + 3);
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        let t = y as f32 / h as f32;
        for x in 0..w {
            let ridge = h as f32
                * (0.55
                    + 0.12 * ((x as f32 / w as f32) * 6.3 + seed as f32).sin()
                    + 0.05 * ((x as f32 / w as f32) * 17. + seed as f32 * 2.).sin());
            let c = if (y as f32) > ridge {
                shade(land, 0.75 - 0.25 * t)
            } else {
                shade(sky, 1.15 - 0.35 * t)
            };
            img.put_pixel(x, y, Rgba([c[0], c[1], c[2], 255]));
        }
    }
    pic(img)
}

/// An object on a pale ground, as product photos are.
fn product(seed: u32) -> Picture {
    let (w, h) = [(320, 320), (360, 300), (300, 360)][seed as usize % 3];
    let mut img = RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]));
    let c = hue(seed * 3 + 1);
    let (bw, bh) = (w * 5 / 9, h * 6 / 9);
    round(
        &mut img,
        (w - bw) / 2,
        (h - bh) / 2,
        bw,
        bh,
        bw / 6,
        shade(c, 0.9),
    );
    round(
        &mut img,
        (w - bw) / 2 + bw / 8,
        (h - bh) / 2 + bh / 10,
        bw * 3 / 4,
        bh / 3,
        bw / 10,
        shade(c, 1.2),
    );
    round(
        &mut img,
        (w - bw / 3) / 2,
        (h + bh) / 2 - bh / 5,
        bw / 3,
        bh / 10,
        bh / 20,
        [40, 40, 44],
    );
    pic(img)
}

fn portrait(seed: u32) -> Picture {
    let mut img = RgbaImage::new(240, 240);
    let bg = hue(seed + 5);
    let skin = [
        [236, 200, 170],
        [198, 150, 112],
        [140, 98, 70],
        [224, 184, 150],
    ][seed as usize % 4];
    let cloth = hue(seed * 7 + 2);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let t = y as f32 / 240.;
        let c = shade(bg, 1.1 - 0.3 * t);
        let head = ((x as f32 - 120.).powi(2) + (y as f32 - 100.).powi(2)).sqrt() < 46.;
        let body = ((x as f32 - 120.).powi(2) / 9000. + (y as f32 - 250.).powi(2) / 7000.) < 1.;
        let c = if head {
            skin
        } else if body {
            shade(cloth, 0.8)
        } else {
            c
        };
        *p = Rgba([c[0], c[1], c[2], 255]);
    }
    pic(img)
}

fn thumb(seed: u32) -> Picture {
    let mut img = RgbaImage::new(320, 180);
    let a = shade(hue(seed), 0.45);
    let b = hue(seed + 2);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let t = (x as f32 / 320. + y as f32 / 360.) / 1.5;
        let c = [0, 1, 2].map(|i| (a[i] as f32 * (1. - t) + b[i] as f32 * t) as u8);
        *p = Rgba([c[0], c[1], c[2], 255]);
    }
    round(&mut img, 28, 40, 150, 90, 10, shade(b, 1.25));
    round(&mut img, 196, 52, 96, 18, 6, [250, 250, 250]);
    round(&mut img, 196, 82, 70, 12, 6, [220, 220, 220]);
    pic(img)
}

fn pic(img: RgbaImage) -> Picture {
    let (width, height) = img.dimensions();
    Picture {
        image: Some(Arc::new(zephium_shell::media::render(img))),
        width,
        height,
    }
}

fn icon(site: Site) -> Option<Arc<RenderImage>> {
    Some(Arc::new(zephium_shell::media::render(site_icon(site))))
}

fn s(x: &str) -> SharedString {
    x.to_owned().into()
}

fn workflows() -> Vec<flow::WorkflowItem> {
    vec![
        flow::WorkflowItem {
            id: 1.into(),
            name: "Morning check".into(),
            command: "/morning".into(),
            when: Some("8:30".into()),
        },
        flow::WorkflowItem {
            id: 2.into(),
            name: "Reorder coffee beans".into(),
            command: "/reorder beans".into(),
            when: None,
        },
        flow::WorkflowItem {
            id: 3.into(),
            name: "Flight prices to Lisbon".into(),
            command: "/flights".into(),
            when: Some("Mon".into()),
        },
    ]
}

fn review_step(
    from: usize,
    sentence: &str,
    kind: flow::StepKind,
    collect: Option<bool>,
) -> flow::ReviewStep {
    flow::ReviewStep {
        from,
        sentence: s(sentence),
        kind,
        collect,
    }
}

fn pieces() -> Vec<flow::PieceView> {
    let piece =
        |id: u128, name: &str, site: &str, ic: Site, reading: flow::Reading| flow::PieceView {
            id: id.into(),
            name: s(name),
            site: s(site),
            icon: icon(ic),
            reading,
            picture: None,
            fresh: flow::Fresh::Read(s("2 min ago")),
            history: Vec::new(),
        };
    let mut price = piece(
        1,
        "Bambino espresso machine",
        "shop.example",
        Site::Product,
        flow::Reading::Value {
            value: s("$279"),
            change: Some((-6.7, s("since Monday"))),
            better: Some(flow::Better::Down),
        },
    );
    price.history = vec![329., 329., 319., 319., 299., 299., 299., 279.];
    let mail = piece(
        2,
        "Unread email",
        "mail.example",
        Site::Mail,
        flow::Reading::Count {
            amount: 3,
            noun: s("unread"),
        },
    );
    let news = piece(
        3,
        "Latest headlines",
        "news.example",
        Site::News,
        flow::Reading::List(sites::HEADLINES.iter().take(5).map(|h| s(h.0)).collect()),
    );
    let mut rates = piece(
        4,
        "Coffee prices",
        "shop.example",
        Site::Shop,
        flow::Reading::Table(vec![
            vec![s("Machine"), s("Now"), s("Was")],
            vec![s("Bambino"), s("$279"), s("$349")],
            vec![s("Stilosa"), s("$119"), s("$119")],
            vec![s("Essential 3700"), s("$139"), s("$179")],
            vec![s("Picopresso"), s("$129"), s("$129")],
        ]),
    );
    rates.fresh = flow::Fresh::Read(s("Today 8:30"));
    let mut photo = piece(
        5,
        "Tram line map",
        "news.example",
        Site::News,
        flow::Reading::Picture,
    );
    photo.picture = Some(scene(560, 315, 9));
    let mut stale = piece(
        6,
        "Lisbon weather",
        "weather.example",
        Site::Wiki,
        flow::Reading::Value {
            value: s("17°"),
            change: None,
            better: None,
        },
    );
    stale.fresh = flow::Fresh::Stale {
        since: s("yesterday 8:30"),
        why: flow::Why::PageChanged,
    };
    vec![price, mail, news, rates, photo, stale]
}

fn join(a: Rect, b: Rect) -> Rect {
    let x = a.origin.x.min(b.origin.x);
    let y = a.origin.y.min(b.origin.y);
    let r = (a.origin.x + a.size.x).max(b.origin.x + b.size.x);
    let bt = (a.origin.y + a.size.y).max(b.origin.y + b.size.y);
    Rect::new(x, y, r - x, bt - y)
}

fn stop_view(k: u8) -> flow::StopView {
    use flow::Consequence::*;
    let (command, step, site, kind, target) = match k {
        1 => (
            "Plan the Lisbon weekend",
            "Send “Flights for the weekend” with two options",
            "mail.example",
            Send,
            Some("Anna Costa · anna@mail.example"),
        ),
        2 => (
            "/tidy inbox",
            "Delete 12 newsletters older than a month",
            "mail.example",
            Delete,
            Some("12 emails in Newsletters, the oldest from 2 Oct"),
        ),
        3 => (
            "Share the reading list",
            "Publish “Text layout reading list” as a public page",
            "docs.example",
            Publish,
            Some("Anyone with the link"),
        ),
        _ => (
            "/reorder beans",
            "Pay $36.40 for 2 bags of house blend beans",
            "shop.example",
            Pay,
            Some("Card ending 4242 · delivered Friday"),
        ),
    };
    flow::StopView {
        command: command.into(),
        step: step.into(),
        site: site.into(),
        kind,
        target: target.map(Into::into),
        always: None,
    }
}

/// The espresso answer at a stage of its run: 0 arriving, then whole.
fn espresso_answer(
    product: Option<CardId>,
    shop: Option<CardId>,
    stage: u8,
    budget: i64,
) -> answer::AnswerView {
    use answer::{Block, Candidate, InputKind, Part};
    let s = |t: &str| -> SharedString { t.to_string().into() };
    let machine = |name: &str, source: u16, price: i64, rating: i64| Candidate {
        name: s(name),
        source,
        values: vec![
            s(&format!("${price}")),
            s(&format!("{:.1}", rating as f32 / 10.)),
        ],
        eligible: price <= budget,
        rank: usize::from(price > budget) * 100 + (100 - rating) as usize,
    };
    let left = |label: &str, source: u16, price: i64| (s(label), source, (budget - price) as f64);
    let mut blocks = vec![
        Block {
            id: 1,
            part: Part::Text {
                title: s(if stage == 0 { "" } else { "Get the Bambino" }),
                live: false,
                text: s(if stage == 0 {
                    "The Bambino steams milk on its own and heats in three seconds for $279. Checking what else fits your budget."
                } else {
                    "Get the Bambino. It makes café-style milk by itself and heats in three seconds, for $279. The Picopresso makes as good a shot for $129 but by hand, and has no steam wand."
                }),
                sources: if stage == 0 { vec![1] } else { vec![1, 2] },
            },
        },
        Block {
            id: 2,
            part: Part::Control {
                label: s("Budget (USD)"),
                input: InputKind::Range {
                    format: Default::default(),
                    min: 100,
                    max: 600,
                    step: 10,
                },
                value: budget,
            },
        },
    ];
    if stage > 0 {
        blocks.push(Block {
            id: 3,
            part: Part::Comparison {
                fields: vec![s("price"), s("rating")],
                options: vec![
                    machine("Bambino", 1, 279, 47),
                    machine("Stilosa", 2, 119, 42),
                    machine("Picopresso", 2, 129, 45),
                    machine("Gaggia Classic Evo Pro", 2, 449, 48),
                    machine("Casabrews 3700", 2, 139, 43),
                ],
            },
        });
        blocks.push(Block {
            id: 4,
            part: Part::Chart {
                title: s("Left from your budget"),
                unit: s("USD left"),
                points: vec![
                    left("Bambino", 1, 279),
                    left("Picopresso", 2, 129),
                    left("Stilosa", 2, 119),
                    left("Gaggia Classic", 2, 449),
                ],
            },
        });
        blocks.push(Block {
            id: 5,
            part: Part::Excerpt {
                quote: s("Heats in three seconds and steams milk on its own."),
                source: 1,
            },
        });
        let node = |label: &str, note: &str, source| answer::Node {
            label: s(label),
            note: s(note),
            source,
        };
        blocks.push(Block {
            id: 6,
            part: Part::Diagram {
                title: s("From bean to cup"),
                nodes: vec![
                    node("Grind", "18 g, fine", Some(1)),
                    node("Pull", "30 seconds at 9 bar", Some(1)),
                    node("Steam", "To 60 degrees", Some(2)),
                    node("Pour", "", None),
                ],
                edges: vec![
                    (0, 1, s("")),
                    (0, 2, s("")),
                    (1, 3, s("")),
                    (2, 3, s("milk")),
                ],
            },
        });
        blocks.push(Block {
            id: 7,
            part: Part::Plan {
                title: s("Before you buy"),
                days: false,
                items: vec![
                    (s("Check that the cup fits under it: 10 cm at most"), 1),
                    (s("Order a burr grinder with it"), 2),
                ],
                tasks: true,
            },
        });
        blocks.push(Block {
            id: 8,
            part: Part::Control {
                label: s("Milk"),
                input: InputKind::Choice(vec![s("Often"), s("Sometimes"), s("Never")]),
                value: 0,
            },
        });
    }
    let icon = || {
        Some(Arc::new(zephium_shell::media::render(site_icon(
            Site::Product,
        ))))
    };
    answer::AnswerView {
        said: None,
        stands: None,
        road: None,
        card: 0.into(),
        asked: s("Which espresso machine should I get for under $300?"),
        blocks,
        sources: vec![
            answer::Source {
                card: product,
                site: s("shop.example · Bambino"),
                icon: icon(),
                title: s("Bambino"),
                entered: false,
                url: None,
                live: true,
                picture: None,
            },
            answer::Source {
                card: shop,
                site: s("shop.example · Espresso machines"),
                icon: icon(),
                title: s("Espresso machines"),
                entered: false,
                url: None,
                live: true,
                picture: None,
            },
        ],
        next: (stage == 0).then(|| s("Comparing price and rating of 5 machines")),
    }
}

const TODAY: &str = "2026-12-19";

/// How full the places are.
#[derive(Clone, Copy, PartialEq)]
enum Much {
    Nothing,
    Some,
}

fn tasks(trip: Option<WorkspaceId>, home: Option<WorkspaceId>, much: Much) -> places::TasksView {
    use places::{Outside, TaskRow, TaskState::*};
    let s = |t: &str| -> SharedString { t.to_string().into() };
    if much == Much::Nothing {
        return places::TasksView::default();
    }
    let today: zephium_core::tasks::Date = TODAY.parse().expect("a day");
    let trip = trip.map(|w| (w, s("Trip to Lisbon")));
    let home = home.map(|w| (w, s("Home renovation")));
    let new = |id: u128, title: &str, state| TaskRow::new(id.into(), s(title), state);
    let run = |id, title: &str, state, detail: &str| TaskRow {
        detail: s(detail),
        run: true,
        agent: true,
        ..new(id, title, state)
    };
    let todo = |id, title: &str, days: Option<i32>| TaskRow {
        due: days.and_then(|n| today.add_days(n)),
        ..new(id, title, Ready)
    };
    let tasks = vec![
        TaskRow {
            workspace: trip.clone(),
            ..run(
                1,
                "Plan the Lisbon weekend",
                Waiting,
                "Send “Flights for the weekend” to Anna?",
            )
        },
        run(
            2,
            "Espresso machine under $300",
            Failed,
            "shop.example wants you to sign in first",
        ),
        run(
            3,
            "Morning headlines",
            Running,
            "Reading the top 5 on news.example",
        ),
        TaskRow {
            by: Some(s("Inbox Sorter")),
            ..run(4, "Sort newsletters", Running, "Reading 40 emails")
        },
        TaskRow {
            workspace: home.clone(),
            ..todo(7, "Measure the living room wall", Some(-1))
        },
        TaskRow {
            time: Some(s("17:30")),
            ..todo(8, "Call the dentist", Some(0))
        },
        todo(9, "Pay rent", Some(0)),
        TaskRow {
            agent: true,
            repeat: Some(s("Every weekday")),
            ..todo(10, "Collect the prices of three flats near Alfama", Some(0))
        },
        TaskRow {
            repeat: Some(s("Every Monday")),
            ..todo(11, "Water the plants", Some(2))
        },
        TaskRow {
            workspace: trip.clone(),
            ..todo(12, "Book the flat before the price changes", Some(4))
        },
        todo(13, "Renew the passport", Some(24)),
        todo(14, "Learn the piano", None),
        TaskRow {
            workspace: home,
            fresh: true,
            ..run(5, "Compare standing desks", Done, "")
        },
        run(6, "Reorder beans", Done, ""),
        new(15, "Answer Marta", Done),
    ];

    places::TasksView {
        tasks,
        outside: vec![
            Outside {
                id: 1.into(),
                name: s("Inbox Sorter"),
                may: vec![s("Looks at this space")],
                seen: s("Connected"),
                works: Some(false),
                cut: false,
            },
            Outside {
                id: 2.into(),
                name: s("Trip Planner"),
                may: vec![s("Works in this space"), s("reads example.org as you")],
                seen: s("Connected"),
                works: Some(true),
                cut: false,
            },
        ],
    }
}

/// The tasks of one morning: 0 an ordinary one, 1 with more and longer of
/// everything, 2 with nothing that waits.
fn day_tasks(trip: Option<WorkspaceId>, home: Option<WorkspaceId>, kind: u8) -> places::TasksView {
    use places::{Outcome, TaskRow, TaskState::*};
    let s = |t: &str| -> SharedString { t.to_string().into() };
    let mut view = tasks(trip, home, Much::Some);
    let shown = |site| {
        Some(Arc::new(zephium_shell::media::render(page_picture(
            site, false,
        ))))
    };
    let ended = |id: u128, title: &str, line: &str, picture, when: &str| TaskRow {
        run: true,
        agent: true,
        fresh: true,
        outcome: Some(Outcome {
            line: s(line),
            picture,
            when: Some(s(when)),
        }),
        ..TaskRow::new(id.into(), s(title), Done)
    };
    view.tasks.retain(|t| !t.fresh && t.title != "Answer Marta");
    if kind == 2 {
        view.tasks.retain(|t| t.state == Ready);
        return view;
    }
    view.tasks.extend([
        TaskRow {
            workspace: home.map(|w| (w, s("Home renovation"))),
            ..ended(
                31,
                "Compare standing desks",
                "The walnut desk at 160 cm fits the wall and costs $80 less than the other two.",
                shown(Site::Shop),
                "07:40",
            )
        },
        ended(
            32,
            "/morning",
            "MRR is $18,240, three new issues are open and four people commented.",
            shown(Site::News),
            "07:00",
        ),
        TaskRow {
            space: Some(s("Work")),
            ..ended(
                33,
                "Ask the airline for a refund",
                "They agreed to pay back $212 within ten days and sent a confirmation.",
                None,
                "Yesterday",
            )
        },
    ]);
    if kind == 1 {
        view.tasks.extend((0..4).map(|n| TaskRow {
            detail: s("The page asks whether the address from last year is still the right one"),
            workspace: trip.map(|w| (w, s("Trip to Lisbon"))),
            ..TaskRow::new(
                (50 + n).into(),
                s("Fill in the form for the parking permit of the flat near Alfama"),
                Waiting,
            )
        }));
        view.tasks.extend((0..9).map(|n: u32| TaskRow {
            due: TODAY.parse().ok(),
            time: n.is_multiple_of(2).then(|| s("09:30")),
            ..TaskRow::new(
                (70 + u128::from(n)).into(),
                s("Ask whether the long terrace on the second floor can be closed in winter"),
                Ready,
            )
        }));
    }
    view
}

fn suggestions() -> Vec<places::Suggestion> {
    let s = |t: &str| -> SharedString { t.to_string().into() };
    vec![places::Suggestion {
        id: 21.into(),
        text: s("You prefer flats with a balcony, close to a metro."),
        from: s("Read on flats.example"),
        holds: s("for “Trip to Lisbon” only"),
        watches: false,
        steps: vec![],
    }]
}

fn known(trip: Option<WorkspaceId>, home: Option<WorkspaceId>) -> Vec<places::Known> {
    use places::{Fact, Known};
    let s = |t: &str| -> SharedString { t.to_string().into() };
    let f = |id: u128, text: &str, from: &str, ws: Option<WorkspaceId>| Fact {
        id: id.into(),
        text: s(text),
        from: s(from),
        workspace: ws,
    };
    vec![
        Known {
            space: s("About you"),
            facts: vec![
                f(
                    1,
                    "Your budget for an espresso machine is $300.",
                    "You said it · Today",
                    None,
                ),
                f(
                    2,
                    "You fly from Berlin, and prefer a window seat.",
                    "You said it · 3 Dec",
                    trip,
                ),
                f(
                    3,
                    "Anna Costa writes from anna@mail.example, and answers in the evening. When \
                     it is urgent she would rather be called than written to.",
                    "Read on mail.example · 1 Dec",
                    None,
                ),
            ],
        },
        Known {
            space: s("In “Home renovation”"),
            facts: vec![f(
                4,
                "The living room wall is 3.4 m wide.",
                "Read on docs.example · 12 Dec",
                home,
            )],
        },
    ]
}

#[tokio::test]
async fn sample_reopens_the_seeded_workspace_and_leaves_no_profile() -> anyhow::Result<()> {
    let (directory, temp) = zephium_host::ProfileDirectory::throwaway()?;
    let path = temp.path().to_owned();
    let profile = Profile::prepare(directory).await?;
    let (product, writer, sample) = prepare(&profile, Shot::Answer(2)).await?;
    let (scope, _) = product.scope();
    assert_eq!(scope.workspace, sample.other);
    let snap = profile
        .fixture()
        .ok_or_else(|| anyhow::anyhow!("throwaway profile required"))?
        .snapshot(scope)
        .await
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let canvas = snap.canvas.unwrap();
    assert_eq!(canvas.workspace.name, "Espresso machine");
    assert_eq!(canvas.cards.len(), 2);
    for card in canvas.cards {
        assert!(sample.pages.iter().any(|(id, _)| *id == card.id));
    }
    drop(product);
    assert!(writer.finish().await);
    assert!(profile.close().await);
    temp.close()?;
    assert!(!path.exists());
    Ok(())
}
