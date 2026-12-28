use super::*;
use zephium_host::documents::Problem;

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Coastal Rail ticket.pdf");
    // Make the same ticket as the PC exercise, without opening a native view.
    let script = include_str!("../../../../../scripts/document-fixtures.py");
    let status = std::process::Command::new(if cfg!(windows) { "python" } else { "python3" })
        .args([
            "-I",
            "-c",
            &format!("__name__='fixtures'\n{script}\nimport sys\nticket(Path(sys.argv[1]))"),
        ])
        .arg(&path)
        .status()?;
    anyhow::ensure!(status.success(), "Could not create ticket");
    shots.bench.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        s.open_document(path, (0, 0));
    })?;
    shots
        .bench
        .settle(|_| true, |s| s.open_page_id().is_some())?;
    let id = shots
        .bench
        .read(|s| s.open_page_id())
        .ok_or_else(|| anyhow::anyhow!("No ticket"))?;
    shots.bench.update(|s, w, cx| s.leave_card(true, w, cx))?;
    shots
        .bench
        .settle(|_| true, |s| s.board.borrow().media.picture(id).is_some())?;
    shots.take("cover")?;
    shots.bench.update(|s, w, cx| s.open(id, w, cx))?;
    shots.bench.update(|s, w, cx| {
        s.pretend_page(id, Default::default(), Default::default(), cx);
        let _ = s.ask_pdf(id, 1, w, cx);
    })?;
    shots.take("after-typing")?;
    shots
        .bench
        .update(|s, _, cx| s.answer(crate::shell::ask::Answer::Cancel, cx))?;
    shots.take("opening")?;
    for (name, error) in [
        ("missing", Problem::Missing),
        ("offline", Problem::Offline),
        ("broken", Problem::Invalid),
        ("unreadable", Problem::Unreadable),
    ] {
        shots.bench.update(|s, _, cx| {
            s.pretend_page(
                id,
                zephium_host::contract::PageState {
                    failed: true,
                    document_error: Some(error),
                    ..Default::default()
                },
                Default::default(),
                cx,
            )
        })?;
        shots.take(name)?;
    }
    #[cfg(all(debug_assertions, feature = "check-app"))]
    {
        shots.bench.update(|s, _, cx| {
            s.pretend_page(id, Default::default(), Default::default(), cx);
            s.front.check_menu += 1;
        })?;
        shots.take("controls")?;
    }
    Ok(())
}
