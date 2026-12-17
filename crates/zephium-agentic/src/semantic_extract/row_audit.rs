//! Task-local counts from the final row mapping, including unsuccessful mappings.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// Closed reasons a candidate did not reach a record.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum SemanticRowDrop {
    /// A captured property had no usable fragments in the delivered read.
    ReadLimit,
    /// Missing name during extraction.
    MissingName,
    /// Missing price during extraction.
    MissingPrice,
    /// Duplicate card during extraction.
    DuplicateCard,
    /// Row limit during extraction.
    RowLimit,
    /// Empty row during extraction.
    EmptyRow,
    /// Missing required during extraction.
    MissingRequired,
    /// Card boundary during extraction.
    CardBoundary,
    /// Verbatim mismatch during extraction.
    VerbatimMismatch,
    /// Source limit during extraction.
    SourceLimit,
    /// Source missing during extraction.
    SourceMissing,
    /// Invalid value during extraction.
    InvalidValue,
    /// Duplicate row during conversion.
    DuplicateRow,
    /// Citation during conversion.
    Citation,
    /// Invalid name during conversion.
    InvalidName,
    /// Invalid cell during conversion.
    InvalidCell,
}
impl SemanticRowDrop {
    /// Content-free trace values for this refusal.
    pub fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::ReadLimit => ("read", "no_card_evidence"),
            Self::MissingName => ("extraction", "missing_name"),
            Self::MissingPrice => ("extraction", "missing_price"),
            Self::DuplicateCard => ("extraction", "duplicate_card"),
            Self::RowLimit => ("extraction", "row_limit"),
            Self::EmptyRow => ("extraction", "empty_row"),
            Self::MissingRequired => ("extraction", "missing_required"),
            Self::CardBoundary => ("extraction", "card_boundary"),
            Self::VerbatimMismatch => ("extraction", "verbatim_mismatch"),
            Self::SourceLimit => ("extraction", "source_limit"),
            Self::SourceMissing => ("extraction", "source_missing"),
            Self::InvalidValue => ("extraction", "invalid_value"),
            Self::DuplicateRow => ("conversion", "duplicate_row"),
            Self::Citation => ("conversion", "citation"),
            Self::InvalidName => ("conversion", "invalid_name"),
            Self::InvalidCell => ("conversion", "invalid_cell"),
        }
    }
}

/// Counts contain only implementation-defined stage and refusal labels.
#[derive(Clone, Debug, Default)]
pub struct SemanticRowReport {
    /// Structural main-frame roots in the snapshot, including roots omitted by the read budget.
    pub snapshot_roots: usize,
    /// Distinct main-frame roots with delivered readable evidence.
    pub read_roots: usize,
    /// Rows submitted by the mapper before deterministic completion.
    pub proposed: usize,
    /// Rows considered by the final mapping before admission or limits.
    pub candidates: usize,
    /// Number refused per stage and reason.
    pub drops: BTreeMap<SemanticRowDrop, usize>,
}

/// Clones belonging to one collection share its diagnostics across mapping and conversion.
#[derive(Clone, Debug, Default)]
pub struct SemanticRowAudit(Arc<Mutex<SemanticRowReport>>);

impl SemanticRowAudit {
    pub(super) fn begin(
        &self,
        read: &super::SemanticReadResult<'_>,
        candidates: usize,
        proposed: usize,
    ) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = SemanticRowReport {
            candidates,
            proposed,
            snapshot_roots: read.snapshot_main_roots,
            read_roots: read
                .fragments()
                .iter()
                .filter(|f| f.provenance().frame().frame() == crate::FrameId::MAIN)
                .filter_map(|f| f.record_root())
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            ..Default::default()
        };
    }

    /// Record a rejection at the stage that discarded the row.
    pub fn dropped(&self, reason: SemanticRowDrop) {
        let mut report = self.0.lock().unwrap_or_else(|e| e.into_inner());
        *report.drops.entry(reason).or_default() += 1;
    }

    /// Snapshot the counts without consuming them.
    pub fn report(&self) -> SemanticRowReport {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}
