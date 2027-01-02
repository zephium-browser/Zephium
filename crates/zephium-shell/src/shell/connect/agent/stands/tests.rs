use super::*;
use crate::shell::bench::{run, Bench};
use crate::shell::rows::tests::draw;

/// Three things asked on one canvas, the last of them at hand.
fn asked(b: &mut Bench) -> anyhow::Result<Vec<(p::ResourceId, CardId)>> {
    let mut runs = Vec::new();
    for _ in 0..3 {
        let made = b.read(|s| s.store.link.made_up_run());
        let run = made.ok_or_else(|| anyhow::anyhow!("no run"))?.0.run;
        b.settle(|_| true, |s| s.store.state.runs.entries.contains_key(&run))?;
        runs.push(run);
    }
    b.update(|s, w, cx| {
        let asked = runs.into_iter().map(|run| (run, CardId::generate()));
        let asked: Vec<_> = asked.collect();
        // Made in one moment they have no order of their own.
        let mut groups = [(); 3].map(|()| p::GroupId::generate());
        groups.sort_by_key(|group| group.bytes());
        let state = Arc::make_mut(&mut s.store.state);
        let canvas = Arc::make_mut(&mut state.canvas);
        for (n, (run, id)) in asked.iter().enumerate() {
            let card = p::Card {
                id: *id,
                kind: p::CardKind::AgentSession(*run),
                title: format!("Question {n}"),
                origin: p::Origin::Field,
                group: groups[n],
                bounds: p::Bounds {
                    x: 0,
                    y: 0,
                    width: 400,
                    height: 300,
                },
                placed_by: p::PlacedBy::System,
                open: false,
                changed: n as i64,
            };
            Arc::make_mut(&mut canvas.run_cards).insert(*id, card);
            let runs = Arc::make_mut(&mut state.runs);
            if let Some(row) = runs.entries.get_mut(run).map(Arc::make_mut) {
                (row.live, row.words) = (n == 0, format!("Question {n}"));
                if n > 0 {
                    row.state = p::TaskState::Done;
                }
            }
        }
        let last = asked[2].0;
        s.select_agent(last, w, cx);
        s.near_searches_anew(cx);
        s.settle_rows(cx);
        asked
    })
}

fn all(s: &Shell, asked: &[(p::ResourceId, CardId)]) -> Vec<Rect> {
    let laid = |(_, card): &(_, CardId)| s.rows.laid.things.get(&canvas_id(*card)).copied();
    asked.iter().filter_map(laid).collect()
}

#[test]
fn every_question_stands_in_its_row() -> anyhow::Result<()> {
    run(|b| {
        let asked = asked(b)?;
        // What each takes is known once it was drawn.
        draw(b)?;
        b.update(|s, w, cx| {
            s.settle_rows(cx);
            let before = all(s, &asked);
            assert_eq!(before.len(), 3, "each has a place of its own");
            assert!(before[0].end().y <= before[1].origin.y);
            assert!(before[1].end().y <= before[2].origin.y);
            assert_eq!(s.answer_at_hand(), Some(asked[2].0));
            for (n, (run, _)) in asked.iter().enumerate().take(2) {
                let layer = s.stood_run(*run).unwrap_or_else(|| panic!("{n} is gone"));
                let question = layer.read(cx).question.as_ref();
                let words = question.map(|q| q.words.to_string());
                assert_eq!(words, Some(format!("Question {n}")));
            }

            // One that is meant comes to hand where it stands.
            s.select_agent(asked[0].0, w, cx);
            s.settle_rows(cx);
            assert_eq!(s.answer_at_hand(), Some(asked[0].0));
            assert!(s.stood_run(asked[2].0).is_some(), "the last one stays");
            assert_eq!(s.answer_layers().count(), 3);
            assert_eq!(all(s, &asked), before, "and nothing moves");

            // A new question leaves all of them there.
            s.take_to_hand(None, cx);
            s.connected.agent.key = None;
            s.follow_stands(cx);
            assert_eq!(s.answer_layers().count(), 4);
        })
    })
}

#[test]
fn one_that_works_beside_goes_on_being_told() -> anyhow::Result<()> {
    run(|b| {
        let asked = asked(b)?;
        b.update(|s, _, cx| {
            let (run, _) = asked[0];
            let plan = |s: &Shell, cx: &gpui::App| {
                let layer = s.stood_run(run)?.read(cx);
                Some(layer.question.as_ref()?.plan.len())
            };
            assert_eq!(plan(s, cx), Some(0));
            let state = Arc::make_mut(&mut s.store.state);
            let runs = Arc::make_mut(&mut state.runs);
            if let Some(row) = runs.entries.get_mut(&run).map(Arc::make_mut) {
                row.plan = vec!["Look at the makers".into()];
            }
            s.follow_stands(cx);
            assert_eq!(plan(s, cx), Some(1));
        })
    })
}

/// What it read stays with it where there will never be an answer, and leaves
/// the canvas again for one that goes on.
#[test]
fn a_stopped_run_shows_what_it_had_read() -> anyhow::Result<()> {
    run(|b| {
        let asked = asked(b)?;
        b.update(|s, _, cx| {
            let (run, session) = asked[1];
            let page = CardId::generate();
            let turn = |s: &mut Shell, live: bool| {
                let state = Arc::make_mut(&mut s.store.state);
                let runs = Arc::make_mut(&mut state.runs);
                let row = runs.entries.get_mut(&run).map(Arc::make_mut);
                let row = row.unwrap_or_else(|| panic!("no run"));
                (row.live, row.answer, row.document) = (live, None, None);
                row.state = match live {
                    true => p::TaskState::Running,
                    false => p::TaskState::Waiting,
                };
            };
            let state = Arc::make_mut(&mut s.store.state);
            let canvas = Arc::make_mut(&mut state.canvas);
            let group = canvas.run_cards[&session].group;
            let card = p::Card {
                id: page,
                kind: p::CardKind::Page(zephium_core::ids::ItemId::generate()),
                title: "Cameras".into(),
                origin: p::Origin::Agent(session),
                group,
                bounds: canvas.run_cards[&session].bounds,
                placed_by: p::PlacedBy::System,
                open: false,
                changed: 9,
            };
            let mut cards = canvas.cards.to_vec();
            cards.push(Arc::new(card));
            canvas.cards = cards.into();
            Arc::make_mut(&mut canvas.bindings).anonymous.insert(page);

            let lies = |s: &Shell, cx: &gpui::App| s.canvas.read(cx).lies(canvas_id(page));
            turn(s, true);
            s.settle_rows(cx);
            assert!(lies(s, cx).is_none(), "it is read for the answer");
            turn(s, false);
            s.settle_rows(cx);
            let to = s.rows.laid.things.get(&canvas_id(page)).copied();
            assert!(to.is_some());
            assert_eq!(lies(s, cx), to, "it stands beside the question");
            turn(s, true);
            s.settle_rows(cx);
            assert!(lies(s, cx).is_none(), "nothing is drawn where it was");
        })
    })
}
