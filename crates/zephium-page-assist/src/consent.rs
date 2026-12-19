//! Cookie and consent banners on a page the agent reads. Optional cookies are
//! refused here, in code; they are never accepted, and a page that opens only
//! to those who accept is left. A purchase or another commitment is never
//! mistaken for consent.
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
const REFUSE: [&str; 49] = [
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
    "do not consent",
    "do not accept",
    "nicht akzeptieren",
    "nicht zustimmen",
    "ne pas accepter",
    "no aceptar",
    "non accettare",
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
    "manage options",
    "manage settings",
    "manage choices",
    "manage cookie settings",
    "cookie preferences",
    "learn more and customize",
    "let me choose",
    "einstellungen verwalten",
    "optionen verwalten",
    "einstellungen anpassen",
    "gerer les options",
    "personnaliser",
    "gerer mes choix",
    "gestionar opciones",
    "gestisci opzioni",
    "opties beheren",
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
const TOPIC: &[&str] = &[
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
    "evasteita",
    "evasteet",
    "cerez",
    "cerezler",
    "cerezleri",
    "informasjonskapsler",
    "sutiket",
    "kolacici",
    "kolacice",
];
/// The same word where it takes endings or is written without spaces.
const TOPIC_INSIDE: &[&str] = &[
    "クッキー",
    "쿠키",
    "cookie를",
    "cookieを",
    "cookieの",
    "файлы cookie",
    "файлів cookie",
];
/// The largest region still read as one banner, in nodes; a dialog, which
/// is plainly one thing, may list its purposes at length.
const BANNER_NODES: usize = 80;
const DIALOG_NODES: usize = 400;

const REFUSAL_STEMS: &[&str] = &[
    "reject",
    "declin",
    "refus",
    "deny",
    "odrzuc",
    "ablehn",
    "rechaz",
    "rifiut",
    "weiger",
    "recus",
    "odmitn",
    "avvis",
    "neka",
    "afvis",
    "hylkaa",
    "elutasit",
    "resping",
    "reddet",
    "απορριψ",
    "отклон",
    "відхил",
    "odbij",
    "zavrn",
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
    "hyvaksy",
    "salli",
    "elfogad",
    "kabul",
    "izin",
    "αποδοχ",
    "αποδεχ",
    "приня",
    "прийня",
    "соглас",
    "погодж",
    "prihvat",
    "sprejm",
    "godta",
];
/// "Ohne Akzeptieren fortfahren", "Continuer sans accepter".
const WITHOUT: &[&str] = &[
    "without", "ohne", "sans", "sin", "senza", "zonder", "sem", "bez", "utan", "uden", "uten",
    "ilman", "fara", "без",
];
/// Scripts written without spaces: a choice is the whole name.
const REFUSE_WHOLE: &[&str] = &[
    "拒否",
    "すべて拒否",
    "すべて拒否する",
    "拒否する",
    "必須のみ",
    "必要なcookieのみ",
    "必要なcookieのみ使用",
    "拒绝",
    "全部拒绝",
    "拒绝全部",
    "仅必要",
    "拒絕",
    "全部拒絕",
    "거부",
    "모두 거부",
    "필수만",
];
const ACCEPT_INSIDE: &[&str] = &[
    "同意",
    "許可",
    "允许",
    "允許",
    "接受",
    "受け入れ",
    "동의",
    "수락",
    "허용",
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
    ("kun", &["nodvend"]),
    ("bare", &["nodvend"]),
    ("vain", &["valttamat"]),
    ("csak", &["szukseges"]),
    ("doar", &["necesar", "esential"]),
    ("numai", &["necesar", "esential"]),
    ("yalnizca", &["gerekli", "zorunlu"]),
    ("sadece", &["gerekli", "zorunlu"]),
    ("только", &["необходим", "обязательн"]),
    ("лише", &["необхідн", "обов"]),
    ("μονο", &["απαραιτητ"]),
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
        // Letters that carry their mark in the shape, which folding keeps.
        .map(|ch| match ch {
            'ł' => 'l',
            'ø' => 'o',
            'đ' => 'd',
            'ı' => 'i',
            ch => ch,
        })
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

/// Whether the words are about cookies or consent.
fn topic(text: &str) -> bool {
    names(text, TOPIC) || {
        let name = words(text);
        TOPIC_INSIDE.iter().any(|part| name.contains(&words(part)))
    }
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
    if exactly(&name, &REFUSE) || REFUSE_WHOLE.iter().any(|whole| name == words(whole)) {
        return Some(Choice::Refuse);
    }
    // The word for accepting follows, at most one other between them.
    let all: Vec<&str> = name.split_whitespace().collect();
    if raw.len() <= 80
        && all.iter().enumerate().any(|(i, w)| {
            WITHOUT.contains(w)
                && all[i + 1..]
                    .iter()
                    .take(2)
                    .any(|next| stem(next, ACCEPTANCE_STEMS))
        })
        && !all
            .iter()
            .any(|w| matches!(*w, "and" | "und" | "et" | "y" | "e"))
    {
        return Some(Choice::Refuse);
    }
    if ACCEPT_INSIDE.iter().any(|part| name.contains(&words(part))) {
        return Some(Choice::Accept);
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
    } else if exactly(
        &name,
        &[
            "yes",
            "tak",
            "ja",
            "oui",
            "si",
            "sim",
            "ano",
            "consent",
            "i consent",
        ],
    ) || (negated && stem(&name, REFUSAL_STEMS))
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
    nodes.iter().any(|part| topic(&label(part))) && !nodes.iter().any(is_input)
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
    let before = (at.saturating_sub(REACH)..at)
        .rev()
        .find(|index| nodes[*index].parent() == node.parent() && topic(&label(&nodes[*index])));
    let after = (at + 1..(at + 4).min(nodes.len()))
        .find(|index| nodes[*index].parent() == node.parent() && topic(&label(&nodes[*index])));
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
                .any(|part| part.role() == SemanticRole::Heading && topic(&label(part)))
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

/// How a banner's control was recognised, the surest first.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum How {
    RefuseByList,
    RefuseByStem,
    Acknowledge,
    Settings,
}

/// The control to click on a banner: a visible, enabled refusal, else a plain
/// acknowledgement of a notice that asks for nothing. Never an accept.
pub fn dismissal(look: &SemanticObservation) -> Option<SemanticReferenceId> {
    offered(look, |choice, listed| match choice {
        Choice::Refuse if listed => Some(How::RefuseByList),
        Choice::Refuse => Some(How::RefuseByStem),
        Choice::Acknowledge => Some(How::Acknowledge),
        Choice::Accept | Choice::Settings => None,
    })
}

/// The refusal alone: all that is ever pressed in a banner's own settings,
/// where optional cookies may already be ticked.
pub fn refusal(look: &SemanticObservation) -> Option<SemanticReferenceId> {
    offered(look, |choice, listed| match choice {
        Choice::Refuse if listed => Some(How::RefuseByList),
        Choice::Refuse => Some(How::RefuseByStem),
        _ => None,
    })
}

/// The banner's way to its settings, for one that shows no refusal at first.
pub fn settings(look: &SemanticObservation) -> Option<SemanticReferenceId> {
    if dismissal(look).is_some() {
        return None;
    }
    offered(look, |choice, _| {
        (choice == Choice::Settings).then_some(How::Settings)
    })
}

fn in_view(rect: &SemanticRect) -> bool {
    let viewport = ContextOwnedViewport::STANDARD;
    rect.width() > 0
        && rect.height() > 0
        && rect.x() < i32::from(viewport.width())
        && rect.y() < i32::from(viewport.height())
        && i64::from(rect.x()) + i64::from(rect.width()) > 0
        && i64::from(rect.y()) + i64::from(rect.height()) > 0
}

fn offered(
    look: &SemanticObservation,
    way: impl Fn(Choice, bool) -> Option<How>,
) -> Option<SemanticReferenceId> {
    let frame = look.frames().first()?;
    let document = walled(look);
    let dialog = frame.nodes().iter().enumerate().find_map(|(i, n)| {
        if n.role() != SemanticRole::Dialog {
            return None;
        }
        let end = subtree_end(frame, i);
        banner(&frame.nodes()[i..end]).then_some(i..end)
    });
    let shown =
        |rect: &SemanticRect| rect.width() > 0 && rect.height() > 0 && (document || in_view(rect));
    let mut best = None::<(How, SemanticReferenceId)>;
    for (index, node) in frame.nodes().iter().enumerate() {
        if choice(node).is_none()
            || dialog.as_ref().is_some_and(|range| !range.contains(&index))
            || node.fields_complete() == Some(false)
            || node.states().contains(SemanticState::Disabled)
            || !node.operations().contains(SemanticOperationClass::Click)
            || node.sensitivity() != SemanticSensitivity::Public
            || !node.geometry().is_some_and(|rect| shown(&rect))
        {
            continue;
        }
        let name = words(&control_name(node));
        let Some(how) =
            banner_choice(node, frame).and_then(|choice| way(choice, exactly(&name, &REFUSE)))
        else {
            continue;
        };
        if best.is_none_or(|(b, _)| how < b) {
            best = Some((how, node.reference()));
        }
    }
    best.map(|(_, id)| id)
}

/// Whether a consent banner lies over a good part of the page: a dialog, a
/// block of text with its accept, or a frame that says it is one.
pub fn covered(look: &SemanticObservation) -> bool {
    let Some(frame) = look.frames().first() else {
        return false;
    };
    let nodes = frame.nodes();
    let large = |parts: &[SemanticNode]| {
        let viewport = ContextOwnedViewport::STANDARD;
        let (w, h) = (i64::from(viewport.width()), i64::from(viewport.height()));
        let mut bounds = None::<(i64, i64, i64, i64)>;
        for rect in parts.iter().filter_map(SemanticNode::geometry) {
            if !in_view(&rect) {
                continue;
            }
            let (x, y) = (i64::from(rect.x()), i64::from(rect.y()));
            let right = (x + i64::from(rect.width())).min(w);
            let low = (y + i64::from(rect.height())).min(h);
            let (x, y) = (x.max(0), y.max(0));
            bounds = Some(bounds.map_or((x, y, right, low), |b| {
                (b.0.min(x), b.1.min(y), b.2.max(right), b.3.max(low))
            }));
        }
        bounds.is_some_and(|(x, y, right, low)| (right - x) * (low - y) * 6 >= w * h)
    };
    walled(look)
        || nodes.iter().enumerate().any(|(i, node)| match node.role() {
            SemanticRole::Dialog => {
                let parts = &nodes[i..subtree_end(frame, i)];
                banner(parts)
                    && large(parts)
                    && parts
                        .iter()
                        .any(|part| matches!(choice(part), Some(Choice::Accept | Choice::Settings)))
            }
            SemanticRole::FrameBoundary => topic(&label(node)) && large(std::slice::from_ref(node)),
            SemanticRole::Button | SemanticRole::Link => {
                banner_choice(node, frame) == Some(Choice::Accept)
                    && region(node, frame).is_some_and(|(start, end)| large(&nodes[start..end]))
            }
            _ => false,
        })
}

/// Whether the page itself asks for consent before it shows anything.
pub fn walled(look: &SemanticObservation) -> bool {
    look.frames().first().is_some_and(|frame| {
        wall_address_reason(frame.frame().origin().as_url()) == Some(WorkReadFailure::Consent)
    }) || document_wall_heading(look).is_some_and(|h| h.reason() == WorkReadFailure::Consent)
}

#[cfg(test)]
mod tests;
