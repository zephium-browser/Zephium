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
