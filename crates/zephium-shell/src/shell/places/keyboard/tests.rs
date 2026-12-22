//! What the system reports on these keyboards is written down in the comments
//! of its own key reader; the pairs are the ones it knows each layout by.
#![cfg(target_os = "macos")]

use super::*;

fn layout(pairs: &'static [(char, char)]) -> Rc<Layout> {
    Rc::new(move |mut k| {
        let mut signs = k.key.chars();
        if let (Some(sign), None) = (signs.next(), signs.next())
            && let Some((_, here)) = pairs.iter().find(|(there, _)| *there == sign)
        {
            k.key = here.to_string();
        }
        KeybindingKeystroke::from_keystroke(k)
    })
}

const AMERICAN: &[(char, char)] = &[];
// Cyrillic keyboards write Latin letters and American signs under Command.
const UKRAINIAN: &[(char, char)] = &[];
const GERMAN: &[(char, char)] = &[
    ('&', '/'),
    ('/', 'ß'),
    ('=', '*'),
    ('*', '('),
    (';', 'ü'),
    (':', 'Ü'),
    ('[', 'ö'),
    ('{', 'Ö'),
    (']', 'ä'),
    ('}', 'Ä'),
];
const NORWEGIAN: &[(char, char)] = &[
    ('&', '/'),
    ('/', '´'),
    ('[', 'ø'),
    ('{', 'Ø'),
    (']', 'æ'),
    ('}', 'Æ'),
];
const CZECH: &[(char, char)] = &[
    ('&', '7'),
    ('7', 'ý'),
    ('[', 'ú'),
    ('{', 'Ú'),
    (']', ')'),
    (')', '0'),
    ('}', '('),
    ('(', '9'),
];

/// The stroke the system reports, and what a person reads.
#[track_caller]
fn check(pairs: &'static [(char, char)], stored: &str, stroke: &str, read: &str) {
    use_layout(layout(pairs));
    assert_eq!(written(stored).as_deref(), Some(stroke));
    let k = Keystroke::parse(Box::leak(stroke.to_owned().into_boxed_str())).unwrap();
    // Pressed once to choose it, the same keys are stored.
    let hears = |keys: &str| {
        Keystroke::parse(Box::leak(keys.to_owned().into_boxed_str())).is_ok_and(|heard| heard == k)
    };
    assert_eq!(pressed(&k, hears).as_deref(), Some(stored));
    assert_eq!(shown(stored), read);
}

#[test]
fn a_digit_with_shift_is_the_sign_of_the_keyboard_in_use() {
    check(AMERICAN, "Cmd+Shift+7", "cmd-&", "⇧⌘7");
    check(GERMAN, "Cmd+Shift+7", "cmd-/", "⇧⌘7");
    check(NORWEGIAN, "Cmd+Shift+7", "cmd-/", "⇧⌘7");
    check(CZECH, "Cmd+Shift+7", "cmd-7", "⇧⌘7");
    check(UKRAINIAN, "Cmd+Shift+7", "cmd-&", "⇧⌘7");
}

#[test]
fn a_digit_alone_is_found_where_it_needs_shift() {
    check(AMERICAN, "Cmd+7", "cmd-7", "⌘7");
    check(GERMAN, "Cmd+7", "cmd-7", "⌘7");
    check(CZECH, "Cmd+7", "cmd-ý", "⌘7");
}

#[test]
fn brackets_move_to_the_letters_beside_them() {
    check(AMERICAN, "Cmd+Shift+]", "cmd-}", "⇧⌘]");
    check(GERMAN, "Cmd+Shift+[", "cmd-Ö", "⇧⌘Ö");
    check(GERMAN, "Cmd+Shift+]", "cmd-Ä", "⇧⌘Ä");
    check(GERMAN, "Cmd+[", "cmd-ö", "⌘Ö");
    check(NORWEGIAN, "Cmd+Shift+]", "cmd-Æ", "⇧⌘Æ");
    check(CZECH, "Cmd+]", "cmd-)", "⌘)");
    check(CZECH, "Cmd+Shift+]", "cmd-(", "⌘(");
}

#[test]
fn letters_and_named_keys_stay() {
    for pairs in [AMERICAN, GERMAN, NORWEGIAN, CZECH, UKRAINIAN] {
        check(pairs, "Cmd+Shift+S", "shift-cmd-s", "⇧⌘S");
        check(pairs, "Ctrl+Enter", "ctrl-enter", "⌃↩");
        check(pairs, "Ctrl+Shift+Tab", "ctrl-shift-tab", "⌃⇧⇥");
    }
}

#[test]
fn a_letter_no_shortcut_can_name_is_refused() {
    use_layout(layout(UKRAINIAN));
    let k = Keystroke::parse("ctrl-ф").unwrap();
    assert_eq!(pressed(&k, |keys| keys == "ctrl-ф"), None);
}
