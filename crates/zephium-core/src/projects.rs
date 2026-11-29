use crate::{
    ids::{ResourceId, SpaceId},
    resources::valid_sort_key,
    tasks::Date,
};
pub type ProjectId = ResourceId;
pub const MAX_PROJECTS: usize = 512;
pub const MAX_AREA_PROJECTS: usize = 128;
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy, Default)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ProjectState {
    Planned,
    #[default]
    Active,
    Paused,
    Done,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ProjectDraft {
    pub area: SpaceId,
    pub title: String,
    pub goal: String,
    pub state: ProjectState,
    pub start: Option<Date>,
    pub target: Option<Date>,
    pub sort_key: Option<String>,
}
impl ProjectDraft {
    pub fn validate(&self) -> bool {
        valid_title(&self.title)
            && valid_goal(&self.goal)
            && !matches!((self.start,self.target),(Some(a),Some(b)) if a>b)
            && self.sort_key.as_deref().is_none_or(valid_sort_key)
    }
}
fn valid_title(s: &str) -> bool {
    !s.is_empty() && s == s.trim() && s.len() <= 1024 && !s.contains('\0')
}
fn valid_goal(s: &str) -> bool {
    s.len() <= 1024 && !s.contains(['\n', '\r', '\0'])
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub id: ProjectId,
    #[serde(flatten)]
    pub draft: ProjectDraft,
    #[serde(with = "crate::tasks::decimal")]
    #[cfg_attr(feature="ipc-types",specta(type=String))]
    pub revision: u64,
    pub trashed: bool,
    #[serde(with = "crate::tasks::decimal")]
    #[cfg_attr(feature="ipc-types",specta(type=String))]
    pub created_at: i64,
    #[serde(with = "crate::tasks::decimal")]
    #[cfg_attr(feature="ipc-types",specta(type=String))]
    pub updated_at: i64,
}
impl std::ops::Deref for Project {
    type Target = ProjectDraft;
    fn deref(&self) -> &Self::Target {
        &self.draft
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ProjectSummary {
    pub project: Project,
    pub open: u32,
    pub done: u32,
    pub needs_you: u32,
    pub running: u32,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "field", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProjectField {
    Title {
        value: String,
    },
    Goal {
        value: String,
    },
    State {
        value: ProjectState,
    },
    Dates {
        start: Option<Date>,
        target: Option<Date>,
    },
    Position {
        sort_key: Option<String>,
    },
    Area {
        area: SpaceId,
    },
}
impl ProjectField {
    pub fn valid_set(fields: &[Self]) -> bool {
        !fields.is_empty()
            && fields.len() <= 6
            && fields.iter().enumerate().all(|(i, f)| {
                !fields[..i]
                    .iter()
                    .any(|other| std::mem::discriminant(f) == std::mem::discriminant(other))
                    && match f {
                        Self::Title { value } => valid_title(value),
                        Self::Goal { value } => valid_goal(value),
                        Self::Dates {
                            start: Some(a),
                            target: Some(b),
                        } => a <= b,
                        Self::Position { sort_key } => {
                            sort_key.as_deref().is_none_or(valid_sort_key)
                        }
                        _ => true,
                    }
            })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_bounds() {
        let mut d = ProjectDraft {
            area: 1.into(),
            title: "Ship".into(),
            goal: "".into(),
            state: ProjectState::Active,
            start: Date::new(2026, 2, 2),
            target: Date::new(2026, 2, 1),
            sort_key: None,
        };
        assert!(!d.validate());
        d.start = None;
        assert!(d.validate());
        d.goal = "first\nsecond".into();
        assert!(!d.validate());
        assert!(!ProjectField::valid_set(&[ProjectField::Title {
            value: " a ".into()
        }]));
    }
}
