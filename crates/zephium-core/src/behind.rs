//! What a person can do about a system whose known holes are still open. It
//! only says what to tell them: whether Zephium runs on it is decided by the
//! assessments of [`crate::macos`] and [`crate::webview2`].

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    MacOs,
    Safari,
    WebView2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Behind {
    /// A newer version is there to be had.
    Update {
        part: Part,
        has: String,
        needs: &'static str,
    },
    /// It was updated, and the system still runs the old one.
    Restart { part: Part, has: String },
    /// The maker brings nothing newer to this system.
    Last { part: Part, has: &'static str },
}

impl Behind {
    /// Tells what was said already from what is new.
    pub fn mark(&self) -> String {
        match self {
            Self::Update { part, needs, .. } => format!("{part:?} {needs}"),
            Self::Restart { part, has } => format!("{part:?} {has} restart"),
            Self::Last { part, has } => format!("{part:?} {has} last"),
        }
    }
}
