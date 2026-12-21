//! The page knows the fixture passwords. The check sees only outcomes.
use super::*;
use zephium_host::page_tools::PageAsk;
use zephium_host::passwords::PasswordAsk;

impl<H: Capture> Check<'_, H> {
    pub(super) fn sign_in_seen(&self) -> Result<()> {
        self.shell.read_with(self.cx, |s, _| {
            let frame = s.store.link.latest();
            let kept = &frame.passwords.value;
            let page = s.open_page_id().and_then(|id| s.page_state(id));
            let question = match s.asking.first().map(|q| &q.question) {
                Some(Question::Keep { change: true, .. }) => "change",
                Some(Question::Keep { .. }) => "save",
                Some(Question::SignIn { .. }) => "accounts",
                Some(_) => "other",
                None => "none",
            };
            println!(
                "SEEN sign in loading {:?} failed {:?} question {question} saved {} never {}",
                page.map(|p| p.loading),
                page.map(|p| p.failed),
                kept.logins.len(),
                kept.never.len()
            );
        })
    }

    async fn outcome(&self, card: CardId, title: &str) -> Result<()> {
        ensure!(
            self.wait(title, |s| s
                .page_state(card)
                .is_some_and(|p| !p.loading && !p.failed && p.title == title)
                && s.pages.borrow().presented(card))
                .await?
        );
        Ok(())
    }

    /// A press in the page that is at `path` now.
    async fn press_at(&mut self, card: CardId, path: &str, y: f64) -> Result<()> {
        let url = format!("{}{path}", self.url);
        let there = self.update(|s, _, _| s.page_state(card).is_some_and(|p| p.url == url))?;
        ensure!(there, "another page");
        self.press_page(card, y).await
    }

    async fn submit_form(&mut self, card: CardId, path: &str) -> Result<()> {
        self.press_at(card, path, 140.).await?;
        self.pause(100).await;
        self.press_at(card, path, 220.).await
    }

    async fn quiet_form(&self, card: CardId, label: &str) -> Result<()> {
        // Longer than both the landing probe and the same-document watcher.
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            if self
                .shell
                .read_with(self.cx, |s, _| s.asking.iter().any(|q| q.card == card))?
            {
                record(label, false);
                anyhow::bail!("unexpected offer");
            }
            self.pause(50).await;
        }
        record(label, true);
        Ok(())
    }

    async fn keep_form(
        &mut self,
        card: CardId,
        name: &str,
        change: bool,
        never: bool,
    ) -> Result<()> {
        let label = if change {
            "change offered"
        } else {
            "save offered"
        };
        ensure!(
            self.wait(label, |s| {
                s.asking.iter().any(|q| {
                    q.card == card
                        && matches!(
                            &q.question,
                            Question::Keep { name: n, change: c } if n == name && *c == change
                        )
                })
            })
            .await?
        );
        let id = self
            .update(|s, _, _| s.asking.iter().find(|q| q.card == card).map(|q| q.id))?
            .context("offer lost")?;
        let revision = self.update(|s, _, _| s.store.link.latest().passwords.revision)?;
        ensure!(self.press(id, if never { 2 } else { 0 }).await?);
        ensure!(
            self.wait(
                if never {
                    "never saved"
                } else {
                    "account saved"
                },
                |s| {
                    let frame = s.store.link.latest();
                    let state = &frame.passwords;
                    state.revision > revision
                        && state.error.is_none()
                        && if never {
                            !state.value.never.is_empty()
                        } else {
                            state.value.logins.iter().filter(|l| l.name == name).count() == 1
                        }
                }
            )
            .await?
        );
        self.quiet_form(card, "single offer").await
    }

    async fn access_to_form(&self, id: CardId, expected: bool) -> Result<()> {
        let [read, workflow] = self.host()?.borrow().access(id)?;
        let picture = self
            .host()?
            .borrow()
            .previews(None)?
            .into_iter()
            .find(|p| p.id == id)
            .context("no page")?;
        let (reader, recorder, pixels) = tokio::time::timeout(Duration::from_secs(10), async {
            tokio::join!(read, workflow, picture.receive)
        })
        .await?;
        let results = [reader?, recorder?, pixels?.is_some()];
        if results != [expected; 3] {
            println!("SEEN reader workflow picture {results:?}");
        }
        ensure!(record(
            if expected {
                "readable before fill"
            } else {
                "filled page withheld"
            },
            results == [expected; 3]
        ));
        // Exercise the recorder itself, including its initial drain, before
        // filling. The same document must then refuse a new recording.
        let workflows = self
            .shell
            .read_with(self.cx, |s, _| s.workflows())?
            .context("workflow host")?;
        let started = tokio::time::timeout(Duration::from_secs(10), workflows.record()).await?;
        use crate::pages::workflows::{Error, Reason};
        let correct = if expected {
            started.is_ok()
        } else {
            matches!(
                started,
                Err(Error::Step {
                    index: 0,
                    why: Reason::DocumentUnavailable
                })
            )
        };
        if !correct {
            println!("SEEN recorder outcome {:?}", started.as_ref().err());
        }
        ensure!(record(
            if expected {
                "recordable before fill"
            } else {
                "recording refused after fill"
            },
            correct
        ));
        if let Ok(recorder) = started {
            ensure!(
                tokio::time::timeout(Duration::from_secs(10), recorder.pause(true))
                    .await?
                    .is_ok()
            );
        }
        Ok(())
    }

    async fn other_site(&mut self, url: &str, label: &str) -> Result<()> {
        let card = self.enter(url).await?;
        self.outcome(card, "Sign in").await?;
        let (to, fill) = tokio::sync::oneshot::channel();
        let asked = self
            .update(|s, _, _| {
                let site = s.store.link.sign_in_site(card)?;
                let frame = s.store.link.latest();
                let kept = &frame.passwords.value;
                if kept.on(&site).next().is_some() {
                    return None;
                }
                let login = kept.logins.iter().find(|l| l.name == "ana")?;
                s.store.link.password(PasswordAsk::Fill(login.id, to)).ok()
            })?
            .context("account isolation")?;
        ensure!(asked.await?.is_ok());
        let filling = fill.await?;
        let denied = self.update(|s, _, _| {
            s.pages
                .borrow()
                .fill_password(&s.store.link, card, filling)
                .is_err()
        })?;
        ensure!(record(label, denied));
        self.back().await
    }

    pub(super) async fn password_journey(&mut self) -> Result<()> {
        #[cfg(target_os = "macos")]
        record(
            "private clipboard expiry",
            zephium_host::passwords::clipboard::check_expiry(),
        );
        let before = self.update(|s, _, _| s.cards().iter().map(|c| c.id).collect::<Vec<_>>())?;
        let url = format!("{}signin", self.url);
        // Only a view constructed for the fixture gets a reader in the
        // temporary profile. Signing out returns to that exact address.
        let page = self.enter(&format!("{}workflow", self.url)).await?;
        ensure!(self.update(|s, _, _| s.pages.borrow().navigate(page, &url))?);
        self.outcome(page, "Sign in").await?;
        ensure!(self.update(|s, _, _| s.page_state(page).is_some_and(|p| p.url == url))?);
        self.press_page(page, 280.).await?;
        self.submit_form(page, "signin").await?;
        self.outcome(page, "Try again").await?;
        self.quiet_form(page, "wrong password ignored").await?;
        self.submit_form(page, "try").await?;
        self.outcome(page, "Welcome").await?;
        self.keep_form(page, "ana", false, false).await?;

        self.press_at(page, "try", 220.).await?;
        self.outcome(page, "Sign in").await?;
        self.access_to_form(page, true).await?;
        let at = self
            .menu_button("page-more-opens")
            .await?
            .context("page actions")?;
        self.click(at).await?;
        self.pause(300).await;
        ensure!(self.focused_flyout()?);
        // From Home, pass the Page group, then Ask, Find and Reader.
        // Arrow keys skip disabled lines, including Watch on the local fixture.
        let steps = self
            .update(|s, _, _| {
                let state = s.page_state(page)?;
                if s.open_page_id() != Some(page) || s.store.link.private {
                    return None;
                }
                s.store.link.sign_in_site(page)?;
                let mut steps = 7 + usize::from(s.watchable(page).is_some());
                if s.compact_head() {
                    steps += 2
                        + usize::from(s.can_travel(page, false, state.back))
                        + usize::from(s.can_travel(page, true, state.forward));
                }
                Some(steps)
            })?
            .context("page cannot fill")?;
        self.key("home")?;
        for _ in 0..steps {
            self.key("down")?;
        }
        self.key("enter")?;
        ensure!(
            self.wait("saved account", |s| {
                s.asking.iter().any(|q| {
                    q.card == page
                        && matches!(&q.question, Question::SignIn { accounts } if accounts == &["ana"])
                })
            })
            .await?
        );
        let id = self
            .update(|s, _, _| s.asking.iter().find(|q| q.card == page).map(|q| q.id))?
            .context("account lost")?;
        ensure!(self.press(id, 2).await?);
        self.outcome(page, "Filled").await?;
        self.access_to_form(page, false).await?;
        let revision = self.update(|s, _, cx| {
            let old = s.front.tools.revision;
            (old, s.ask_page(PageAsk::Source, cx))
        })?;
        ensure!(
            revision.1
                && self
                    .wait("source refused", |s| s.front.tools.revision > revision.0
                        && s.front.tools.error.is_some()
                        && s.front.tools.reading.is_none())
                    .await?
        );
        self.submit_form(page, "workflow").await?;
        self.outcome(page, "Welcome").await?;
        self.quiet_form(page, "saved password ignored").await?;
        self.back().await?;

        let page = self.enter(&format!("{}change", self.url)).await?;
        self.outcome(page, "New password").await?;
        self.submit_form(page, "change").await?;
        self.outcome(page, "Welcome").await?;
        self.keep_form(page, "ana", true, false).await?;
        self.back().await?;

        let port = std::env::var("ZEPHIUM_CHECK_OTHER_PORT")?.parse::<u16>()?;
        ensure!(port != 0);
        self.other_site(
            &url.replace("127.0.0.1", "localhost"),
            "different host refused",
        )
        .await?;
        self.other_site(
            &format!("http://127.0.0.1:{port}/signin"),
            "different port refused",
        )
        .await?;

        let page = self.enter(&format!("{}name", self.url)).await?;
        self.outcome(page, "Account name").await?;
        self.press_at(page, "name", 220.).await?;
        self.outcome(page, "Password only").await?;
        self.submit_form(page, "next").await?;
        self.outcome(page, "Welcome").await?;
        self.keep_form(page, "bea", false, false).await?;
        self.back().await?;

        for path in ["same", "again"] {
            let page = self.enter(&format!("{}{path}", self.url)).await?;
            self.outcome(page, "Member form").await?;
            self.submit_form(page, path).await?;
            self.outcome(page, "Member home").await?;
            if path == "same" {
                self.keep_form(page, "cam", false, true).await?;
            } else {
                self.quiet_form(page, "never respected").await?;
            }
            self.back().await?;
        }
        self.update(|s, w, cx| {
            let cards = s.cards().iter().map(|c| c.id);
            s.remove(cards.filter(|id| !before.contains(id)).collect(), w, cx);
        })?;
        ensure!(
            self.wait("sign in pages closed", |s| {
                s.cards().iter().all(|c| before.contains(&c.id))
            })
            .await?
        );
        record("saved passwords", true);
        Ok(())
    }

    pub(super) async fn private_sign_in(&mut self) -> Result<()> {
        let page = self.enter(&format!("{}same", self.url)).await?;
        self.outcome(page, "Member form").await?;
        ensure!(
            self.update(|s, _, _| s.store.link.sign_in_site(page).is_none()
                && s.store.link.password(PasswordAsk::Open).is_err())?
        );
        self.submit_form(page, "same").await?;
        self.outcome(page, "Member home").await?;
        self.quiet_form(page, "private sign in").await?;
        self.back().await
    }
}
