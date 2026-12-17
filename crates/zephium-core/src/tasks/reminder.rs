use super::Date;
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reminder {
    At { date: Date, time: String },
    BeforeDue { minutes: u16 },
}
impl Reminder {
    pub fn validate(&self, due_time: Option<&str>) -> bool {
        match self {
            Self::At { time, .. } => crate::resources::valid_time(time),
            Self::BeforeDue { minutes } => {
                *minutes <= 10080 && due_time.is_some_and(crate::resources::valid_time)
            }
        }
    }
}
