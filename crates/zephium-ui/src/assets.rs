use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

use crate::sign;
use crate::tokens::size;

/// Serves everything [`sign`] draws, under its own paths and the kit's.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match sign::of_kit(path) {
            Some(sign) => sign::drawn(&sign.path(size::icon_m())),
            None => sign::drawn(path),
        }
    }

    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}
