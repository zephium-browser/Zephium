//! The pictures of the thing itself, which stand under its name.

use super::*;

/// Fewer do not fill a row.
const LEAST: usize = 3;
/// How high the first one is at least, for it is looked at large.
const LARGE: u32 = 380;
/// Anything smaller would only be blown up.
const SIDES: (u32, u32) = (200, 120);
/// One that is smaller than this is not looked at large.
const SMALL: u32 = 260;

impl Shot {
    /// It is sharp only as one of a few over each other.
    pub fn is_small(&self) -> bool {
        let sides = self.picture.width.zip(self.picture.height);
        sides.is_some_and(|(w, h)| w.min(h) < SMALL)
    }
}

impl Sheet {
    pub(super) fn look_at(&mut self, subject: &Subject) {
        if !alike::pictured(super::answered(subject).0) {
            return;
        }
        let seen = subject.answers().iter().filter_map(|answer| match answer {
            Answer::Pictures(seen) => Some(seen),
            _ => None,
        });
        let fits = |seen: &&crate::answers::Seen| {
            let sides = seen.size.map(|(w, h)| (w.max(h), w.min(h)));
            sides.is_none_or(|(long, short)| long >= SIDES.0 && short >= SIDES.1)
        };
        let mut seen: Vec<_> = seen.flatten().filter(fits).collect();
        if seen.len() < LEAST {
            return;
        }
        let large = |seen: &&crate::answers::Seen| seen.size.is_none_or(|(_, high)| high >= LARGE);
        if let Some(at) = seen.iter().position(large) {
            seen[..=at].rotate_right(1);
        }
        // Wide ones stand over each other, so they come together.
        let is_wide = |seen: &&crate::answers::Seen| seen.size.is_none_or(|(w, h)| w >= h);
        let is_small =
            |seen: &&crate::answers::Seen| seen.size.is_some_and(|(w, h)| w.min(h) < SMALL);
        seen[1..].sort_by_key(|seen| (is_small(seen), !is_wide(seen)));
        let shots = seen.into_iter().enumerate().map(|(i, seen)| {
            let site = seen
                .page
                .as_ref()
                .and_then(|url| names::of_host(url.host_str()?));
            let name = seen.name.as_deref().map(shows).filter(|n| !n.is_empty());
            let name = name.map_or_else(
                || self.name.clone(),
                |name| names::title(name, site.as_deref().unwrap_or_default()),
            );
            Shot {
                id: format!("seen-{i}"),
                page: seen.page.clone().map(|url| (url, name.clone())),
                name,
                picture: Picture {
                    width: seen.size.map(|(w, _)| w),
                    height: seen.size.map(|(_, h)| h),
                    ..picture(&seen.picture)
                },
            }
        });
        self.shots = shots.collect();
    }
}
