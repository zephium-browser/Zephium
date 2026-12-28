//! What a task gives to the agent it is given to: its name, its notes, the
//! steps that are still open and the things that belong to it. The person saw
//! each of them before, and may have left some out.

use zephium_core::product::{Along, Doer, Task};

/// So much of the notes goes along. The rest is still in the task.
pub const NOTES: usize = 12_000;
/// And so much altogether.
const ALL: usize = 15_000;

/// The agent a task was given to.
pub fn agent(doer: &Doer) -> Option<zephium_agents::Provider> {
    match doer {
        Doer::Coding { agent, .. } => serde_json::from_str(agent).ok(),
        _ => None,
    }
}

/// Whether the folder sets this agent up in a way of its own.
pub fn brings(agent: &str, folder: &std::path::Path) -> bool {
    let provider = serde_json::from_str(agent);
    provider.is_ok_and(|p| zephium_agents::brings(folder, &p))
}

/// Where a page is, without the rest of its address.
pub fn site(url: &str) -> String {
    let url = url::Url::parse(url).ok();
    let host = url.as_ref().and_then(|u| u.host_str());
    host.unwrap_or("a page")
        .trim_start_matches("www.")
        .to_owned()
}

/// The passage it was noted from. Another agent is told the site, as with every
/// page, not the address.
pub fn noted(task: &Task, without: &[Along]) -> Option<String> {
    let from = task.context.source.as_ref()?;
    (!from.quote.is_empty() && !without.contains(&Along::Source))
        .then(|| format!("Noted from {}: “{}”", site(&from.url), from.quote))
}

/// The words for it, all of them the person's own.
pub fn words(task: &Task, without: &[Along]) -> String {
    let mut out = task.title.trim().to_owned();
    let notes = task.notes.trim();
    if !notes.is_empty() && !without.contains(&Along::Notes) {
        out.push_str("\n\n");
        out.push_str(&notes[..notes.floor_char_boundary(NOTES)]);
        if notes.len() > NOTES {
            out.push_str("\n(The notes go on.)");
        }
    }
    let open = task.plan.steps.iter().filter(|s| !s.completed);
    let open: Vec<_> = open.map(|s| format!("- {}", s.title.trim())).collect();
    if !open.is_empty() && !without.contains(&Along::Steps) {
        out.push_str("\n\nSteps:");
        for (n, step) in open.iter().enumerate() {
            if out.len() + step.len() > ALL {
                out.push_str(&format!("\n(And {} more steps.)", open.len() - n));
                break;
            }
            out.push('\n');
            out.push_str(step);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::product::{Owner, PagePlace, ResourceId, TaskContext, TaskPlan, TaskState};
    use zephium_core::tasks::TaskStep;

    #[test]
    fn what_was_left_out_is_not_told() {
        let step = |title: &str, completed| TaskStep {
            id: ResourceId::generate().to_string(),
            title: title.into(),
            completed,
        };
        let task = Task {
            plan: Box::new(TaskPlan {
                steps: vec![step("Read it", true), step("Sort it", false)],
                ..Default::default()
            }),
            id: ResourceId::generate(),
            title: "Sort the list".into(),
            notes: "é".repeat(NOTES),
            due: None,
            due_time: None,
            deadline: None,
            repeat: None,
            project: None,
            context: TaskContext {
                owner: Owner::Person,
                workspace: None,
                cards: vec![],
                source: None,
                watch: None,
            },
            state: TaskState::Ready,
            run: false,
            review: false,
        };
        let all = words(&task, &[]);
        assert!(all.starts_with("Sort the list\n\né") && all.ends_with("Steps:\n- Sort it"));
        assert!(all.len() < 16_384 && !all.contains("Read it"));
        let none = words(&task, &[Along::Notes, Along::Steps]);
        assert_eq!(none, "Sort the list");
        let mut task = task;
        task.context.source = Some(PagePlace {
            url: "https://www.example.org/a?key=1".into(),
            selector: String::new(),
            quote: "Newest first".into(),
        });
        let told = noted(&task, &[]).unwrap();
        assert_eq!(told, "Noted from example.org: “Newest first”");
        assert_eq!(noted(&task, &[Along::Source]), None);
    }
}
