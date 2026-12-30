use super::{EngineHost, EventPermit, ItemId, NavigationEpoch};
use std::time::{Duration, Instant};
use zephium_core::{ports::engine::EngineEvent, product::PagePosition};

/// One pending promise on the committed top frame. Only the view supplies
/// identity and zoom. No page has a native method it can call.
pub(super) fn watch(host: &EngineHost, id: ItemId, epoch: NavigationEpoch, permit: &EventPermit) {
    Watch {
        id,
        epoch,
        permit: permit.clone(),
        last: None,
        moving: false,
    }
    .listen(host);
}

struct Watch {
    id: ItemId,
    epoch: NavigationEpoch,
    permit: EventPermit,
    last: Option<Instant>,
    moving: bool,
}

impl Watch {
    fn listen(self, host: &EngineHost) {
        let Some(view) = host.views.get(&self.id).filter(|v| {
            v.event_permit.same_generation(&self.permit)
                && v.navigation.current_committed() == Some(self.epoch)
        }) else {
            return;
        };
        #[cfg(feature = "agentic-browser")]
        if view.workflow {
            return;
        }
        crate::platform::cosmetic_pull::evaluate(
            &view.view,
            "window.__zephiumScroll?.()",
            move |answer| {
                if let Some(answer) = answer.filter(|s| s.len() <= 16) {
                    let _ = super::try_with(move |host| self.report(host, &answer));
                }
            },
        );
    }

    fn report(mut self, host: &EngineHost, answer: &str) {
        let Some(view) = host.views.get(&self.id) else {
            return;
        };
        let leaving = answer.strip_prefix("leave ");
        // pagehide may run during a provisional load. Never accept it once
        // another document has committed, even at the identical address.
        let navigation = &view.navigation;
        if !view.event_permit.same_generation(&self.permit)
            || navigation.document_replaced(self.epoch)
            || !(navigation.current_committed() == Some(self.epoch)
                || leaving.is_some()
                    && navigation
                        .resident_document_snapshot()
                        .is_some_and(|(epoch, _)| epoch == self.epoch))
        {
            return;
        }
        let position = if answer == "moving" {
            if self.moving && !view.position_read.replace(false) {
                return;
            }
            None
        } else {
            let now = Instant::now();
            let Some(scroll) = offset(leaving.unwrap_or(answer), self.last, now, leaving.is_some())
                .filter(|_| self.moving)
            else {
                return;
            };
            self.last = Some(now);
            Some(PagePosition {
                scroll,
                zoom_percent: zephium_core::zoom::percent(view.applied_zoom.get()),
            })
        };
        self.permit.emit(
            &host.sink,
            EngineEvent::PageScroll {
                id: self.id,
                navigation: self.epoch.presentation_id(),
                position,
            },
        );
        if leaving.is_none() {
            self.moving = position.is_none();
            self.listen(host);
        }
    }
}

fn offset(value: &str, last: Option<Instant>, now: Instant, leaving: bool) -> Option<i32> {
    // Stop a script returning already-resolved promises in a loop. The
    // terminal report never rearms the watch.
    if !leaving && last.is_some_and(|t| now.duration_since(t) < Duration::from_millis(300)) {
        return None;
    }
    value.parse::<i32>().ok().filter(|n| *n >= 0)
}

#[test]
fn a_page_cannot_supply_a_destination_or_spin_the_watch() {
    let now = Instant::now();
    for bad in ["-1", "2147483648", "17 123", "card=2", "0.5"] {
        assert_eq!(offset(bad, None, now, false), None);
    }
    assert_eq!(offset("45", None, now, false), Some(45));
    assert_eq!(offset("60", Some(now), now, false), None);
    assert_eq!(offset("60", Some(now), now, true), Some(60));
}
