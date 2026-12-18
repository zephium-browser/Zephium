//! Installs the look and maps it onto the kit's theme, so kit parts used
//! underneath (text editing, scrollbars, overlays) wear the same colours.

use gpui::{App, SharedString};
use gpui_component::{Theme, ThemeMode};

use crate::look::{radius, text, Appearance, Look};

/// Sets the active look. Call after `gpui_component::init` and on every
/// appearance change.
pub fn install(appearance: Appearance, cx: &mut App) {
    let look = Look::new(appearance);
    let (reduce_motion, material) = cx
        .try_global::<Look>()
        .map(|current| (current.reduce_motion, current.material))
        .unwrap_or((false, false));
    if cfg!(windows) {
        let names = cx.text_system().all_font_names();
        text::choose(|family| names.iter().any(|n| n == family));
    } else {
        text::choose(|_| true);
    }
    cx.set_global(Look {
        reduce_motion,
        material,
        ..look
    });
    let mode = match appearance {
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
    };
    let caret = Theme::global(cx).cursor_blink;
    Theme::change(mode, None, cx);
    let p = look.palette;
    Theme::update(cx, |theme| {
        theme.font_family = SharedString::new_static(text::family());
        theme.font_size = text::UI.size;
        theme.mono_font_family = SharedString::new_static(text::mono());
        theme.radius = radius::MD;
        theme.radius_lg = radius::LG;
        theme.shadow = true;
        let c = &mut theme.colors;
        // Over the system material the window surface stays clear; every
        // region paints its own ground.
        c.background = if material {
            gpui::transparent_black()
        } else {
            p.ground
        };
        c.foreground = p.ink;
        c.border = p.line;
        c.input = p.line_strong;
        c.ring = p.accent;
        c.caret = p.accent;
        c.selection = p.accent.opacity(0.22);
        c.primary = p.solid;
        c.primary_hover = p.solid.opacity(0.9);
        c.primary_active = p.solid.opacity(0.82);
        c.primary_foreground = p.on_solid;
        c.secondary = p.surface;
        c.secondary_hover = p.hover;
        c.secondary_active = p.press;
        c.secondary_foreground = p.ink;
        c.muted = p.sunken;
        c.muted_foreground = p.ink_soft;
        c.accent = p.hover;
        c.accent_foreground = p.ink;
        c.popover = p.raised;
        c.popover_foreground = p.ink;
        c.list = p.surface;
        c.list_hover = p.hover;
        c.list_active = p.selected;
        c.list_active_border = p.accent;
        c.sidebar = p.chrome;
        c.sidebar_foreground = p.ink;
        c.sidebar_border = p.line;
        c.sidebar_accent = p.selected;
        c.sidebar_accent_foreground = p.ink;
        c.switch = p.line_strong;
        c.switch_thumb = p.surface;
        c.slider_bar = p.solid;
        c.slider_thumb = p.surface;
        c.progress_bar = p.accent;
        c.danger = p.danger;
        c.warning = p.warning;
        c.success = p.positive;
        c.info = p.accent;
        c.link = p.accent_ink;
        c.scrollbar = gpui::transparent_black();
        c.scrollbar_thumb = p.ink.opacity(0.22);
        c.scrollbar_thumb_hover = p.ink.opacity(0.35);
        c.overlay = p.scrim;
        c.skeleton = p.sunken;
        c.title_bar = p.chrome;
        c.title_bar_border = p.line;
        c.window_border = p.line_strong;
        theme.cursor_blink = caret;
    });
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

/// Turns reduced motion on or off. Live indicators hold still and transitions
/// become cuts.
pub fn set_reduce_motion(reduce: bool, cx: &mut App) {
    let mut look = cx
        .try_global::<Look>()
        .copied()
        .unwrap_or_else(|| Look::new(Appearance::Light));
    look.reduce_motion = reduce;
    cx.set_global(look);
}

/// Says whether the sidebar stands on the system's material.
pub fn set_material(material: bool, cx: &mut App) {
    let mut look = cx
        .try_global::<Look>()
        .copied()
        .unwrap_or_else(|| Look::new(Appearance::Light));
    look.material = material;
    cx.set_global(look);
    let ground = look.palette.ground;
    Theme::update(cx, |theme| {
        theme.colors.background = if material {
            gpui::transparent_black()
        } else {
            ground
        };
    });
}
