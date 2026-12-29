//! What one changed in its own copy, and the way of it into the folder.

use zephium_core::product as p;
use zephium_host::cards::outside::{CopyError, CopyState, Place as Works, Preview};

use super::model::{Copy, Work};
use super::*;

/// The names of the first two, and how many more there are.
fn named(paths: &[std::path::PathBuf]) -> String {
    let name = |p: &std::path::PathBuf| {
        let name = p.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    };
    match paths {
        [] => "something".into(),
        [one] => name(one),
        [one, two] => format!("{} and {}", name(one), name(two)),
        [one, rest @ ..] => format!("{} and {} more", name(one), rest.len()),
    }
}

/// Why nothing was brought in, in one plain sentence.
fn held(error: &CopyError, folder: &str) -> SharedString {
    match error {
        CopyError::Conflicts(paths) => format!(
            "{} was changed in {folder} as well since it began. Nothing was brought in",
            named(paths)
        ),
        CopyError::Changed(paths) => format!("{} has just changed. Look once more", named(paths)),
        CopyError::Busy => "It is still at work".into(),
        CopyError::Space => "There is no room for this on the disk".into(),
        CopyError::Unsafe(path) => format!(
            "{} leads out of the folder, so it stays where it is",
            named(std::slice::from_ref(path))
        ),
        _ => format!("This could not be put into {folder}"),
    }
    .into()
}

impl Shell {
    /// Whether what came of a run waits to be brought into its folder. Only
    /// for one that lies here.
    pub(in crate::shell) fn waits_apart(
        &self,
        run: p::ResourceId,
        cx: &gpui::App,
    ) -> Option<CardId> {
        let mut works = self.session_layer.read(cx).works.iter();
        let card = |work: &&Work| {
            let live = self.working.live.get(&work.card);
            live.is_some_and(|l| l.key.run == run)
        };
        let work = works.find(card)?;
        let waits = matches!(work.copy, Copy::Apart | Copy::Held(_));
        (waits && super::near::way(work).is_some()).then_some(work.card)
    }

    fn keeps_copy(&self, card: CardId, copy: Copy, cx: &mut Context<Self>) {
        self.session_layer
            .update(cx, |l, cx| l.change(card, |w| w.copy = copy, cx));
    }

    /// Looks where the changes of one with its own copy stand now.
    pub(super) fn look_apart(&mut self, card: CardId, cx: &mut Context<Self>) {
        let (Some(outside), Some(live)) =
            (self.connected.outside.clone(), self.working.live.get(&card))
        else {
            return;
        };
        if live.place != Works::OwnCopy {
            return;
        }
        let key = live.key;
        cx.spawn(async move |this, cx| {
            let found = outside.preview_joining(key).await;
            let _ = this.update(cx, |s, cx| {
                let Ok(found) = found else { return };
                let copy = match found.apart.files.is_empty() && found.joined {
                    true => Copy::In,
                    false => Copy::Apart,
                };
                s.keeps_copy(card, copy, cx);
            });
        })
        .detach();
    }

    /// Puts what it changed into the folder, just as it was looked at.
    pub(in crate::shell) fn bring_in(&mut self, card: CardId, cx: &mut Context<Self>) {
        let (Some(outside), Some(live)) =
            (self.connected.outside.clone(), self.working.live.get(&card))
        else {
            return;
        };
        let key = live.key;
        self.keeps_copy(card, Copy::Joining, cx);
        cx.spawn(async move |this, cx| {
            let joined = async {
                let Preview {
                    conflicts, seen, ..
                } = outside.preview_joining(key).await?;
                if !conflicts.is_empty() {
                    return Err(CopyError::Conflicts(conflicts));
                }
                outside.join(key, seen).await
            }
            .await;
            let _ = this.update(cx, |s, cx| {
                let folder = s.session_layer.read(cx).work(card);
                let folder = folder.map(|w| w.folder.clone()).unwrap_or_default();
                let copy = match &joined {
                    Ok(_) => Copy::In,
                    Err(why) => Copy::Held(held(why, &folder)),
                };
                s.keeps_copy(card, copy, cx);
            });
        })
        .detach();
    }

    /// The folder is as it was before.
    pub(super) fn take_out(&mut self, card: CardId, cx: &mut Context<Self>) {
        let (Some(outside), Some(live)) =
            (self.connected.outside.clone(), self.working.live.get(&card))
        else {
            return;
        };
        let key = live.key;
        cx.spawn(async move |this, cx| {
            let out = outside.take_back_join(key).await;
            let _ = this.update(cx, |s, cx| match out {
                Ok(()) => s.keeps_copy(card, Copy::Apart, cx),
                Err(CopyError::Changed(_)) => {
                    s.notice("The files were changed since. They stay as they are.", cx)
                }
                Err(_) => s.notice("This could not be taken back just now.", cx),
            });
        })
        .detach();
    }

    /// Follows the making of a copy, for as long as this workspace is open.
    pub(super) fn follow_copies(&mut self, cx: &mut Context<Self>) {
        let Some(outside) = self.connected.outside.clone() else {
            return;
        };
        if self.working.copies.is_some() {
            return;
        }
        let mut events = outside.copy_events();
        self.working.copies = Some(cx.spawn(async move |this, cx| {
            use tokio::sync::broadcast::error::RecvError;
            loop {
                let (key, state) = match events.recv().await {
                    Ok(event) => event,
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => return,
                };
                let told = this.update(cx, |s, cx| match state {
                    CopyState::Making { .. } => s.keeps_copy(key.card, Copy::Making, cx),
                    CopyState::Apart(apart) if apart.files.is_empty() => s.look_apart(key.card, cx),
                    CopyState::Apart(_) => s.keeps_copy(key.card, Copy::Apart, cx),
                    _ => {}
                });
                if told.is_err() {
                    return;
                }
            }
        }));
    }
}
