//! Leave work in flight. The harness reads the last edit after the process ends.
use super::*;
use tokio::sync::oneshot::error::TryRecvError;
use zephium_core::downloads::DownloadState;
use zephium_host::contract::Outcome;

fn canvas_only(s: &Shell) -> bool {
    s.place == Place::Canvas
        && s.cards().is_empty()
        && !s.field.open
        && s.places.open.is_none()
        && s.asking.is_empty()
        && s.store.state.runs.active.is_empty()
        && s.downloads.is_empty()
        && s.capsule.voice.is_none()
}

fn receiving(s: &Shell) -> bool {
    s.store.link.latest().downloads.value.rows.iter().any(|d| {
        d.filename == "journal.txt"
            && d.state == DownloadState::Receiving
            && d.received.parse::<u64>().is_ok_and(|bytes| {
                bytes > 0
                    && d.total
                        .as_deref()
                        .is_none_or(|n| n.parse::<u64>().is_ok_and(|total| bytes < total))
            })
    })
}

fn loaded(s: &Shell, id: CardId, url: &str, title: &str) -> bool {
    s.pages.borrow().exists(id)
        && s.page_state(id)
            .is_some_and(|p| p.url == url && p.title == title && !p.gone && !p.failed && !p.loading)
}

fn queue_note(s: &Shell) -> bool {
    let mut note = s.store.link.ask(m::Ask::Note {
        note: None,
        text: "Last coastal walk".into(),
    });
    // Admission can refuse immediately. Never wait for the writer.
    matches!(
        note.settled.try_recv(),
        Err(TryRecvError::Empty) | Ok(Outcome::Done(_))
    )
}

impl<H: Capture> Check<'_, H> {
    async fn local_page(&mut self, url: &str, title: &str) -> Result<CardId> {
        let id = self.enter(url).await?;
        ensure!(
            self.wait("local page loaded", |s| loaded(s, id, url, title))
                .await?
        );
        Ok(id)
    }

    async fn save_journal(&mut self, page: CardId) -> Result<()> {
        let question = |s: &Shell| {
            s.asking.iter().find(|q| q.card == page
                && matches!(&q.question, Question::Download { name, .. } if name == "journal.txt"))
                .map(|q| q.id)
        };
        let prompt = |s: &Shell| {
            let entries = &s.store.link.current().prompts.entries;
            crate::pages::check::prompt_name(entries.iter().find(|p| p.card == page))
        };
        let ready = self
            .wait("download permission", |s| question(s).is_some())
            .await?;
        self.update(|s, _, cx| {
            let Some(id) = question(s).filter(|_| ready) else {
                println!("FAIL journal prompt - {}", prompt(s));
                anyhow::bail!("missing journal question");
            };
            s.answer_at(page, id, Answer::Save, cx);
            Ok::<_, anyhow::Error>(())
        })??;
        if !self.wait("journal receiving", receiving).await? {
            let pending = self.shell.read_with(self.cx, |s, _| prompt(s))?;
            println!("FAIL journal after download permission - pending prompt {pending}");
            anyhow::bail!("journal did not start");
        }
        Ok(())
    }

    pub(super) async fn quit_with(&mut self, port: u16) -> Result<()> {
        let kind = std::env::var("ZEPHIUM_QUIT_WITH").unwrap_or_else(|_| "nothing".into());
        let kind = kind.as_str();
        let pause = cfg!(windows)
            && std::env::var_os("ZEPHIUM_CHECK_REOPEN").is_some()
            && std::env::var_os("ZEPHIUM_CHECK_PAUSE").is_some();
        if kind == "reopen" {
            // Read the restored workspace before changing it. Never queue another note.
            record("window ready", true);
            let read = self.update(|s, _, _| {
                s.cards()
                    .iter()
                    .find(|c| matches!(c.kind, CardKind::Note(_)))
                    .map(|c| s.store.link.content(c.id))
            })?;
            let restored = if let Some(read) = read {
                matches!(
                    tokio::time::timeout(Duration::from_secs(5), read).await,
                    Ok(Ok(zephium_host::contract::Content::Note(text))) if text.as_ref() == "Last coastal walk"
                )
            } else {
                false
            };
            ensure!(record("note restored", restored));
            #[cfg(windows)]
            if std::env::var_os("ZEPHIUM_CHECK_REOPEN").is_some() {
                // Only the command line supplies this page. Never navigate
                // here to make a lost handover look like a successful one.
                let address = format!("{}window", self.url);
                ensure!(
                    self.within_seconds("local page loaded", 20, |s| {
                        s.front_card().is_some_and(|id| {
                            loaded(s, id, &address, "Walking map") && s.pages.borrow().presented(id)
                        })
                    })
                    .await?
                );
                ensure!(
                    self.wait(
                        if pause {
                            "partial paused"
                        } else {
                            "partial stopped"
                        },
                        |s| {
                            matches!(s.downloads.as_slice(), [row]
                            if row.name.as_ref() == "journal.txt"
                                && if pause {
                                    row.got == downloads::Got::PausedRestart && row.received > 0
                                } else {
                                    row.got == downloads::Got::Stopped
                                })
                        }
                    )
                    .await?
                );
                ensure!(record(
                    "address visible",
                    self.update(|s, w, _| {
                        w.is_visible()
                            && s.front_card().is_some_and(|id| {
                                loaded(s, id, &address, "Walking map")
                                    && s.pages.borrow().presented(id)
                            })
                    })?
                ));
                return Ok(());
            }
            self.local_page(&format!("{}window", self.url), "Walking map")
                .await?;
            return Ok(());
        }
        #[cfg(windows)]
        if kind == "early" {
            ensure!(record(
                "open early",
                self.update(|s, _, _| s.store.link.temporary && !s.store.link.private)?
            ));
            ensure!(record("note queued", self.update(|s, _, _| queue_note(s))?));
            return Ok(());
        }
        ensure!(
            matches!(
                kind,
                "nothing" | "page" | "download" | "agent" | "recording" | "all"
            ) || (cfg!(windows) && matches!(kind, "one" | "twelve" | "loading"))
        );
        let wants = |what| kind == what || kind == "all";
        self.fresh().await?;
        #[cfg(windows)]
        if matches!(kind, "one" | "twelve" | "loading") {
            return self.quit_pages(kind).await;
        }
        let agent = if wants("agent") {
            ensure!(self.wait("run host ready", |s| s.runs().is_some()).await?);
            Some(self.pending_agent(port, false).await?)
        } else {
            None
        };
        let first = format!("{}workflow", self.url);
        let second = format!("{}link", self.url);
        let pages = if wants("page") || wants("download") {
            let journal = self.local_page(&first, "Field notes").await?;
            if wants("download") {
                self.save_journal(journal).await?;
                if pause {
                    self.update(|s, _, cx| {
                        if let Some(row) = s
                            .downloads
                            .iter()
                            .find(|row| row.name.as_ref() == "journal.txt")
                        {
                            s.download_intent(downloads::DownloadIntent::Pause(row.id.clone()), cx);
                        }
                    })?;
                    ensure!(self.wait("journal paused", |s| {
                        matches!(s.downloads.as_slice(), [row] if row.got == downloads::Got::Paused && row.received > 0)
                    }).await?);
                }
            }
            if wants("page") {
                Some((journal, self.local_page(&second, "Coastal journal").await?))
            } else {
                None
            }
        } else {
            None
        };
        let voice = if wants("recording") {
            Some(self.listen_until_quit().await?)
        } else {
            None
        };

        // Check everything again together, without yielding between the proofs
        // and the last write. In particular, starting a page can change focus.
        self.update(|s, _, _| -> Result<()> {
            if kind == "nothing" {
                ensure!(record("open nothing", canvas_only(s)));
            }
            if let Some((a, b)) = pages {
                ensure!(record(
                    "open page",
                    a != b
                        && loaded(s, a, &first, "Field notes")
                        && loaded(s, b, &second, "Coastal journal")
                        && s.place == Place::Open(b)
                        && s.pages.borrow().presented(b)
                ));
            }
            if wants("download") {
                ensure!(record("open download", if pause {
                    matches!(s.downloads.as_slice(), [row] if row.got == downloads::Got::Paused && row.received > 0)
                } else { receiving(s) }));
            }
            if let Some(script) = agent {
                let a = &s.connected.agent;
                let latest = s.store.link.latest();
                ensure!(record(
                    "open agent",
                    script.calls() == 6
                        && a.live
                        && a.key.is_some_and(|key| latest.runs.active.contains(&key))
                ));
            }
            if let Some(script) = voice {
                ensure!(record("open recording", script.listening(s)));
            }
            if kind == "all" {
                record("open all", true);
            }
            ensure!(record("note queued", queue_note(s)));
            Ok(())
        })?
    }

    #[cfg(windows)]
    async fn quit_pages(&mut self, kind: &str) -> Result<()> {
        let count = if kind == "twelve" {
            self.keep_fixture_awake().await?;
            12
        } else {
            1
        };
        // The title is deliberately attributed only after load completion.
        // A presented navigation proves the held response actually committed.
        let loading = |s: &Shell, id, url: &str| {
            s.front_card() == Some(id)
                && s.pages.borrow().presented(id)
                && s.page_state(id).is_some_and(|p| {
                    p.url == url && p.navigation.is_some() && p.loading && !p.failed && !p.gone
                })
        };
        let mut pages = Vec::new();
        for n in 0..count {
            let url = format!("{}quit/{kind}/{n}", self.url);
            let id = if kind == "loading" {
                // enter() waits for completion. The server holds this response until shutdown.
                self.update(|s, _, cx| {
                    s.open_page(url.clone(), zephium_core::product::Origin::Field);
                    cx.notify();
                })?;
                ensure!(
                    self.wait("response started", |s| {
                        s.front_card().is_some_and(|id| loading(s, id, &url))
                    })
                    .await?
                );
                self.update(|s, _, _| s.front_card())?
                    .context("missing loading page")?
            } else {
                self.local_page(&url, "Walking map").await?
            };
            pages.push((id, url));
        }
        self.update(|s, _, _| -> Result<()> {
            let live = s.cards().len() == count
                && pages.iter().all(|(id, url)| {
                    if kind == "loading" {
                        loading(s, *id, url)
                    } else {
                        loaded(s, *id, url, "Walking map")
                    }
                });
            ensure!(record(&format!("open {kind}"), live));
            ensure!(record("note queued", queue_note(s)));
            Ok(())
        })?
    }
}
