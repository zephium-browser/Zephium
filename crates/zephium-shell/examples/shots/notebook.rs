use super::*;
use zephium_core::{
    notes::{NoteCall, NoteResponse},
    time::*,
};
use zephium_host::product::Book;

pub(super) async fn seed(product: &Product) -> anyhow::Result<()> {
    for text in [
        "# Paper sizes\nCut four test sheets before Friday.",
        "# Gallery visit\nThe west wall catches the last light.",
        "# Places to print\nOpen studio on the first Saturday.",
        "# Winter exhibition\nThe first room is about **light**. Keep the two small prints together, with a little more air above them.\n\n> Start with the palest ink and work towards the shadows.\n[Printmaking](https://wiki.example/wiki/Printmaking)\n\n## Before the opening\n- [x] Reserve the press\n- [ ] Check the paper stock\n- [ ] Send the final dimensions to Mara\n\n---\n\nTry a second proof on *warm white* paper."
    ]{
        let answer=product.link.book(Book::Call(NoteCall::Create{request_id:zephium_core::ids::ResourceId::generate().to_string(),markdown:text.into()})).await.map_err(|_|anyhow::anyhow!("could not seed library"))?;
        anyhow::ensure!(matches!(answer,NoteResponse::Applied{..}));
    }
    Ok(())
}
pub(super) fn show(s: &mut Shell, n: u8, cx: &mut gpui::Context<Shell>) {
    if n < 4 {
        s.show_panel(
            Some(if n < 2 {
                places::Panel::Notes
            } else {
                places::Panel::Time
            }),
            cx,
        )
    }
    if n == 1 || n == 3 {
        s.split_panel(cx);
    }
    if n >= 2 {
        let buckets = [
            0, 0, 0, 0, 0, 0, 0, 4, 18, 37, 48, 23, 6, 16, 41, 17, 0, 0, 0, 0, 0, 0, 0, 0,
        ]
        .into_iter()
        .map(|m| BucketTime {
            browse_ms: m * 60000,
            work_ms: 0,
        })
        .collect();
        let sites = [
            ("wiki.example", 83),
            ("museum.example", 71),
            ("mail.example", 56),
        ]
        .map(|(site, m)| SiteTime {
            site: site.into(),
            spent_ms: m * 60000,
            opens: 2,
            series: vec![],
        })
        .to_vec();
        let options = FocusOptions {
            shut: vec![if n == 4 {
                "wiki.example".into()
            } else {
                "mail.example".into()
            }],
            breaks: true,
            goal: Some(60),
        };
        s.present_time(
            Overview {
                report: TimeReport {
                    buckets,
                    sites,
                    ..Default::default()
                },
                last_week: 184 * 60000,
                workspaces: vec![
                    ("Winter exhibition".into(), 190 * 60000),
                    ("Lisbon".into(), 20 * 60000),
                ],
                focused_today: 25 * 60000,
                options,
            },
            cx,
        );
        if n == 4 {
            s.start_focus(45, None, cx)
        }
    }
}
