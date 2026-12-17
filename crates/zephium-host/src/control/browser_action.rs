use zephium_agentic::{
    SemanticActionIntent, SemanticActionProposal, SemanticActionText, SemanticActivation,
    SemanticEffectClass, SemanticObservation, SemanticPressKey, SemanticRole, SemanticScrollAmount,
    SemanticScrollDirection, SemanticSensitivity, SemanticSettleBudget, SemanticState,
    SemanticVerification, SemanticWaitCondition,
};
use zephium_control::catalog::{
    browser::{BrowserKey, PageInput, Verdict, VerdictReason},
    types::ElementRef,
};

use super::{browser_native::ActionFailure, browser_projection::Observation};

const SETTLE_MILLIS: u32 = 3000;

pub(super) fn recipe(
    input: &PageInput,
    baseline: &Observation,
    current: &SemanticObservation,
    local_edits: bool,
) -> Result<(SemanticActionProposal, SemanticEffectClass), ActionFailure> {
    let source_node = |reference: &ElementRef| {
        let id = baseline.reference(reference).map_err(|_| stale())?;
        current
            .corresponding_node(&baseline.tree, id)
            .ok_or_else(stale)
    };
    let default_target = |reference: Option<&ElementRef>| match reference {
        Some(reference) => source_node(reference),
        None => current
            .frames()
            .first()
            .and_then(|frame| frame.nodes().first())
            .filter(|node| node.role() == SemanticRole::Document)
            .ok_or_else(stale),
    };
    if let Some(target) = primary_reference(input) {
        let node = source_node(target)?;
        if node.states().contains(SemanticState::Disabled) {
            return Err(ActionFailure(
                Verdict::NotDispatched,
                VerdictReason::Disabled,
            ));
        }
        if node.sensitivity() != SemanticSensitivity::Public {
            return Err(blocked());
        }
    }
    let (intent, effect, verification) = match input {
        PageInput::Scroll { reference, x, y } => {
            if *x != 0 && *y != 0 {
                return Err(unsupported());
            }
            let direction = match (*x, *y) {
                (0, n) if n < 0 => SemanticScrollDirection::Up,
                (0, _) => SemanticScrollDirection::Down,
                (n, _) if n < 0 => SemanticScrollDirection::Left,
                _ => SemanticScrollDirection::Right,
            };
            let amount = match x.unsigned_abs().max(y.unsigned_abs()) {
                0..=100 => SemanticScrollAmount::Line,
                101..=400 => SemanticScrollAmount::HalfPage,
                _ => SemanticScrollAmount::Page,
            };
            (
                SemanticActionIntent::Scroll {
                    target: default_target(reference.as_ref())?.reference(),
                    direction,
                    amount,
                },
                SemanticEffectClass::Read,
                SemanticVerification::ScrollPositionChanged,
            )
        }
        PageInput::Click { reference } => {
            let node = source_node(reference)?;
            if node.activation() != Some(SemanticActivation::Disclosure) {
                return Err(blocked());
            }
            (
                SemanticActionIntent::Click {
                    target: node.reference(),
                },
                SemanticEffectClass::Read,
                SemanticVerification::TargetState {
                    state: SemanticState::Expanded,
                    present: !node.states().contains(SemanticState::Expanded),
                },
            )
        }
        PageInput::Fill { reference, text } if local_edits => {
            let node = source_node(reference)?;
            let value = SemanticActionText::try_new(text.as_str().into()).map_err(|_| blocked())?;
            (
                SemanticActionIntent::Fill {
                    target: node.reference(),
                    value,
                },
                SemanticEffectClass::LocalWrite,
                SemanticVerification::TargetValueMatchesInput,
            )
        }
        PageInput::Select { reference, option } if local_edits => {
            let target = source_node(reference)?.reference();
            let option = source_node(option)?;
            if option.sensitivity() != SemanticSensitivity::Public {
                return Err(blocked());
            }
            (
                SemanticActionIntent::Select {
                    target,
                    option: option.reference(),
                },
                SemanticEffectClass::LocalWrite,
                SemanticVerification::TargetSelectionMatchesOption,
            )
        }
        PageInput::Check { reference, checked } if local_edits => {
            let node = source_node(reference)?;
            if node
                .activation()
                .is_some_and(|activation| activation != SemanticActivation::Ordinary)
                || !matches!(node.role(), SemanticRole::Checkbox | SemanticRole::Radio)
                || node.states().contains(SemanticState::Checked) == *checked
            {
                return Err(unsupported());
            }
            (
                SemanticActionIntent::Click {
                    target: node.reference(),
                },
                SemanticEffectClass::LocalWrite,
                SemanticVerification::TargetState {
                    state: SemanticState::Checked,
                    present: *checked,
                },
            )
        }
        PageInput::Press {
            reference: Some(reference),
            key: BrowserKey::Escape,
        } => (
            SemanticActionIntent::Press {
                target: source_node(reference)?.reference(),
                key: SemanticPressKey::Escape,
            },
            SemanticEffectClass::Read,
            SemanticVerification::PageChanged,
        ),
        PageInput::Fill { .. }
        | PageInput::Select { .. }
        | PageInput::Check { .. }
        | PageInput::Press { .. } => return Err(blocked()),
        PageInput::Hover { .. } | PageInput::Drag { .. } | PageInput::Upload { .. } => {
            return Err(unsupported())
        }
    };
    let budget = SemanticSettleBudget::try_new(SETTLE_MILLIS).map_err(|_| unsupported())?;
    let proposal = SemanticActionProposal::try_new(
        intent,
        effect,
        SemanticWaitCondition::Immediate,
        verification,
        budget,
    )
    .map_err(|_| unsupported())?;
    Ok((proposal, effect))
}

pub(super) fn primary_reference(input: &PageInput) -> Option<&ElementRef> {
    match input {
        PageInput::Click { reference }
        | PageInput::Fill { reference, .. }
        | PageInput::Select { reference, .. }
        | PageInput::Check { reference, .. }
        | PageInput::Hover { reference }
        | PageInput::Upload { reference, .. } => Some(reference),
        PageInput::Press { reference, .. } | PageInput::Scroll { reference, .. } => {
            reference.as_ref()
        }
        PageInput::Drag { from, .. } => Some(from),
    }
}

fn stale() -> ActionFailure {
    ActionFailure(Verdict::NotDispatched, VerdictReason::StaleReference)
}

fn blocked() -> ActionFailure {
    ActionFailure(Verdict::Blocked, VerdictReason::ApprovalRequired)
}

pub(super) fn unsupported() -> ActionFailure {
    ActionFailure(Verdict::NotDispatched, VerdictReason::Unsupported)
}

pub(super) fn recovery(
    result: Verdict,
    reason: VerdictReason,
) -> zephium_control::catalog::browser::Recovery {
    use zephium_control::catalog::browser::Recovery;
    if result == Verdict::EffectUnconfirmed {
        return Recovery::InspectBeforeRetrying;
    }
    match reason {
        VerdictReason::Takeover | VerdictReason::ApprovalRequired => Recovery::WaitForPerson,
        VerdictReason::Unsupported => Recovery::ChooseSupportedOperation,
        _ => Recovery::Snapshot,
    }
}
