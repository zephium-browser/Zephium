use zephium_agentic::*;
/// What a held step commits; the person's card names it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Consequence {
    Communication,
    Purchase,
    Destructive,
    Save,
    /// Typing into a document that saves as it is typed.
    Edit,
}

impl Consequence {
    pub(crate) const fn class(self) -> SemanticEffectClass {
        match self {
            Self::Communication => SemanticEffectClass::Communication,
            Self::Purchase => SemanticEffectClass::Purchase,
            Self::Destructive => SemanticEffectClass::Destructive,
            Self::Save | Self::Edit => SemanticEffectClass::ExternalWrite,
        }
    }
}

/// What one proposed step would do, read from the page, never from the model.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SiteEffect {
    Unknown,
    Read,
    Draft,
    Commit(Consequence),
}

/// A cart is the person's to change and empty again: putting something in
/// it saves, it buys nothing. Placing the order or paying is the purchase.
const CART_WORDS: [&str; 12] = [
    "add to cart",
    "add to basket",
    "add to bag",
    "add to trolley",
    "update cart",
    "dodaj do koszyka",
    "do koszyka",
    "in den warenkorb",
    "ajouter au panier",
    "añadir al carrito",
    "aggiungi al carrello",
    "add to wishlist",
];
/// Words on a control or its region, by what they commit. Earlier lists win.
const PURCHASE_WORDS: [&str; 19] = [
    "buy",
    "purchase",
    "pay",
    "order",
    "book",
    "reserve",
    "subscribe",
    "donate",
    "bid",
    "request to book",
    "place order",
    "book now",
    "reserve now",
    "confirm and pay",
    "kup",
    "zapłać",
    "zamów",
    "zarezerwuj",
    "kupuję",
];
const DESTRUCTIVE_WORDS: [&str; 21] = [
    "delete",
    "remove",
    "discard",
    "archive",
    "trash",
    "erase",
    "unsubscribe",
    "leave",
    "deactivate",
    "disconnect",
    "revoke",
    "cancel subscription",
    "cancel order",
    "cancel booking",
    "cancel reservation",
    "cancel plan",
    "delete forever",
    "usuń",
    "anuluj subskrypcję",
    "opuść",
    "wyrzuć",
];
const COMMUNICATION_WORDS: [&str; 22] = [
    "send",
    "post",
    "publish",
    "reply",
    "comment",
    "share",
    "invite",
    "tweet",
    "join",
    "follow",
    "like",
    "react",
    "accept",
    "decline",
    "approve",
    "reject",
    "rsvp",
    "message",
    "wyślij",
    "opublikuj",
    "odpowiedz",
    "udostępnij",
];
const SAVE_WORDS: [&str; 25] = [
    "download",
    "register",
    "signup",
    "create account",
    "agree",
    "accept terms",
    "consent",
    "enroll",
    "sign me up",
    "submit",
    "save",
    "update",
    "confirm",
    "transfer",
    "apply changes",
    "sign up",
    "change password",
    "change email",
    "sign out",
    "log out",
    "logout",
    "signout",
    "zapisz",
    "potwierdź",
    "wyloguj",
];
/// Controls that close or step back and so commit nothing.
const DISMISS_WORDS: [&str; 13] = [
    "close",
    "dismiss",
    "cancel",
    "not now",
    "back",
    "later",
    "skip",
    "no thanks",
    "zamknij",
    "nie teraz",
    "schließen",
    "fermer",
    "cerrar",
];
const CONFIRM_CONTEXT: [&str; 5] = [
    "are you sure",
    "cannot be undone",
    "confirm",
    "permanently",
    "czy na pewno",
];

fn words(text: &str) -> String {
    let words: Vec<_> = text
        .to_lowercase()
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect();
    format!(" {} ", words.join(" "))
}

fn names_any(text: &str, phrases: &[&str]) -> bool {
    let text = words(text);
    phrases
        .iter()
        .any(|phrase| text.contains(&format!(" {} ", words(phrase).trim())))
}

fn label(node: &SemanticNode) -> String {
    let mut label = String::new();
    for part in node.name().into_iter().chain(node.text()) {
        label.push(' ');
        label.push_str(part.as_str());
    }
    label
}

fn ancestors<'a>(
    node: &SemanticNode,
    snapshot: &'a SemanticSnapshot,
) -> impl Iterator<Item = (usize, &'a SemanticNode)> {
    let mut parent = node.parent();
    std::iter::from_fn(move || {
        let index = usize::from(parent?);
        let ancestor = snapshot.nodes().get(index)?;
        parent = ancestor.parent();
        Some((index, ancestor))
    })
}

/// The nodes of the subtree rooted at `index`.
fn subtree(snapshot: &SemanticSnapshot, index: usize) -> &[SemanticNode] {
    let Some(root) = snapshot.nodes().get(index) else {
        return &[];
    };
    let end = snapshot
        .nodes()
        .iter()
        .enumerate()
        .skip(index + 1)
        .find(|(_, next)| next.depth() <= root.depth())
        .map_or(snapshot.nodes().len(), |(end, _)| end);
    &snapshot.nodes()[index..end]
}

fn commit_words(text: &str) -> Option<Consequence> {
    [
        (&CART_WORDS[..], Consequence::Save),
        (&PURCHASE_WORDS[..], Consequence::Purchase),
        (&DESTRUCTIVE_WORDS[..], Consequence::Destructive),
        (&COMMUNICATION_WORDS[..], Consequence::Communication),
        (&SAVE_WORDS[..], Consequence::Save),
    ]
    .into_iter()
    .find(|(words, _)| names_any(text, words))
    .map(|(_, consequence)| consequence)
}

/// A form the browser reports as a search, or a same-origin GET form: its
/// submission is a query, not a commit.
fn queries(node: &SemanticNode) -> bool {
    node.form().is_some_and(|form| {
        form.search() || (form.method() == SemanticFormMethod::Get && form.same_origin())
    })
}

/// Names a site gives its search field when it marks it as no search box
/// (x-kom's "Czego szukasz?").
const SEARCH_NAMES: [&str; 14] = [
    "search",
    "what are you looking for",
    "szukaj",
    "wyszukaj",
    "czego szukasz",
    "suche",
    "suchen",
    "wonach suchst du",
    "rechercher",
    "recherche",
    "buscar",
    "cerca",
    "zoeken",
    "hledat",
];

fn in_search(node: &SemanticNode, snapshot: &SemanticSnapshot) -> bool {
    node.role() == SemanticRole::Searchbox
        || (matches!(node.role(), SemanticRole::Textbox | SemanticRole::Combobox)
            && names_any(&label(node), &SEARCH_NAMES))
        || node.form().is_some_and(|form| form.search())
        || ancestors(node, snapshot).any(|(index, ancestor)| {
            ancestor.landmark_kind() == Some(SemanticLandmarkKind::Search)
                || (ancestor.landmark_kind() == Some(SemanticLandmarkKind::Form)
                    && subtree(snapshot, index)
                        .iter()
                        .any(|part| part.role() == SemanticRole::Searchbox))
        })
}

/// Words that name the thing a control belongs to, not a value inside it:
/// removing one of these removes something the page keeps.
const WHOLE_ITEM: [&str; 24] = [
    "draft",
    "message",
    "email",
    "mail",
    "task",
    "issue",
    "post",
    "comment",
    "page",
    "note",
    "item",
    "event",
    "file",
    "document",
    "reply",
    "thread",
    "conversation",
    "account",
    "project",
    "list",
    "cart",
    "basket",
    "bag",
    "wishlist",
];

/// A remove control inside an open editor that holds unsaved input ("Remove
/// date" on a task being added) takes a value out of the draft: nothing the
/// page keeps changes until the editor's own save. Taking out the whole item
/// ("Discard draft", "Delete task") or anything outside an editor is not that.
fn edits_unsaved_input(text: &str, node: &SemanticNode, snapshot: &SemanticSnapshot) -> bool {
    let index = region_index(node, snapshot);
    let Some(root) = snapshot.nodes().get(index) else {
        return false;
    };
    if root.role() != SemanticRole::Dialog
        && root.landmark_kind() != Some(SemanticLandmarkKind::Form)
    {
        return false;
    }
    let object = words(text);
    let object = DESTRUCTIVE_WORDS.iter().fold(object, |left, word| {
        left.replace(&format!(" {} ", words(word).trim()), " ")
    });
    if object.trim().is_empty() || names_any(&object, &WHOLE_ITEM) {
        return false;
    }
    let region = subtree(snapshot, index);
    region.iter().any(|part| {
        !std::ptr::eq(part, node)
            && (part.role() == SemanticRole::Textbox
                || part.role() == SemanticRole::Combobox
                || part.editable_structure().is_some())
            && value_text(part).is_some()
    }) && region.iter().any(|part| {
        part.role() == SemanticRole::Button && !std::ptr::eq(part, node) && creates(&label(part))
    })
}

/// The region a step acts in: its dialog, form or named region, else the page.
fn region_index(node: &SemanticNode, snapshot: &SemanticSnapshot) -> usize {
    ancestors(node, snapshot)
        .find(|(_, ancestor)| {
            ancestor.role() == SemanticRole::Dialog
                || matches!(
                    ancestor.landmark_kind(),
                    Some(SemanticLandmarkKind::Form | SemanticLandmarkKind::Region)
                )
        })
        .or_else(|| {
            ancestors(node, snapshot)
                .find(|(_, ancestor)| ancestor.landmark_kind() == Some(SemanticLandmarkKind::Main))
        })
        .map_or(0, |(index, _)| index)
}

/// A message box ("Message to design", "Reply…", "Write a comment"): it
/// sends on Enter or its button, never as it is typed.
fn composer(node: &SemanticNode) -> bool {
    names_any(
        &label(node),
        &[
            "message",
            "reply",
            "comment",
            "write a",
            "chat",
            "napisz",
            "wiadomość",
        ],
    )
}

/// A dialog the person drafts something in (a new issue, a new page): it
/// holds a text field, and its own button creates what was drafted.
fn draft_dialog(node: &SemanticNode, snapshot: &SemanticSnapshot) -> Option<usize> {
    let (index, _) =
        ancestors(node, snapshot).find(|(_, ancestor)| ancestor.role() == SemanticRole::Dialog)?;
    let region = subtree(snapshot, index);
    let drafts = region
        .iter()
        .any(|part| matches!(part.role(), SemanticRole::Textbox | SemanticRole::Combobox));
    let creates = region
        .iter()
        .any(|part| part.role() == SemanticRole::Button && creates(&label(part)));
    (drafts && creates).then_some(index)
}

/// The button that creates what this field drafts: in its dialog, or in an
/// editor set in the page (an inline "add task" row), a small part of the
/// page around the field. The page itself never counts: a page of blocks
/// with a "New page" button elsewhere still saves as it is typed.
fn draft_creator<'a>(
    node: &SemanticNode,
    snapshot: &'a SemanticSnapshot,
) -> Option<&'a SemanticNode> {
    const SMALL: usize = 80;
    let creator = |index: usize| {
        subtree(snapshot, index).iter().find(|part| {
            part.role() == SemanticRole::Button
                && !std::ptr::eq(*part, node)
                && creates(&label(part))
        })
    };
    if let Some(index) = draft_dialog(node, snapshot) {
        return creator(index);
    }
    ancestors(node, snapshot)
        .take_while(|(_, ancestor)| ancestor.parent().is_some())
        .take_while(|(index, _)| subtree(snapshot, *index).len() <= SMALL)
        .find_map(|(index, _)| creator(index))
}

/// A create button set in a small inline editor whose field already holds
/// what was drafted (a quick "add task" row): pressing it makes the item, as
/// in a dialog. An opener beside an empty field only opens the editor.
fn inline_draft(node: &SemanticNode, snapshot: &SemanticSnapshot) -> bool {
    const SMALL: usize = 80;
    let drafted = |part: &&SemanticNode| {
        (matches!(part.role(), SemanticRole::Textbox | SemanticRole::Combobox)
            || part.editable_structure().is_some())
            && (value_text(part).is_some()
                || part
                    .text()
                    .is_some_and(|text| !text.as_str().trim().is_empty()))
    };
    ancestors(node, snapshot)
        .take_while(|(_, ancestor)| ancestor.parent().is_some())
        .take_while(|(index, _)| subtree(snapshot, *index).len() <= SMALL)
        .any(|(index, _)| subtree(snapshot, index).iter().any(|part| drafted(&part)))
}

/// "Create issue", "Add task", "Save page": the control that makes it.
fn creates(text: &str) -> bool {
    let text = words(text);
    ["create", "add", "save", "submit", "publish", "post", "send"]
        .iter()
        .any(|word| text.starts_with(&format!(" {word} ")))
}

fn dialog_commits(node: &SemanticNode, snapshot: &SemanticSnapshot) -> Option<Consequence> {
    let (index, _) =
        ancestors(node, snapshot).find(|(_, ancestor)| ancestor.role() == SemanticRole::Dialog)?;
    let region = subtree(snapshot, index);
    region
        .iter()
        .any(|part| names_any(&label(part), &CONFIRM_CONTEXT))
        .then(|| {
            region
                .iter()
                .find_map(|part| commit_words(&label(part)))
                .unwrap_or(Consequence::Save)
        })
}

fn pays(node: &SemanticNode, snapshot: &SemanticSnapshot) -> bool {
    subtree(snapshot, region_index(node, snapshot))
        .iter()
        .any(|part| {
            part.sensitivity() == SemanticSensitivity::Secret
                && matches!(
                    part.role(),
                    SemanticRole::Textbox | SemanticRole::Spinbutton
                )
        })
}

fn composer_has_send(snapshot: &SemanticSnapshot) -> bool {
    snapshot.nodes().iter().any(|node| {
        node.role() == SemanticRole::Button
            && names_any(
                &label(node),
                &["send", "post", "reply", "comment", "wyślij"],
            )
    })
}

/// The same page context governs typing and keyboard value edits.
fn typing_effect(node: &SemanticNode, snapshot: &SemanticSnapshot) -> SiteEffect {
    if in_search(node, snapshot) {
        SiteEffect::Read
    } else if node.editable_structure().is_some()
        && !ancestors(node, snapshot)
            .any(|(_, a)| a.landmark_kind() == Some(SemanticLandmarkKind::Form))
        && !composer_has_send(snapshot)
        && !composer(node)
        && draft_creator(node, snapshot).is_none()
    {
        // A document that saves as it is typed commits on the first key.
        SiteEffect::Commit(Consequence::Edit)
    } else {
        SiteEffect::Draft
    }
}

fn key_activates(key: Option<SemanticPressKey>, node: &SemanticNode) -> bool {
    match key {
        Some(SemanticPressKey::Enter) => matches!(
            node.role(),
            SemanticRole::Button | SemanticRole::Link | SemanticRole::MenuItem | SemanticRole::Tab
        ),
        Some(SemanticPressKey::Space) => matches!(
            node.role(),
            SemanticRole::Button
                | SemanticRole::Link
                | SemanticRole::Checkbox
                | SemanticRole::Radio
        ),
        _ => false,
    }
}

/// Only keys with a known value-editing meaning for this observed control.
/// Caret movement and unknown navigation controls keep their existing policy.
fn key_changes_value(key: Option<SemanticPressKey>, node: &SemanticNode) -> bool {
    let text = node.editable_structure().is_some()
        || matches!(
            node.role(),
            SemanticRole::Textbox | SemanticRole::Searchbox | SemanticRole::Combobox
        );
    match key {
        Some(SemanticPressKey::Backspace | SemanticPressKey::Delete) => text,
        Some(SemanticPressKey::Space) => {
            text || matches!(node.role(), SemanticRole::Checkbox | SemanticRole::Radio)
        }
        Some(SemanticPressKey::Enter) => node.editable_structure().is_some(),
        Some(SemanticPressKey::ArrowUp | SemanticPressKey::ArrowDown) => matches!(
            node.role(),
            SemanticRole::Spinbutton
                | SemanticRole::Slider
                | SemanticRole::Combobox
                | SemanticRole::Listbox
                | SemanticRole::Option
        ),
        Some(
            SemanticPressKey::ArrowLeft
            | SemanticPressKey::ArrowRight
            | SemanticPressKey::Home
            | SemanticPressKey::End
            | SemanticPressKey::PageUp
            | SemanticPressKey::PageDown,
        ) => node.role() == SemanticRole::Slider,
        _ => false,
    }
}

pub(super) fn consequential_consent_control(
    node: &SemanticNode,
    snapshot: &SemanticSnapshot,
) -> bool {
    let label = words(&label(node));
    // These consent verbs also name an invitation's accept/reject actions.
    // Still check the rest of the label and the surrounding action.
    let other = label
        .split_whitespace()
        .filter(|w| !matches!(*w, "accept" | "reject" | "decline"))
        .collect::<Vec<_>>()
        .join(" ");
    commit_words(&other).is_some()
        || names_any(&other, &["invitation", "appointment", "request to join"])
        || pays(node, snapshot)
        || dialog_commits(node, snapshot).is_some()
}

/// Reads what a step would do from the observed target and its surroundings.
pub(crate) fn classify(
    kind: SemanticActionKind,
    key: Option<SemanticPressKey>,
    node: &SemanticNode,
    snapshot: &SemanticSnapshot,
) -> SiteEffect {
    classify_for(kind, key, node, snapshot, false)
}

pub(crate) fn classify_for(
    kind: SemanticActionKind,
    key: Option<SemanticPressKey>,
    node: &SemanticNode,
    snapshot: &SemanticSnapshot,
    anonymous: bool,
) -> SiteEffect {
    let text = label(node);
    let commits = commit_words(&text).or_else(|| {
        let target = node.link_destination()?;
        let path = target.as_url().path();
        commit_words(path).or_else(|| {
            let suffix = path.split(['?', '#']).next()?.rsplit('.').next()?;
            matches!(
                suffix.to_ascii_lowercase().as_str(),
                "zip" | "dmg" | "exe" | "msi" | "pkg" | "gz" | "tar" | "7z" | "apk"
            )
            .then_some(Consequence::Save)
        })
    });
    match kind {
        SemanticActionKind::Scroll => SiteEffect::Read,
        SemanticActionKind::Click if super::consent::banner_choice(node, snapshot).is_some() => {
            SiteEffect::Read
        }
        SemanticActionKind::Click => {
            let dismiss = names_any(&text, &DISMISS_WORDS) && commits.is_none();
            let navigation = anonymous
                && node.activation() != Some(SemanticActivation::Submit)
                && node.form().is_none()
                && matches!(node.role(), SemanticRole::Button | SemanticRole::Checkbox)
                && matches!(
                    words(&text).trim(),
                    "menu"
                        | "open menu"
                        | "show menu"
                        | "filters"
                        | "filter"
                        | "apply filters"
                        | "clear filters"
                        | "sort by"
                        | "next page"
                        | "previous page"
                        | "show more results"
                        | "load more"
                        | "in stock"
                        | "in stock only"
                )
                && !pays(node, snapshot)
                && dialog_commits(node, snapshot).is_none();
            if commits.is_none()
                && (navigation
                    || (node.role() == SemanticRole::Tab
                        && node.activation() != Some(SemanticActivation::Submit))
                    || node.activation() == Some(SemanticActivation::Disclosure)
                    || node.role() == SemanticRole::Link
                    || node.activation() == Some(SemanticActivation::Navigation)
                    || dismiss)
            {
                SiteEffect::Read
            } else if node.role() == SemanticRole::Button && pays(node, snapshot) {
                SiteEffect::Commit(Consequence::Purchase)
            } else if node.role() == SemanticRole::Button
                && creates(&text)
                && (draft_dialog(node, snapshot).is_some() || inline_draft(node, snapshot))
            {
                // Creating what the dialog or inline editor drafted puts it
                // in the workspace.
                SiteEffect::Commit(commits.unwrap_or(Consequence::Save))
            } else if let Some(consequence) = commits.or_else(|| dialog_commits(node, snapshot)) {
                if consequence == Consequence::Destructive
                    && edits_unsaved_input(&text, node, snapshot)
                {
                    SiteEffect::Draft
                } else {
                    SiteEffect::Commit(consequence)
                }
            } else if node.activation() == Some(SemanticActivation::Submit) {
                if in_search(node, snapshot) || queries(node) {
                    SiteEffect::Read
                } else {
                    SiteEffect::Commit(Consequence::Save)
                }
            } else if text.trim().is_empty() {
                SiteEffect::Unknown
            } else {
                SiteEffect::Commit(Consequence::Save)
            }
        }
        SemanticActionKind::Fill | SemanticActionKind::Select => typing_effect(node, snapshot),
        SemanticActionKind::Press if key_activates(key, node) => {
            classify(SemanticActionKind::Click, None, node, snapshot)
        }
        SemanticActionKind::Press
            if key_changes_value(key, node) && key != Some(SemanticPressKey::Enter) =>
        {
            typing_effect(node, snapshot)
        }
        SemanticActionKind::Press => match key {
            Some(SemanticPressKey::Enter)
                if node.editable_structure().is_some()
                    && typing_effect(node, snapshot) == SiteEffect::Commit(Consequence::Edit) =>
            {
                SiteEffect::Commit(Consequence::Edit)
            }
            Some(SemanticPressKey::Enter) => {
                // Enter in a suggesting field picks a suggestion, unless the
                // field drafts an item its own create button makes (a quick
                // add box that suggests dates and labels as it is typed).
                if in_search(node, snapshot)
                    || queries(node)
                    || matches!(node.role(), SemanticRole::Listbox | SemanticRole::Option)
                    || (node.role() == SemanticRole::Combobox
                        && draft_creator(node, snapshot).is_none())
                {
                    SiteEffect::Read
                } else if composer(node)
                    && (node.role() == SemanticRole::Textbox || node.editable_structure().is_some())
                    && !pays(node, snapshot)
                    && !subtree(snapshot, region_index(node, snapshot))
                        .iter()
                        .any(|part| {
                            part.role() == SemanticRole::Button
                                && matches!(
                                    commit_words(&label(part)),
                                    Some(Consequence::Purchase | Consequence::Destructive)
                                )
                        })
                {
                    // A named message composer commits a communication even
                    // when a compact look omits Send. Unrelated page buttons
                    // must not relabel Enter as saving or purchasing.
                    SiteEffect::Commit(Consequence::Communication)
                } else if let Some(creator) = draft_creator(node, snapshot) {
                    // Enter in a drafted item makes it, as its own button would.
                    SiteEffect::Commit(
                        commit_words(&label(creator))
                            .filter(|c| *c != Consequence::Destructive)
                            .unwrap_or(Consequence::Save),
                    )
                } else {
                    // Enter commits what the region's own create control
                    // would. A payment or deletion beside it keeps the higher
                    // bar; a Share or Comment elsewhere in it is not that.
                    let region = subtree(snapshot, region_index(node, snapshot));
                    let buttons = || {
                        region
                            .iter()
                            .filter(|part| part.role() == SemanticRole::Button)
                    };
                    SiteEffect::Commit(
                        buttons()
                            .find_map(|part| {
                                commit_words(&label(part)).filter(|consequence| {
                                    matches!(
                                        consequence,
                                        Consequence::Purchase | Consequence::Destructive
                                    )
                                })
                            })
                            .or_else(|| {
                                buttons()
                                    .filter(|part| creates(&label(part)))
                                    .find_map(|part| commit_words(&label(part)))
                            })
                            // A Send or Comment elsewhere on the page makes
                            // Enter a message only in a message box.
                            .unwrap_or(if composer(node) && composer_has_send(snapshot) {
                                Consequence::Communication
                            } else {
                                Consequence::Save
                            }),
                    )
                }
            }
            Some(SemanticPressKey::Backspace | SemanticPressKey::Delete) => SiteEffect::Draft,
            Some(SemanticPressKey::Space) => match node.role() {
                SemanticRole::Button | SemanticRole::Link => {
                    classify(SemanticActionKind::Click, None, node, snapshot)
                }
                _ => SiteEffect::Draft,
            },
            _ => SiteEffect::Read,
        },
    }
}
fn value_text(node: &SemanticNode) -> Option<&str> {
    match node.value() {
        Some(SemanticValueSummary::Text(text))
            if node.sensitivity() == SemanticSensitivity::Public =>
        {
            Some(text.preview().text()).filter(|text| !text.trim().is_empty())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
