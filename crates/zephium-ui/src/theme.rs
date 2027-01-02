//! Installs the look and maps it onto the kit's theme, so kit parts used
//! underneath (text editing, scrollbars, overlays) wear the same colours.

use gpui::{App, Global, SharedString};
use gpui_component::{Theme, ThemeMode};

use crate::look::{radius, text, Appearance, Look, Platform};
use crate::{tokens, typeface};

/// What the platform said last, and what the person chose in Zephium.
#[derive(Clone, Copy, Default)]
struct Settings {
    platform: Platform,
    /// Reduced motion asked for in Zephium itself, on top of the system's.
    prefer_reduced_motion: bool,
    typeface: bool,
    recipe: Option<crate::recipe::Recipe>,
    transition: Option<(std::time::Instant, gpui::Hsla)>,
}

impl Global for Settings {}

pub(crate) fn high_contrast(cx: &App) -> bool {
    cx.try_global::<Settings>()
        .is_some_and(|s| s.platform.high_contrast)
}

/// Sets the active look. Call after `gpui_component::init` and on every
/// appearance change.
pub fn install(appearance: Appearance, cx: &mut App) {
    let settings = *cx.default_global::<Settings>();
    let material = cx.try_global::<Look>().is_some_and(|l| l.material);
    let mut look = Look::with(appearance, &settings.platform);
    look.reduce_motion |= settings.prefer_reduced_motion;
    look.material = material;
    let recipe = settings.recipe.unwrap_or(crate::recipe::ORIGINAL);
    tokens::set_recipe(recipe);
    let look = wear(look, cx);
    cx.set_reduce_motion(look.reduce_motion);
    if !settings.typeface {
        match typeface::load(cx) {
            Ok(()) => cx.default_global::<Settings>().typeface = true,
            // Words are then drawn in the system's typeface.
            Err(error) => eprintln!("The typeface could not be loaded: {error}"),
        }
    }
    let mode = match appearance {
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
    };
    let caret = Theme::global(cx).cursor_blink;
    Theme::change(mode, None, cx);
    dress(look, caret, cx);
}

fn dress(look: Look, caret: gpui_base::input::CursorBlink, cx: &mut App) {
    let p = look.palette;
    Theme::update(cx, |theme| {
        theme.font_family = SharedString::new_static(text::family());
        theme.font_size = tokens::text::body().size;
        theme.mono_font_family = SharedString::new_static(text::mono());
        theme.radius = radius::CONTROL;
        theme.radius_lg = radius::PANEL;
        theme.shadow = true;
        let c = &mut theme.colors;
        // Over the system material the window surface stays clear; every
        // region paints its own ground.
        c.background = if look.material {
            gpui::transparent_black()
        } else {
            p.surface.canvas
        };
        c.foreground = p.text.primary;
        c.border = p.separator;
        c.input = p.control.border;
        c.ring = p.focus;
        c.caret = p.text.primary;
        c.selection = p.accent.opacity(0.25);
        c.primary = p.accent;
        c.primary_hover = p.accent.opacity(0.9);
        c.primary_active = p.accent.opacity(0.82);
        c.primary_foreground = p.text.on_accent;
        c.secondary = p.control.fill;
        c.secondary_hover = p.control.hover;
        c.secondary_active = p.control.pressed;
        c.secondary_foreground = p.text.primary;
        c.muted = p.control.fill;
        c.muted_foreground = p.text.secondary;
        c.accent = p.control.fill;
        c.accent_foreground = p.text.primary;
        c.popover = p.surface.overlay;
        c.popover_foreground = p.text.primary;
        c.list = p.surface.content;
        c.list_hover = p.control.fill;
        c.list_active = p.selection.inactive;
        c.list_active_border = p.focus;
        c.sidebar = p.surface.chrome;
        c.sidebar_foreground = p.text.primary;
        c.sidebar_border = p.separator;
        c.sidebar_accent = p.selection.inactive;
        c.sidebar_accent_foreground = p.text.primary;
        c.switch = p.control.pressed;
        c.switch_thumb = gpui::white();
        c.slider_bar = p.accent;
        c.slider_thumb = gpui::white();
        c.progress_bar = p.accent;
        c.danger = p.status.danger;
        c.warning = p.status.warning;
        c.success = p.status.positive;
        c.info = p.accent;
        c.link = p.link;
        c.scrollbar = gpui::transparent_black();
        c.scrollbar_thumb = p.text.primary.opacity(0.25);
        c.scrollbar_thumb_hover = p.text.primary.opacity(0.4);
        c.overlay = p.scrim;
        c.skeleton = p.control.fill;
        c.title_bar = p.surface.chrome;
        c.title_bar_border = p.separator;
        c.window_border = p.separator;
        theme.cursor_blink = caret;
    });
}

/// The new look in the same appearance. Where the system shows no blurred
/// desktop, or the person wants none, the window's material is whole.
fn wear(mut look: Look, cx: &mut App) -> Look {
    let material = look.material && !look.reduce_transparency;
    let mut new = tokens::Look {
        reduce_motion: look.reduce_motion,
        ..tokens::Look::new(look.appearance.into())
    };
    let high = cx.default_global::<Settings>().platform.high_contrast;
    tokens::recipe().apply_on(&mut new, high, cfg!(windows) && material);
    #[cfg(windows)]
    crate::material::acrylic::install(&new, material, cx);
    look.palette = crate::Palette::of(&new);
    cx.set_global(look);
    // The launcher has its own backdrop even on the first Windows 11 release.
    cx.set_global(if material {
        new
    } else if cfg!(windows) && !look.reduce_transparency {
        new.sidebar_cover = 1.;
        new
    } else {
        new.solid()
    });
    look
}

pub fn use_recipe(recipe: crate::recipe::Recipe, previous: gpui::Hsla, cx: &mut App) -> bool {
    let now = cx.background_executor().now();
    let settings = cx.default_global::<Settings>();
    if settings.recipe == Some(recipe) {
        return false;
    }
    settings.transition = settings
        .recipe
        .filter(|old| {
            !settings.platform.high_contrast
                && !settings.platform.reduce_motion
                && !settings.prefer_reduced_motion
                && recipe.contrast != crate::recipe::Contrast::High
                && old.contrast != crate::recipe::Contrast::High
        })
        .map(|_| (now, previous));
    settings.recipe = Some(recipe);
    again(cx);
    cx.refresh_windows();
    true
}

/// One short veil over the changing well. Never retain a copy of the window.
pub(crate) fn transition(window: &mut gpui::Window, cx: &mut App) -> Option<gpui::Hsla> {
    let settings = cx.try_global::<Settings>()?;
    let (start, from) = settings.transition?;
    let t = cx
        .background_executor()
        .now()
        .saturating_duration_since(start)
        .as_secs_f32()
        / tokens::motion::lead().as_secs_f32();
    if t >= 1.
        || settings.platform.high_contrast
        || settings.platform.reduce_motion
        || settings.prefer_reduced_motion
    {
        cx.default_global::<Settings>().transition = None;
        return None;
    }
    window.request_animation_frame();
    Some(from.opacity(0.32 * (1. - t).powi(2)))
}

/// Puts the look on again, after its file has changed.
pub fn again(cx: &mut App) {
    let appearance = cx
        .try_global::<Look>()
        .map_or(Appearance::Light, |look| look.appearance);
    install(appearance, cx);
}

/// What the system was last heard to say.
pub fn platform(cx: &App) -> Platform {
    cx.try_global::<Settings>()
        .map(|settings| settings.platform)
        .unwrap_or_default()
}

/// Takes what the platform says (system colours, reduced motion, reduced
/// transparency) and redraws the look with it.
pub fn set_platform(platform: Platform, cx: &mut App) {
    let settings = cx.default_global::<Settings>();
    if settings.platform == platform {
        return;
    }
    settings.platform = platform;
    again(cx);
}

/// The caret blinks only while the window is in front, and rests, shown,
/// a while after the last key, so a focused field costs nothing at rest.
pub fn set_caret_live(live: bool, cx: &mut App) {
    use gpui_base::input::CursorBlink;
    use std::time::Duration;
    let policy = if live {
        CursorBlink::blinking(Duration::from_millis(530)).with_idle_timeout(Duration::from_secs(12))
    } else {
        CursorBlink::steady()
    };
    if Theme::global(cx).cursor_blink != policy {
        Theme::update(cx, |theme| theme.cursor_blink = policy);
    }
}

/// Asks for reduced motion in Zephium itself, whatever the system says.
/// Loaders hold still and transitions become cuts.
pub fn set_reduce_motion(reduce: bool, cx: &mut App) {
    cx.default_global::<Settings>().prefer_reduced_motion = reduce;
    let mut look = cx
        .try_global::<Look>()
        .copied()
        .unwrap_or_else(|| Look::new(Appearance::Light));
    let platform = cx.default_global::<Settings>().platform;
    look.reduce_motion = reduce || platform.reduce_motion;
    wear(look, cx);
    cx.set_reduce_motion(look.reduce_motion);
}

/// Whether reduced motion was asked for in Zephium itself.
pub fn prefers_reduced_motion(cx: &mut App) -> bool {
    cx.default_global::<Settings>().prefer_reduced_motion
}

/// Says whether the sidebar stands on the system's material.
pub fn set_material(material: bool, cx: &mut App) {
    let mut look = cx
        .try_global::<Look>()
        .copied()
        .unwrap_or_else(|| Look::new(Appearance::Light));
    look.material = material;
    let previous = look.palette;
    let look = wear(look, cx);
    if look.palette != previous {
        return dress(look, Theme::global(cx).cursor_blink, cx);
    }
    let ground = look.palette.surface.canvas;
    Theme::update(cx, |theme| {
        theme.colors.background = if material {
            gpui::transparent_black()
        } else {
            ground
        };
    });
}
