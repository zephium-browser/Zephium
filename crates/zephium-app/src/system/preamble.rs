use zephium_core::tasks::{LinkKind, TaskDetail};

pub fn build<S>(task: &TaskDetail<S>, area: &str, rules: &str) -> String {
    let mut head = format!(
        "This is a task in Zephium.\nTask: {}\nArea: {}",
        task.row.title, area
    );
    if let Some(project) = &task.row.project {
        head.push_str(" · Project: ");
        head.push_str(&project.title);
    }
    head.push_str("\nNotes:\n");
    let tail = format!(
        "\nNext action: {}\nLinks:",
        task.row.next_action.as_deref().unwrap_or("none yet")
    );
    let rules = format!("\nRules for {area}, from the person:\n{rules}\nKeep this task's next action true with the zephium tool tasks_update (one line).\nWhen you wait on something, set state waiting with a next action that says what for.\nWhen you open a pull request, link it with tasks_link.");
    let room = (16384usize)
        .saturating_sub(head.len() + tail.len() + rules.len())
        .min(8192);
    head.push_str(
        &task.description[..task
            .description
            .floor_char_boundary(task.description.len().min(room))],
    );
    head.push_str(&tail);
    let urls = task.context.iter().map(|c| c.url.as_str()).chain(
        task.links
            .iter()
            .filter(|l| matches!(l.kind, LinkKind::Github | LinkKind::Page) && l.validate())
            .map(|l| l.target.as_str()),
    );
    for url in urls {
        if head.len() + 1 + url.len() + rules.len() <= 16384 {
            head.push('\n');
            head.push_str(url);
        }
    }
    head.push_str(&rules);
    head
}
