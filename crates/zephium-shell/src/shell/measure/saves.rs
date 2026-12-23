//! One clock across the UI, the profile writer and the UI reply callback.
use super::{
    fresh, m, places, AsyncWindowContext, Bounds, Duration, Instant, Intent, Result, Shell,
    WeakEntity,
};
use anyhow::{ensure, Context as _};
use futures_util::future::{join_all, select, Either};
use m::Ask;

struct Save {
    pressed: Instant,
    replied: Instant,
    phases: [Duration; 4],
}

// Submit a whole burst in one foreground turn. Each callback belongs to one
// ticket. A changed projection or an empty queue cannot stand in for a reply.
async fn submit(
    shell: &WeakEntity<Shell>,
    cx: &mut AsyncWindowContext,
    edits: Vec<Ask>,
) -> Result<Vec<Save>> {
    let replies = shell.update(cx, |s, _| {
        let mut replies = Vec::with_capacity(edits.len());
        for edit in edits {
            let (send, receive) = tokio::sync::oneshot::channel();
            let pressed = Instant::now();
            s.then(edit, move |_, done, _, _| {
                let replied = Instant::now();
                let _ = send.send(done.and_then(|d| d.timing).map(|t| Save {
                    pressed,
                    replied,
                    phases: [
                        t.begin - pressed,
                        t.committing - t.begin,
                        t.committed - t.committing,
                        replied - t.committed,
                    ],
                }));
            });
            replies.push(receive);
        }
        replies
    })?;
    let timeout = cx.background_executor().timer(Duration::from_secs(60));
    let Either::Left((results, _)) = select(join_all(replies), timeout).await else {
        anyhow::bail!("save replies timed out")
    };
    results
        .into_iter()
        .map(|r| r?.context("missing durable save receipt"))
        .collect()
}

async fn one(shell: &WeakEntity<Shell>, cx: &mut AsyncWindowContext, edit: Ask) -> Result<Save> {
    submit(shell, cx, vec![edit])
        .await?
        .pop()
        .context("missing save")
}

fn note(n: usize) -> Ask {
    Ask::Note {
        note: None,
        text: format!("Note {n} for the weekly review").into(),
    }
}

pub(super) async fn run(shell: &WeakEntity<Shell>, cx: &mut AsyncWindowContext) -> Result<()> {
    ensure!(std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--temporary"));
    ensure!(shell.read_with(cx, |s, _| s.store.link.temporary && !s.store.link.private)?);
    fresh(shell, cx).await?;
    let mut samples = Vec::with_capacity(60);
    for n in 1..=20 {
        // Create a different unticked task for each press, outside the sample.
        let task = shell.read_with(cx, |s, _| {
            s.written_task(
                &places::Written {
                    title: format!("Review note {n}"),
                    ..Default::default()
                },
                false,
            )
        })?;
        let id = task.id;
        one(shell, cx, Ask::Edit(Intent::SaveTask(Box::new(task)))).await?;
        samples.push(("note", one(shell, cx, note(n)).await?));
        let (card, bounds) = shell
            .read_with(cx, |s, _| {
                let card = s.cards().first()?;
                Some((
                    card.id,
                    Bounds {
                        x: card.bounds.x + 32,
                        ..card.bounds
                    },
                ))
            })?
            .context("missing card")?;
        let place = Ask::Place(vec![(card, bounds)]);
        samples.push(("move", one(shell, cx, place).await?));
        ensure!(shell.read_with(cx, |s, _| {
            s.cards().len() == n && s.card(card).is_some_and(|c| c.bounds == bounds)
        })?);
        let tick = Ask::Edit(Intent::Complete(id));
        samples.push(("tick", one(shell, cx, tick).await?));
    }
    let burst = submit(shell, cx, (21..=60).map(note).collect()).await?;
    ensure!(burst.len() == 40 && shell.read_with(cx, |s, _| s.cards().len() == 60)?);
    let last = burst
        .iter()
        .map(|s| s.replied)
        .max()
        .context("empty burst")?;
    for (kind, save) in samples {
        let [queue, transaction, commit, reply] = save.phases.map(|d| d.as_nanos());
        let total = (save.replied - save.pressed).as_nanos();
        println!("MEASURE save {kind} {total} {queue} {transaction} {commit} {reply}");
    }
    println!("MEASURE saves 40 {}", (last - burst[0].pressed).as_nanos());
    Ok(())
}
