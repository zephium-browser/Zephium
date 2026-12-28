//! What the table of keys must never do. No key is asked of the system.

use std::cell::Cell;
use std::sync::{Arc, Mutex};

use super::*;

const HELD: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Ctrl"
};

fn own(of: &str, keys: &str) -> OwnKey {
    let keys = keys.replace("Mod", HELD);
    OwnKey {
        keys: Accelerator::parse(&keys, Platform::CURRENT)
            .map_or(keys, |keys| keys.format(Platform::CURRENT)),
        of: of.to_owned(),
        name: of.to_owned(),
        url: None,
        whose: None,
        gone: false,
    }
}

type Saved = Arc<Mutex<Vec<OwnKey>>>;
type Opened = Rc<RefCell<Vec<String>>>;

/// Another program keeps Alt with K. Each key that is held counts.
fn table(cx: &mut gpui::TestAppContext) -> (Saved, Opened, Rc<Cell<i32>>, impl Fn(&str) + use<>) {
    struct Counts(Rc<Cell<i32>>);
    impl Drop for Counts {
        fn drop(&mut self) {
            self.0.set(self.0.get() - 1);
        }
    }
    let (saved, opened, many) = (
        Saved::default(),
        Opened::default(),
        Rc::<Cell<i32>>::default(),
    );
    let (save, open, count) = (saved.clone(), opened.clone(), many.clone());
    let take: Take = Box::new(move |keys| {
        if keys.alt && keys.key.token() == "K" {
            return None;
        }
        count.set(count.get() + 1);
        Some(Taken {
            id: number(keys),
            _key: Box::new(Counts(count.clone())),
        })
    });
    let pressed = cx.update(|cx| {
        let save = move |all: &[OwnKey]| {
            *save.lock().unwrap() = all.to_vec();
            true
        };
        let there: There = Rc::new(|_, _| Task::ready(None));
        listen(take, Vec::new(), save, there, cx, move |own, _| {
            open.borrow_mut().push(own.of.clone());
        })
    });
    let press = move |keys: &str| {
        let keys = keys.replace("Mod", HELD);
        let keys = Accelerator::parse(&keys, Platform::CURRENT).unwrap();
        pressed.try_send(number(&keys)).unwrap();
    };
    (saved, opened, many, press)
}

#[gpui::test]
fn a_key_opens_one_thing_and_moves_only_when_asked(cx: &mut gpui::TestAppContext) {
    let (saved, opened, many, press) = table(cx);
    let (one, two) = (own("app:one", "Mod+Alt+S"), own("app:two", "Mod+Alt+S"));
    cx.update(|cx| {
        assert_eq!(try_give(one.clone(), &[], cx), Ok(()));
        let has = No::Has(Has::Own(one.name.clone()));
        assert_eq!(try_give(two.clone(), &[], cx), Err(has));
        assert_eq!(all(cx).len(), 1);
    });
    press("Mod+Alt+S");
    cx.run_until_parked();
    assert_eq!(*opened.borrow(), ["app:one"]);
    cx.update(|cx| {
        assert_eq!(stands("app:one", cx), Stands::Proven);
        assert!(give(two.clone(), cx));
        assert_eq!(stands("app:one", cx), Stands::Without);
        // Another key for the same thing gives the first one back.
        assert_eq!(try_give(own("app:two", "Mod+Alt+D"), &[], cx), Ok(()));
        assert_eq!(all(cx).len(), 1);
    });
    assert_eq!(many.get(), 1);
    press("Mod+Alt+S");
    cx.run_until_parked();
    press("Mod+Alt+D");
    cx.run_until_parked();
    assert_eq!(*opened.borrow(), ["app:one", "app:two"]);
    assert_eq!(*saved.lock().unwrap(), [own("app:two", "Mod+Alt+D")]);
    cx.update(|cx| take_away("app:two", cx));
    cx.run_until_parked();
    assert_eq!(many.get(), 0);
    assert!(saved.lock().unwrap().is_empty());
}

#[gpui::test]
fn what_is_needed_everywhere_is_never_given(cx: &mut gpui::TestAppContext) {
    let (_, _, many, _) = table(cx);
    cx.update(|cx| {
        for keys in ["S", "Shift+S", "Enter", "Tab", "Space", "Escape", "Mod+C"] {
            let no = try_give(own("app:one", keys), &[], cx);
            assert!(matches!(no, Err(No::Never(_))), "{keys} {no:?}");
        }
        // A refusal leaves the key it has.
        assert_eq!(try_give(own("app:one", "Mod+Alt+S"), &[], cx), Ok(()));
        let no = try_give(own("app:one", "Alt+K"), &[], cx);
        assert_eq!(no, Err(No::Refused));
        assert!(!give(own("app:one", "Alt+K"), cx));
        assert_eq!(all(cx)[0].0, own("app:one", "Mod+Alt+S"));
    });
    assert_eq!(many.get(), 1);
}

#[gpui::test]
fn a_key_of_the_windows_is_said_before_it_moves(cx: &mut gpui::TestAppContext) {
    let (..) = table(cx);
    let keymap = [KeymapEntry {
        id: "nav.hardReload".into(),
        title: String::new(),
        group: zephium_host::keymap::KeymapGroup::View,
        accelerator: Some(own("", "Mod+Shift+R").keys),
        default_accelerator: None,
        customizable: true,
        customized: false,
    }];
    cx.update(|cx| {
        let no = try_give(own("do:copied", "Mod+Shift+R"), &keymap, cx);
        assert!(matches!(no, Err(No::Has(Has::Window("nav.hardReload", _)))));
        assert_eq!(try_give(own("do:copied", "Mod+Shift+R"), &[], cx), Ok(()));
        let said = shown(&keymap[0].accelerator.clone().unwrap());
        assert_eq!(shown_with(&said, cx).unwrap().of, "do:copied");
    });
}

#[gpui::test]
fn the_key_of_what_is_gone_is_free(cx: &mut gpui::TestAppContext) {
    let (saved, opened, many, press) = table(cx);
    cx.update(|cx| {
        assert!(give(own("note:one", "Mod+Alt+S"), cx));
        found("note:one", false, cx);
        assert_eq!(stands("note:one", cx), Stands::Gone);
        assert!(key_of("note:one", cx).is_none());
    });
    assert_eq!(many.get(), 0);
    cx.update(|cx| {
        // It comes back, unless its key has something else to open by then.
        found("note:one", true, cx);
        assert_eq!(stands("note:one", cx), Stands::Taken);
        found("note:one", false, cx);
        assert_eq!(try_give(own("app:two", "Mod+Alt+S"), &[], cx), Ok(()));
        found("note:one", true, cx);
        assert_eq!(stands("note:one", cx), Stands::Gone);
    });
    press("Mod+Alt+S");
    cx.run_until_parked();
    assert_eq!(*opened.borrow(), ["app:two"]);
    assert!(saved.lock().unwrap().iter().any(|own| own.gone));
}

#[gpui::test]
fn while_a_key_is_given_none_opens_anything(cx: &mut gpui::TestAppContext) {
    let (_, opened, many, press) = table(cx);
    let heard = Opened::default();
    let told = heard.clone();
    let hearing = cx.update(|cx| {
        assert!(give(own("app:one", "Mod+Alt+S"), cx));
        let told = move |keys, _: &mut App| told.borrow_mut().push(keys);
        let hearing = hear(told, cx).unwrap();
        hearing.hold([cfg!(target_os = "macos"), false, true, false], cx);
        hearing
    });
    press("Mod+Alt+S");
    cx.run_until_parked();
    assert!(opened.borrow().is_empty());
    assert_eq!(*heard.borrow(), [own("", "Mod+Alt+S").keys]);
    if cfg!(target_os = "macos") {
        // Those of other programs come here for this moment only.
        assert!(many.get() > 40);
        press("Mod+Alt+D");
        cx.run_until_parked();
        assert_eq!(heard.borrow().last(), Some(&own("", "Mod+Alt+D").keys));
    }
    drop(hearing);
    assert_eq!(many.get(), 1);
    press("Mod+Alt+S");
    cx.run_until_parked();
    assert_eq!(*opened.borrow(), ["app:one"]);
}
