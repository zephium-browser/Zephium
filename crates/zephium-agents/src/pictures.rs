//! Pictures a result came with. They are handed on as they are; only their
//! kind and size are checked here.
use crate::{bounds::*, protocol::*, ItemId, Known, Picture};
use base64::Engine as _;
use serde_json::Value as V;
use std::path::Path;

const EACH: usize = 4;

fn bytes(mime: &str, data: &str) -> Option<Picture> {
    if !matches!(
        mime,
        "image/png" | "image/jpeg" | "image/gif" | "image/webp"
    ) || data.len() > IMAGE / 3 * 4 + 4
    {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    (!bytes.is_empty() && bytes.len() <= IMAGE).then(|| Picture::Bytes {
        mime: mime.into(),
        bytes,
    })
}

fn inline(block: &V) -> Option<Picture> {
    match s(block, "type") {
        // Claude, then a tool server's own shape, then Codex's own tools.
        "image" if block["source"]["type"] == "base64" => bytes(
            s(&block["source"], "media_type"),
            s(&block["source"], "data"),
        ),
        "image" => bytes(s(block, "mimeType"), s(block, "data")),
        "inputImage" => {
            let data = s(block, "imageUrl").strip_prefix("data:")?;
            let (mime, data) = data.split_once(";base64,")?;
            bytes(mime, data)
        }
        _ => None,
    }
}

/// A file only where the session works: a path a program names is no leave to
/// read what lies elsewhere.
pub(crate) fn file(item: &str, path: &str, folder: &Path) -> Option<Known> {
    let path = Path::new(path).canonicalize().ok()?;
    let inside = path.starts_with(folder.canonicalize().ok()?);
    let size = path.metadata().ok()?;
    (inside && size.is_file() && size.len() <= IMAGE as u64).then(|| Known::Pictures {
        item: ItemId(cap(item, 512)),
        pictures: vec![Picture::File(path)],
    })
}

pub(crate) fn found(item: &str, blocks: &V) -> Option<Known> {
    let pictures: Vec<_> = arr(blocks).filter_map(inline).take(EACH).collect();
    (!pictures.is_empty()).then(|| Known::Pictures {
        item: ItemId(cap(item, 512)),
        pictures,
    })
}
