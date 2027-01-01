use std::sync::Arc;
use zephium_core::work::{model::*, runtime::*};
/// A resolved model and its ready client.
#[derive(Clone)]
pub struct LeadModel {
    pub entry: WorkModelEntry,
    pub client: Arc<dyn WorkModelClient>,
    /// The stronger one, which weighs and writes.
    pub page: Option<Arc<LeadModel>>,
    /// Nobody new sees what that one is given: the same provider, from the
    /// same catalogue, behind the same address and key. It is settled once,
    /// where both are found, and where it isn't known it is not so.
    pub same_house: bool,
}
/// Per million tokens, in micro-USD, when the catalog has no price.
const UNPRICED: WorkModelPrice = WorkModelPrice {
    input: 15_000_000,
    cached_input: 1_500_000,
    output: 60_000_000,
};

/// Tokens a call bills: fresh input and output. Cached input is charged in
/// the cost at its own price but not counted against the token limit.
pub(crate) fn usage(entry: &WorkModelEntry, usage: WorkModelUsage) -> WorkUsage {
    let cached = usage.cached_input_tokens.min(usage.input_tokens);
    let fresh = usage.input_tokens - cached;
    let tokens = fresh.saturating_add(usage.output_tokens);
    let (cost, accounting) = match (usage.cost_micros, &entry.price) {
        _ if entry.is_free_compatible() => (0, WorkUsageAccounting::Exact),
        (Some(cost), _) => (cost, WorkUsageAccounting::Exact),
        (None, Some(price)) => (
            priced(price, fresh, cached, usage.output_tokens),
            WorkUsageAccounting::Exact,
        ),
        (None, None) => (
            priced(&UNPRICED, fresh, cached, usage.output_tokens),
            WorkUsageAccounting::ConservativeReservation,
        ),
    };
    WorkUsage {
        model_tokens: u32::try_from(tokens).unwrap_or(u32::MAX),
        cost_micro_usd: u32::try_from(cost).unwrap_or(u32::MAX),
        operations: 1,
        accounting,
    }
}
fn priced(price: &WorkModelPrice, fresh: u64, cached: u64, output: u64) -> u64 {
    let part = |tokens: u64, rate: u64| (u128::from(tokens) * u128::from(rate)).div_ceil(1_000_000);
    u64::try_from(
        part(fresh, price.input) + part(cached, price.cached_input) + part(output, price.output),
    )
    .unwrap_or(u64::MAX)
}
#[cfg(test)]
mod tests {
    use super::*;

    fn entry(price: Option<WorkModelPrice>) -> WorkModelEntry {
        WorkModelEntry {
            id: "openai/gpt-6".into(),
            model: WorkModelRef {
                provider: WorkModelProvider::OpenAi,
                wire: WorkModelWire::OpenAiResponses,
                model: "gpt-6".into(),
            },
            display_name: "GPT-6".into(),
            roles: vec![WorkModelRole::Lead],
            recommended: true,
            context_window: 400_000,
            max_output: 32_000,
            supports: WorkModelSupports {
                tools: true,
                vision: true,
                prompt_cache: true,
                reasoning: true,
                native_search: true,
            },
            price,
        }
    }

    #[test]
    fn local_calls_never_charge_and_mixed_calls_keep_paid_usage() {
        let mut local = entry(Some(WorkModelPrice {
            input: 0,
            cached_input: 0,
            output: 0,
        }));
        local.model.provider = WorkModelProvider::Compatible;
        let reported = WorkModelUsage {
            input_tokens: 1000,
            output_tokens: 100,
            cost_micros: Some(9000),
            ..Default::default()
        };
        let free = usage(&local, reported);
        assert_eq!(free.cost_micro_usd, 0);
        assert_eq!(free.model_tokens, 1100);
        assert_eq!(free.accounting, WorkUsageAccounting::Exact);
        let paid = usage(&entry(None), reported);
        assert_eq!(free.cost_micro_usd + paid.cost_micro_usd, 9000);
    }

    #[test]
    fn cached_input_is_priced_but_not_counted_against_the_token_limit() {
        let price = WorkModelPrice {
            input: 2_000_000,
            cached_input: 200_000,
            output: 8_000_000,
        };
        let used = usage(
            &entry(Some(price)),
            WorkModelUsage {
                input_tokens: 10_000,
                cached_input_tokens: 8_000,
                cache_write_input_tokens: 0,
                output_tokens: 500,
                reasoning_tokens: 0,
                cost_micros: None,
            },
        );
        assert_eq!(used.model_tokens, 2_500);
        assert_eq!(used.cost_micro_usd, 4_000 + 1_600 + 4_000);
        assert_eq!(used.accounting, WorkUsageAccounting::Exact);
        let unpriced = usage(
            &entry(None),
            WorkModelUsage {
                input_tokens: 1_000,
                cached_input_tokens: 0,
                cache_write_input_tokens: 0,
                output_tokens: 100,
                reasoning_tokens: 0,
                cost_micros: None,
            },
        );
        assert_eq!(
            unpriced.accounting,
            WorkUsageAccounting::ConservativeReservation
        );
        assert_eq!(unpriced.cost_micro_usd, 15_000 + 6_000);
    }
}
