//! One picker at a time. Only an explicit press in chrome commits a rule.
use super::Shell;
use gpui::{point, px, AnyElement, Bounds, Context, IntoElement, ParentElement, Pixels, Styled};
use zephium_core::{
    blocker::{BlockerSite, ElementPickerCompletion, ElementPickerRequest as Pick},
    permissions::PageOrigin,
    ports::engine::Engine,
};
use zephium_host::{contract::Ask, sites::SiteAsk};
use zephium_ui::{
    parts::{Button, ButtonSize, Notice},
    sign::Sign,
    tokens::{size, space},
};

pub(super) struct Picking {
    pub(super) count: Option<u32>,
    finish: Option<bool>,
    _task: gpui::Task<()>,
}
impl Shell {
    pub(super) fn end_hiding(&mut self, save: bool, cx: &mut Context<Self>) {
        if let Some(p) = self.hiding.as_mut() {
            p.finish = Some(save);
            cx.notify()
        }
    }

    pub(super) fn start_hiding(&mut self, origin: PageOrigin, cx: &mut Context<Self>) {
        if self.hiding.is_some() {
            return;
        }
        let Some(card) = self.open_page_id() else {
            return;
        };
        let Some(main) = self.pages.borrow().main.clone() else {
            return;
        };
        let main = main.borrow();
        let Some(p) = main.resident(card) else { return };
        let Some(nav) = p.state_navigation() else {
            return;
        };
        let Some(site) = BlockerSite::from_url(origin.as_str()) else {
            return;
        };
        if main.core.anonymous(card)
            || url::Url::parse(&p.url)
                .ok()
                .and_then(|u| PageOrigin::from_url(&u).ok())
                .as_ref()
                != Some(&origin)
        {
            return;
        }
        let engine = main.engine.clone();
        let item = p.item;
        let profile = main.scope().profile;
        let task = cx.spawn(async move |this, cx| {
            let ask = |request| {
                let (tx, rx) = tokio::sync::oneshot::channel();
                engine.element_picker(
                    profile,
                    item,
                    site.clone(),
                    request,
                    ElementPickerCompletion::new(move |result| {
                        let _ = tx.send(result);
                    }),
                );
                async move {
                    tokio::time::timeout(std::time::Duration::from_secs(3), rx)
                        .await
                        .ok()?
                        .ok()
                        .flatten()
                }
            };
            let mut answer = ask(Pick::Start).await;
            let mut preview = None;
            let mut save = None;
            let session = answer.as_ref().map(|r| r.session);
            let mut failed = false;
            for _ in 0..1200 {
                let Some(reply) = answer.take() else {
                    failed = true;
                    break;
                };
                if !reply.active || Some(reply.session) != session {
                    break;
                }
                if preview
                    .as_ref()
                    .is_some_and(|s: &zephium_core::blocker::ElementSelection| {
                        reply.selection.as_ref().is_none_or(|current| {
                            current.selector != s.selector || current.count != s.count
                        })
                    })
                {
                    failed = true;
                    break;
                }
                let session = reply.session;
                let state = this
                    .update(cx, |this, cx| {
                        if this.open_page_id() != Some(card)
                            || this.page_state(card).and_then(|p| p.navigation) != Some(nav)
                        {
                            return Some(false);
                        }
                        let Some(pick) = this.hiding.as_mut() else {
                            return Some(false);
                        };
                        let count = preview
                            .as_ref()
                            .map(|s: &zephium_core::blocker::ElementSelection| s.count);
                        if pick.count != count {
                            pick.count = count;
                            cx.notify()
                        }
                        pick.finish
                    })
                    .unwrap_or(Some(false));
                if let Some(confirm) = state {
                    if confirm {
                        save = preview
                    }
                    break;
                }
                if let Some(choice) = reply.selection
                    && preview.is_none()
                {
                    answer = ask(Pick::Preview {
                        session,
                        enabled: true,
                    })
                    .await;
                    if answer
                        .as_ref()
                        .and_then(|r| r.selection.as_ref())
                        .is_none_or(|s| s.selector != choice.selector || s.count != choice.count)
                    {
                        failed = true;
                        break;
                    }
                    preview = Some(choice);
                    continue;
                }
                cx.background_executor()
                    .timer(zephium_ui::tokens::motion::menu_close())
                    .await;
                answer = ask(Pick::Read { session }).await;
            }
            if let Some(session) = session {
                let _ = ask(Pick::Stop { session }).await;
            }
            let _ = this.update(cx, |this, cx| {
                this.hiding = None;
                cx.notify();
                if this.open_page_id() != Some(card)
                    || this.page_state(card).and_then(|p| p.navigation) != Some(nav)
                {
                    return;
                }
                if failed {
                    this.notice("Couldn’t select part of this page.", cx);
                    return;
                }
                if let Some(s) = save {
                    let selector = s.selector;
                    let change = SiteAsk::Hide {
                        origin: origin.clone(),
                        selector: selector.clone(),
                        label: s.label,
                    };
                    this.browse_then(
                        Ask::Site(change),
                        move |this, result, cx| {
                            if let Err(why) = result {
                                this.notice(why, cx);
                                return;
                            }
                            let sites = this.store.link.latest().sites.clone();
                            if sites.value.origin.as_ref() != Some(&origin) {
                                return;
                            }
                            let Some(rule) = sites
                                .value
                                .hidden
                                .iter()
                                .find(|h| h.selector == selector)
                                .map(|h| h.id)
                            else {
                                return;
                            };
                            this.say(
                                Sign::Tick,
                                "Hidden on this site",
                                Some((
                                    "Undo",
                                    std::rc::Rc::new(move |this, _, cx| {
                                        this.unsay(cx);
                                        this.browse(
                                            Ask::Site(SiteAsk::Restore {
                                                origin: origin.clone(),
                                                rule,
                                            }),
                                            cx,
                                        )
                                    }),
                                )),
                                cx,
                            );
                        },
                        cx,
                    );
                }
            });
        });
        self.hiding = Some(Picking {
            count: None,
            finish: None,
            _task: task,
        });
        cx.notify();
    }

    pub(super) fn hiding_bar(
        &self,
        cw: f32,
        ch: f32,
        cx: &Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        let pick = self.hiding.as_ref()?;
        let words = match pick.count {
            Some(1) => "Hide this item here?".to_owned(),
            Some(n) => format!("Hide all {n} items here?"),
            None => "Choose what to hide".to_owned(),
        };
        let mut line = Notice::new("hiding", Sign::Crop, words);
        if pick.count.is_some() {
            line = line.action(
                Button::new("save-hide", "Hide")
                    .size(ButtonSize::Small)
                    .on_press(self.on_shell(cx, |this, _, cx| this.end_hiding(true, cx))),
            )
        }
        line = line.action(
            Button::new("cancel-hide", "Cancel")
                .size(ButtonSize::Small)
                .on_press(self.on_shell(cx, |this, _, cx| this.end_hiding(false, cx))),
        );
        let width = size::ask().min(px(cw) - space::s24());
        let height = size::table_row();
        let at = point((px(cw) - width) / 2., px(ch) - space::s16() - height);
        Some((
            gpui::div()
                .absolute()
                .left(at.x)
                .bottom(space::s16())
                .child(line.width(width))
                .into_any_element(),
            Bounds::new(at, gpui::size(width, height)),
        ))
    }
}
