//! What a press in a page is worth when a file begins. WebView2 says of a
//! navigation whether someone pressed, and of a download nothing. The window
//! passes the devices on to its pages, so it knows what was pressed and where.
use super::site::Began;
use crate::PagePress;
use zephium_core::permissions::PageOrigin;

/// How long after a press the file it asked for may begin.
const HOLDS: u64 = 3_000;

/// What the window says about the page a file comes from.
#[derive(Clone, Copy, Debug)]
pub(in crate::host) enum Heard {
    /// The page is not fed by a window of ours.
    Unknown,
    Nothing,
    Press(PagePress),
}

/// Where a file came from, as far as the engine can tell.
pub(super) struct Asked<'a> {
    /// The site the page shows.
    pub site: Option<&'a PageOrigin>,
    /// Who in the page asked for the file, when it is known not to be the
    /// page itself: a frame that went to it, or whoever made its contents.
    pub by: Option<&'a PageOrigin>,
    /// When the page came to its site, in system milliseconds.
    pub arrived: Option<u64>,
}

/// One press is good for one file of the page it was made in, for a moment,
/// and only while the page stays on its site.
pub(super) fn began(heard: Heard, asked: Asked<'_>, now: u64) -> Began {
    let press = match heard {
        Heard::Unknown => return Began::Unsure,
        Heard::Nothing => return Began::ByItself,
        Heard::Press(press) => press,
    };
    let (Some(arrived), Some(site)) = (asked.arrived, asked.site) else {
        return Began::Unsure;
    };
    // What happens within one tick has no order.
    if press.began <= arrived {
        return Began::ByItself;
    }
    let fresh = now.checked_sub(press.ended).is_some_and(|ago| ago < HOLDS);
    if fresh && asked.by.is_none_or(|by| by == site) {
        Began::Pressed
    } else {
        Began::Unsure
    }
}

/// Whether a page that now shows `new` has left the site it showed before. A
/// page without an address of its own is never the same site twice.
pub(super) fn left(old: Option<&PageOrigin>, new: Option<&PageOrigin>) -> bool {
    old.is_none() || old != new
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(name: &str) -> PageOrigin {
        PageOrigin::parse_exact(name).unwrap()
    }

    fn pressed(began: u64, ended: u64) -> Heard {
        Heard::Press(PagePress { began, ended })
    }

    fn here(heard: Heard, now: u64) -> Began {
        let site = site("https://example.org");
        let asked = Asked {
            site: Some(&site),
            by: None,
            arrived: Some(100),
        };
        began(heard, asked, now)
    }

    #[test]
    fn a_press_in_the_page_lets_its_file_begin_for_three_seconds() {
        assert_eq!(here(pressed(1_000, 1_080), 1_080), Began::Pressed);
        assert_eq!(here(pressed(1_000, 1_080), 4_079), Began::Pressed);
        assert_eq!(here(pressed(1_000, 1_080), 4_080), Began::Unsure);
        // A clock that ran backwards proves nothing.
        assert_eq!(here(pressed(1_000, 1_080), 1_079), Began::Unsure);
    }

    #[test]
    fn without_a_press_the_page_began_it_and_an_unfed_page_is_not_accused() {
        assert_eq!(here(Heard::Nothing, 2_000), Began::ByItself);
        assert_eq!(here(Heard::Unknown, 2_000), Began::Unsure);
    }

    #[test]
    fn a_press_made_before_the_page_came_to_its_site_is_not_for_it() {
        for start in [50, 99, 100] {
            assert_eq!(here(pressed(start, 150), 200), Began::ByItself);
        }
        assert_eq!(here(pressed(101, 150), 200), Began::Pressed);
        let (a, b) = (site("https://a.example"), site("https://b.example"));
        assert!(!left(Some(&a), Some(&a)));
        assert!(left(Some(&a), Some(&b)));
        assert!(left(Some(&a), Some(&site("http://a.example"))));
        assert!(left(Some(&a), None));
        assert!(left(None, Some(&a)));
        assert!(left(None, None));
    }

    #[test]
    fn a_page_whose_site_or_arrival_is_unknown_is_asked_about() {
        let here = site("https://example.org");
        for (site, arrived) in [(None, Some(1)), (Some(&here), None), (None, None)] {
            let asked = Asked {
                site,
                by: None,
                arrived,
            };
            assert_eq!(began(pressed(10, 20), asked, 30), Began::Unsure);
        }
    }

    #[test]
    fn another_sites_frame_cannot_spend_a_press_on_the_page() {
        let (page, frame) = (site("https://news.example"), site("https://ads.example"));
        let by = |by| {
            let asked = Asked {
                site: Some(&page),
                by: Some(by),
                arrived: Some(1),
            };
            began(pressed(10, 20), asked, 30)
        };
        assert_eq!(by(&frame), Began::Unsure);
        assert_eq!(by(&page), Began::Pressed);
    }
}
