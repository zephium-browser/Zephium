use std::sync::{Arc, Mutex};
use zephium_canvas_model::search::{search_map, Body, SearchMap, SearchPlan};

/// One measured plan per search. A new measurement replaces the old one.
#[derive(Clone, Default)]
pub struct SearchPlaces(Arc<Mutex<Option<Measured>>>);
struct Measured {
    plan: SearchPlan,
    map: Arc<SearchMap>,
}
impl SearchPlaces {
    pub fn place(&self, plan: SearchPlan) -> Option<Arc<SearchMap>> {
        let size = |n: f32| n.is_finite() && (0.0..=16384.).contains(&n);
        if plan.bottom.is_some_and(|b| !size(b))
            || !size(plan.subject)
            || !size(plan.part)
            || !size(plan.needs)
            || plan.parts > 256
            || plan.arms.len() > 32
            || plan.past > 256
            || plan.listed > 4096
            || plan.arms.iter().any(|a| match &a.body {
                Body::Rows(rows) => rows.len() > 40 || !rows.iter().copied().all(size),
                Body::Mosaic { ratios, wish } => {
                    ratios.len() > 40
                        || !size(*wish)
                        || *wish == 0.
                        || !ratios.iter().copied().all(size)
                }
                Body::Tiles {
                    across,
                    count,
                    height,
                } => *count > 40 || !(1..=16).contains(across) || !size(*height),
            })
        {
            return None;
        }
        let mut saved = self.0.lock().ok()?;
        if let Some(old) = saved.as_ref()
            && old.plan == plan
        {
            return Some(old.map.clone());
        }
        let map = Arc::new(search_map(&plan));
        *saved = Some(Measured {
            plan,
            map: map.clone(),
        });
        Some(map)
    }
}

#[test]
fn resizing_a_map_replaces_only_the_measured_layout() {
    use zephium_canvas_model::search::Arm;
    let places = SearchPlaces::default();
    let mut plan = SearchPlan {
        subject: 120.,
        arms: vec![Arm {
            media: false,
            far: true,
            wide: false,
            more: false,
            body: Body::Rows(vec![50.]),
        }],
        ..Default::default()
    };
    let wide = places.place(plan.clone()).unwrap();
    assert!(Arc::ptr_eq(&wide, &places.place(plan.clone()).unwrap()));
    plan.narrow = true;
    let narrow = places.place(plan.clone()).unwrap();
    assert!(wide.arms[0].cells[0].origin.x > narrow.arms[0].cells[0].origin.x);
    plan.subject = f32::NAN;
    assert!(places.place(plan).is_none());
}
