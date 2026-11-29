use std::collections::BTreeMap;
use zephium_core::ids::ProfileId;

#[derive(Default)]
pub(crate) struct Badge {
    profiles: BTreeMap<ProfileId, (u32, bool)>,
    roster_changed: bool,
    displayed: u64,
}

impl Badge {
    pub fn roster(&mut self, profiles: &[zephium_app::system::coordinator::WorkerProfile]) -> bool {
        if profiles.len() == self.profiles.len()
            && profiles
                .iter()
                .all(|p| self.profiles.contains_key(&p.profile))
        {
            return false;
        }
        self.profiles
            .retain(|id, _| profiles.iter().any(|p| p.profile == *id));
        for p in profiles {
            self.profiles.entry(p.profile).or_insert((0, true));
        }
        self.roster_changed = true;
        true
    }

    pub fn mark(&mut self, profile: ProfileId) -> bool {
        if let Some((_, dirty)) = self.profiles.get_mut(&profile) {
            return !std::mem::replace(dirty, true);
        }
        false
    }

    pub fn mark_all(&mut self) {
        for (_, dirty) in self.profiles.values_mut() {
            *dirty = true;
        }
    }

    pub fn pending(&self) -> bool {
        self.roster_changed || self.profiles.values().any(|(_, dirty)| *dirty)
    }

    pub fn take_dirty(&mut self) -> Vec<ProfileId> {
        self.roster_changed = false;
        self.profiles
            .iter_mut()
            .filter_map(|(&id, (_, dirty))| std::mem::take(dirty).then_some(id))
            .collect()
    }

    pub fn update(&mut self, profile: ProfileId, count: u32) {
        if let Some((value, false)) = self.profiles.get_mut(&profile) {
            *value = count;
        }
    }

    pub fn total(&self) -> Option<u64> {
        let count = self.profiles.values().map(|(n, _)| u64::from(*n)).sum();
        (count != self.displayed).then_some(count)
    }
    pub fn applied(&mut self, count: u64) {
        self.displayed = count;
    }
}

pub(crate) fn show(app: &tauri::AppHandle, count: u64) -> bool {
    use tauri::Manager;
    let Some(window) = app.get_webview_window(crate::MAIN_LABEL) else {
        return false;
    };
    #[cfg(target_os = "windows")]
    {
        let icon = (count > 0).then(|| {
            tauri::image::Image::new_owned(raster::pixels(count.min(10) as usize), 16, 16)
        });
        window.set_overlay_icon(icon).is_ok()
    }
    #[cfg(not(target_os = "windows"))]
    window
        .set_badge_count((count > 0).then(|| i64::try_from(count).unwrap_or(i64::MAX)))
        .is_ok()
}

#[cfg(any(target_os = "windows", test))]
mod raster {
    const SIZE: usize = 16;
    const SCALE: usize = 2;
    const BADGE: [u8; 4] = [0xC4, 0x2B, 0x1C, 0xFF];
    const MARK: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];

    /// Three columns by five rows, one row per entry, high bit on the left.
    fn glyph(c: char) -> [u8; 5] {
        match c {
            '0' => [7, 5, 5, 5, 7],
            '1' => [2, 6, 2, 2, 7],
            '2' => [7, 1, 7, 4, 7],
            '3' => [7, 1, 7, 1, 7],
            '4' => [5, 5, 7, 1, 1],
            '5' => [7, 4, 7, 1, 7],
            '6' => [7, 4, 7, 5, 7],
            '7' => [7, 1, 1, 1, 1],
            '8' => [7, 5, 7, 5, 7],
            '9' => [7, 5, 7, 1, 7],
            _ => [0, 2, 7, 2, 0],
        }
    }

    /// A rounded square holding the count, or "9+" above nine, as RGBA.
    pub(super) fn pixels(count: usize) -> Vec<u8> {
        let label = if count > 9 {
            "9+".to_owned()
        } else {
            count.to_string()
        };
        let glyphs: Vec<[u8; 5]> = label.chars().map(glyph).collect();
        let width = glyphs.len() * 3 * SCALE + (glyphs.len() - 1) * SCALE;
        let left = (SIZE - width) / 2;
        let top = (SIZE - 5 * SCALE) / 2;
        let mut rgba = vec![0; SIZE * SIZE * 4];
        for y in 0..SIZE {
            for x in 0..SIZE {
                if !inside(x, y) {
                    continue;
                }
                let ink = if marked(&glyphs, x.wrapping_sub(left), y.wrapping_sub(top)) {
                    MARK
                } else {
                    BADGE
                };
                let at = (y * SIZE + x) * 4;
                rgba[at..at + 4].copy_from_slice(&ink);
            }
        }
        rgba
    }

    /// Within the square once its corners are rounded off.
    fn inside(x: usize, y: usize) -> bool {
        const RADIUS: f32 = 4.0;
        let edge = |v: usize| {
            let v = v as f32 + 0.5;
            if v < RADIUS {
                RADIUS - v
            } else if v > SIZE as f32 - RADIUS {
                v - (SIZE as f32 - RADIUS)
            } else {
                0.0
            }
        };
        let (dx, dy) = (edge(x), edge(y));
        dx * dx + dy * dy <= RADIUS * RADIUS
    }

    fn marked(glyphs: &[[u8; 5]], x: usize, y: usize) -> bool {
        let (column, row) = (x / SCALE, y / SCALE);
        let (index, within) = (column / 4, column % 4);
        row < 5
            && within < 3
            && glyphs
                .get(index)
                .is_some_and(|glyph| glyph[row] & (4 >> within) != 0)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn at(rgba: &[u8], x: usize, y: usize) -> [u8; 4] {
            let at = (y * SIZE + x) * 4;
            rgba[at..at + 4].try_into().unwrap()
        }

        #[test]
        fn the_badge_is_a_rounded_square_with_white_strokes() {
            let one = pixels(1);
            assert_eq!(at(&one, 0, 0), [0; 4]);
            assert_eq!(at(&one, 15, 15), [0; 4]);
            assert_eq!(at(&one, 0, 8), BADGE);
            // "1" is centred: its foot spans columns 5 to 10 on the bottom rows.
            for x in 5..11 {
                assert_eq!(at(&one, x, 12), MARK);
            }
            assert_eq!(at(&one, 4, 12), BADGE);
        }

        #[test]
        fn above_nine_reads_nine_plus() {
            let many = pixels(12);
            assert_eq!(many, pixels(250));
            assert_ne!(many, pixels(9));
            // The plus sign's bar sits on the middle row, right of the nine.
            for x in 9..15 {
                assert_eq!(at(&many, x, 7), MARK);
            }
        }
    }
}

#[cfg(test)]
mod count_tests {
    use super::*;
    use zephium_app::system::coordinator::WorkerProfile;
    #[test]
    fn only_changed_totals_cross_the_native_boundary() {
        let p = ProfileId::from(1);
        let q = ProfileId::from(2);
        let mut badge = Badge::default();
        let owners = [p, q].map(|profile| WorkerProfile {
            profile,
            areas: vec![],
        });
        assert!(badge.roster(&owners));
        assert_eq!(badge.take_dirty(), [p, q]);
        badge.update(p, 2);
        badge.update(q, 3);
        assert_eq!(badge.total(), Some(5));
        badge.applied(5);
        for _ in 0..128 {
            assert!(!badge.roster(&owners));
            assert!(!badge.pending());
            assert_eq!(badge.total(), None);
        }
        assert!(badge.mark(q));
        for _ in 0..128 {
            assert!(!badge.mark(q));
        }
        assert_eq!(badge.take_dirty(), [q]);
        badge.update(q, 3);
        assert_eq!(badge.total(), None);
        assert!(badge.roster(&owners[..1]));
        badge.update(q, 9);
        assert_eq!(badge.total(), Some(2));
        badge.applied(2);
        badge.update(p, 0);
        assert_eq!(badge.total(), Some(0));
    }
}
