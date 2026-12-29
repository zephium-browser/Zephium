//! Keys as the keyboard in use writes them. A command keeps its key by the
//! place it has on an American keyboard, and the layout says what that place
//! is called here: Shift and 7 is `&` there, `/` in Norway and `7` in Prague.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{App, KeybindingKeystroke, Keystroke, SharedString};
use zephium_core::accelerator::{Accelerator, Platform};

const MAC: bool = cfg!(target_os = "macos");

/// The sign an American key writes together with Shift. The layouts are
/// described from there.
const SHIFTED: [(&str, &str); 21] = [
    ("1", "!"),
    ("2", "@"),
    ("3", "#"),
    ("4", "$"),
    ("5", "%"),
    ("6", "^"),
    ("7", "&"),
    ("8", "*"),
    ("9", "("),
    ("0", ")"),
    ("-", "_"),
    ("=", "+"),
    ("[", "{"),
    ("]", "}"),
    (";", ":"),
    ("'", "\""),
    ("/", "?"),
    ("\\", "|"),
    ("`", "~"),
    (",", "<"),
    (".", ">"),
];

/// What a stroke on an American keyboard is on another.
type Layout = dyn Fn(Keystroke) -> KeybindingKeystroke;

thread_local! {
    /// What was asked of the system about its keys, by their name.
    static SIGNS: RefCell<HashMap<String, Option<String>>> = RefCell::default();
    /// The layout the windows bind and write their keys with.
    static NOW: RefCell<Option<Rc<Layout>>> = const { RefCell::new(None) };
}

/// Takes the keyboard in use from the system.
pub(super) fn take(cx: &App) {
    SIGNS.with(|signs| signs.borrow_mut().clear());
    let mapper = cx.keyboard_mapper().clone();
    use_layout(Rc::new(move |k| mapper.map_key_equivalent(k, true)));
}

fn use_layout(layout: Rc<Layout>) {
    NOW.with(|now| *now.borrow_mut() = Some(layout));
}

/// An accelerator and the name of its key on an American keyboard.
fn read(accelerator: &str) -> Option<(Accelerator, String)> {
    let a = Accelerator::parse(accelerator, Platform::CURRENT)?;
    let text = a.format(Platform::CURRENT);
    // The key itself may be a plus sign.
    let key = match text.rsplit_once('+') {
        Some((_, key)) if !key.is_empty() => key.to_owned(),
        Some(_) => "+".to_owned(),
        None => text,
    };
    Some((a, key))
}

fn sign(plain: &str) -> Option<&'static str> {
    SHIFTED
        .iter()
        .find(|(key, _)| *key == plain)
        .map(|(_, sign)| *sign)
}

/// What the system reports when the key of this name is pressed here.
pub(in crate::shell) fn here(key: &str, shift: bool) -> KeybindingKeystroke {
    let mut stroke = Keystroke {
        key: key.to_lowercase(),
        ..Default::default()
    };
    // macOS reports the sign alone, Windows is asked for the key and Shift.
    match sign(key).filter(|_| MAC && shift) {
        Some(sign) => stroke.key = sign.into(),
        None => stroke.modifiers.shift = shift,
    }
    match NOW.with(|now| now.borrow().clone()) {
        Some(layout) => layout(stroke),
        None => KeybindingKeystroke::from_keystroke(stroke),
    }
}

/// An accelerator as the window's keymap writes it, on the keyboard in use.
pub(super) fn written(accelerator: &str) -> Option<String> {
    let (a, key) = read(accelerator)?;
    let here = here(&key, a.shift);
    let mut out = String::new();
    for (held, name) in [
        (a.ctrl, "ctrl-"),
        (a.alt, "alt-"),
        (here.inner().modifiers.shift, "shift-"),
        (a.meta, "cmd-"),
    ] {
        if held {
            out.push_str(name);
        }
    }
    out.push_str(&here.inner().key);
    Some(out)
}

/// What was pressed, as the keymap stores it. `hears` says whether the keymap
/// would hear this stroke again under a name.
pub(super) fn pressed(k: &Keystroke, hears: impl Fn(&str) -> bool) -> Option<String> {
    let m = k.modifiers;
    let named = |key: &str, shift: bool| {
        let mut text = String::new();
        for (held, name) in [
            (m.platform, "Cmd+"),
            (m.control, "Ctrl+"),
            (m.alt, "Alt+"),
            (shift, "Shift+"),
        ] {
            if held {
                text.push_str(name);
            }
        }
        text.push_str(key);
        let text = Accelerator::parse(&text, Platform::CURRENT)?.format(Platform::CURRENT);
        hears(&written(&text)?).then_some(text)
    };
    // A sign is found by the place that writes it here.
    let places = SHIFTED.iter().map(|(plain, _)| *plain);
    named(&k.key, m.shift)
        .or_else(|| places.clone().find_map(|key| named(key, m.shift)))
        .or_else(|| places.clone().find_map(|key| named(key, true)))
}

/// A key and Shift as they stand on the keyboard in use. Shift is left out
/// where the sign itself has to be named.
fn label(key: &str, shift: bool) -> (String, bool) {
    let digit = key.len() == 1 && key.as_bytes()[0].is_ascii_digit();
    if digit || sign(key).is_none() {
        return (key.to_owned(), shift);
    }
    let big = |name: &str| name.to_uppercase();
    if !MAC {
        return (big(here(key, shift).key()), shift);
    }
    let plain = here(key, false).inner().key.clone();
    let typed = here(key, shift).inner().key.clone();
    if !shift || typed.chars().all(char::is_alphabetic) {
        (big(&typed), shift)
    } else if plain == key {
        (plain, true)
    } else {
        (typed, false)
    }
}

/// An accelerator as a person reads it.
pub(crate) fn shown(accelerator: &str) -> SharedString {
    let Some((a, key)) = read(accelerator) else {
        return accelerator.to_owned().into();
    };
    let (key, shift) = label(&key, a.shift);
    spelled(&a, &key, shift)
}

/// The same for a key that is heard over every app. It is a place on the
/// keyboard, and called by what is written there.
pub(crate) fn shown_everywhere(accelerator: &str) -> SharedString {
    let Some((a, key)) = read(accelerator) else {
        return accelerator.to_owned().into();
    };
    let sign = written_on(&key).unwrap_or(key);
    spelled(&a, &sign, a.shift)
}

/// These keys as large caps show them, or before there is one the keys that
/// are held.
pub(crate) fn caps(held: &gpui::Modifiers, keys: &str) -> SharedString {
    if !keys.is_empty() {
        return shown_everywhere(keys);
    }
    let held = [held.platform, held.shift, held.alt, held.control];
    // Any key will do, it isn't shown.
    let some = held_with("F1", held).filter(|_| held.contains(&true));
    let Some((a, _)) = some.and_then(|keys| read(&keys)) else {
        return SharedString::default();
    };
    spelled(&a, "", a.shift)
}

/// What is written on this key in the layout in use.
pub(crate) fn written_on(key: &str) -> Option<String> {
    SIGNS.with(|signs| {
        let mut signs = signs.borrow_mut();
        let ask = || zephium_system::keyboard::sign(key);
        signs.entry(key.to_owned()).or_insert_with(ask).clone()
    })
}

/// What was pressed for every app, by the place of its key.
pub(crate) fn pressed_everywhere(k: &Keystroke) -> Option<String> {
    let m = k.modifiers;
    let (key, held) = zephium_system::keyboard::pressed().unwrap_or_else(|| {
        // Without the system's own word for it the sign says where it lies.
        let plain = SHIFTED.iter().find(|(_, sign)| *sign == k.key);
        let key = plain.map_or(k.key.as_str(), |(plain, _)| *plain);
        let shift = m.shift || plain.is_some();
        let key = zephium_system::keyboard::keys().find(|known| known.eq_ignore_ascii_case(key));
        (
            key.unwrap_or_default(),
            [m.platform, shift, m.alt, m.control],
        )
    });
    held_with(key, held)
}

/// These keys as they are kept.
pub(crate) fn held_with(key: &str, held: zephium_system::keyboard::Held) -> Option<String> {
    let mut text = String::new();
    for (held, name) in held.into_iter().zip(["Cmd+", "Shift+", "Alt+", "Ctrl+"]) {
        if held {
            text.push_str(name);
        }
    }
    text.push_str(key);
    Some(Accelerator::parse(&text, Platform::CURRENT)?.format(Platform::CURRENT))
}

fn spelled(a: &Accelerator, key: &str, shift: bool) -> SharedString {
    let mut out = String::new();
    if !MAC {
        for (held, name) in [
            (a.ctrl, "Ctrl "),
            (a.alt, "Alt "),
            (shift, "Shift "),
            (a.meta, "Win "),
        ] {
            if held {
                out.push_str(name);
            }
        }
        out.push_str(key);
        return out.into();
    }
    for (held, sign) in [(a.ctrl, '⌃'), (a.alt, '⌥'), (shift, '⇧'), (a.meta, '⌘')] {
        if held {
            out.push(sign);
        }
    }
    out.push_str(match key {
        "Tab" => "⇥",
        "Enter" => "↩",
        "Escape" => "⎋",
        "Backspace" => "⌫",
        "Delete" => "⌦",
        "Up" => "↑",
        "Down" => "↓",
        "Left" => "←",
        "Right" => "→",
        other => other,
    });
    out.into()
}

#[cfg(test)]
mod tests;
