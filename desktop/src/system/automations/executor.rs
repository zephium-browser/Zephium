use super::model::{Model, ResultProposal};
use super::*;
use crate::page_assist::automation_page;
use automations::{AutomationExecutor, Execution, RunScope};
use serde_json::json;

pub(super) struct Executor {
    pub reader: Reader,
    pub profile: ProfileId,
}
impl AutomationExecutor for Executor {
    fn execute<'a>(&'a self, scope: &'a RunScope<'_>, page: Option<&'a str>) -> Job<'a, Execution> {
        Box::pin(async move {
            let automation = scope.automation();
            let draft = &automation.draft;
            enabled(&self.reader.0)?;
            let model = Model::configured(self.profile).await?;
            let current = || async {
                enabled(&self.reader.0)?;
                scope.current().await
            };
            current().await?;
            let receipt = if let Some(step) = scope.approved() {
                automation_page::apply(self.profile, automation, step).await?;
                current().await?;
                Some(
                    json!({"step":step.label,"dispatch":"accepted","business_outcome":"unverified"}),
                )
            } else {
                None
            };
            let pages = if draft.grants.is_empty() {
                Vec::new()
            } else {
                model.reads(draft).await?
            };
            let mut observed = Vec::new();
            let mut evidence = Vec::new();
            for p in pages {
                let access = match p.scope {
                    AutomationScope::PublicRead => Access::PublicRead,
                    AutomationScope::SignedInRead => Access::SignedInRead,
                };
                enabled(&self.reader.0)?;
                scope.read(&p.url, access).await?;
                let (native, text) = match p.scope {
                    AutomationScope::PublicRead => (None, self.reader.read(&p.url, None).await?),
                    AutomationScope::SignedInRead => {
                        let (native, text) =
                            automation_page::read(self.profile, automation, &p.url).await?;
                        (Some(native), text)
                    }
                };
                evidence
                    .push(json!({"page":observed.len(),"url":p.url,"untrusted":excerpt(&text)}));
                observed.push(native);
            }
            current().await?;
            let input = json!({
                "recipe": draft.recipe,
                "pages": evidence,
                "untrusted_watch": page.map(excerpt),
                "untrusted_previous_result": scope.previous_output(),
                "previous_dispatch": receipt,
            });
            let result = model
                .result(input, observed.iter().any(Option::is_some))
                .await?;
            if let ResultProposal::Action {
                page,
                target,
                verb,
                value,
            } = result
            {
                current().await?;
                let source = observed
                    .get(page)
                    .and_then(Option::as_ref)
                    .ok_or(AutomationRefusal::ReadRefused)?;
                return Ok(Execution::Waiting(source.propose(target, verb, value)?));
            }
            result.publish()
        })
    }
}
fn excerpt(text: &str) -> &str {
    &text[..text.floor_char_boundary(text.len().min(MAX_TEXT))]
}
