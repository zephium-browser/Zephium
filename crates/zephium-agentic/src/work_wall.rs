//! Content-free classification of public access pages.
use crate::WorkReadFailure;

/// A position in the fixed list of access-page headings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WallHeading(u8);

const HEADINGS: &[(&str, WorkReadFailure)] = {
    use WorkReadFailure::{Challenge, Consent, Denied, LoginRequired, RateLimited};
    &[
        ("just a moment", Challenge),
        ("checking your browser", Challenge),
        ("verify you are human", Challenge),
        ("verify you are a human", Challenge),
        ("confirm you're a person", Challenge),
        ("confirm you’re a person", Challenge),
        ("confirm you are human", Challenge),
        ("please verify you are a human", Challenge),
        ("are you a robot?", Challenge),
        ("sign in to continue", LoginRequired),
        ("log in to continue", LoginRequired),
        ("consent required", Consent),
        ("before you continue to google", Consent),
        ("before you continue to youtube", Consent),
        ("please accept cookies to continue", Consent),
        ("accept cookies to continue", Consent),
        ("sign in", LoginRequired),
        ("log in", LoginRequired),
        ("cookie consent", Consent),
        ("your privacy choices", Consent),
        ("verify that you are human", Challenge),
        ("before you continue", Consent),
        ("too many requests", RateLimited),
        ("429 too many requests", RateLimited),
        ("503 service unavailable", RateLimited),
        ("access denied", Denied),
        ("request blocked", Denied),
        ("403 forbidden", Denied),
        ("press & hold", Challenge),
        ("press and hold", Challenge),
        ("human verification", Challenge),
        ("complete the security check", Challenge),
    ]
};

impl WallHeading {
    /// Recognizes an exact normalized heading without retaining its text.
    pub fn classify(text: &str) -> Option<Self> {
        let text = text.trim().trim_end_matches(['.', '!', '…']);
        let index = HEADINGS
            .iter()
            .position(|(label, _)| text.eq_ignore_ascii_case(label))?;
        u8::try_from(index).ok().map(Self)
    }

    /// Whether this heading describes an automatic browser check.
    pub fn automatic_check(self) -> bool {
        matches!(
            HEADINGS[usize::from(self.0)].0,
            "just a moment" | "checking your browser"
        )
    }

    /// The access requirement identified by this heading.
    pub fn reason(self) -> WorkReadFailure {
        HEADINGS[usize::from(self.0)].1
    }
}

/// The access requirement identified by the address alone.
pub fn wall_address_reason(url: &url::Url) -> Option<WorkReadFailure> {
    if url.path().starts_with("/cdn-cgi/challenge-platform/") {
        Some(WorkReadFailure::Challenge)
    } else if url
        .host_str()
        .is_some_and(|host| host.starts_with("consent."))
    {
        Some(WorkReadFailure::Consent)
    } else {
        None
    }
}

/// A fixed primary access heading. A secondary banner heading beside
/// ordinary page content does not identify the document as a wall.
pub fn document_wall_heading(look: &crate::SemanticObservation) -> Option<WallHeading> {
    let frame = look.frames().first()?;
    let headings = || {
        frame
            .nodes()
            .iter()
            .filter(|n| n.role() == crate::SemanticRole::Heading)
    };
    let level = |n: &crate::SemanticNode| n.heading_level().map_or(7, |h| h.get());
    let primary = headings().map(level).min()?;
    if frame.nodes().len() > 24 && primary != 1 {
        return None;
    }
    let mut matched = None;
    for node in headings().filter(|n| level(n) == primary) {
        let heading = WallHeading::classify(node.name().or_else(|| node.text())?.as_str())?;
        matched.get_or_insert(heading);
    }
    matched
}
