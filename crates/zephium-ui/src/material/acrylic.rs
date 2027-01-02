//! The sidebar and field take their ink from the window's material.

use std::cell::Cell;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, Global, GlobalElementId, InspectorElementId,
    LayoutId, Pixels, Window,
};

use crate::tokens::Look;

struct Acrylic(Option<Look>);
impl Global for Acrylic {}

pub(crate) fn install(look: &Look, material: bool, cx: &mut App) {
    let words = (material && look.sidebar_cover < 1.).then(|| {
        let mut words = *look;
        crate::recipe::acrylic_words(&mut words);
        words
    });
    cx.set_global(Acrylic(words));
}

thread_local! {
    static ON_MATERIAL: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn current(cx: &App) -> Option<Look> {
    if ON_MATERIAL.get() {
        return cx.try_global::<Acrylic>()?.0;
    }
    None
}

fn scoped<T>(draw: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            ON_MATERIAL.set(self.0);
        }
    }
    let _restore = Restore(ON_MATERIAL.replace(true));
    draw()
}

/// Include rows made later, as the list comes into view.
pub fn on_material(draw: impl FnOnce() -> AnyElement) -> AnyElement {
    OnMaterial(scoped(draw)).into_any()
}

struct OnMaterial(AnyElement);

impl Element for OnMaterial {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (scoped(|| self.0.request_layout(window, cx)), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        scoped(|| self.0.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        scoped(|| self.0.paint(window, cx));
    }
}
