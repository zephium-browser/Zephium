use super::*;
use zephium_host::profiles::{LinkSource, ProfileAsk, ProfilesView};

pub(super) struct Delivery {
    target: Target,
    sender: Option<LinkSource>,
    profile: ProfileId,
    opened: Option<tokio::sync::oneshot::Sender<bool>>,
}

impl State {
    pub(super) fn collect_links(&mut self, request: Request) -> Option<Request> {
        let (targets, sender) = match request {
            Request::Show(v) if !v.is_empty() => (v, None),
            Request::FromApp(v, app) => (v, Some(app)),
            Request::MoveLink {
                profile,
                url,
                sender,
                opened,
            } => {
                self.pending.push_back(Delivery {
                    target: Target::Page(*url),
                    profile,
                    sender,
                    opened: Some(opened),
                });
                return None;
            }
            other => return Some(other),
        };
        let session = self.session.as_ref()?;
        let fallback = session
            .windows
            .iter()
            .rev()
            .find(|w| !w.private)
            .map_or(session.last_regular, |w| w.profile);
        for target in targets {
            self.pending.push_back(Delivery {
                target,
                profile: fallback,
                sender: sender.clone(),
                opened: None,
            });
        }
        None
    }
}

impl Delivery {
    fn destination(&self, view: &ProfilesView) -> ProfileId {
        if self.opened.is_some() {
            return self.profile;
        }
        let fallback = if view.profiles.iter().any(|p| p.id == self.profile) {
            self.profile
        } else {
            view.current
        };
        match &self.target {
            Target::Page(url) => view
                .destination(url, self.sender.as_ref())
                .unwrap_or(fallback),
            Target::File(_) => fallback,
        }
    }
}

// Another profile can have edited the registry. Resolve the whole batch
// against one fresh snapshot, before activating the first window.
async fn registry(primary: &Profile) -> (std::sync::Arc<ProfilesView>, bool) {
    let owner = &primary.profiles;
    let refreshed = match owner.ask(ProfileAsk::Refresh) {
        Ok(reply) => matches!(reply.await, Ok(Ok(_))),
        Err(_) => false,
    };
    let view = owner.latest().value.clone();
    let available = refreshed && view.links_available;
    (view, available)
}

impl Desktop {
    pub(super) async fn open_links(&self, cx: &mut AsyncApp) -> Result<()> {
        let Some(core) = self
            .0
            .borrow()
            .session
            .as_ref()
            .map(|s| s.profiles[0].core.clone())
        else {
            return Ok(());
        };
        let (view, available) = registry(core.profile()).await;
        let mut failed = false;
        loop {
            let Some((id, can_route)) = self.0.borrow().pending.front().map(|d| {
                (
                    d.destination(&view),
                    available || d.opened.is_some() || matches!(d.target, Target::File(_)),
                )
            }) else {
                break;
            };
            if can_route
                && view.profiles.iter().any(|p| p.id == id)
                && self.deliver_link(id, &view, cx).await
            {
                continue;
            }
            self.0.borrow_mut().pending.pop_front();
            failed = true;
        }
        anyhow::ensure!(!failed, "link window unavailable");
        Ok(())
    }

    async fn deliver_link(
        &self,
        id: ProfileId,
        view: &std::sync::Arc<ProfilesView>,
        cx: &mut AsyncApp,
    ) -> bool {
        // Closing during restore can retire the window between the lookup
        // and handoff. The item stays queued until an unsealed window owns it.
        for _ in 0..2 {
            let saved = self.0.borrow().session.as_ref().and_then(|s| {
                s.windows
                    .is_empty()
                    .then(|| s.last_closed.as_ref().map(|v| v.borrow().clone()))
                    .flatten()
                    .filter(|v| v.scope.profile == id)
            });
            if self
                .open(Request::Profile(None, id), saved, None, cx)
                .await
                .is_err()
            {
                continue;
            }
            let link = self.0.borrow().session.as_ref().and_then(|s| {
                s.windows
                    .iter()
                    .rev()
                    .find(|w| !w.private && w.profile == id)
                    .cloned()
            });
            let Some(link) = link else { continue };
            #[cfg(windows)]
            {
                let ready = self.0.borrow().link_ready.clone();
                while !link.host.borrow().core.ready()
                    && self
                        .0
                        .borrow()
                        .session
                        .as_ref()
                        .is_some_and(|s| s.windows.iter().any(|w| w.handle == link.handle))
                {
                    ready.notified().await;
                }
                if !link.host.borrow().core.ready() {
                    continue;
                }
            }
            let sent = link
                .app
                .update(cx, |app, cx| {
                    app.shell.update(cx, |shell, cx| {
                        if !shell.accepts_links() {
                            return false;
                        }
                        let Some(item) = self.0.borrow_mut().pending.pop_front() else {
                            return false;
                        };
                        shell.open_link(item.target, item.sender, item.opened, view.clone(), cx);
                        true
                    })
                })
                .unwrap_or(false);
            if sent {
                return true;
            }
        }
        false
    }
}

pub(super) async fn save_links(
    primary: &Profile,
    profiles: Vec<Rc<CardHost>>,
    mut pending: std::collections::VecDeque<Delivery>,
    rows: &mut [SavedWindow],
) -> bool {
    // A move needs a live source to receive the acknowledgement and close
    // its original. If quit won the race, keep only the original.
    pending.retain(|d| d.opened.is_none());
    if pending.is_empty() {
        return true;
    }
    let (view, available) = registry(primary).await;
    let mut clean = true;
    if !available {
        clean = pending.iter().all(|d| matches!(d.target, Target::File(_)));
        pending.retain(|d| matches!(d.target, Target::File(_)));
    }
    while let Some(item) = pending.pop_front() {
        let id = item.destination(&view);
        let mut batch = vec![item.target];
        while pending.front().is_some_and(|n| n.destination(&view) == id) {
            if let Some(n) = pending.pop_front() {
                batch.push(n.target)
            }
        }
        if let Some(core) = profiles
            .iter()
            .find(|p| !p.private() && p.profile().id() == id)
        {
            clean &= save_pending(core.profile(), batch, rows).await;
        } else if let Ok(profile) = primary.named(id).await {
            clean &= save_pending(&profile, batch, rows).await;
            clean &= profile.close().await;
        } else {
            clean = false
        }
    }
    clean
}

#[tokio::test]
async fn quit_routes_a_pending_app_link_to_its_named_profile() {
    let (dir, _keep) = zephium_host::ProfileDirectory::throwaway().unwrap();
    let primary = Profile::prepare(dir).await.unwrap();
    let app = LinkSource::App {
        bundle: "example.mail".into(),
        name: "Mail".into(),
    };
    primary
        .profiles
        .ask(ProfileAsk::Create("Work".into()))
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    let work = primary
        .profiles
        .latest()
        .value
        .profiles
        .iter()
        .find(|p| p.id != primary.id())
        .unwrap()
        .id;
    let other = primary.named(work).await.unwrap();
    other
        .profiles
        .ask(ProfileAsk::RememberLink(app.clone()))
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    assert!(other.close().await);
    let pending = std::collections::VecDeque::from([Delivery {
        target: Target::Page("https://handover.invalid/".parse().unwrap()),
        profile: primary.id(),
        sender: Some(app),
        opened: None,
    }]);
    assert!(save_links(&primary, Vec::new(), pending, &mut []).await);
    let other = primary.named(work).await.unwrap();
    let (product, writer) = Product::connect(&other).await.unwrap();
    let front = product.link.current().canvas.front().unwrap();
    assert_eq!(product.address(front), Some("https://handover.invalid/"));
    assert!(writer.finish().await);
    drop(product);
    assert!(other.close().await && primary.close().await);
}
