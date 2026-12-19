use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

use crate::icon::{icon_bytes, ICON_FILES};
use crate::sign;

/// Kit components ask for their own icon names; they draw ours instead.
fn kit_alias(name: &str) -> &str {
    match name {
        "check" => "tick-02",
        "close" | "x" => "cancel-01",
        "chevron-down" => "arrow-down-01",
        "chevron-right" => "arrow-right-01",
        "search" => "search-01",
        other => other,
    }
}

/// Serves the embedded icons at `icons/<name>.svg`, and what [`sign`] draws.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(drawn) = sign::drawn(path)? {
            return Ok(Some(drawn));
        }
        let name = path
            .strip_prefix("icons/")
            .and_then(|rest| rest.strip_suffix(".svg"));
        Ok(name
            .and_then(|name| icon_bytes(kit_alias(name)))
            .map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        if path.trim_end_matches('/') != "icons" {
            return Ok(Vec::new());
        }
        Ok(ICON_FILES
            .iter()
            .map(|name| SharedString::from(format!("icons/{name}.svg")))
            .collect())
    }
}
