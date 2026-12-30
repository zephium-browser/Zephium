//! A clipboard history as full as it gets, in a folder of its own and with a
//! vault of its own: made-up words and pictures made of noise.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use gpui::{AnyWindowHandle, AsyncApp, Keystroke};
use zephium_host::clipboard::{Closed, Content, History, Key, New, Vault};
use zephium_shell::clips::{Clips, Front, Hands, Just};
use zephium_shell::launcher::To;
use zephium_system::{Big, Clipboard};

use super::{cost, drawn, launcher, main_window, wait};

#[derive(Default)]
struct Own(Mutex<Option<Key>>);

impl Vault for Own {
    fn read(&self) -> Result<Option<Key>, Closed> {
        Ok(self.0.lock().map_err(|_| Closed)?.clone())
    }
    fn write(&self, key: &Key) -> Result<(), Closed> {
        *self.0.lock().map_err(|_| Closed)? = Some(key.clone());
        Ok(())
    }
    fn remove(&self) -> Result<(), Closed> {
        *self.0.lock().map_err(|_| Closed)? = None;
        Ok(())
    }
}

/// Numbers in no order, the same ones every time.
struct Noise(u64);
impl Noise {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn bytes(&mut self, many: usize) -> Vec<u8> {
        (0..many / 8)
            .flat_map(|_| self.next().to_le_bytes())
            .collect()
    }
}

const WORDS: [&str; 12] = [
    "harbour", "lamp", "quiet", "ticket", "river", "contract", "boots", "figures", "evening",
    "window", "garden", "letter",
];

fn words(noise: &mut Noise, many: usize) -> String {
    let words = (0..many).map(|_| WORDS[(noise.next() % 12) as usize]);
    words.collect::<Vec<_>>().join(" ")
}

fn text(noise: &mut Noise, n: usize, many: usize) -> New {
    New {
        app: Some(("com.example.pens".into(), "Pens".into())),
        page: Some((
            format!(
                "https://example.com/{n}/{}",
                words(noise, 3).replace(' ', "-")
            ),
            words(noise, 6),
        )),
        ..New::of(Content::Text(format!("number {n} {}", words(noise, many))))
    }
}

/// Three thousand of them, 600 MB: a tenth are pictures.
fn fill(history: &History, picture: &[u8]) -> usize {
    let mut noise = Noise(0x9e37_79b9_7f4a_7c15);
    let small = zephium_system::clipboard::small(picture, 960);
    let now = jiff::Timestamp::now().as_millisecond();
    for n in 0..3000 {
        let new = if n % 10 == 0 {
            let many = (2 << 20) - small.as_ref().map_or(0, |(bytes, _)| bytes.len()) - 40_000;
            New {
                content: Content::Picture(noise.bytes(many).into()),
                small: small.clone(),
                ..text(&mut noise, n, 0)
            }
        } else {
            let many = 20 + (noise.next() % 400) as usize;
            text(&mut noise, n, many)
        };
        history.keep_at(new, now - (3000 - n as i64) * 100_000);
    }
    history.list().len()
}

/// Every file with when it was written and how large it is.
fn files(folder: &Path) -> HashMap<String, (std::time::SystemTime, u64)> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    all.filter_map(|file| {
        let about = file.metadata().ok()?;
        let name = file.file_name().into_string().ok()?;
        Some((name, (about.modified().ok()?, about.len())))
    })
    .collect()
}

fn press(key: &str) -> Keystroke {
    Keystroke {
        key: key.into(),
        key_char: (key.len() == 1).then(|| key.into()),
        ..Default::default()
    }
}

/// Opens the list with its own key, and says after how long and in which
/// picture it was there.
async fn list(
    panel: &launcher::Panel,
    cx: &mut AsyncApp,
) -> anyhow::Result<(AnyWindowHandle, String)> {
    let began = Instant::now();
    cx.update(|cx| panel.go(To::Copied, cx));
    let window = loop {
        if let Some(window) = panel.window() {
            break window;
        }
        wait(0, cx).await;
        anyhow::ensure!(began.elapsed().as_secs() < 5, "no window came");
    };
    let mut pictures = 1;
    let mut first = None;
    loop {
        let there = cx.update(|cx| !panel.rows(cx).is_empty());
        let (_, at) = drawn(window, cx)
            .await
            .ok_or_else(|| anyhow::anyhow!("nothing was drawn"))?;
        first.get_or_insert(at - began);
        if there {
            return Ok((
                window,
                format!(
                    "{:?} in picture {pictures}, the first one after {first:?}",
                    at - began
                ),
            ));
        }
        pictures += 1;
        anyhow::ensure!(pictures < 200, "no list came");
    }
}

/// Fills one, and says what one more thing costs.
fn full() -> anyhow::Result<(tempfile::TempDir, History)> {
    let folder = tempfile::tempdir()?;
    let picture = std::fs::read(std::env::var("ZEPHIUM_PICTURE").unwrap_or_default())?;
    let history = History::at(folder.path(), Arc::new(Own::default()));
    anyhow::ensure!(history.turn_on(), "it didn't turn on");
    let began = Instant::now();
    let many = fill(&history, &picture);
    let place = folder.path().join("clipboard");
    let all = files(&place);
    let room: u64 = all.values().map(|(_, long)| long).sum();
    let heads = all.iter().filter(|(name, _)| name.starts_with("heads"));
    let heads: Vec<u64> = heads.map(|(_, (_, long))| *long).collect();
    println!(
        "{many} pieces, {:.0} MB in {} files, made in {:?}; {} files of heads, {} KB",
        room as f64 / 1e6,
        all.len(),
        began.elapsed(),
        heads.len(),
        heads.iter().sum::<u64>() / 1000
    );
    let mut noise = Noise(7);
    for (what, many) in [("a short text", 12), ("a long text", 300)] {
        let before = files(&place);
        let new = text(&mut noise, 5000 + many, many);
        let began = Instant::now();
        anyhow::ensure!(history.keep(new).is_some(), "it wasn't kept");
        let took = began.elapsed();
        let after = files(&place);
        let wrote = after
            .iter()
            .filter(|(name, is)| before.get(*name) != Some(*is));
        let wrote: Vec<u64> = wrote.map(|(_, (_, long))| *long).collect();
        println!(
            "one more, {what}: {took:?}, wrote {} files, {:.1} KB",
            wrote.len(),
            wrote.iter().sum::<u64>() as f64 / 1e3
        );
    }
    let began = Instant::now();
    let many = history.list().len();
    println!("the list alone: {many} in {:?}", began.elapsed());
    Ok((folder, history))
}

fn share(history: History, cx: &mut gpui::App) {
    let board = Clipboard::made_up();
    Clips::new(board, history, Hands::none(), |_| Front::default(), cx).share(cx);
}

/// The pictures `1.png` to `10.png` of a folder are copied, one after the other, and each goes the
/// whole way: off the board, made small, sealed and written.
fn ten(cx: &mut gpui::HeadlessAppContext) -> anyhow::Result<()> {
    let folder = tempfile::tempdir()?;
    let history = History::at(folder.path(), Arc::new(Own::default()));
    anyhow::ensure!(history.turn_on(), "it didn't turn on");
    let board = Clipboard::made_up();
    let clips = cx.update(|cx| {
        let (board, hands) = (board.clone(), Hands::none());
        let clips = Clips::new(board, history, hands, |_| Front::default(), cx);
        clips.share(cx);
        clips
    });
    let ten = std::path::PathBuf::from(std::env::var("ZEPHIUM_TEN").unwrap_or_default());
    println!("before ten pictures: {:.2} MB", cost().0);
    for n in 1..=10 {
        let picture = [zephium_system::clipboard::Content::Picture(file(
            &ten.join(format!("{n}.png")),
        )?)];
        anyhow::ensure!(board.put(&picture, &[], false).is_some(), "not copied");
        drop(picture);
        let began = Instant::now();
        let kept = match cx.update(|cx| clips.just(cx)) {
            Just::Coming(read) => {
                cx.run_until_parked();
                cx.foreground_executor().block_on(read)
            }
            _ => None,
        };
        anyhow::ensure!(kept.is_some(), "picture {n} wasn't kept");
        let took = began.elapsed();
        std::thread::sleep(std::time::Duration::from_secs(1));
        println!("after {n}: {:.2} MB, took {took:.0?}", cost().0);
    }
    let done = zephium_system::clipboard::Content::Text("done".into());
    board.put(&[done], &[], false);
    Ok(())
}

/// Reading it leaves nothing behind either.
fn file(path: &Path) -> anyhow::Result<Big> {
    use std::io::Read as _;
    let mut file = std::fs::File::open(path)?;
    let mut all = Big::room(file.metadata()?.len() as usize);
    let mut part = [0; 16 << 10];
    loop {
        match file.read(&mut part)? {
            0 => return Ok(all),
            many => all.extend_from_slice(&part[..many]),
        }
    }
}

/// The same without any window, for when somebody has Zephium open: the
/// pictures are drawn, and nothing is shown.
pub fn unseen(rest: u64) -> anyhow::Result<()> {
    use gpui::HeadlessAppContext;
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_text_system(),
        Arc::new(zephium_ui::Assets),
        gpui_platform::current_headless_renderer,
    );
    let panel = cx.update(super::ready);
    if std::env::args().any(|a| a == "ten") {
        return ten(&mut cx);
    }
    if std::env::args().any(|a| a == "own") {
        return own(&panel, rest, &mut cx);
    }
    let (_folder, history) = full()?;
    cx.update(|cx| share(history, cx));
    cx.run_until_parked();
    // Once without the list, so that letters and shaders are there.
    round(&panel, false, &mut cx)?;
    println!("before: {:.1} MB", cost().0);
    for copied in [false, true] {
        for _ in 0..8 {
            round(&panel, copied, &mut cx)?;
        }
    }
    println!("closed: {:.1} MB", cost().0);
    std::thread::sleep(std::time::Duration::from_secs(rest));
    cx.run_until_parked();
    println!("closed for {rest} s: {:.1} MB", cost().0);
    Ok(())
}

/// Notes and tasks: 2,440 of the one and 300 of the other.
fn own(
    panel: &launcher::Panel,
    rest: u64,
    cx: &mut gpui::HeadlessAppContext,
) -> anyhow::Result<()> {
    round(panel, false, cx)?;
    println!("before: {:.1} MB", cost().0);
    for _ in 0..4 {
        round(panel, false, cx)?;
    }
    let held = |key: &str| Keystroke {
        modifiers: gpui::Modifiers {
            platform: cfg!(target_os = "macos"),
            control: cfg!(not(target_os = "macos")),
            ..Default::default()
        },
        key: key.into(),
        ..Default::default()
    };
    for (what, opens) in [
        ("tasks", &["t"][..]),
        ("notes", &["n", "f"][..]),
        ("a note", &["n"][..]),
    ] {
        for _ in 0..4 {
            cx.update(|cx| panel.toggle(cx));
            cx.run_until_parked();
            let window = panel
                .window()
                .ok_or_else(|| anyhow::anyhow!("no window came"))?;
            cx.capture_screenshot(window)?;
            let mut times = Vec::new();
            let keys = opens.iter().map(|key| held(key));
            for key in keys.chain(["h", "a", "r", "b"].map(press)) {
                let began = Instant::now();
                cx.update_window(window, |_, w, cx| w.dispatch_keystroke(key, cx))?;
                cx.update_window(window, |_, w, cx| w.draw(cx).clear(cx))?;
                times.push(began.elapsed());
                cx.run_until_parked();
            }
            println!("{what}: {times:.1?}; {:.1} MB", cost().0);
            cx.update_window(window, |_, w, cx| w.dispatch_keystroke(press("escape"), cx))?;
            cx.update(|cx| panel.toggle(cx));
            cx.run_until_parked();
        }
    }
    println!("closed: {:.1} MB", cost().0);
    std::thread::sleep(std::time::Duration::from_secs(rest));
    cx.run_until_parked();
    println!("closed for {rest} s: {:.1} MB", cost().0);
    Ok(())
}

fn round(
    panel: &launcher::Panel,
    copied: bool,
    cx: &mut gpui::HeadlessAppContext,
) -> anyhow::Result<()> {
    let began = Instant::now();
    cx.update(|cx| match copied {
        true => panel.go(To::Copied, cx),
        false => panel.toggle(cx),
    });
    // One thing after another, with every picture they lead to.
    let (mut made, mut listed) = (None, None);
    while cx.background_executor().tick() {
        if panel.window().is_some() {
            made.get_or_insert_with(|| began.elapsed());
        }
        if !cx.update(|cx| panel.rows(cx)).is_empty() {
            listed.get_or_insert_with(|| began.elapsed());
        }
    }
    let all = began.elapsed();
    let window = panel
        .window()
        .ok_or_else(|| anyhow::anyhow!("no window came"))?;
    cx.capture_screenshot(window)?;
    let mut times = Vec::new();
    for key in ["h", "a", "r", "b"] {
        let began = Instant::now();
        cx.update_window(window, |_, w, cx| w.dispatch_keystroke(press(key), cx))?;
        cx.update_window(window, |_, w, cx| w.draw(cx).clear(cx))?;
        times.push(began.elapsed());
        cx.run_until_parked();
    }
    println!(
        "{}: window {made:?}, rows {listed:?}, everything {all:?}; letters {times:?}; {:.1} MB",
        if copied { "list" } else { "launcher" },
        cost().0
    );
    cx.update(|cx| panel.toggle(cx));
    cx.run_until_parked();
    Ok(())
}

pub async fn walk(panel: launcher::Panel, rest: u64, cx: &mut AsyncApp) -> anyhow::Result<()> {
    main_window(cx).await?;
    let (_folder, history) = cx.background_executor().spawn(async { full() }).await?;
    cx.update(|cx| share(history, cx));
    wait(3000, cx).await;
    println!("before: {:.1} MB", cost().0);
    // Everything else is as fast as without it.
    for round in 0..6 {
        let (took, window) = super::open(&panel, cx).await?;
        println!("launcher {round}: {took:?}");
        wait(150, cx).await;
        let mut times = Vec::new();
        for key in ["h", "a", "r", "b"] {
            times.push(letter(window, key, cx)?);
            wait(16, cx).await;
        }
        println!("  letters: {times:?}");
        cx.update(|cx| panel.toggle(cx));
        wait(300, cx).await;
    }
    for round in 0..8 {
        let (window, said) = list(&panel, cx).await?;
        println!("list {round}: {said}");
        wait(100, cx).await;
        let mut times = Vec::new();
        for key in ["h", "a", "r", "b"] {
            times.push(letter(window, key, cx)?);
            wait(16, cx).await;
        }
        println!("  letters: {times:?}");
        if round == 7 {
            println!("open: {:.1} MB", cost().0);
        }
        cx.update(|cx| panel.toggle(cx));
        wait(300, cx).await;
    }
    wait(rest * 1000, cx).await;
    println!("closed for {rest} s: {:.1} MB", cost().0);
    Ok(())
}

/// The list after this letter, and the picture of it.
fn letter(
    window: AnyWindowHandle,
    key: &str,
    cx: &mut AsyncApp,
) -> anyhow::Result<std::time::Duration> {
    let began = Instant::now();
    window.update(cx, |_, window, cx| {
        window.dispatch_keystroke(press(key), cx)
    })?;
    window.update(cx, |_, window, cx| window.draw(cx).clear(cx))?;
    Ok(began.elapsed())
}
