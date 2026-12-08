use super::{
    artifact::{public_host, WorkEvidenceLink},
    WorkError,
};
use serde::{Deserialize, Serialize};

/// Criteria refer to the request already retained on this execution. Named
/// sites describe its scope; they never grant an account or an origin.
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WorkResearchTaskV1 {
    pub fields: Vec<String>,
    pub candidates: Vec<String>,
    pub named_sites: Vec<String>,
    pub allowed_origins: Vec<String>,
    pub required_sites: Vec<String>,
    pub action_limit: u8,
    pub timeout_seconds: u16,
}

impl WorkResearchTaskV1 {
    pub fn valid(&self) -> bool {
        let distinct = |items: &[String], limit: usize| {
            items.len() <= 8
                && items.iter().enumerate().all(|(i, item)| {
                    line(item, limit) && !items[..i].iter().any(|v| v.eq_ignore_ascii_case(item))
                })
        };
        (1..=30).contains(&self.action_limit)
            && (1..=300).contains(&self.timeout_seconds)
            && distinct(&self.fields, 32)
            && distinct(&self.candidates, 72)
            && distinct(&self.named_sites, 253)
            && self.named_sites.iter().all(|s| public_host(s))
            && distinct(&self.allowed_origins, 300)
            && self.allowed_origins.iter().all(|origin| {
                super::runtime::validate_public_url(origin)
                    .is_ok_and(|url| url.origin().ascii_serialization() == *origin)
            })
            && distinct(&self.required_sites, 253)
            && self
                .required_sites
                .iter()
                .all(|s| self.named_sites.contains(s))
    }
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WorkReadPurposeV1 {
    pub intent: String,
    pub field: String,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkContinuationV1 {
    OpenSite {
        site: String,
        reason: super::runtime::WorkReadFailure,
    },
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WorkComparisonValueV1 {
    pub field: String,
    pub value: String,
    pub source: WorkEvidenceLink,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WorkCandidateV1 {
    pub id: String,
    pub name: String,
    pub url: String,
    pub source: WorkEvidenceLink,
    pub values: Vec<WorkComparisonValueV1>,
}

#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WorkComparisonV1 {
    pub required: Vec<String>,
    pub candidates: Vec<WorkCandidateV1>,
    pub recommended: Option<String>,
}

pub fn line(text: &str, max: usize) -> bool {
    !text.trim().is_empty()
        && text.trim() == text
        && text.len() <= max
        && !text.chars().any(char::is_control)
}
impl WorkReadPurposeV1 {
    pub fn valid(&self) -> bool {
        line(&self.intent, 160) && line(&self.field, 48)
    }
}
impl WorkContinuationV1 {
    pub fn valid(&self) -> bool {
        let Self::OpenSite { site, .. } = self;
        public_host(site)
    }
}
impl WorkComparisonV1 {
    pub fn validate(&self) -> Result<(), WorkError> {
        let fields = &self.required;
        if fields.is_empty()
            || fields.len() > 8
            || fields
                .iter()
                .enumerate()
                .any(|(i, f)| !line(f, 32) || fields[..i].contains(f))
            || self.candidates.len() > 8
            || self.recommended.is_some() == self.candidates.is_empty()
            || self
                .recommended
                .as_ref()
                .is_some_and(|id| !self.candidates.iter().any(|c| &c.id == id))
        {
            return Err(WorkError::Invalid);
        }
        for (i, c) in self.candidates.iter().enumerate() {
            if !line(&c.id, 32)
                || !line(&c.name, 72)
                || c.source.source_id == 0
                || self.candidates[..i]
                    .iter()
                    .any(|p| p.id == c.id || p.name.eq_ignore_ascii_case(&c.name))
                || c.values.len() > 8
                || !c.url.starts_with("https://")
                || super::runtime::validate_public_url(&c.url).is_err()
                || c.values.iter().enumerate().any(|(i, v)| {
                    !fields.contains(&v.field)
                        || !match v.field.as_str() {
                            "link" => v.value == c.url,
                            "picture" | "image" | "photo" => {
                                super::runtime::validate_public_reference_url(&v.value).is_ok()
                            }
                            _ => line(&v.value, 120),
                        }
                        || v.source.source_id == 0
                        || c.values[..i].iter().any(|p| p.field == v.field)
                })
            {
                return Err(WorkError::Invalid);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::WorkArtifactId;

    fn contract() -> WorkComparisonV1 {
        let source = WorkEvidenceLink {
            extraction_id: WorkArtifactId::from(1),
            source_id: 1,
        };
        WorkComparisonV1 {
            required: vec!["capacity".into()],
            candidates: vec![WorkCandidateV1 {
                id: "c1".into(),
                name: "Samsung T7".into(),
                url: "https://samsung.com/t7".into(),
                source: source.clone(),
                values: vec![WorkComparisonValueV1 {
                    field: "capacity".into(),
                    value: "500 GB".into(),
                    source,
                }],
            }],
            recommended: Some("c1".into()),
        }
    }

    #[test]
    fn one_recommendation_must_resolve_to_one_candidate() {
        let mut c = contract();
        assert!(c.validate().is_ok());
        c.recommended = Some("c2".into());
        assert!(c.validate().is_err());
        c.recommended = None;
        assert!(c.validate().is_err());
        c.candidates.clear();
        assert!(c.validate().is_ok());
        let mut c = contract();
        c.candidates.push(c.candidates[0].clone());
        assert!(c.validate().is_err());
    }

    #[test]
    fn every_value_belongs_to_a_requested_field_with_one_citation() {
        let mut c = contract();
        c.candidates[0].values[0].source.source_id = 0;
        assert!(c.validate().is_err());
        let mut c = contract();
        c.candidates[0].values[0].field = "uncited extra".into();
        assert!(c.validate().is_err());
        let mut c = contract();
        let other = WorkComparisonValueV1 {
            value: "1 TB".into(),
            ..c.candidates[0].values[0].clone()
        };
        c.candidates[0].values.push(other);
        assert!(c.validate().is_err());
        for url in [
            "file:///etc/hosts",
            "http://vendor.com/",
            "https://secret@vendor.com/item",
        ] {
            let mut c = contract();
            c.candidates[0].url = url.into();
            assert!(c.validate().is_err());
        }
    }

    #[test]
    fn old_steps_decode_and_malformed_purposes_and_site_offers_are_refused() {
        use crate::work::runtime::{WorkLocalStepV1, WorkReadFailure, WorkStepKindV1};
        let old: WorkLocalStepV1 = serde_json::from_str("{}").unwrap();
        assert!(old.validate(&WorkStepKindV1::Publish).is_ok());
        let mut local = WorkLocalStepV1 {
            purpose: Some(WorkReadPurposeV1 {
                intent: "First line\nHidden line".into(),
                field: "price".into(),
            }),
            ..Default::default()
        };
        assert!(local
            .validate(&WorkStepKindV1::Search {
                query: "price".into()
            })
            .is_err());
        local.purpose = None;
        local.continuation = Some(WorkContinuationV1::OpenSite {
            site: "allegro.pl/path".into(),
            reason: WorkReadFailure::Challenge,
        });
        let finish = WorkStepKindV1::Finish {
            answered: false,
            budget_ended: false,
            followups: vec![],
            title: None,
        };
        assert!(local.validate(&finish).is_err());
        local.continuation = Some(WorkContinuationV1::OpenSite {
            site: "allegro.pl".into(),
            reason: WorkReadFailure::Challenge,
        });
        assert!(local.validate(&finish).is_ok());
        assert!(local.validate(&WorkStepKindV1::Publish).is_err());
    }
}
