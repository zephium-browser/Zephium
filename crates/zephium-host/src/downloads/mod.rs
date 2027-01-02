//! The engine owns file identities, recovery and publication. Only ids and
//! revisions cross the window boundary.
pub mod files;
use crate::{
    cards::Event,
    owner::{Feed, Owner, Receipt, Result, STALE},
};
use std::{
    sync::{mpsc, Arc},
    time::Duration,
};
pub use zephium_core::downloads::DownloadCall as DownloadAsk;
use zephium_core::{
    downloads::*,
    ports::engine::{Engine, Partition},
};

#[derive(Default, Clone)]
pub struct Downloads {
    pub rows: Arc<[Arc<DownloadView>]>,
    pub next: Option<String>,
    pub cleanup: Option<DownloadCleanup>,
    pub preferences: Option<DownloadPreferences>,
    pub loaded: bool,
}
struct Request {
    call: DownloadAsk,
    done: Option<DownloadCompletion>,
}
pub struct Library {
    owner: Owner<Request, Downloads>,
    notify: tokio::sync::mpsc::Sender<()>,
    task: tokio::task::JoinHandle<()>,
    native: crate::profiles::Native,
    partition: Partition,
}
impl Library {
    pub fn feed(&self) -> Feed<Downloads> {
        self.owner.feed()
    }
    pub fn ask(&self, call: DownloadAsk) -> Result<Receipt> {
        self.submit(call, None)
    }
    pub(crate) fn submit(
        &self,
        call: DownloadAsk,
        done: Option<DownloadCompletion>,
    ) -> Result<Receipt> {
        if !call.validate() {
            return Err("Choose a valid download.");
        }
        self.owner.ask(Request { call, done })
    }
    pub(crate) fn changed(&self) {
        let _ = self.notify.try_send(());
    }
    pub(crate) async fn drain(self) -> bool {
        drop(self.notify);
        let settled = self.task.await.is_ok();
        self.owner.drain().await && settled
    }
    pub(crate) fn new(
        native: crate::profiles::Native,
        partition: Partition,
        store: std::sync::Arc<zephium_store::SqliteStore>,
    ) -> Self {
        let own = native.clone();
        let owner = Owner::new(Downloads::default(), move |req: Request, old| {
            let (engine, events) = native.get().ok_or("Downloads aren’t ready.")?;
            let engine = engine.upgrade().ok_or(crate::owner::CLOSED)?;
            admit(old, &req.call)?;
            let (tx, rx) = mpsc::sync_channel(1);
            let first = matches!(req.call, DownloadAsk::List { before: None, .. });
            let clear_since = match &req.call {
                DownloadAsk::Clear => Some(i64::MIN),
                DownloadAsk::ClearSince { since } => Some(*since),
                _ => None,
            };
            if !engine.download_call(
                partition,
                req.call,
                DownloadCompletion::new(move |r| {
                    let _ = tx.send(r);
                }),
            ) {
                return Err("Downloads aren’t available right now.");
            }
            let response = rx
                .recv_timeout(Duration::from_secs(30))
                .map_err(|_| "The download change couldn’t be confirmed.")?;
            let mut next = old.clone();
            let reply = match response {
                DownloadResponse::Error { error } => {
                    if let Some(done) = req.done {
                        done.finish(DownloadResponse::Error { error });
                    }
                    return Err(message(error));
                }
                DownloadResponse::Page {
                    entries,
                    next: cursor,
                    supported,
                    cleanup,
                } => {
                    if !supported {
                        return Err("Downloads aren’t available on this system.");
                    }
                    next.next = cursor;
                    next.loaded = true;
                    let update = next.merge(entries, Vec::new(), cleanup, first);
                    super::cards::emit(events, Event::Downloads(partition.profile(), update));
                    DownloadResponse::Applied
                }
                DownloadResponse::Updates {
                    entries,
                    removed,
                    cleanup,
                } => {
                    let update = next.merge(entries, removed, cleanup, false);
                    super::cards::emit(events, Event::Downloads(partition.profile(), update));
                    DownloadResponse::Applied
                }
                DownloadResponse::Applied => {
                    // The recent ring cannot name older rows loaded from history.
                    if let (Some(since), Some(cleanup)) = (clear_since, old.cleanup.clone()) {
                        let mut rows = old.rows.to_vec();
                        let mut removed = Vec::new();
                        rows.retain(|row| {
                            if row.state.terminal()
                                && row.created_at.parse::<i64>().is_ok_and(|at| at >= since)
                            {
                                removed.push(row.id.clone());
                                false
                            } else {
                                true
                            }
                        });
                        next.rows = rows.into();
                        let update = DownloadResponse::Updates {
                            entries: Vec::new(),
                            removed,
                            cleanup,
                        };
                        super::cards::emit(events, Event::Downloads(partition.profile(), update));
                    }
                    DownloadResponse::Applied
                }
                r @ DownloadResponse::Preferences { .. } => {
                    if let DownloadResponse::Preferences { preferences, .. } = &r {
                        next.preferences = Some(preferences.clone())
                    }
                    r
                }
                r => r,
            };
            if let Some(done) = req.done {
                done.finish(reply)
            }
            if clear_since.is_some() {
                crate::history::erased(&store)?;
            }
            Ok(next)
        });
        let (notify, task) = owner.notifications(|| Request {
            call: DownloadAsk::Updates,
            done: None,
        });
        Self {
            owner,
            notify,
            task,
            native: own,
            partition,
        }
    }
}
fn admit(old: &Downloads, ask: &DownloadAsk) -> Result<()> {
    use DownloadAsk::*;
    use DownloadState::*;
    let (id, allowed): (&str, fn(DownloadState) -> bool) = match ask {
        Pause { id } => (id, |s| s == Receiving),
        Restart { id } => (id, |s| matches!(s, Failed | Interrupted | PausedRestart)),
        Resume { id } => (id, |s| s == Paused),
        Cancel { id } => (id, |s| matches!(s, Receiving | Pending | Paused)),
        Open { id } | Reveal { id } => (id, |s| s == Completed),
        Keep { id } | Discard { id } => (id, |s| s == Held),
        Forget { id } => (id, DownloadState::terminal),
        List {
            before: Some(before),
            ..
        } if old.next.as_ref() != Some(before) => return Err(STALE),
        _ => return Ok(()),
    };
    if old.rows.iter().any(|r| {
        r.id == id
            && allowed(r.state)
            && (!matches!(ask, Restart { .. }) || r.state != PausedRestart || r.can_restart)
    }) {
        Ok(())
    } else {
        Err("The download changed. Check its status first.")
    }
}
impl Downloads {
    // Page reads and native updates run in the same mailbox. No outstanding
    // older page can resurrect a removal, even during initial recovery.
    fn merge(
        &mut self,
        entries: Vec<DownloadView>,
        mut removed: Vec<String>,
        cleanup: DownloadCleanup,
        first: bool,
    ) -> DownloadResponse {
        let mut rows = self.rows.to_vec();
        if first {
            removed.extend(
                rows.iter()
                    .filter(|r| !entries.iter().any(|d| d.id == r.id))
                    .map(|r| r.id.clone()),
            )
        }
        rows.retain(|d| !removed.contains(&d.id));
        let mut changed = Vec::new();
        for entry in entries {
            let Ok(revision) = u32::from_str_radix(&entry.revision, 16) else {
                continue;
            };
            if removed.contains(&entry.id) {
                continue;
            }
            let i = rows.partition_point(|r| r.id > entry.id);
            if let Some(old) = rows.get(i).filter(|r| r.id == entry.id) {
                if u32::from_str_radix(&old.revision, 16).is_ok_and(|v| v >= revision) {
                    continue;
                }
                rows.remove(i);
            }
            changed.push(entry.clone());
            rows.insert(i, Arc::new(entry));
        }
        changed.sort_by(|a, b| b.id.cmp(&a.id));
        if rows.len() > MAX_DOWNLOAD_HISTORY {
            removed.extend(rows.drain(MAX_DOWNLOAD_HISTORY..).map(|d| d.id.clone()))
        }
        self.rows = rows.into();
        self.cleanup = Some(cleanup.clone());
        DownloadResponse::Updates {
            entries: changed,
            removed,
            cleanup,
        }
    }
}
pub fn message(error: DownloadError) -> &'static str {
    use DownloadError::*;
    match error {
        Invalid => "This action no longer applies to the download.",
        Unavailable | Runtime => "Downloads aren’t available right now.",
        Unsupported => "This download action isn’t supported here.",
        Capacity => "Wait for another download to finish.",
        Storage => "Couldn’t save the download record.",
        Destination => "Choose another download folder.",
        Permission => "Allow access to the download folder.",
        Network | ConnectionLost | Timeout => "The connection was interrupted.",
        Authentication => "Sign in to the site and try again.",
        Certificate => "The site’s certificate couldn’t be verified.",
        Server | Source => "The site couldn’t provide the file.",
        FileBusy => "Close the file and try again.",
        FileTooLarge => "The file is too large.",
        Integrity | ChangedFile => "The file changed and can’t be opened safely.",
        DiskFull => "Free some disk space and try again.",
        Protection => "The system blocked this file.",
        MissingFile => "The file is no longer in its download folder.",
        Cancelled => "The download was cancelled.",
    }
}

#[test]
fn only_a_live_pause_can_resume_and_only_a_released_pause_can_restart() {
    let id = zephium_core::ids::DownloadId::generate().to_string();
    let pause = DownloadView {
        id: id.clone(),
        revision: "0000000a".into(),
        created_at: "1".into(),
        filename: "file.exe".into(),
        source: "https://example.org".into(),
        source_is_context: false,
        can_restart: false,
        state: DownloadState::Paused,
        received: "10".into(),
        total: Some("20".into()),
        error: None,
        insecure: false,
    };
    let cleanup = DownloadCleanup {
        running: false,
        error: None,
    };
    let mut list = Downloads::default();
    let resume = DownloadAsk::Resume { id: id.clone() };
    let restart = DownloadAsk::Restart { id: id.clone() };
    list.merge(vec![pause.clone()], vec![], cleanup.clone(), true);
    assert!(admit(&list, &resume).is_ok());
    assert!(admit(&list, &restart).is_err());
    list.merge(
        vec![DownloadView {
            revision: "0000000b".into(),
            state: DownloadState::PausedRestart,
            can_restart: true,
            ..pause.clone()
        }],
        vec![],
        cleanup.clone(),
        false,
    );
    list.merge(vec![pause], vec![], cleanup, false);
    assert!(admit(&list, &restart).is_ok());
    assert!(admit(&list, &resume).is_err());
    assert!(admit(&list, &DownloadAsk::Keep { id: id.clone() }).is_err());
    assert!(admit(&list, &DownloadAsk::Open { id }).is_err());
    let without_link = DownloadView {
        revision: "0000000c".into(),
        can_restart: false,
        ..(*list.rows[0]).clone()
    };
    list.merge(
        vec![without_link],
        vec![],
        list.cleanup.clone().unwrap(),
        false,
    );
    assert!(admit(&list, &restart).is_err());
}

#[test]
fn stale_progress_cannot_release_a_held_file_or_revive_it_after_removal() {
    let id = zephium_core::ids::DownloadId::generate().to_string();
    let held = DownloadView {
        id: id.clone(),
        revision: "2".into(),
        created_at: "1".into(),
        filename: "file.exe".into(),
        source: "https://example.org".into(),
        source_is_context: false,
        can_restart: false,
        state: DownloadState::Held,
        received: "10".into(),
        total: None,
        error: None,
        insecure: true,
    };
    let cleanup = DownloadCleanup {
        running: false,
        error: None,
    };
    let mut list = Downloads::default();
    list.merge(vec![held.clone()], vec![], cleanup.clone(), true);
    list.merge(
        vec![DownloadView {
            revision: "1".into(),
            state: DownloadState::Completed,
            ..held.clone()
        }],
        vec![],
        cleanup.clone(),
        false,
    );
    assert!(admit(&list, &DownloadAsk::Open { id: id.clone() }).is_err());
    assert!(admit(&list, &DownloadAsk::Reveal { id: id.clone() }).is_err());
    assert!(admit(&list, &DownloadAsk::Forget { id: id.clone() }).is_err());
    assert!(admit(&list, &DownloadAsk::Keep { id: id.clone() }).is_ok());
    list.merge(vec![held], vec![id], cleanup, false);
    assert!(list.rows.is_empty());
}
