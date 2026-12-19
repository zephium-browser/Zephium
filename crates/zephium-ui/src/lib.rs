//! Zephium's interface parts: the visual language and plain components that
//! take values and callbacks. No product logic lives here.

pub mod activity;
pub mod assets;
pub mod button;
pub mod canvas;
pub mod card;
pub mod controls;
pub mod field;
pub mod icon;
pub mod list;
pub mod look;
pub mod motion;
pub mod overlay;
pub mod sidebar;
pub mod style;
pub mod theme;

pub use assets::Assets;
pub use button::{Appear, Button, ButtonKind, ButtonSize, Handler, Keys, ValueHandler};
pub use icon::{Glyph, Icon, IconName};
pub use look::{ActiveLook, Appearance, Elevation, Look, Palette, Platform, SystemColors};

/// GPUI's opaque id fits a four-byte role and a full row key.
pub fn element_id(role: &[u8; 4], key: u128) -> gpui::ElementId {
    let mut bytes = [0; 20];
    bytes[..4].copy_from_slice(role);
    bytes[4..].copy_from_slice(&key.to_be_bytes());
    gpui::ElementId::OpaqueId(bytes)
}
