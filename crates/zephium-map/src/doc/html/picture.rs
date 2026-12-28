use super::{DocBuilder, NodeRef};
use crate::destinations::target_key;
use url::Url;

fn dimension(n: &NodeRef, attr: &str) -> Option<u32> {
    n.attr(attr)?.trim().parse().ok()
}

fn source_width(descriptor: &str, width: Option<u32>) -> Option<u32> {
    if let Some(px) = descriptor.strip_suffix('w') {
        return px.parse().ok();
    }
    let density = if descriptor.is_empty() {
        1.0
    } else {
        descriptor.strip_suffix('x')?.parse::<f64>().ok()?
    };
    let pixels = f64::from(width?) * density;
    (pixels.is_finite() && pixels > 0.0 && pixels <= f64::from(u32::MAX)).then_some(pixels as u32)
}

fn candidates(mut set: &str) -> impl Iterator<Item = (&str, &str)> {
    std::iter::from_fn(move || {
        set = set.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
        if set.is_empty() {
            return None;
        }
        // Commas inside a URL belong to the URL, including data: URLs.
        let end = set
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(set.len());
        let (url, rest) = set.split_at(end);
        if url.ends_with(',') {
            set = rest;
            return Some((url.trim_end_matches(','), ""));
        }
        let (descriptor, next) = rest.split_once(',').unwrap_or((rest, ""));
        set = next;
        Some((url, descriptor.trim()))
    })
}

pub(super) fn image(builder: &mut DocBuilder, n: &NodeRef, base: &Url) -> (Option<Url>, bool) {
    let width = dimension(n, "width");
    let height = dimension(n, "height");
    let large = |px: u32| {
        px >= 240
            && height.is_none_or(|h| {
                let w = width.unwrap_or(px);
                w > 0 && u64::from(h) * u64::from(px) >= 126 * u64::from(w)
            })
    };
    if let Some(set) = n.attr("srcset").filter(|_| !n.clipped("srcset")) {
        let mut best = None;
        for (raw, descriptor) in candidates(set).take(32) {
            let Some(px) = source_width(descriptor, width).filter(|&w| large(w)) else {
                continue;
            };
            // Prefer the smallest source that fills a card, otherwise the largest available.
            let rank = (px < 640, px.abs_diff(640));
            if best.as_ref().is_some_and(|(held, _)| *held <= rank)
                || raw.len() > builder.limits.url_bytes as usize
                || raw.chars().any(char::is_control)
            {
                continue;
            }
            if let Ok(url) = base.join(raw)
                && target_key(&url).is_some()
                && url.as_str().len() <= builder.limits.url_bytes as usize
            {
                best = Some((rank, url));
            }
        }
        if let Some((_, url)) = best {
            return (Some(url), true);
        }
    }
    (builder.resolve(n, "src", base), width.is_some_and(large))
}

/// The source of a set whose width is nearest to `wide`, in pixels.
pub(super) fn nearest(set: &str, wide: u32) -> Option<&str> {
    let of = |(url, descriptor)| Some((source_width(descriptor, None)?, url));
    let all = candidates(set).take(32).filter_map(of);
    all.min_by_key(|(px, _)| (*px < wide, px.abs_diff(wide)))
        .map(|(_, url)| url)
}
