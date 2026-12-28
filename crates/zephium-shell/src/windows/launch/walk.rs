//! The launcher in the whole app, with a profile that is thrown away and only
//! the apps every computer of this kind has. It types and picks by itself.
//! `--walk-launcher` on a build with `measure`; no window can be seen.

use std::time::{Duration, Instant};

use anyhow::{ensure, Context as _, Result};
use gpui::{AsyncApp, Keystroke, Modifiers};
use zephium_system::Apps;

use super::*;

struct Walk {
    panel: Panel,
}

impl Walk {
    async fn rest(&self, ms: u64, cx: &AsyncApp) {
        let time = Duration::from_millis(ms);
        cx.background_executor().timer(time).await;
    }

    async fn open(&self, cx: &mut AsyncApp) -> Result<()> {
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
        let command = Modifiers {
            platform: cfg!(target_os = "macos"),
            control: cfg!(windows),
            ..Default::default()
        };
        self.rest(4000, cx).await;
        self.open(cx).await?;
        self.words("walk by the river", cx).await?;
        self.press("n", command, cx)?;
        self.gone(cx).await?;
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
        self.press("enter", Modifiers::default(), cx)?;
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
            self.press("w", command, cx)?;
            self.gone(cx).await?;
        }
        Ok(())
    }
}

impl Desktop {
    pub(in crate::windows) fn walk_launcher(&self, core: &CardHost, cx: &mut App) {
        let computer = Computer::new(
            Apps::within(vec!["/System/Applications".into()]),
            Vec::new,
            Arc::new(|_| Vec::new()),
        );
        let panel = Panel::unseen(Rc::new(Launch::new(self)), computer);
        follow(&panel, core, cx);
        cx.spawn(async move |cx| {
            match (Walk { panel }).all(cx).await {
                Ok(()) => println!("LAUNCHER done"),
                Err(error) => println!("LAUNCHER FAIL {error}"),
            }
            cx.update(zephium_shell::request_quit);
        })
        .detach();
    }
}
