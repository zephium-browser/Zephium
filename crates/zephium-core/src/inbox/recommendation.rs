use super::*;
pub enum RecommendationBasis<'a> {
    Edit { inside_session_folder: bool },
    Command { provider_read_only: bool },
    Question { provider_option: Option<&'a str> },
    ControlConfirm { danger: bool },
    Interrupted,
    ProviderUnavailable,
    Finished,
    PullClosedUnmerged,
    ReviewRequested,
}
pub fn recommend(
    basis: RecommendationBasis<'_>,
    options: &[InboxOption],
    reason: &str,
) -> Option<Recommendation> {
    let option = options.iter().find(|o| match basis {
        RecommendationBasis::Edit {
            inside_session_folder: true,
        }
        | RecommendationBasis::Command {
            provider_read_only: true,
        } => {
            o.label == OptionLabel::Allow
                && o.class == AnswerClass::Affirm
                && o.batch_safe()
                && matches!(o.effect, InboxEffect::AgentAnswer { .. })
        }
        RecommendationBasis::Question {
            provider_option: Some(id),
        } => o.id == id && matches!(o.effect, InboxEffect::AgentAnswer { .. }),
        RecommendationBasis::ControlConfirm { danger: false } => {
            o.tone != Tone::Danger
                && matches!(o.effect, InboxEffect::ControlConfirm { allow: true, .. })
        }
        RecommendationBasis::Interrupted => matches!(o.effect, InboxEffect::ResumeAgent { .. }),
        RecommendationBasis::ProviderUnavailable => {
            matches!(o.effect, InboxEffect::OpenSettings { .. })
        }
        RecommendationBasis::Finished => o.effect == InboxEffect::AcceptResult,
        RecommendationBasis::PullClosedUnmerged => {
            matches!(o.effect, InboxEffect::TaskCancel { .. })
        }
        RecommendationBasis::ReviewRequested => o.effect == InboxEffect::MakeTaskFromUpdate,
        _ => false,
    })?;
    Some(Recommendation {
        option: option.id.clone(),
        reason: reason.chars().filter(|c| *c != '\0').take(200).collect(),
        by: match basis {
            RecommendationBasis::Question { .. } => RecommendedBy::Agent,
            RecommendationBasis::Edit { .. } | RecommendationBasis::Command { .. } => {
                RecommendedBy::Rules
            }
            _ => RecommendedBy::System,
        },
    })
}
