//! Recognise banner choices without mistaking a purchase or other commitment for consent.
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
use zephium_agentic::*;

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
    if choice != Choice::Accept && super::effects::consequential_consent_control(node, snapshot) {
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
