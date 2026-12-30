//! Whether the launcher shows what is in the documents of the folders a Mac
//! asks for. It asks when the person turns that on, and only then: never at a
//! start, never while something is typed, never again by itself.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AppContext as _, Global, Task};
use zephium_host::folders::{Answers, Folder};

struct Folders {
    home: Option<PathBuf>,
    answers: Answers,
    /// The system is being asked right now.
    asks: Option<Task<()>>,
    save: async_channel::Sender<Answers>,
    /// The last change isn't on the disk.
    unsaved: bool,
}
impl Global for Folders {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stand {
    Off,
    Asks,
    /// On, but not from these.
    On(Vec<Folder>),
    Refused,
}

/// Starts from what was answered before. `save` keeps a change, away from here.
pub fn remember(
    cx: &mut App,
    home: Option<PathBuf>,
    answers: Answers,
    save: impl Fn(&Answers) -> bool + Send + Sync + 'static,
) {
    let (send, changes) = async_channel::unbounded::<Answers>();
    cx.set_global(Folders {
        home,
        answers,
        asks: None,
        save: send,
        unsaved: false,
    });
    let save = Arc::new(save);
    cx.spawn(async move |cx| {
        while let Ok(answers) = changes.recv().await {
            let save = save.clone();
            let kept = cx.background_spawn(async move { save(&answers) }).await;
            cx.update(|cx| {
                if std::mem::replace(&mut cx.global_mut::<Folders>().unsaved, !kept) == kept {
                    cx.refresh_windows();
                }
            });
        }
    })
    .detach();
}

fn folders(cx: &App) -> Option<&Folders> {
    cx.try_global::<Folders>()
}

/// None where nobody can be asked.
pub(crate) fn stand(cx: &App) -> Option<Stand> {
    let folders = folders(cx).filter(|folders| folders.home.is_some())?;
    let Answers { yes, no } = &folders.answers;
    Some(match (yes.is_empty(), no.is_empty()) {
        _ if folders.asks.is_some() => Stand::Asks,
        (false, _) => Stand::On(no.clone()),
        (true, false) => Stand::Refused,
        (true, true) => Stand::Off,
    })
}

/// Whether what is seen won't be there the next time.
pub(crate) fn unsaved(cx: &App) -> bool {
    folders(cx).is_some_and(|folders| folders.unsaved)
}

/// The folders whose documents are shown.
pub(super) fn allowed(cx: &App) -> &[Folder] {
    folders(cx).map_or(&[], |folders| &folders.answers.yes)
}

/// Looks into one folder after the other, which is what makes the system ask.
pub(crate) fn turn_on(cx: &mut App) {
    let Some(folders) = folders(cx).filter(|folders| folders.asks.is_none()) else {
        return;
    };
    let Some(home) = folders.home.clone() else {
        return;
    };
    let asks = cx.spawn(async move |cx| {
        let mut answers = Answers::default();
        for folder in Folder::ALL {
            let at = home.join(folder.name());
            let may = cx.background_spawn(async move { crate::outside::may_look_into(&at) });
            match may.await {
                Some(true) => answers.yes.push(folder),
                Some(false) => answers.no.push(folder),
                None => {}
            }
        }
        cx.update(|cx| change(answers, cx));
    });
    cx.global_mut::<Folders>().asks = Some(asks);
    cx.refresh_windows();
}

pub(crate) fn turn_off(cx: &mut App) {
    if folders(cx).is_some() {
        change(Answers::default(), cx);
    }
}

fn change(answers: Answers, cx: &mut App) {
    let folders = cx.global_mut::<Folders>();
    folders.asks = None;
    folders.answers = answers.clone();
    let _ = folders.save.try_send(answers);
    cx.refresh_windows();
}
