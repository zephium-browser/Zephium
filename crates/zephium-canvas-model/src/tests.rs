use super::*;

#[test]
fn pointer_stays_over_the_same_world_point_even_at_zoom_limits() {
    let area = Rect::new(240., 52., 1000., 800.);
    let pointer = Point::new(500., 755.);
    let mut camera = Camera::new(Point::new(-305., 995.), 0.5);
    let anchor = camera.world(pointer, area);
    for factor in [1.5, 50., 0.0001, 0., f32::NAN, 20.] {
        camera.zoom_at(pointer, area, factor);
        let delta = camera.screen(anchor, area) - pointer;
        assert!(delta.x.abs() < 0.005 && delta.y.abs() < 0.005);
    }
}

#[test]
fn near_content_and_detail_survive_small_reversals() {
    let mut index = SpatialIndex::default();
    let mut cull = Culling::default();
    let view = Rect::new(0., 0., 1000., 800.);
    for (id, x) in [(1, 100.), (2, 1900.), (3, 4100.)] {
        index.set(id, Rect::new(x, 100., 10., 10.));
    }
    assert_eq!(cull.update(&index, view, 0.55), [1]);
    assert_eq!(cull.near, [1, 2].into());
    assert_eq!(cull.detail, Detail::Simplified);
    for (x, z, detail) in [
        (2900., 0.49, Detail::Far),
        (4000., 0.55, Detail::Far),
        (4100., 0.61, Detail::Simplified),
    ] {
        index.set(2, Rect::new(x, 100., 10., 10.));
        cull.update(&index, view, z);
        assert_eq!(cull.near.contains(&2), x <= 4000.);
        assert_eq!(cull.detail, detail);
    }
}

#[test]
fn group_growth_pushes_a_chain_but_never_a_placed_card() {
    let mut layout = Layout::default();
    let size = Point::new(160., 110.);
    for id in 1..=7 {
        layout.open(id, None, size).unwrap();
    }
    let pinned = Rect::new(246., 210., 180., 110.);
    layout.place(5, pinned).unwrap();
    let before = layout.index();
    let child = layout.open(8, Some(1), size).unwrap();
    assert_eq!(child.origin, Point::new(184., 0.));
    let after = layout.index();
    for id in [2, 3] {
        assert!(after.rect(id).unwrap().origin.x > before.rect(id).unwrap().origin.x);
    }
    assert_eq!(before.rect(7), after.rect(7));
    let mut restored = Layout::restore(layout.groups().to_vec()).unwrap();
    for id in 9..=60 {
        let parent = Some(if id % 3 == 0 { 5 } else { 8 });
        let size = Point::new(80. + (id % 4) as f32 * 32., 90.);
        assert_eq!(
            layout.open(id, parent, size).unwrap(),
            restored.open(id, parent, size).unwrap()
        );
    }
    assert_eq!(layout, restored);
    assert_eq!(layout.index().rect(5), Some(pinned));
    let index = layout.index();
    for (id, r) in index.items() {
        assert_eq!(index.query(r), [id], "overlap at {id}");
    }
    let snapshot = layout.clone();
    assert!(layout.open(61, Some(1), Point::new(f32::NAN, 1.)).is_err());
    assert!(layout.place(5, Rect::default()).is_err());
    assert_eq!(layout, snapshot);
}

#[test]
fn a_search_map_grows_without_moving_anything_seen() {
    use search::{search_map, Arm, Body, SearchPlan, Spot, Way};
    let arm = |far, wide, body| Arm {
        media: false,
        far,
        wide,
        body,
        more: true,
    };
    let tall = Body::Rows(vec![220., 64., 64., 64.]);
    let pictures = Body::Mosaic {
        ratios: vec![1.8, 0.7, 1.3, 1.5, f32::NAN],
        wish: 104.,
    };
    let tiles = Body::Tiles {
        across: 3,
        height: 200.,
        count: 5,
    };
    let all = [
        arm(true, false, pictures),
        arm(false, false, tall.clone()),
        arm(true, false, tall),
        arm(false, true, tiles),
    ];
    for narrow in [false, true] {
        let mut seen: Vec<Rect> = Vec::new();
        for count in 0..=all.len() {
            let map = search_map(&SearchPlan {
                subject: 400.,
                compact: false,
                centered: false,
                local: 0,
                needs: 160.,
                parts: 4,
                part: 30.,
                arms: all[..count].to_vec(),
                narrow,
                past: 3,
                listed: 17,
                bottom: None,
                arriving: false,
            });
            let cells: Vec<Rect> = map
                .arms
                .iter()
                .flat_map(|a| std::iter::once(a.head).chain(a.cells.clone()).chain(a.more))
                .collect();
            assert_eq!(cells[..seen.len()], seen[..]);
            let things: Vec<Rect> = cells
                .iter()
                .copied()
                .chain([map.subject])
                .chain(map.needs)
                .chain(map.parts.clone())
                .chain(map.past.iter().map(|p| p.0))
                .collect();
            for (i, a) in things.iter().enumerate() {
                assert!(a.valid());
                for b in &things[i + 1..] {
                    assert!(!a.overlaps(*b), "{a:?} {b:?}");
                }
            }
            seen = cells;
        }
    }
    // A height limit on a portrait must not shorten the row or distort its last cell.
    let one = search::mosaic(&[0.65], 340., 104.);
    assert_eq!(one[0].end().x, 340.);
    let pair = search::mosaic(&[0.65, 0.65], 340., 104.);
    assert_eq!(pair[0].size, pair[1].size);
    assert_eq!(pair[1].end().x, 340.);
    // Every row of a mosaic ends at the same edge.
    let rows = search::mosaic(&[1.5, 1., 0.7, 2., 1.2, 1.2, 1.2], 340., 104.);
    for r in &rows {
        let end = rows
            .iter()
            .filter(|o| o.origin.y == r.origin.y)
            .map(|o| o.end().x)
            .fold(0., f32::max);
        assert!((end - 340.).abs() < 0.1);
    }
    let map = search_map(&SearchPlan {
        subject: 400.,
        compact: false,
        centered: false,
        local: 0,
        needs: 0.,
        parts: 2,
        part: 30.,
        arms: all[..3].to_vec(),
        narrow: false,
        past: 2,
        listed: 0,
        bottom: None,
        arriving: false,
    });
    let go = |from, way| map.next(from, way);
    assert_eq!(go(Spot::Subject, Way::Right), Spot::Cell(1, 0));
    assert_eq!(go(Spot::Subject, Way::Up), Spot::Past(0));
    assert_eq!(go(Spot::Past(0), Way::Right), Spot::Past(1));
    assert_eq!(go(Spot::Past(0), Way::Down), Spot::Subject);
    assert_eq!(go(Spot::Subject, Way::Down), Spot::Part(0));
    assert_eq!(go(Spot::Cell(1, 0), Way::Down), Spot::Cell(1, 1));
    assert_eq!(go(Spot::Cell(1, 0), Way::Left), Spot::Subject);
    assert!(matches!(go(Spot::Cell(1, 0), Way::Right), Spot::Cell(0, _)));
    assert_eq!(go(Spot::Cell(1, 0), Way::Up), Spot::Cell(1, 0));
}

#[test]
fn overlapping_cards_keep_stored_order_even_with_identical_low_bits() {
    let mut index = SpatialIndex::default();
    let (back, front) = ((1 << 127) | 7, 7);
    let bounds = Rect::new(100., 0., 40., 40.);
    index.set(back, bounds);
    index.set(front, bounds);
    index.set(10, Rect::new(0., 0., 40., 40.));
    index.set(back, bounds);
    assert_eq!(index.query(bounds), [back, front]);
    assert_eq!(index.hit(bounds.center()), Some(front));
    assert_eq!(index.reading_order(), [10, back, front]);
    assert_eq!(index.next(Some(10), Direction::Right), Some(back));
    let mut selection = Selection::default();
    selection.marquee(&index, bounds, &Default::default());
    assert_eq!(selection.focus, Some(back));
    assert_eq!(selection.cards(&index), [(back, bounds), (front, bounds)]);
}

#[test]
fn a_dropped_card_lands_beside_what_is_there() {
    let taken = [
        Rect::new(0., 0., 100., 100.),
        Rect::new(120., 0., 100., 300.),
    ];
    let free = Rect::new(400., 0., 50., 50.);
    assert_eq!(search::free_place(free, &taken, 10.), free);
    let moved = search::free_place(Rect::new(40., 90., 50., 50.), &taken, 10.);
    assert_eq!(moved, Rect::new(40., 110., 50., 50.));
}

#[test]
fn the_island_never_splits_a_row_or_strands_the_last_control() {
    use search::{search_map, Arm, Body, SearchPlan, Spot};
    let arm = |body| Arm {
        media: false,
        far: false,
        wide: false,
        more: true,
        body,
    };
    for narrow in [false, true] {
        let mut plan = SearchPlan {
            subject: 290.,
            narrow,
            arms: vec![
                arm(Body::Rows(vec![90., 75., 75.])),
                arm(Body::Rows(vec![])),
                arm(Body::Mosaic {
                    ratios: vec![1.; 8],
                    wish: 105.,
                }),
            ],
            ..Default::default()
        };
        plan.arms[2].media = true;
        let expanded = search_map(&plan);
        for bottom in (325..850).step_by(15) {
            plan.bottom = Some(bottom as f32);
            let map = search_map(&plan);
            assert!(map.bounds().end().y <= bottom as f32, "{bottom} {map:?}");
            let last = map.rect(Spot::More(0)).unwrap();
            let meanings = map.rect(Spot::More(1)).unwrap();
            assert_eq!(meanings.origin.y, last.end().y + search::CELL_GAP);
            let n = map.arms[2].cells.len();
            if n == 0 && bottom >= 340 {
                let link = map.rect(Spot::More(2)).unwrap();
                assert!(link.end().x <= map.subject.end().x);
                assert!(link.origin.y >= map.subject.end().y);
                assert_eq!(map.arms[2].cable.last().unwrap().y, link.center().y);
            }
            assert!(
                n == 0
                    || n == 8
                    || expanded.arms[2].cells[n - 1].origin.y != expanded.arms[2].cells[n].origin.y
            );
        }
    }
}

#[test]
fn results_grow_down_from_the_clicked_row_even_when_obstacles_arrive_out_of_order() {
    let map = Rect::new(900., 100., 700., 600.);
    let row = Rect::new(1300., 310., 300., 100.);
    let first = crate::search::beside(map, row, &[]);
    assert_eq!(first.origin.y, row.origin.y);
    assert!(first.origin.x > map.end().x);
    let next = crate::search::beside(map, row, &[first]);
    let last = crate::search::beside(map, row, &[next, first]);
    assert!(next.origin.y > first.end().y && last.origin.y > next.end().y);
}

#[test]
fn more_does_not_move_neighbours_or_leave_clicks_under_the_new_rows() {
    use search::{search_map, Arm, Body, SearchPlan};
    let arm = Arm {
        media: false,
        far: false,
        wide: false,
        body: Body::Rows(vec![80.]),
        more: true,
    };
    let plan = SearchPlan {
        subject: 128.,
        arms: vec![arm.clone(), arm.clone(), Arm { far: true, ..arm }],
        ..Default::default()
    };
    let mut map = search_map(&plan);
    let far = map.arms[2].clone();
    let first = map.arms[0].cells[0];
    map.expand(0, &Body::Rows(vec![80.; 6]));
    assert_eq!(map.arms[2], far);
    assert_eq!(map.arms[0].cells[0], first);
    assert!(map.arms[1].cells.is_empty() && map.arms[1].more.is_none());
}
