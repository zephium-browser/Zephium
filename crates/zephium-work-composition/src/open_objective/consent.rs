//! Cookie and consent banners on a page worked for the person. Choosing on
//! a banner commits nothing the person would confirm: Rust refuses optional
//! cookies itself when the banner offers it, and a choice the page agent
//! makes there is a read, never a held step. Optional cookies are never accepted.
use super::*;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
use zephium_agent_controller::{ConsentChoice, ConsentControls};

/// What one banner control chooses, by its name.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum Choice {
    /// Refuses optional cookies: the privacy-preserving choice.
    Refuse,
    /// Closes or acknowledges a notice without granting anything.
    Acknowledge,
    /// Grants optional cookies.
    Accept,
    /// Opens the banner's own settings.
    Settings,
}

/// Earlier lists win: "accept only necessary" refuses.
const REFUSE: [&str; 42] = [
    "reject",
    "reject all",
    "reject cookies",
    "reject all cookies",
    "reject non essential cookies",
    "reject all optional cookies",
    "decline all cookies",
    "accept only necessary",
    "accept only necessary cookies",
    "accept necessary cookies only",
    "accept essential cookies only",
    "use essential cookies only",
    "reject optional cookies",
    "decline",
    "decline all",
    "decline optional cookies",
    "refuse",
    "refuse all",
    "deny",
    "deny all",
    "necessary only",
    "only necessary",
    "necessary cookies only",
    "only necessary cookies",
    "use necessary cookies only",
    "essential only",
    "only essential",
    "essential cookies only",
    "only essential cookies",
    "strictly necessary only",
    "continue without accepting",
    "odrzuc",
    "odrzuc wszystkie",
    "tylko niezbedne",
    "akceptuj tylko niezbedne",
    "nie zgadzam sie",
    "nie akceptuje",
    "alle ablehnen",
    "nur notwendige",
    "tout refuser",
    "refuser",
    "rechazar todo",
];
const ACKNOWLEDGE: [&str; 11] = [
    "ok",
    "okay",
    "got it",
    "close",
    "dismiss",
    "continue",
    "i understand",
    "understood",
    "rozumiem",
    "zamknij",
    "kontynuuj",
];
const ACCEPT: [&str; 17] = [
    "accept",
    "accept all",
    "accept cookies",
    "accept all cookies",
    "agree",
    "i agree",
    "agree and continue",
    "allow",
    "allow all",
    "allow cookies",
    "allow all cookies",
    "akceptuj",
    "akceptuje",
    "zgadzam sie",
    "alle akzeptieren",
    "tout accepter",
    "aceptar todo",
];
const SETTINGS: &[&str] = &[
    "settings",
    "cookie settings",
    "manage",
    "manage preferences",
    "manage cookies",
    "customize",
    "customise",
    "preferences",
    "more options",
    "options",
    "ustawienia",
    "zarzadzaj",
    "wiecej opcji",
    "einstellungen",
    "weitere optionen",
    "parametres",
    "plus d options",
    "configuracion",
    "mas opciones",
    "impostazioni",
    "altre opzioni",
    "instellingen",
    "mais opcoes",
    "configuracoes",
    "nastaveni",
    "fler alternativ",
    "installningar",
];
/// Words a banner's own text uses for its topic.
const TOPIC: [&str; 12] = [
    "cookie",
    "cookies",
    "your privacy",
    "privacy choices",
    "privacy settings",
    "ciasteczek",
    "ciasteczka",
    "pliki cookie",
    "plikow cookie",
    "consent",
    "tracking technologies",
    "zgody",
];
/// The largest region still read as one banner, in nodes; a dialog, which
/// is plainly one thing, may list its purposes at length.
const BANNER_NODES: usize = 80;
const DIALOG_NODES: usize = 400;

const REFUSAL_STEMS: &[&str] = &[
    "reject", "declin", "refus", "deny", "odrzuc", "ablehn", "rechaz", "rifiut", "weiger", "recus",
    "odmitn", "avvis", "neka",
];
const ACCEPTANCE_STEMS: &[&str] = &[
    "accept",
    "agree",
    "allow",
    "akcept",
    "zaakcept",
    "zgadzam",
    "akzeptier",
    "zustimm",
    "accepter",
    "acept",
    "accett",
    "akkoord",
    "aanvaard",
    "aceit",
    "souhlas",
    "godkann",
    "tillat",
    "erlaub",
    "autorisi",
    "permit",
    "consentir",
    "einwillig",
];
const NECESSARY: &[(&str, &[&str])] = &[
    ("only", &["necessar", "essential"]),
    ("tylko", &["niezbed", "koniecz"]),
    ("nur", &["notwendig", "erforderlich", "essenziel"]),
    ("uniquement", &["necessair", "essentiel"]),
    ("seulement", &["necessair", "essentiel"]),
    ("solo", &["necesari", "esencial", "necessari", "essenzial"]),
    ("alleen", &["noodzakelijk", "essentieel"]),
    ("apenas", &["necessari", "essencia"]),
    ("somente", &["necessari", "essencia"]),
    ("pouze", &["nezbytn", "nutn"]),
    ("jen", &["nezbytn", "nutn"]),
    ("endast", &["nodvand", "essentiel"]),
    ("bara", &["nodvand", "essentiel"]),
];

fn stem(name: &str, stems: &[&str]) -> bool {
    name.split_whitespace()
        .any(|w| stems.iter().any(|s| w.starts_with(s)))
}

fn words(text: &str) -> String {
    let folded: String = text
        .nfd()
        .filter(|ch| !is_combining_mark(*ch))
        .flat_map(char::to_lowercase)
        .map(|ch| if ch == 'ł' { 'l' } else { ch })
        .collect();
    folded
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn exactly(name: &str, phrases: &[&str]) -> bool {
    phrases.contains(&name)
}

fn names(text: &str, phrases: &[&str]) -> bool {
    let name = format!(" {} ", words(text));
    phrases
        .iter()
        .any(|phrase| name.contains(&format!(" {phrase} ")))
}

fn label(node: &SemanticNode) -> String {
    let mut label = String::new();
    for part in node.name().into_iter().chain(node.text()) {
        label.push(' ');
        label.push_str(part.as_str());
    }
    label
}

/// The choice a banner control makes, from its name alone. An
/// acknowledgement must be the whole name; the others may be phrases in it.
pub(crate) fn choice(node: &SemanticNode) -> Option<Choice> {
    if !matches!(node.role(), SemanticRole::Button | SemanticRole::Link) {
        return None;
    }
    let raw = control_name(node);
    if raw.trim().is_empty() {
        return None;
    }
    let name = words(&raw);
    if exactly(&name, &REFUSE) {
        return Some(Choice::Refuse);
    }
    let necessary = NECESSARY.iter().any(|(only, required)| {
        name.split_whitespace().any(|w| w == *only)
            && stem(&name, required)
            && name.split_whitespace().all(|w| {
                w == *only
                    || stem(w, required)
                    || stem(w, ACCEPTANCE_STEMS)
                    || matches!(
                        w,
                        "use"
                            | "strictly"
                            | "the"
                            | "cookies"
                            | "cookie"
                            | "tracking"
                            | "pliki"
                            | "technisch"
                            | "les"
                            | "des"
                            | "los"
                            | "las"
                            | "i"
                            | "os"
                            | "de"
                            | "kakor"
                    )
            })
    });
    let limited_grant = name.split_once(" and ").is_some_and(|(deny, grant)| {
        matches!(
            deny,
            "reject optional cookies" | "decline optional cookies" | "refuse optional cookies"
        ) && matches!(
            grant,
            "accept necessary cookies" | "accept essential cookies" | "allow essential cookies"
        )
    });
    let negated = name.split_whitespace().any(|w| {
        matches!(
            w,
            "not" | "non" | "nicht" | "nie" | "pas" | "no" | "nao" | "niet" | "inte"
        )
    });
    if raw.len() <= 80
        && !negated
        && (necessary || limited_grant)
        && (limited_grant
            || !name.split_whitespace().any(|w| {
                matches!(
                    w,
                    "all" | "alle" | "wszystko" | "optional" | "facultatif" | "optionnel"
                )
            }))
    {
        Some(Choice::Refuse)
    } else if exactly(&name, &["yes", "tak", "ja", "oui", "si", "sim", "ano"])
        || (negated && stem(&name, REFUSAL_STEMS))
        || stem(&name, ACCEPTANCE_STEMS)
        || names(&name, &ACCEPT)
    {
        Some(Choice::Accept)
    } else if raw.len() <= 80 && !negated && stem(&name, REFUSAL_STEMS) {
        Some(Choice::Refuse)
    } else if raw.len() <= 80 && exactly(&name, SETTINGS) {
        Some(Choice::Settings)
    } else if exactly(&name, &ACKNOWLEDGE) {
        Some(Choice::Acknowledge)
    } else {
        None
    }
}

fn control_name(node: &SemanticNode) -> String {
    if node.name() == node.text() {
        node.name()
            .map_or_else(String::new, |v| v.as_str().to_owned())
    } else {
        label(node)
    }
}

fn subtree_end(snapshot: &SemanticSnapshot, index: usize) -> usize {
    let depth = snapshot.nodes()[index].depth();
    snapshot
        .nodes()
        .iter()
        .enumerate()
        .skip(index + 1)
        .find(|(_, next)| next.depth() <= depth)
        .map_or(snapshot.nodes().len(), |(end, _)| end)
}

/// A region is a banner when its own text is about cookies and it holds no
/// field the person types into.
fn is_input(part: &SemanticNode) -> bool {
    matches!(
        part.role(),
        SemanticRole::Textbox
            | SemanticRole::Searchbox
            | SemanticRole::Password
            | SemanticRole::Spinbutton
    ) || part.sensitivity() == SemanticSensitivity::Secret
}

fn banner(nodes: &[SemanticNode]) -> bool {
    nodes.iter().any(|part| names(&label(part), &TOPIC)) && !nodes.iter().any(is_input)
}

/// The consent banner holding `node`, as its subtree's bounds: the nearest
/// small enclosing region whose own text is about cookies, or a whole small
/// page that is itself a consent page.
pub(crate) fn region(node: &SemanticNode, snapshot: &SemanticSnapshot) -> Option<(usize, usize)> {
    enclosing(node, snapshot).or_else(|| nearby(node, snapshot))
}

/// A fitted look may flatten a banner into the page: its text then sits
/// right beside its controls, in page order.
fn nearby(node: &SemanticNode, snapshot: &SemanticSnapshot) -> Option<(usize, usize)> {
    const REACH: usize = 12;
    choice(node)?;
    let nodes = snapshot.nodes();
    let at = nodes
        .iter()
        .position(|candidate| candidate.reference() == node.reference())?;
    // The nearest cookie text before the control, or just after it, with no
    // field the person types into between them.
    let before = (at.saturating_sub(REACH)..at).rev().find(|index| {
        nodes[*index].parent() == node.parent() && names(&label(&nodes[*index]), &TOPIC)
    });
    let after = (at + 1..(at + 4).min(nodes.len())).find(|index| {
        nodes[*index].parent() == node.parent() && names(&label(&nodes[*index]), &TOPIC)
    });
    let (start, end) = match (before, after) {
        (Some(start), _) => (start, at + 1),
        (None, Some(end)) => (at, end + 1),
        (None, None) => return None,
    };
    let end = end
        + nodes[end..]
            .iter()
            .take(REACH)
            .take_while(|part| {
                part.parent() == node.parent()
                    && matches!(
                        part.role(),
                        SemanticRole::Paragraph | SemanticRole::Button | SemanticRole::Status
                    )
            })
            .count();
    banner(&nodes[start..end]).then_some((start, end))
}

fn enclosing(node: &SemanticNode, snapshot: &SemanticSnapshot) -> Option<(usize, usize)> {
    let mut parent = node.parent();
    while let Some(index) = parent {
        let index = usize::from(index);
        let ancestor = snapshot.nodes().get(index)?;
        let end = subtree_end(snapshot, index);
        let limit = if ancestor.role() == SemanticRole::Dialog {
            DIALOG_NODES
        } else {
            BANNER_NODES
        };
        if ancestor.role() != SemanticRole::Document
            && end - index <= limit
            && banner(&snapshot.nodes()[index..end])
        {
            return Some((index, end));
        }
        if ancestor.role() == SemanticRole::Document {
            // A consent page: the document itself asks, and says so in a
            // heading, beside at most a few hundred nodes.
            let page = &snapshot.nodes()[index..end];
            let asks = page
                .iter()
                .any(|part| part.role() == SemanticRole::Heading && names(&label(part), &TOPIC))
                || snapshot
                    .frame()
                    .origin()
                    .as_url()
                    .host_str()
                    .is_some_and(|host| host.starts_with("consent."));
            let consent_heading = page.iter().any(|part| {
                part.role() == SemanticRole::Heading
                    && part
                        .name()
                        .or_else(|| part.text())
                        .and_then(|v| zephium_agentic::WallHeading::classify(v.as_str()))
                        .is_some_and(|h| h.reason() == WorkReadFailure::Consent)
            });
            return ((asks || consent_heading)
                && page.len() <= DIALOG_NODES
                && !page.iter().any(is_input))
            .then_some((index, end));
        }
        parent = ancestor.parent();
    }
    None
}

/// A banner control's choice when it sits in a consent banner.
pub(crate) fn banner_choice(node: &SemanticNode, snapshot: &SemanticSnapshot) -> Option<Choice> {
    if !matches!(node.role(), SemanticRole::Button | SemanticRole::Link) {
        return None;
    }
    let (start, end) = region(node, snapshot)?;
    scoped_choice(node, snapshot, &snapshot.nodes()[start..end])
}

fn scoped_choice(
    node: &SemanticNode,
    snapshot: &SemanticSnapshot,
    region: &[SemanticNode],
) -> Option<Choice> {
    let choice = choice(node)?;
    if choice != Choice::Accept && super::site_work::consequential_consent_control(node, snapshot) {
        return None;
    }
    if choice == Choice::Acknowledge {
        let messages: Vec<_> = region
            .iter()
            .filter(|n| matches!(n.role(), SemanticRole::Paragraph | SemanticRole::Status))
            .flat_map(|n| n.text().or_else(|| n.name()))
            .collect();
        let informational = !messages.is_empty()
            && messages.iter().all(|text| {
                exactly(
                    &words(text.as_str()),
                    &[
                        "we are placing cookies on your device",
                        "we want to let you know that we are placing cookies on your device",
                        "this site uses cookies",
                        "we use cookies",
                        "this site uses essential cookies",
                        "this site uses necessary cookies",
                    ],
                )
            });
        if !informational || agreement(region) {
            return Some(Choice::Accept);
        }
    }
    Some(choice)
}

fn agreement(nodes: &[SemanticNode]) -> bool {
    nodes.iter().any(|part| {
        if !matches!(
            part.role(),
            SemanticRole::Paragraph
                | SemanticRole::Dialog
                | SemanticRole::Heading
                | SemanticRole::Status
                | SemanticRole::Group
        ) {
            return false;
        }
        let text = label(part);
        names(
            &text,
            &[
                "by continuing",
                "by clicking",
                "by selecting",
                "continuing means",
                "kontynuujac",
                "klikajac",
            ],
        ) || stem(&words(&text), ACCEPTANCE_STEMS)
            || names(
                &text,
                &["consent to", "zgadzasz", "einverstanden", "your agreement"],
            )
    })
}

/// Whether the banner holding `node` also offers a refusal.
#[cfg(test)]
pub(crate) fn offers_refusal(node: &SemanticNode, snapshot: &SemanticSnapshot) -> bool {
    region(node, snapshot).is_some_and(|(start, end)| {
        snapshot.nodes()[start..end]
            .iter()
            .any(|part| choice(part) == Some(Choice::Refuse))
    })
}

/// The control Rust clicks on the first view: a visible, enabled refusal in
/// a consent banner, else a plain acknowledgement there. Never an accept.
pub(crate) fn dismissal(observation: &SemanticObservation) -> Option<SemanticReferenceId> {
    controls(observation)
        .preferred
        .filter(|(how, _)| *how != ConsentChoice::Settings)
        .map(|(_, id)| id)
}

fn choice_method(node: &SemanticNode, kind: Option<Choice>) -> Option<ConsentChoice> {
    Some(match kind? {
        Choice::Refuse if exactly(&words(&control_name(node)), &REFUSE) => {
            ConsentChoice::RefuseByList
        }
        Choice::Refuse => ConsentChoice::RefuseByStem,
        Choice::Settings => ConsentChoice::Settings,
        Choice::Acknowledge => ConsentChoice::Acknowledge,
        Choice::Accept => return None,
    })
}

pub(super) fn read_controls(
    look: &SemanticObservation,
    allowed: Option<SemanticReferenceId>,
) -> ConsentControls {
    let preferred = look.frames().first().and_then(|frame| {
        let node = frame
            .nodes()
            .iter()
            .find(|n| Some(n.reference()) == allowed)?;
        Some((
            choice_method(node, banner_choice(node, frame))?,
            node.reference(),
        ))
    });
    ConsentControls {
        preferred,
        ..Default::default()
    }
}

pub(crate) fn controls(look: &SemanticObservation) -> ConsentControls {
    let mut result = ConsentControls::default();
    let Some(frame) = look.frames().first() else {
        return result;
    };
    let document = super::site_work::read_block(look) == Some(WorkReadFailure::Consent);
    let viewport = ContextOwnedViewport::STANDARD;
    let dialog = frame.nodes().iter().enumerate().find_map(|(i, n)| {
        if n.role() != SemanticRole::Dialog {
            return None;
        }
        let end = subtree_end(frame, i);
        banner(&frame.nodes()[i..end]).then_some(i..end)
    });
    for (index, node) in frame.nodes().iter().enumerate() {
        if !matches!(node.role(), SemanticRole::Button | SemanticRole::Link)
            || (!document && choice(node).is_none())
            || dialog.as_ref().is_some_and(|range| !range.contains(&index))
            || node.fields_complete() == Some(false)
            || node.states().contains(SemanticState::Disabled)
            || !node.operations().contains(SemanticOperationClass::Click)
            || node.sensitivity() != SemanticSensitivity::Public
            || !node.geometry().is_some_and(|r| {
                r.width() > 0
                    && r.height() > 0
                    && (document
                        || (r.x() < i32::from(viewport.width())
                            && r.y() < i32::from(viewport.height())
                            && i64::from(r.x()) + i64::from(r.width()) > 0
                            && i64::from(r.y()) + i64::from(r.height()) > 0))
            })
        {
            continue;
        }
        let Some((start, end)) = region(node, frame) else {
            continue;
        };
        let id = node.reference();
        let kind = scoped_choice(node, frame, &frame.nodes()[start..end]);
        if document
            && node.role() == SemanticRole::Button
            && node.name().is_some_and(|n| n.len() <= 80)
            && (kind.is_some() || !super::site_work::consequential_consent_control(node, frame))
            && (frame.nodes()[start].role() != SemanticRole::Document
                || node.parent() == Some(start as u16)
                || frame.nodes()[start..end]
                    .iter()
                    .any(|other| other.parent() == node.parent() && choice(other).is_some()))
        {
            result.buttons.push(id);
            if kind.is_none()
                && !frame.nodes()[start..end].iter().any(|n| {
                    names(
                        &label(n),
                        &[
                            "by continuing",
                            "continuing means",
                            "by clicking",
                            "kontynuujac",
                            "en continuant",
                            "indem sie fortfahren",
                            "al continuar",
                            "continuando",
                            "ao continuar",
                        ],
                    )
                })
                && control_name(node).len() <= 80
                && !frame.nodes()[start..end]
                    .iter()
                    .any(|other| choice(other) == Some(Choice::Refuse))
            {
                result.eligible.push(id);
            }
        }
        let Some(how) = choice_method(node, kind) else {
            continue;
        };
        if how == ConsentChoice::Acknowledge {
            result.acknowledge = Some(id);
        }
        if result.preferred.is_none_or(|(best, _)| how < best) {
            result.preferred = Some((how, id));
        }
    }
    result
}

/// A look that may have cut a consent banner's controls off: the page is a
/// consent host, or a heading, dialog or short text is about cookies while no
/// refusal or acknowledgement shows.
pub(crate) fn suspected(observation: &SemanticObservation) -> bool {
    let Some(snapshot) = observation.frames().first() else {
        return false;
    };
    let host = snapshot
        .frame()
        .origin()
        .as_url()
        .host_str()
        .is_some_and(|host| host.starts_with("consent."));
    let topic = snapshot.nodes().iter().any(|node| {
        matches!(
            node.role(),
            SemanticRole::Heading | SemanticRole::Dialog | SemanticRole::Paragraph
        ) && label(node).len() <= 400
            && names(&label(node), &TOPIC)
    });
    let control = snapshot
        .nodes()
        .iter()
        .any(|node| matches!(choice(node), Some(Choice::Refuse | Choice::Acknowledge)));
    (host || topic) && !control
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page(nodes: Vec<serde_json::Value>) -> SemanticObservation {
        super::super::tests::reading_observation(json!(nodes), "complete")
    }
    fn node(observation: &SemanticObservation, key: usize) -> &SemanticNode {
        &observation.frames()[0].nodes()[key - 1]
    }
    fn at(x: u32) -> serde_json::Value {
        json!({"x": x, "y": 700, "w": 120, "h": 32})
    }

    fn choices(labels: &[&str], notice: &str) -> SemanticObservation {
        consent_page(labels, "Consent required", notice)
    }

    fn consent_page(labels: &[&str], heading: &str, notice: &str) -> SemanticObservation {
        let mut nodes = vec![
            json!({"k":1,"r":"document"}),
            json!({"k":2,"p":0,"r":"heading","l":1,"n":heading}),
            json!({"k":3,"p":0,"r":"dialog","n":"Cookies"}),
            json!({"k":4,"p":2,"r":"paragraph","t":notice}),
        ];
        nodes.extend(labels.iter().enumerate().map(|(i, name)| {
            json!({
                "k":5+i,"r":"button","p":2,"n":name,"o":1,"ak":1,"b":at(10+i as u32*100)
            })
        }));
        nodes.push(
            json!({"k":nodes.len()+1,"r":"button","p":0,"n":"Language","o":1,"ak":1,"b":at(8)}),
        );
        super::super::tests::reading_observation_at_origin(
            json!(nodes),
            "complete",
            None,
            "https://consent.google.com/",
        )
    }

    #[test]
    fn inflected_refusals_win_over_acceptance_in_european_languages() {
        for (refusal, acceptance) in [
            ("Odrzuć wszystko", "Zaakceptuj wszystko"),
            ("Alles ablehnen", "Allen zustimmen"),
            ("Decline optional tracking", "Allow all tracking"),
            ("Refuser les témoins", "Accepter les témoins"),
            ("Rechazar todas", "Aceptar todas"),
            ("Rifiuta tutti", "Accetta tutti"),
            ("Alles weigeren", "Akkoord"),
            ("Recusar todos", "Aceitar todos"),
            ("Odmítnout vše", "Souhlasím"),
            ("Avvisa alla", "Godkänn alla"),
            ("Accept essential tracking only", "Accept all"),
            (
                "Reject optional cookies and accept essential cookies",
                "Accept all and decline necessary cookies",
            ),
        ] {
            let (heading, notice) = match refusal {
                "Odrzuć wszystko" => (
                    "Zanim przejdziesz do Google",
                    "Używamy plików cookie i danych.",
                ),
                "Alles ablehnen" => (
                    "Bevor Sie zu Google weitergehen",
                    "Wir verwenden Cookies und Daten.",
                ),
                _ => ("Before you continue to Google", "We use cookies and data."),
            };
            let look = consent_page(&[acceptance, refusal], heading, notice);
            let options = controls(&look);
            assert_eq!(
                options.select(Some(node(&look, 5).reference())),
                Some((ConsentChoice::RefuseByStem, node(&look, 6).reference())),
                "{refusal}"
            );
            assert!(options.eligible.is_empty());
        }
    }

    #[test]
    fn model_choices_are_scoped_and_vetoed_before_settings_or_acknowledgement() {
        let look = choices(&["Aceitar tudo", "Nein danke", "Settings"], "Cookies");
        let options = controls(&look);
        let id = |key| node(&look, key).reference();
        assert_eq!(options.buttons, [id(5), id(6), id(7)]);
        assert_eq!(
            options.select(Some(id(6))),
            Some((ConsentChoice::RefuseByModel, id(6)))
        );
        let unrelated = choices(&["Reject invitation", "Settings"], "Cookies");
        let choices_on_page = controls(&unrelated);
        assert!(!choices_on_page
            .buttons
            .contains(&node(&unrelated, 5).reference()));
        assert_eq!(
            choices_on_page.select(Some(node(&unrelated, 5).reference())),
            Some((ConsentChoice::Settings, node(&unrelated, 6).reference()))
        );
        for pick in [None, Some(id(5)), Some(id(8))] {
            assert_eq!(options.select(pick), Some((ConsentChoice::Settings, id(7))));
        }
        let first = choices(&["Accept", "Settings"], "Cookies");
        assert_eq!(
            controls(&first).select(Some(node(&first, 5).reference())),
            Some((ConsentChoice::Settings, node(&first, 6).reference()))
        );
        let settings = choices(&["Accept", "Reject all"], "Cookies");
        assert_eq!(
            controls(&settings).select(None),
            Some((ConsentChoice::RefuseByList, node(&settings, 6).reference()))
        );
        let notice = choices(&["Continue"], "We are placing cookies on your device.");
        assert_eq!(
            controls(&notice).select(None),
            Some((ConsentChoice::Acknowledge, node(&notice, 5).reference()))
        );
        for notice in [
            "By continuing you agree to cookies.",
            "En continuant vous acceptez les cookies.",
            "Kontynuując wyrażasz zgodę.",
            "Cookie preferences",
            "We use cookies. Your next click opts you in.",
        ] {
            let look = choices(&["Continue"], notice);
            assert_eq!(
                controls(&look).select(Some(node(&look, 5).reference())),
                None
            );
        }
    }

    #[test]
    fn a_results_banner_needs_a_visible_refusal() {
        for y in [20, 2000] {
            let look = page(vec![
                json!({"k":1,"r":"document"}),
                json!({"k":2,"r":"heading","p":0,"l":1,"n":"Flight results"}),
                json!({"k":3,"r":"dialog","p":0,"n":"Cookies"}),
                json!({"k":4,"r":"button","p":2,"n":"Odrzuć wszystko","o":1,"ak":1,"b":{"x":4,"y":y,"w":120,"h":32}}),
                json!({"k":5,"r":"paragraph","p":0,"t":"Dublin to Lisbon"}),
            ]);
            assert!(controls(&look).buttons.is_empty());
            assert_eq!(controls(&look).preferred.is_some(), y == 20);
        }
    }

    fn airbnb() -> SemanticObservation {
        let mut nodes = vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"heading","n":"Homes in Lisbon","l":1}),
            json!({"k":3,"p":0,"r":"group"}),
            json!({"k":4,"p":2,"r":"paragraph","t":"We use cookies and other technologies to personalize content."}),
            json!({"k":5,"p":2,"r":"group"}),
            json!({"k":6,"p":4,"r":"button","n":"Accept all","o":1,"ak":1,"b":at(10)}),
            json!({"k":7,"p":4,"r":"button","n":"Only necessary","o":1,"ak":1,"b":at(140)}),
            json!({"k":8,"p":4,"r":"button","n":"Manage preferences","o":1,"ak":1,"b":at(270)}),
            json!({"k":9,"p":0,"r":"button","n":"Accept invitation","o":1,"ak":1,"b":at(400)}),
        ];
        // Make the results page larger than its consent banner.
        nodes.extend((10..100).map(|k| json!({"k":k,"p":0,"r":"paragraph","t":"Entire home"})));
        page(nodes)
    }

    #[test]
    fn a_cookie_banner_is_refused_by_rust_never_accepted() {
        let banner = airbnb();
        let snapshot = &banner.frames()[0];
        assert_eq!(dismissal(&banner), Some(node(&banner, 7).reference()));
        assert_eq!(
            banner_choice(node(&banner, 6), snapshot),
            Some(Choice::Accept)
        );
        assert_eq!(
            banner_choice(node(&banner, 8), snapshot),
            Some(Choice::Settings)
        );
        assert!(offers_refusal(node(&banner, 6), snapshot));
        // An accept outside any banner is no banner choice.
        assert_eq!(banner_choice(node(&banner, 9), snapshot), None);

        // A banner with only an accept is left alone.
        let accept_only = page(vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"dialog","n":"Cookies"}),
            json!({"k":3,"p":1,"r":"paragraph","t":"This site uses cookies."}),
            json!({"k":4,"p":1,"r":"button","n":"Accept all cookies","o":1,"ak":1,"b":at(10)}),
        ]);
        assert_eq!(dismissal(&accept_only), None);
        // A notice acknowledged with OK is closed.
        let notice = page(vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"group"}),
            json!({"k":3,"p":1,"r":"paragraph","t":"We are placing cookies on your device."}),
            json!({"k":4,"p":1,"r":"button","n":"Continue","o":1,"ak":1,"b":at(10)}),
        ]);
        assert_eq!(dismissal(&notice), Some(node(&notice, 4).reference()));
    }

    #[test]
    fn continuing_is_not_an_acknowledgement_when_the_notice_makes_it_agreement() {
        let look = page(vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"dialog","n":"Cookies"}),
            json!({"k":3,"p":1,"r":"paragraph","t":"By continuing you agree to optional cookies."}),
            json!({"k":4,"p":1,"r":"button","n":"Continue","o":1,"ak":1,"fc":true,"b":at(10)}),
        ]);
        assert_eq!(
            banner_choice(node(&look, 4), &look.frames()[0]),
            Some(Choice::Accept)
        );
        assert_eq!(dismissal(&look), None);
        assert_eq!(
            super::super::read_interactions::ReadingInteractionPolicy.consent_dismissal(&look),
            None
        );
    }

    #[test]
    fn a_consent_heading_beside_results_is_a_banner() {
        let look = page(vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"heading","l":1,"n":"Available flights"}),
            json!({"k":3,"p":0,"r":"dialog"}),
            json!({"k":4,"p":2,"r":"heading","l":2,"n":"Consent required"}),
            json!({"k":5,"p":2,"r":"button","n":"Reject all","o":1,"ak":1,"b":at(10)}),
        ]);
        assert_eq!(super::super::site_work::read_block(&look), None);
        assert_eq!(dismissal(&look), Some(node(&look, 5).reference()));
    }

    #[test]
    fn a_long_privacy_dialog_is_a_banner() {
        let mut nodes = vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"dialog"}),
            json!({"k":3,"p":1,"r":"heading","n":"We value your privacy","l":2}),
            json!({"k":4,"p":1,"r":"button","n":"Accept all","o":1,"ak":1,"b":at(10)}),
            json!({"k":5,"p":1,"r":"button","n":"Reject all","o":1,"ak":1,"b":at(140)}),
        ];
        nodes.extend((6..95).map(|k| json!({"k":k,"p":1,"r":"paragraph","t":"Purpose"})));
        nodes.extend((95..100).map(|k| json!({"k":k,"p":0,"r":"paragraph","t":"Flight"})));
        let kayak = page(nodes);
        assert_eq!(dismissal(&kayak), Some(node(&kayak, 5).reference()));
    }

    #[test]
    fn a_flattened_banner_is_read_from_its_neighbours() {
        let mut nodes = vec![json!({"k":1,"r":"document","o":16})];
        nodes.extend((2..40).map(|k| json!({"k":k,"p":0,"r":"paragraph","t":"Flight"})));
        nodes.push(json!({"k":40,"p":0,"r":"textbox","n":"From","o":2}));
        nodes.extend((41..70).map(|k| json!({"k":k,"p":0,"r":"paragraph","t":"Flight"})));
        nodes.push(
            json!({"k":70,"p":0,"r":"paragraph","t":"KAYAK and its partners wish to use cookies."}),
        );
        nodes.push(json!({"k":71,"p":0,"r":"button","n":"Accept all","o":1,"ak":1,"b":at(10)}));
        nodes.push(json!({"k":72,"p":0,"r":"button","n":"Reject all","o":1,"ak":1,"b":at(140)}));
        nodes.push(json!({"k":73,"p":0,"r":"textbox","n":"","o":2}));
        let kayak = page(nodes);
        assert_eq!(dismissal(&kayak), Some(node(&kayak, 72).reference()));
        // A control far from any cookie text is no banner's.
        assert_eq!(banner_choice(node(&kayak, 40), &kayak.frames()[0]), None);
    }

    #[test]
    fn a_consent_page_is_a_banner_and_a_form_with_fields_is_not() {
        let google = page(vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"heading","n":"Before you continue to Google","l":1}),
            json!({"k":3,"p":0,"r":"paragraph","t":"We use cookies and data to deliver and maintain Google services."}),
            json!({"k":4,"p":0,"r":"button","n":"Reject all","o":1,"ak":1,"b":at(10)}),
            json!({"k":5,"p":0,"r":"button","n":"Accept all","o":1,"ak":1,"b":at(140)}),
            json!({"k":6,"p":0,"r":"button","n":"More options","o":1,"ak":1,"b":at(270)}),
        ]);
        assert_eq!(dismissal(&google), Some(node(&google, 4).reference()));
        let google = page(vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"heading","n":"We use cookies","l":1}),
            json!({"k":3,"p":0,"r":"button","n":"Reject all","o":1,"ak":1,"b":at(10)}),
            json!({"k":4,"p":0,"r":"button","n":"Accept all","o":1,"ak":1,"b":at(140)}),
        ]);
        assert_eq!(dismissal(&google), Some(node(&google, 3).reference()));
        let newsletter = page(vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"group"}),
            json!({"k":3,"p":1,"r":"paragraph","t":"Get cookies recipes weekly."}),
            json!({"k":4,"p":1,"r":"textbox","n":"Email","o":2}),
            json!({"k":5,"p":1,"r":"button","n":"Continue","o":1,"ak":1,"b":at(10)}),
        ]);
        assert_eq!(dismissal(&newsletter), None);
    }

    #[test]
    fn a_look_that_cut_off_a_consent_banners_buttons_is_suspected() {
        // Google's consent page, fitted: the text, not yet the buttons.
        let cut = page(vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"heading","n":"Before you continue to Google","l":1}),
            json!({"k":3,"p":0,"r":"paragraph","t":"We use cookies and data to deliver and maintain Google services."}),
            json!({"k":4,"p":0,"r":"paragraph","t":"Track outages and protect against spam."}),
        ]);
        assert_eq!(dismissal(&cut), None);
        assert!(suspected(&cut));
        // Its refusal in view: the ordinary dismissal takes it.
        assert!(!suspected(&page(vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"paragraph","t":"We use cookies to improve this site."}),
            json!({"k":3,"p":0,"r":"button","n":"Reject all","o":1,"ak":1,"b":at(10)}),
        ])));
        // A page about something else is not.
        assert!(!suspected(&page(vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"heading","n":"Homes in Lisbon","l":1}),
            json!({"k":3,"p":0,"r":"paragraph","t":"Entire home"}),
        ])));
    }
}
