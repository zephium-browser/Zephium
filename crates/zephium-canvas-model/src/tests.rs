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
fn mixed_search_branches_preserve_the_subject_and_keyboard_path() {
    let root = Rect::new(400., -60., 250., 120.);
    let map = search_map(
        (1, root),
        &[
            vec![(2, Point::new(150., 70.)), (3, Point::new(125., 250.))],
            vec![(4, Point::new(200., 120.))],
            vec![(5, Point::new(170., 250.))],
        ],
    )
    .unwrap()
    .index();
    assert_eq!(map.rect(1), Some(root));
    assert_eq!(map.next(Some(1), Direction::Left), Some(4));
    assert_eq!(map.next(Some(2), Direction::Right), Some(3));
    for (id, r) in map.items() {
        assert_eq!(map.query(r), [id]);
    }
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
