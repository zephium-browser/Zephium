//! Only a committed human page can own a notice. The browser supplies the
//! identity, origin, icon and destination. The page supplies two plain strings.
use super::EngineHost;
use crate::navigation_epoch::NavigationEpoch;
use std::sync::atomic::{AtomicU64, Ordering};
use zephium_core::ids::ItemId;
use zephium_core::permissions::PageOrigin;
use zephium_core::ports::engine::{EngineEvent, PageNotice};

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub(super) use mac::Slot;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub(super) use win::Slot;

fn sequence() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn plain(text: &str, limit: usize) -> String {
    text.chars()
        .take(limit)
        .map(|c| match c {
            '\u{061c}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}' => ' ',
            _ if c.is_control() || c.is_whitespace() => ' ',
            _ => c,
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

impl EngineHost {
    fn notice_origin(&self, id: ItemId, epoch: NavigationEpoch) -> Option<PageOrigin> {
        let view = self.views.get(&id)?;
        let (current, url) = view.navigation.committed_snapshot()?;
        let secure = url.starts_with("https://");
        #[cfg(all(windows, debug_assertions, feature = "check-app"))]
        let secure = secure
            || self
                .partitions
                .get(&id)
                .is_some_and(|partition| super::workflow::check_page(*partition, &url));
        if current != epoch || !secure || view.notices.is_none() {
            return None;
        }
        PageOrigin::from_url(&url::Url::parse(&url).ok()?).ok()
    }

    fn emit_notice(
        &self,
        id: ItemId,
        epoch: NavigationEpoch,
        serial: u64,
        words: Option<(PageOrigin, String, String)>,
    ) {
        let Some(view) = self.views.get(&id) else {
            return;
        };
        let notice = words.map(|(origin, title, body)| PageNotice {
            origin,
            title: plain(&title, 120),
            body: plain(&body, 360),
        });
        view.event_permit.emit(
            &self.sink,
            EngineEvent::PageNotification {
                id,
                navigation: epoch.presentation_id(),
                serial,
                notice,
            },
        );
    }

    pub(crate) fn answer_notice(&mut self, id: ItemId, serial: u64, click: bool) {
        if let Some(view) = self.views.get(&id)
            && let Some(slot) = &view.notices
        {
            #[cfg(target_os = "macos")]
            slot.answer(&view.view, &view.navigation, serial, click);
            #[cfg(windows)]
            slot.answer(
                || {
                    self.resume_view(id, "notification");
                },
                &view.navigation,
                serial,
                click,
            );
        }
    }
}

#[test]
fn words_are_bounded_and_cannot_reorder_the_site_label() {
    assert_eq!(plain("  title\nline\u{202e}a\0", 120), "title line a");
    assert_eq!(plain(&"é".repeat(900), 360).chars().count(), 360);
    let notice = PageNotice {
        origin: PageOrigin::from_native_components("https", "example.org", None).unwrap(),
        title: "secret".into(),
        body: "private".into(),
    };
    assert_eq!(format!("{notice:?}"), "PageNotice");
}
