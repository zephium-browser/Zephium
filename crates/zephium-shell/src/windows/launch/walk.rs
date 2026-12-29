//! The launcher in the whole app, with a profile that is thrown away and only
//! the apps every computer of this kind has. It types and picks by itself.
//! `--walk-launcher` on a build with `measure`; no window can be seen.

use std::time::{Duration, Instant};

use anyhow::{ensure, Context as _, Result};
use gpui::{AsyncApp, Keystroke, Modifiers};
use zephium_system::Apps;

use super::*;

const COMMAND: Modifiers = Modifiers {
    control: cfg!(windows),
    alt: false,
    shift: false,
    platform: cfg!(target_os = "macos"),
    function: false,
};

struct Walk {
    panel: Panel,
    launch: Rc<Launch>,
}

/// Files that nobody has: many of one name, as a computer full of folders has
/// them, more than are read.
fn files(words: &str) -> zephium_system::files::Read {
    let file = |n: usize| zephium_system::File {
        path: format!("/walk/project {n}/wiki"),
        name: "wiki".to_owned(),
        folder: true,
        used: Some(n as u32),
        theirs: true,
    };
    let fits = "wiki".starts_with(words) && !words.is_empty();
    zephium_system::files::Read {
        files: (0..160).filter(|_| fits).map(file).collect(),
        all: !fits,
    }
}

impl Walk {
    async fn rest(&self, ms: u64, cx: &AsyncApp) {
        let time = Duration::from_millis(ms);
        cx.background_executor().timer(time).await;
    }

    /// Opens it at its beginning, also when it goes on with a note.
    async fn open(&self, cx: &mut AsyncApp) -> Result<()> {
        self.come(cx).await?;
        for _ in 0..4 {
            if cx.update(|cx| self.panel.note(cx)).is_none() {
                break;
            }
            self.press("escape", Modifiers::default(), cx)?;
            self.rest(100, cx).await;
        }
        Ok(())
    }

    async fn come(&self, cx: &mut AsyncApp) -> Result<()> {
        let began = Instant::now();
        cx.update(|cx| self.panel.toggle(cx));
        while self.panel.window().is_none() {
            ensure!(began.elapsed() < Duration::from_secs(5), "no window came");
            self.rest(1, cx).await;
        }
        println!("LAUNCHER there in {:?}", began.elapsed());
        self.rest(300, cx).await;
        Ok(())
    }

    fn press(&self, key: &str, modifiers: Modifiers, cx: &mut AsyncApp) -> Result<()> {
        let typed = (!modifiers.platform).then(|| key.to_owned());
        let stroke = Keystroke {
            key: if key == " " { "space" } else { key }.to_owned(),
            key_char: typed.filter(|t| t.chars().count() == 1),
            modifiers,
        };
        let window = self.panel.window().context("the launcher is closed")?;
        window.update(cx, |_, window, cx| window.dispatch_keystroke(stroke, cx))?;
        Ok(())
    }

    async fn words(&self, words: &str, cx: &mut AsyncApp) -> Result<()> {
        for c in words.chars() {
            self.press(&c.to_string(), Modifiers::default(), cx)?;
            self.rest(20, cx).await;
        }
        self.rest(200, cx).await;
        Ok(())
    }

    fn rows(&self, cx: &mut AsyncApp) -> Vec<String> {
        cx.update(|cx| self.panel.rows(cx))
    }

    /// Until it is so, or for as long as nobody would wait.
    async fn until(&self, what: &str, so: impl Fn(&App) -> bool, cx: &mut AsyncApp) -> Result<()> {
        let began = Instant::now();
        while !cx.update(|cx| so(cx)) {
            ensure!(began.elapsed() < Duration::from_secs(4), "{what}");
            self.rest(10, cx).await;
        }
        println!("LAUNCHER {what} until {:?}", began.elapsed());
        Ok(())
    }

    fn note_in_window(&self, cx: &App) -> Option<String> {
        let app = self.launch.window()?.app.upgrade()?;
        app.read(cx).shell.read(cx).note_seen()
    }

    /// The words are the beginning of a note, and closing keeps it.
    async fn begin(&self, cx: &mut AsyncApp) -> Result<()> {
        self.press("n", COMMAND, cx)?;
        self.until("no note", |cx| self.panel.note(cx).is_some(), cx)
            .await?;
        self.press("w", COMMAND, cx)?;
        self.gone(cx).await
    }

    /// One note, open in the window and here, written in at both places.
    async fn note(&self, cx: &mut AsyncApp) -> Result<()> {
        let has = |note: Option<String>, words: &str| note.is_some_and(|n| n.contains(words));
        self.open(cx).await?;
        self.words("walk by the river", cx).await?;
        self.press("enter", Modifiers::default(), cx)?;
        self.until("not here", |cx| self.panel.note(cx).is_some(), cx)
            .await?;
        self.words(" with bread", cx).await?;
        let both = |cx: &App| (self.panel.note(cx), self.note_in_window(cx));
        println!("LAUNCHER written: {:?}", cx.update(|cx| both(cx)));
        self.press("o", COMMAND, cx)?;
        self.gone(cx).await?;
        let there = |cx: &App| has(self.note_in_window(cx), "with bread");
        let came = self.until("not in the window", there, cx).await;
        println!("LAUNCHER moved: {:?}", cx.update(|cx| both(cx)));
        came?;
        self.come(cx).await?;
        if cx.update(|cx| self.panel.note(cx)).is_none() {
            self.words("walk by the river", cx).await?;
            self.press("enter", Modifiers::default(), cx)?;
        }
        let here = |cx: &App| has(self.panel.note(cx), "with bread");
        self.until("not here again", here, cx).await?;
        self.words(" and cheese", cx).await?;
        let there = |cx: &App| has(self.note_in_window(cx), "bread and cheese");
        self.until("the window has the old words", there, cx)
            .await?;
        let link = self.launch.window().context("no window")?;
        let app = link.app.upgrade().context("no app")?;
        link.handle.update(cx, |_, window, cx| {
            let shell = app.read(cx).shell.clone();
            shell.update(cx, |s, cx| s.note_typed(" and an apple", window, cx));
        })?;
        let here = |cx: &App| has(self.panel.note(cx), "cheese and an apple");
        self.until("the launcher has the old words", here, cx)
            .await?;
        self.words(" too", cx).await?;
        self.rest(1000, cx).await;
        let both = cx.update(|cx| both(cx));
        println!("LAUNCHER {both:?}");
        ensure!(
            both.0 == both.1 && has(both.0, "cheese too and an apple"),
            "two notes of one"
        );
        self.press("w", COMMAND, cx)?;
        self.gone(cx).await
    }

    /// Letters as they come from a quick hand, and what the list costs then.
    async fn files(&self, cx: &mut AsyncApp) -> Result<()> {
        self.open(cx).await?;
        for (c, wait) in [("w", 40), ("i", 40), ("k", 600)] {
            let began = Instant::now();
            self.press(c, Modifiers::default(), cx)?;
            println!("LAUNCHER {c}: {:?}", began.elapsed());
            self.rest(wait, cx).await;
        }
        let rows = self.rows(cx);
        println!("LAUNCHER wik: {rows:?}");
        let folders = rows.iter().filter(|r| *r == "wiki").count();
        ensure!(folders == 1, "{folders} of one name");
        self.press("w", COMMAND, cx)?;
        self.gone(cx).await
    }

    /// Everything stops in the middle of a word. Whether it was kept is seen
    /// in what is left of this run.
    async fn quit(&self, cx: &mut AsyncApp) -> Result<()> {
        self.open(cx).await?;
        self.press("n", COMMAND, cx)?;
        self.rest(300, cx).await;
        for c in "The boat leaves at noo".chars() {
            self.press(&c.to_string(), Modifiers::default(), cx)?;
        }
        println!("LAUNCHER quits in the middle of a word");
        Ok(())
    }

    /// Once it was kept, the launcher goes by itself.
    async fn gone(&self, cx: &AsyncApp) -> Result<()> {
        let began = Instant::now();
        while self.panel.window().is_some() {
            ensure!(began.elapsed() < Duration::from_secs(4), "it stayed open");
            self.rest(20, cx).await;
        }
        Ok(())
    }

    async fn all(&self, cx: &mut AsyncApp) -> Result<()> {
        self.rest(4000, cx).await;
        self.open(cx).await?;
        self.words("walk by the river", cx).await?;
        self.begin(cx).await?;
        println!("LAUNCHER a note was kept");
        self.open(cx).await?;
        self.words("new task walk the dog tomorrow", cx).await?;
        println!("LAUNCHER {:?}", self.rows(cx));
        self.press("enter", Modifiers::default(), cx)?;
        self.gone(cx).await?;
        println!("LAUNCHER a task was kept");
        self.open(cx).await?;
        self.press("escape", Modifiers::default(), cx)?;
        self.gone(cx).await?;
        self.open(cx).await?;
        self.words("walk", cx).await?;
        let rows = self.rows(cx);
        println!("LAUNCHER {rows:?}");
        ensure!(rows.iter().any(|r| r == "walk by the river"), "no note");
        ensure!(rows.iter().any(|r| r == "walk the dog"), "no task");
        // It is ticked where it stands, and the other way round.
        for _ in 0..2 {
            self.press("enter", Modifiers::default(), cx)?;
            self.rest(300, cx).await;
        }
        self.press("w", COMMAND, cx)?;
        self.gone(cx).await?;
        for (words, wanted) in [("calcu", "Calculator"), ("sett", "Settings"), ("12*12", "")] {
            self.open(cx).await?;
            self.words(words, cx).await?;
            let rows = self.rows(cx);
            println!("LAUNCHER {words}: {rows:?}");
            ensure!(
                rows.iter().any(|r| r.contains(wanted)),
                "{words} finds nothing"
            );
            self.press("w", COMMAND, cx)?;
            self.gone(cx).await?;
        }
        self.files(cx).await?;
        self.note(cx).await?;
        self.copied(cx).await?;
        self.commands(true, cx).await?;
        let desktop = Desktop(self.launch.desktop.upgrade().context("no desktop")?);
        // A run whose folder is looked at afterwards ends with its window.
        let kept = desktop.0.borrow().session.as_ref().is_some_and(|s| s.check);
        if kept {
            return self.quit(cx).await;
        }
        // The ordinary case: nothing of Zephium is open.
        cx.update(|cx| {
            for window in cx.windows() {
                desktop.request_close(window, cx);
            }
        });
        self.rest(1500, cx).await;
        println!("LAUNCHER every window is closed");
        self.commands(false, cx).await?;
        self.open(cx).await?;
        self.words("a note without a window", cx).await?;
        self.begin(cx).await?;
        self.open(cx).await?;
        self.words("walk", cx).await?;
        let rows = self.rows(cx);
        println!("LAUNCHER {rows:?}");
        for wanted in ["walk by the river", "walk the dog"] {
            ensure!(rows.iter().any(|r| r == wanted), "no {wanted}");
        }
        self.press("escape", Modifiers::default(), cx)?;
        self.words("without a window", cx).await?;
        let rows = self.rows(cx);
        println!("LAUNCHER {rows:?}");
        ensure!(rows.iter().any(|r| r.starts_with("a note")), "no new note");
        ensure!(cx.update(|cx| cx.windows().len()) == 1, "it opened Zephium");
        self.press("w", COMMAND, cx)?;
        self.gone(cx).await?;
        // Long enough to count from outside how often it wakes.
        println!("LAUNCHER rests and looks at the clipboard");
        self.rest(22_000, cx).await;
        if let Some(clips) = cx.update(|cx| zephium_shell::clips::Clips::of(cx)) {
            cx.update(|cx| clips.turn_off(cx)).await;
        }
        println!("LAUNCHER rests without it");
        self.rest(22_000, cx).await;
        self.quit(cx).await
    }

    /// What was copied, on a clipboard of this run's own. It is turned on where
    /// it is found, and what was typed and chosen lies on that clipboard.
    async fn copied(&self, cx: &mut AsyncApp) -> Result<()> {
        use zephium_shell::clips::Clips;
        let clips = cx.update(|cx| Clips::of(cx)).context("no clipboard")?;
        ensure!(clips.is_passing(), "it would be written down");
        self.open(cx).await?;
        self.words("clipboard", cx).await?;
        println!("LAUNCHER {:?}", self.rows(cx));
        self.press("enter", Modifiers::default(), cx)?;
        self.rest(200, cx).await;
        self.press("enter", Modifiers::default(), cx)?;
        self.rest(500, cx).await;
        for words in [
            "Rua do Ouro 12",
            "#E4572E",
            "https://example.com/walk",
            "12 pencils",
        ] {
            let copied = cx.update(|cx| clips.copy(words.to_owned(), cx));
            ensure!(copied.await, "{words} wasn't copied");
        }
        self.press("w", COMMAND, cx)?;
        self.gone(cx).await?;
        self.open(cx).await?;
        self.words("clipboard", cx).await?;
        self.press("enter", Modifiers::default(), cx)?;
        self.rest(300, cx).await;
        let rows = self.rows(cx);
        println!("LAUNCHER copied: {rows:?}");
        ensure!(
            rows.first().is_some_and(|r| r == "12 pencils"),
            "not the last"
        );
        self.words("ouro", cx).await?;
        println!("LAUNCHER ouro: {:?}", self.rows(cx));
        // The first time it is asked whether Zephium may press keys.
        self.press("enter", Modifiers::default(), cx)?;
        self.rest(700, cx).await;
        self.press("left", Modifiers::default(), cx)?;
        self.press("enter", Modifiers::default(), cx)?;
        self.gone(cx).await?;
        self.open(cx).await?;
        self.words("ouro", cx).await?;
        let rows = self.rows(cx);
        println!("LAUNCHER among everything: {rows:?}");
        ensure!(
            rows.iter().any(|r| r == "Rua do Ouro 12"),
            "not in the list"
        );
        self.press("w", COMMAND, cx)?;
        self.gone(cx).await
    }

    /// Switches change where they are found, and the row says what came of it.
    async fn commands(&self, rounds: bool, cx: &mut AsyncApp) -> Result<()> {
        self.open(cx).await?;
        for words in ["block ads and trackers", "suggest searches", "dark mode"] {
            self.words(words, cx).await?;
            let before = self.rows(cx);
            for turn in 0..2 {
                self.press("enter", Modifiers::default(), cx)?;
                self.rest(500, cx).await;
                let now = self.rows(cx);
                println!(
                    "LAUNCHER {words}: {:?} then {:?}",
                    before.first(),
                    now.first()
                );
                ensure!(
                    (now.first() == before.first()) == (turn == 1),
                    "{words} stays"
                );
            }
            self.press("escape", Modifiers::default(), cx)?;
        }
        for words in ["focus round", "clear the last hour"] {
            if words == "focus round" && !rounds {
                continue;
            }
            self.words(words, cx).await?;
            println!("LAUNCHER {words}: {:?}", self.rows(cx));
            for _ in 0..2 {
                self.press("enter", Modifiers::default(), cx)?;
                self.rest(1200, cx).await;
                println!("LAUNCHER {words}: {:?}", self.rows(cx));
            }
            self.press("escape", Modifiers::default(), cx)?;
        }
        if rounds {
            self.words("end the focus round", cx).await?;
            println!("LAUNCHER {:?}", self.rows(cx));
            self.press("enter", Modifiers::default(), cx)?;
            self.rest(500, cx).await;
        }
        if self.panel.window().is_some() {
            self.press("w", COMMAND, cx)?;
        }
        self.gone(cx).await
    }
}

impl Desktop {
    pub(in crate::windows) fn walk_launcher(&self, core: &CardHost, cx: &mut App) {
        let computer = Computer::new(
            Apps::within(vec!["/System/Applications".into()]),
            Vec::new,
            Arc::new(files),
        );
        let launch = Rc::new(Launch::new(self));
        let panel = Panel::unseen(launch.clone(), computer);
        // It is what quitting looks at, as the person's own is.
        self.0.borrow_mut().launcher = Some(panel.clone());
        follow(&panel, core, cx);
        cx.spawn(async move |cx| {
            match (Walk { panel, launch }).all(cx).await {
                Ok(()) => println!("LAUNCHER done"),
                Err(error) => println!("LAUNCHER FAIL {error}"),
            }
            cx.update(zephium_shell::request_quit);
        })
        .detach();
    }
}
