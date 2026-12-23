//! Window-owned and never serialized. A stale system click cannot target the
//! next document, even on the same origin or the same card.
use super::*;
use zephium_core::{
    ids::ItemId,
    ports::engine::{NavigationPresentationId, PageNotice},
};
use zephium_host::contract::SystemNotice;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Response {
    Open,
    Close,
    Silence,
}

pub(super) struct Row {
    pub card: CardId,
    item: ItemId,
    navigation: NavigationPresentationId,
    pub serial: u64,
    pub text: PageNotice,
    pub at: i64,
    delivery: Option<Task<()>>,
}

impl Row {
    fn live(&self, s: &Shell) -> bool {
        s.pages.borrow().main.as_ref().is_some_and(|host| {
            let main = host.borrow();
            main.owns_notice(self.card, self.item, self.navigation)
                && main.core.may_notify(&self.text.origin)
        })
    }

    pub fn site(&self) -> &str {
        self.text
            .origin
            .as_str()
            .strip_prefix("https://")
            .unwrap_or(self.text.origin.as_str())
    }
}

fn replace(rows: &mut Vec<Row>, row: Row) -> Option<Row> {
    let index = rows
        .iter()
        .position(|old| old.text.origin == row.text.origin || old.item == row.item)
        .or_else(|| (rows.len() >= 32).then_some(0));
    let old = index.map(|index| rows.remove(index));
    rows.push(row);
    old
}

pub(super) fn in_background(window: &Window, cx: &gpui::App) -> bool {
    let active = cx.active_window();
    // On Windows the input queue can still name our minimised window.
    // A different active window must continue to suppress system delivery.
    active.is_none()
        || (cfg!(windows) && !window.is_visible() && active == Some(window.window_handle()))
}

impl Shell {
    pub fn has_page_notices(&self) -> bool {
        !self.page_notices.is_empty()
    }

    pub fn prune_notices(&mut self, cx: &mut Context<Self>) {
        if self.page_notices.is_empty() {
            return;
        }
        let old = std::mem::take(&mut self.page_notices);
        let count = old.len();
        self.page_notices = old.into_iter().filter(|row| row.live(self)).collect();
        if self.page_notices.len() != count {
            cx.notify();
        }
    }

    pub(super) fn take_notice(
        &mut self,
        event: PageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let PageEvent::Notification {
            card,
            item,
            navigation,
            serial,
            notice,
        } = event
        else {
            return;
        };
        let Some(text) = notice else {
            if let Some(index) = self
                .page_notices
                .iter()
                .position(|row| row.serial == serial)
            {
                self.page_notices.remove(index);
                cx.notify();
            }
            return;
        };
        let row = Row {
            card,
            item,
            navigation,
            serial,
            text,
            at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |t| t.as_millis() as i64),
            delivery: None,
        };
        if !row.live(self) || self.silenced.contains(&row.text.origin) {
            self.send_response(&row, false);
            return;
        }
        if let Some(old) = replace(&mut self.page_notices, row) {
            self.send_response(&old, false);
        }
        if !self.store.link.private && in_background(window, cx) {
            // Collapse a burst before handing anything to the operating system.
            let task = cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(zephium_ui::tokens::motion::open())
                    .await;
                let (send, recv) = async_channel::bounded(1);
                let Ok(Some(_shown)) = this.update_in(cx, |this, window, cx| {
                    let row = this.page_notices.iter().find(|r| r.serial == serial)?;
                    if !in_background(window, cx) || !row.live(this) {
                        return None;
                    }
                    SystemNotice::show(row.site(), &row.text.title, &row.text.body, move |open| {
                        let _ = send.try_send(open);
                    })
                }) else {
                    return;
                };
                if let Ok(open) = recv.recv().await {
                    let _ = this.update_in(cx, |s, w, cx| {
                        s.respond_notice(
                            serial,
                            if open {
                                Response::Open
                            } else {
                                Response::Close
                            },
                            w,
                            cx,
                        )
                    });
                }
            });
            if let Some(row) = self.page_notices.last_mut() {
                row.delivery = Some(task);
            }
        }
        cx.notify();
    }

    fn send_response(&self, row: &Row, open: bool) {
        if let Some(main) = &self.pages.borrow().main {
            main.borrow()
                .engine
                .answer_notice(row.item, row.serial, open);
        }
    }

    pub(super) fn respond_notice(
        &mut self,
        serial: u64,
        answer: Response,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .page_notices
            .iter()
            .position(|row| row.serial == serial)
        else {
            return;
        };
        let row = self.page_notices.remove(index);
        let open = answer == Response::Open && row.live(self);
        self.send_response(&row, open);
        if open {
            self.show_panel(None, cx);
            self.media_returned(row.card, w, cx);
        } else if answer == Response::Silence {
            use zephium_core::permissions::{RememberedPagePermission, SitePermissionKind};
            if self.store.link.private || (cfg!(windows) && self.store.link.temporary) {
                if self.silenced.len() >= 128 {
                    self.silenced.remove(0);
                }
                self.silenced.push(row.text.origin);
            } else {
                self.let_site(
                    vec![row.text.origin],
                    SitePermissionKind::Notifications,
                    Some(RememberedPagePermission::Deny),
                    cx,
                );
            }
        }
        cx.notify();
    }
}

#[test]
fn bursts_replace_the_previous_owner_and_do_not_displace_unrelated_sites() {
    use zephium_core::permissions::PageOrigin;
    let mut rows = Vec::new();
    let row = |site: u64, serial| Row {
        card: CardId::generate(),
        item: ItemId::generate(),
        navigation: NavigationPresentationId::from_raw(serial),
        serial,
        text: PageNotice {
            origin: PageOrigin::from_native_components(
                "https",
                &format!("site{site}.example"),
                None,
            )
            .unwrap(),
            title: "title".into(),
            body: String::new(),
        },
        at: 0,
        delivery: None,
    };
    for site in 1..=32 {
        assert!(replace(&mut rows, row(site, site)).is_none());
    }
    for serial in 33..=132 {
        assert_eq!(
            replace(&mut rows, row(32, serial)).unwrap().serial,
            serial - 1
        );
    }
    assert_eq!(replace(&mut rows, row(33, 133)).unwrap().serial, 1);
    assert_eq!(rows.len(), 32);
    assert_eq!(rows[30].serial, 132);
}
