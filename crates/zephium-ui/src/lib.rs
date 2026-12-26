//! Zephium's interface parts: the visual language and plain components that
//! take values and callbacks. No product logic lives here.
//!
//! Every colour, size and duration is in `look.toml`; [`tokens`] reads it and
//! [`dress`] puts it on. [`material`] draws edges and shadows, [`sign`] the
//! icons, [`movement`] moves things, and [`parts`] holds everything that is
//! put on a screen.
//!
//! The modules after these are the look before this one. Each goes when the
//! last screen named beside it has moved over; nothing new uses them.

pub mod dress;
pub mod maker;
pub mod material;
pub mod movement;
pub mod parts;
pub mod recipe;
pub mod sign;
pub mod tokens;
pub mod typeface;

mod assets;

/// Waits for: places, status, field, sidebar.
pub mod activity;
/// Waits for: every screen before this look.
pub mod button;
/// Waits for: nothing but this crate's older modules.
pub mod canvas;
/// Waits for: nothing but this crate's older modules.
pub mod card;
/// Waits for: workflow board.
pub mod controls;
/// Waits for: field, questions, status, workflow board.
pub mod field;
/// Waits for: every screen before this look.
pub mod icon;
/// Waits for: nothing but this crate's older modules.
pub mod list;
/// Waits for: every screen before this look.
pub mod look;
/// Waits for: answers, canvas.
pub mod motion;
/// Waits for: menus.
pub mod overlay;
/// Waits for: sidebar.
pub mod sidebar;
/// Waits for: questions, downloads, field, workflow board, places, sidebar.
pub mod style;
/// Puts on both looks while both are used.
pub mod theme;

pub use assets::Assets;
pub use button::{Appear, Button, ButtonKind, ButtonSize, Handler, Keys, ValueHandler};
pub use icon::{Glyph, Icon, IconName};
pub use look::{ActiveLook, Appearance, Elevation, Look, Palette, Platform};

/// GPUI's opaque id fits a four-byte role and a full row key.
pub fn element_id(role: &[u8; 4], key: u128) -> gpui::ElementId {
    let mut bytes = [0; 20];
    bytes[..4].copy_from_slice(role);
    bytes[4..].copy_from_slice(&key.to_be_bytes());
    gpui::ElementId::OpaqueId(bytes)
}
