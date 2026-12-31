//! A page sits beneath the window's content and shows only where the renderer
//! erases it, so the pixels decide whether a page can be seen at all.
#![cfg(windows)]

use gpui::{
    point, rgba, size, Bounds, ContentMask, DevicePixels, HitboxId, Hsla, NativeViewId,
    PaintNativeView, Quad, ScaledPixels, Scene,
};

fn square(at: f32, side: f32) -> Bounds<ScaledPixels> {
    Bounds::new(
        point(ScaledPixels(at), ScaledPixels(at)),
        size(ScaledPixels(side), ScaledPixels(side)),
    )
}

fn filled(bounds: Bounds<ScaledPixels>, color: u32) -> Quad {
    Quad {
        bounds,
        content_mask: ContentMask { bounds },
        background: Hsla::from(rgba(color)).into(),
        ..Default::default()
    }
}

#[test]
fn a_page_shows_through_the_ground_and_under_what_is_painted_after_it() {
    let mut renderer = gpui_platform::current_headless_renderer()
        .expect("Direct3D or its software adapter")
        .expect("a headless renderer on Windows");
    let page = square(8., 40.);
    let mut scene = Scene::default();
    scene.insert_primitive(filled(square(0., 64.), 0xffff_ffff));
    scene.insert_primitive(PaintNativeView {
        order: 0,
        id: NativeViewId::for_test(1),
        hitbox_id: HitboxId::placeholder(),
        bounds: page,
        content_mask: ContentMask { bounds: page },
        background: Hsla::transparent_black(),
        erases: true,
    });
    scene.insert_primitive(filled(square(20., 8.), 0xff00_00ff));
    scene.finish();

    let image = renderer
        .render_scene_to_image(&scene, size(DevicePixels(64), DevicePixels(64)))
        .expect("a drawn frame");
    let at = |x, y| image.get_pixel(x, y).0;
    assert_eq!(
        at(4, 4),
        [255, 255, 255, 255],
        "the ground outside the page"
    );
    for (x, y) in [(8, 8), (47, 8), (8, 47), (47, 47), (40, 12)] {
        assert_eq!(at(x, y), [0, 0, 0, 0], "the page at {x}, {y}");
    }
    assert_eq!(at(48, 48), [255, 255, 255, 255], "the ground past the page");
    assert_eq!(at(24, 24), [255, 0, 0, 255], "a menu over the page");
}
