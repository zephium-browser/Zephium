//! The keys that are heard over every app, owned by the UI thread: what each
//! of them opens, and how it stands with the system. What is seen in the
//! launcher and in Settings is this one table.
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::{App, AppContext as _, Global, SharedString, Task};
use zephium_core::accelerator::{Accelerator, AcceleratorError, Platform};
use zephium_core::commands;
use zephium_host::keymap::KeymapEntry;
use zephium_host::own_keys::OwnKey;
use zephium_system::keyboard::Held as Together;

use crate::shell::places::keyboard::{held_with, shown, shown_everywhere, written_on};
use crate::shell::places::keys::name_of;

/// What is known of a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// Nothing in this run listens for keys.
    Deaf,
    /// It has none.
    Without,
    /// It was given in this run and nobody pressed it yet.
    Waiting,
    /// That one was pressed since, and came here.
    Proven,
    Taken,
    /// Another program keeps it for itself.
    Refused,
    /// What it opened isn't there any more.
    Gone,
}

/// A key that is ours until this is dropped, and the number its presses have.
struct Taken {
    id: u32,
    _key: Box<dyn Any>,
}
/// Takes a key from the system, if it can be had.
type Take = Box<dyn Fn(&Accelerator) -> Option<Taken>>;
/// Whether these are held right now, and a window of ours has the keyboard.
type Holds = Rc<dyn Fn(Together) -> bool>;

struct Held {
    own: OwnKey,
    taken: Option<Taken>,
    stands: Stands,
}

/// Whether what a key opens is still there, as far as that can be known.
type There = Rc<dyn Fn(&OwnKey, &mut App) -> Task<Option<bool>>>;

struct Keys {
    take: Take,
    holds: Holds,
    there: There,
    /// It was said that another program has one of them.
    warned: bool,
    all: Vec<Held>,
    save: async_channel::Sender<Vec<OwnKey>>,
    /// The last change isn't on the disk.
    unsaved: bool,
    #[cfg(windows)]
    pending: usize,
    #[cfg(windows)]
    disabling_launcher: bool,
    /// Somebody gives a key right now, and hears all of them.
    hears: Weak<Hears>,
    /// Until it was said long enough that one works.
    said: Option<Task<()>>,
}
impl Global for Keys {}

type Told = Rc<dyn Fn(String, &mut App)>;

struct Hears {
    told: Told,
    /// Keys that are only taken while they could be the one that is given.
    lent: RefCell<Vec<(String, Taken)>>,
    /// Gives them back, also when nobody says that the others were let go.
    back: Cell<Option<Task<()>>>,
    #[cfg(windows)]
    _ear: Option<zephium_system::Ear>,
}

/// The number of a key where the system takes any.
#[cfg(any(target_os = "macos", test))]
fn number(keys: &Accelerator) -> u32 {
    let held = [keys.meta, keys.ctrl, keys.alt, keys.shift];
    let held = held
        .into_iter()
        .fold(1, |all, held| all << 1 | u32::from(held));
    held << 16 | keys.key.virtual_key()
}

fn read(keys: &str) -> Option<Accelerator> {
    Accelerator::parse(keys, Platform::CURRENT)
}

/// How the system gives them away. It isn't asked before the first one.
fn of_the_system() -> Take {
    let manager = std::cell::OnceCell::new();
    Box::new(move |keys| {
        // It also hears the presses of those it didn't take itself.
        let manager: &Option<Rc<GlobalHotKeyManager>> =
            manager.get_or_init(|| GlobalHotKeyManager::new().ok().map(Rc::new));
        let manager = manager.clone()?;
        #[cfg(target_os = "macos")]
        {
            let held = [keys.meta, keys.shift, keys.alt, keys.ctrl];
            let id = number(keys);
            let taken = zephium_system::OwnKey::take(&keys.key.token(), held, id)?;
            Some(Taken {
                id,
                _key: Box::new((taken, manager)),
            })
        }
        #[cfg(windows)]
        {
            // One that lies with the manager, and is given back there.
            struct Registered(global_hotkey::hotkey::HotKey, Rc<GlobalHotKeyManager>);
            impl Drop for Registered {
                fn drop(&mut self) {
                    let _ = self.1.unregister(self.0);
                }
            }
            let key = zephium_system::named_here(&keys.key.token())?;
            let held = [keys.meta, keys.shift, keys.alt, keys.ctrl];
            let key: global_hotkey::hotkey::HotKey = held_with(key, held)?.parse().ok()?;
            manager.register(key).ok()?;
            Some(Taken {
                id: key.id(),
                _key: Box::new(Registered(key, manager)),
            })
        }
    })
}

/// Takes every key of the table. `open` hears what was asked for with one,
/// and `save` keeps the table, away from here.
pub fn install(
    cx: &mut App,
    kept: Vec<OwnKey>,
    save: impl Fn(&[OwnKey]) -> bool + Send + Sync + 'static,
    there: impl Fn(&OwnKey, &mut App) -> Task<Option<bool>> + 'static,
    open: impl Fn(&OwnKey, &mut App) + 'static,
) {
    let holds: Holds = Rc::new(|held| zephium_system::keyboard::holding() == Some(held));
    let pressed = listen(of_the_system(), holds, kept, save, Rc::new(there), cx, open);
    #[cfg(all(windows, debug_assertions, feature = "check-app"))]
    if std::env::var("ZEPHIUM_CHECK_PART").as_deref() == Ok("ready-probe")
        && std::env::args_os()
            .nth(1)
            .is_some_and(|a| a == "--temporary")
        && stands(zephium_host::own_keys::LAUNCHER, cx) == Stands::Taken
    {
        println!("PASS launcher registered");
    }
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            let _ = pressed.try_send(event.id);
        }
    }));
    // On a PC a key is taken by what the layout calls it.
    #[cfg(windows)]
    cx.on_keyboard_layout_change(|cx| {
        for held in &mut cx.global_mut::<Keys>().all {
            held.taken = None;
        }
        let Keys { take, all, .. } = cx.global_mut::<Keys>();
        for held in all.iter_mut().filter(|held| held.stands != Stands::Gone) {
            held.taken = read(&held.own.keys).and_then(|keys| take(&keys));
            if held.taken.is_none() {
                held.stands = Stands::Refused;
            } else if held.stands == Stands::Refused {
                held.stands = Stands::Taken;
            }
        }
    })
    .detach();
}

/// Exercise a refused launcher key without taking any system shortcut.
#[cfg(all(windows, debug_assertions, feature = "check-app"))]
pub fn check_unregistered(
    cx: &mut App,
    kept: Vec<OwnKey>,
    save: impl Fn(&[OwnKey]) -> bool + Send + Sync + 'static,
) {
    let _ = listen(
        Box::new(|_| None),
        Rc::new(|_| false),
        kept,
        save,
        Rc::new(|_, _| Task::ready(None)),
        cx,
        |_, _| {},
    );
}

/// The same with keys that `take` gives. What is pressed is sent to it.
fn listen(
    take: Take,
    holds: Holds,
    kept: Vec<OwnKey>,
    save: impl Fn(&[OwnKey]) -> bool + Send + Sync + 'static,
    there: There,
    cx: &mut App,
    open: impl Fn(&OwnKey, &mut App) + 'static,
) -> async_channel::Sender<u32> {
    let hold = |own: OwnKey| {
        let taken = read(&own.keys)
            .filter(|_| !own.gone)
            .and_then(|keys| take(&keys));
        let stands = match &taken {
            _ if own.gone => Stands::Gone,
            Some(_) => Stands::Taken,
            None => Stands::Refused,
        };
        Held { own, taken, stands }
    };
    let all = kept.into_iter().map(hold).collect();
    let (send_all, to_save) = async_channel::unbounded::<Vec<OwnKey>>();
    cx.set_global(Keys {
        take,
        holds,
        there,
        warned: false,
        all,
        save: send_all,
        unsaved: false,
        #[cfg(windows)]
        pending: 0,
        #[cfg(windows)]
        disabling_launcher: false,
        hears: Weak::new(),
        said: None,
    });
    let save = std::sync::Arc::new(save);
    cx.spawn(async move |cx| {
        while let Ok(all) = to_save.recv().await {
            let save = save.clone();
            let kept = cx.background_spawn(async move { save(&all) }).await;
            cx.update(|cx| {
                #[cfg(windows)]
                {
                    cx.global_mut::<Keys>().pending -= 1;
                }
                if std::mem::replace(&mut cx.global_mut::<Keys>().unsaved, !kept) == kept {
                    cx.refresh_windows();
                }
            });
        }
    })
    .detach();
    let (send, events) = async_channel::bounded(1);
    cx.spawn(async move |cx| {
        while let Ok(id) = events.recv().await {
            cx.update(|cx| pressed(id, &open, cx));
        }
    })
    .detach();
    send
}

fn pressed(id: u32, open: &impl Fn(&OwnKey, &mut App), cx: &mut App) {
    let keys = cx.global_mut::<Keys>();
    let is = |taken: &Option<Taken>| taken.as_ref().is_some_and(|taken| taken.id == id);
    let held = keys.all.iter_mut().find(|held| is(&held.taken));
    if let Some(hears) = keys.hears.upgrade() {
        // It is for whoever is giving one, also when it opens something.
        let lent = |hears: &Hears| {
            let lent = hears.lent.borrow();
            let lent = lent.iter().find(|(_, taken)| taken.id == id);
            lent.map(|(keys, _)| keys.clone())
        };
        let pressed = held.map(|held| held.own.keys.clone());
        if let Some(pressed) = pressed.or_else(|| lent(&hears)) {
            (hears.told)(pressed, cx);
        }
        return;
    }
    let Some(held) = held else { return };
    let own = held.own.clone();
    if held.stands == Stands::Waiting {
        held.stands = Stands::Proven;
        cx.refresh_windows();
    }
    open(&own, cx);
}

fn keys(cx: &App) -> Option<&Keys> {
    cx.try_global::<Keys>()
}

/// Removing the assignment disables the launcher. A registration conflict
/// leaves it enabled, so the notification icon must still offer it.
#[cfg(windows)]
pub fn enabled(cx: &App) -> bool {
    held(zephium_host::own_keys::LAUNCHER, cx).is_some()
}

#[cfg(windows)]
pub fn when_disabled(cx: &mut App, mut quit: impl FnMut(&mut App) + 'static) {
    cx.observe_global::<Keys>(move |cx| {
        let keys = cx.global::<Keys>();
        if keys.disabling_launcher && keys.pending == 0 && !keys.unsaved {
            cx.global_mut::<Keys>().disabling_launcher = false;
            quit(cx);
        }
    })
    .detach();
}

#[cfg(windows)]
pub fn saving(cx: &App) -> bool {
    keys(cx).is_some_and(|k| k.disabling_launcher && (k.pending != 0 || k.unsaved))
}

/// Everything that has a key, in the order it was given.
pub(crate) fn all(cx: &App) -> Vec<(OwnKey, Stands)> {
    let all = keys(cx).into_iter().flat_map(|keys| &keys.all);
    all.map(|held| (held.own.clone(), held.stands)).collect()
}

/// Whether what is seen isn't kept yet and won't be there the next time.
pub(crate) fn unsaved(cx: &App) -> bool {
    keys(cx).is_some_and(|keys| keys.unsaved)
}

fn held<'a>(of: &str, cx: &'a App) -> Option<&'a Held> {
    keys(cx)?.all.iter().find(|held| held.own.of == of)
}

pub(crate) fn stands(of: &str, cx: &App) -> Stands {
    if keys(cx).is_none() {
        return Stands::Deaf;
    }
    held(of, cx).map_or(Stands::Without, |held| held.stands)
}

/// The key that opens this, as a person reads it.
pub(crate) fn key_of(of: &str, cx: &App) -> Option<SharedString> {
    let held = held(of, cx)?;
    (held.taken.is_some()).then(|| shown_everywhere(&held.own.keys))
}

/// What is opened with the keys that a person reads like this.
pub(crate) fn shown_with(said: &str, cx: &App) -> Option<OwnKey> {
    let mut all = keys(cx)?.all.iter();
    let is = |held: &&Held| held.taken.is_some() && shown_everywhere(&held.own.keys) == said;
    all.find(is).map(|held| held.own.clone())
}

/// What these keys open already.
fn opens(keys: &str, cx: &App) -> Option<OwnKey> {
    let all = self::keys(cx)?.all.iter();
    let mut there = all.filter(|held| held.stands != Stands::Gone);
    there
        .find(|held| held.own.keys == keys)
        .map(|held| held.own.clone())
}

/// Why these can't be heard everywhere, if they can't.
pub(crate) fn never(keys: &str) -> Option<&'static str> {
    const WRITES: &str = "This shortcut writes or moves in text. Choose another.";
    let Some(keys) = read(keys) else {
        return Some("This shortcut can’t be used. Choose another.");
    };
    let held = [keys.meta, keys.shift, keys.alt, keys.ctrl];
    let key = keys.key.token();
    // Copying is where the layout writes its letter.
    let said = written_on(&key).and_then(|sign| read(&held_with(&sign, held)?));
    match said.unwrap_or(keys).everywhere(Platform::CURRENT) {
        Ok(()) => {}
        Err(AcceleratorError::Reserved) => {
            return Some("Every app needs this shortcut. Choose another.")
        }
        Err(_) if cfg!(target_os = "macos") => {
            return Some("This would write a letter. Hold ⌘, ⌥ or ⌃ with it.")
        }
        Err(_) => return Some("This would write a letter. Hold Ctrl or Alt with it."),
    }
    #[cfg(windows)]
    if keys.ctrl && keys.alt && !keys.shift && zephium_system::writes(&key) {
        return Some(WRITES);
    }
    let _ = WRITES;
    zephium_system::keyboard::is_kept(&key, held).then_some(
        "macOS uses this shortcut itself. Turn it off in System Settings, or choose another.",
    )
}

/// Somebody sees now that a key works. In a moment nothing says so any more.
pub(crate) fn seen_to_work(cx: &mut App) {
    const LONG: Duration = Duration::from_secs(3);
    let works = |keys: &Keys| keys.all.iter().any(|held| held.stands == Stands::Proven);
    if !keys(cx).is_some_and(|keys| keys.said.is_none() && works(keys)) {
        return;
    }
    let said = cx.spawn(async move |cx| {
        cx.background_executor().timer(LONG).await;
        cx.update(|cx| {
            let keys = cx.global_mut::<Keys>();
            keys.said = None;
            for held in &mut keys.all {
                if held.stands == Stands::Proven {
                    held.stands = Stands::Taken;
                }
            }
            cx.refresh_windows();
        });
    });
    cx.global_mut::<Keys>().said = Some(said);
}

/// Changes the table, and has it kept.
fn change<R>(cx: &mut App, does: impl FnOnce(&Take, &mut Vec<Held>) -> Option<R>) -> Option<R> {
    cx.try_global::<Keys>()?;
    #[cfg(windows)]
    let was_enabled = enabled(cx);
    let Keys {
        take, all, save, ..
    } = cx.global_mut::<Keys>();
    let done = does(take, all)?;
    let sent = save.try_send(all.iter().map(|held| held.own.clone()).collect());
    #[cfg(windows)]
    {
        let disabled = !enabled(cx);
        let keys = cx.global_mut::<Keys>();
        keys.disabling_launcher = disabled && (was_enabled || keys.disabling_launcher);
        if sent.is_ok() {
            keys.pending += 1;
        } else {
            keys.unsaved = true;
        }
    }
    #[cfg(not(windows))]
    let _ = sent;
    cx.refresh_windows();
    Some(done)
}

/// What has these keys already.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Has {
    /// Something that is opened from every app, by its name.
    Own(String),
    /// A command of Zephium's windows, and its name.
    Window(&'static str, &'static str),
}

/// Why something didn't get its key.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum No {
    Never(&'static str),
    Has(Has),
    Refused,
}

/// A window's command that is shown with the same keys.
fn in_windows(keys: &str, keymap: &[KeymapEntry]) -> Option<Has> {
    let said = shown_everywhere(keys);
    keymap.iter().find_map(|entry| {
        (shown(entry.accelerator.as_deref()?) == said).then_some(())?;
        let name = name_of(&entry.id)?;
        Some(Has::Window(commands::get(&entry.id)?.id, name))
    })
}

/// Whether nothing else here has these keys, or that they are its own already.
fn free(own: &OwnKey, keymap: &[KeymapEntry], cx: &App) -> Result<bool, No> {
    if let Some(why) = never(&own.keys) {
        return Err(No::Never(why));
    }
    match opens(&own.keys, cx) {
        Some(had) if had.of != own.of => return Err(No::Has(Has::Own(had.name))),
        Some(_) => return Ok(true),
        None => {}
    }
    match in_windows(&own.keys, keymap) {
        Some(has) => Err(No::Has(has)),
        None => Ok(false),
    }
}

/// Whether [`try_give`] would give it these keys. They are asked for and let
/// go of again.
pub(crate) fn may_give(own: &OwnKey, keymap: &[KeymapEntry], cx: &App) -> Result<(), No> {
    if free(own, keymap, cx)? {
        return Ok(());
    }
    let taken = keys(cx).zip(read(&own.keys));
    let taken = taken.and_then(|(all, keys)| (all.take)(&keys));
    taken.map(drop).ok_or(No::Refused)
}

/// Gives this the keys, if nothing else has them and they can be had.
/// `keymap` is what the windows of Zephium listen to.
pub(crate) fn try_give(own: OwnKey, keymap: &[KeymapEntry], cx: &mut App) -> Result<(), No> {
    if free(&own, keymap, cx)? || give(own, cx) {
        Ok(())
    } else {
        Err(No::Refused)
    }
}

/// What a person reads when a key can't be had.
pub(crate) const REFUSED: &str = "Another program keeps this shortcut to itself. Choose another.";

/// Gives this a key, and takes it from whatever had it. Nothing is changed
/// when the system refuses it.
pub(crate) fn give(own: OwnKey, cx: &mut App) -> bool {
    if let Some(hears) = keys(cx).and_then(|keys| keys.hears.upgrade()) {
        hears.give_back();
    }
    let given = change(cx, |take, all| {
        let keys = read(&own.keys)?;
        let has = |held: &Held| held.stands != Stands::Gone && held.own.keys == own.keys;
        let had = all.iter().position(has);
        let taken = match had.and_then(|at| all[at].taken.take()) {
            Some(taken) => taken,
            None => take(&keys)?,
        };
        let at = all.iter().position(|held| held.own.of == own.of);
        let new = Held {
            own,
            taken: Some(taken),
            stands: Stands::Waiting,
        };
        let there = at.or(had);
        match there {
            Some(at) => all[at] = new,
            None => all.push(new),
        }
        if let Some(had) = had.filter(|had| Some(*had) != there) {
            all.remove(had);
        }
        Some(())
    });
    given.is_some()
}

/// It has no key any more.
pub(crate) fn take_away(of: &str, cx: &mut App) {
    change(cx, |_, all| {
        let at = all.iter().position(|held| held.own.of == of)?;
        all.remove(at);
        Some(())
    });
}

/// Tries a key again that another program kept.
pub(crate) fn again(of: &str, cx: &mut App) {
    change(cx, |take, all| {
        let held = all.iter_mut().find(|held| held.own.of == of)?;
        held.taken = Some(take(&read(&held.own.keys)?)?);
        held.stands = Stands::Waiting;
        Some(())
    });
}

/// Asks of everything that has a key whether it is still there.
pub(crate) fn look_after(cx: &mut App) {
    let Some(keys) = keys(cx) else { return };
    let there = keys.there.clone();
    for (own, _) in all(cx) {
        let asked = there(&own, cx);
        cx.spawn(async move |cx| {
            if let Some(there) = asked.await {
                cx.update(|cx| found(&own.of, there, cx));
            }
        })
        .detach();
    }
}

/// This is there, or it isn't any more. Its key is free then, and it has it
/// again when it comes back and nothing else got it.
pub fn found(of: &str, there: bool, cx: &mut App) {
    change(cx, |take, all| {
        let at = all.iter().position(|held| held.own.of == of)?;
        if there != all[at].own.gone {
            return None;
        }
        let keys = all[at].own.keys.clone();
        let given = |held: &Held| held.stands != Stands::Gone && held.own.keys == keys;
        if there && all.iter().any(given) {
            return None;
        }
        let held = &mut all[at];
        held.own.gone = !there;
        held.taken = read(&keys).filter(|_| there).and_then(|keys| take(&keys));
        held.stands = match &held.taken {
            _ if !there => Stands::Gone,
            Some(_) => Stands::Taken,
            None => Stands::Refused,
        };
        Some(())
    });
}

/// This profile was removed, and with it all that was opened there.
pub(crate) fn left(profile: zephium_core::ids::ProfileId, cx: &mut App) {
    change(cx, |_, all| {
        let many = all.len();
        all.retain(|held| held.own.whose != Some(profile));
        (all.len() < many).then_some(())
    });
}

/// The name of something whose key another program has. It is said once.
pub(crate) fn warns(cx: &mut App) -> Option<String> {
    let keys = self::keys(cx)?;
    let refused = |held: &&Held| held.stands == Stands::Refused;
    let name = keys.all.iter().find(refused)?.own.name.clone();
    let warned = &mut cx.global_mut::<Keys>().warned;
    (!std::mem::replace(warned, true)).then_some(name)
}

/// While this lives every key goes to whoever asked, and opens nothing.
pub(crate) struct Hearing(Rc<Hears>);

/// `told` hears the keys that something has already: ours, and as far as the
/// system lets them be heard those of other programs. All others come to the
/// window in front as they always do.
pub(crate) fn hear(told: impl Fn(String, &mut App) + 'static, cx: &mut App) -> Option<Hearing> {
    keys(cx)?;
    let told: Told = Rc::new(told);
    #[cfg(windows)]
    let ear = {
        let (send, heard) = async_channel::bounded(4);
        let ear = zephium_system::Ear::open(move |key, held| {
            let _ = send.try_send(held_with(key, held));
        });
        let told = told.clone();
        cx.spawn(async move |cx| {
            while let Ok(keys) = heard.recv().await {
                if let Some(keys) = keys {
                    cx.update(|cx| told(keys, cx));
                }
            }
        })
        .detach();
        ear
    };
    let hears = Rc::new(Hears {
        told,
        lent: RefCell::default(),
        back: Cell::default(),
        #[cfg(windows)]
        _ear: ear,
    });
    cx.global_mut::<Keys>().hears = Rc::downgrade(&hears);
    Some(Hearing(hears))
}

impl Hears {
    /// Every other program has its keys again.
    fn give_back(&self) {
        self.back.take();
        self.lent.borrow_mut().clear();
    }
}

impl Hearing {
    /// These are held now. On a Mac another program that has the key would
    /// get the press, so for this moment all that could follow are ours.
    pub fn hold(&self, held: Together, cx: &App) {
        /// A display that sleeps or a locked screen may keep it from us that
        /// the keys were let go. So it is looked after, and only meanwhile.
        const LOOKS: Duration = Duration::from_millis(250);
        /// Nobody needs longer for the last key.
        const MOST: usize = 40;
        if !cfg!(target_os = "macos") {
            return;
        }
        self.0.give_back();
        let [command, _, option, control] = held;
        if !(command || option || control) {
            return;
        }
        let Some(own) = keys(cx) else { return };
        let (hears, holds) = (Rc::downgrade(&self.0), own.holds.clone());
        self.0.back.set(Some(cx.spawn(async move |cx| {
            for _ in 0..MOST {
                cx.background_executor().timer(LOOKS).await;
                if !holds(held) {
                    break;
                }
            }
            if let Some(hears) = hears.upgrade() {
                hears.lent.borrow_mut().clear();
            }
        })));
        let mut lent = self.0.lent.borrow_mut();
        for key in zephium_system::keyboard::keys() {
            let Some(text) = held_with(key, held) else {
                continue;
            };
            let Some(keys) = read(&text).filter(|k| k.everywhere(Platform::CURRENT).is_ok()) else {
                continue;
            };
            if let Some(taken) = (own.take)(&keys) {
                lent.push((text, taken));
            }
        }
    }
}

/// Lets a test press keys. Nothing is asked of the system for it.
#[cfg(test)]
pub(crate) fn pretend<Open: Fn(&OwnKey, &mut App) + 'static>(
    cx: &mut App,
    kept: Vec<OwnKey>,
    open: Open,
) -> impl Fn(&str) + use<Open> {
    let take: Take = Box::new(|keys| {
        Some(Taken {
            id: number(keys),
            _key: Box::new(()),
        })
    });
    let pressed = listen(
        take,
        Rc::new(|_| true),
        kept,
        |_| true,
        Rc::new(|_, _| Task::ready(None)),
        cx,
        open,
    );
    move |keys| pressed.try_send(number(&read(keys).unwrap())).unwrap()
}

/// How many keys are ours only for the moment in which one is given.
#[cfg(test)]
pub(crate) fn lent(cx: &App) -> usize {
    let hears = keys(cx).and_then(|keys| keys.hears.upgrade());
    hears.map_or(0, |hears| hears.lent.borrow().len())
}

/// These keys as the table has them.
#[cfg(test)]
pub(crate) fn opens_with(keys: &str) -> String {
    read(keys).unwrap().format(Platform::CURRENT)
}

/// Lets a picture show a key as it would stand.
#[cfg(test)]
pub(crate) fn show(of: &str, stands: Stands, cx: &mut App) {
    let all = &mut cx.global_mut::<Keys>().all;
    if let Some(held) = all.iter_mut().find(|held| held.own.of == of) {
        held.stands = stands;
        held.own.gone = stands == Stands::Gone;
        if matches!(stands, Stands::Gone | Stands::Refused) {
            held.taken = None;
        }
    }
}

#[cfg(test)]
mod tests;
