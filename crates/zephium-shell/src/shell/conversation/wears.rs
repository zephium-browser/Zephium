//! How the site in front looks to them: the looks that are there at once, and
//! those that were written for them.

use gpui::{div, AnyElement, Context, IntoElement, ParentElement as _, Styled as _};
use zephium_host::looks::{site, LookAsk, Ready, SiteLooks};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use crate::model::Ask;
use crate::shell::Shell;

impl Shell {
    /// The site in front, and what it wears.
    fn looks_here(&self) -> Option<(String, SiteLooks)> {
        let url = self.store.address(self.open_page_id()?)?;
        let view = self.everyday.view.as_ref()?;
        let worn = view.looks.value.of(url).cloned();
        Some((site(url)?, worn.unwrap_or_default()))
    }

    fn wear(&mut self, ready: Ready, cx: &mut Context<Self>) {
        let Some(url) = self
            .open_page_id()
            .and_then(|page| self.store.address(page).map(|url| url.to_string()))
        else {
            return;
        };
        let ask = match self.looks_here() {
            Some((site, worn)) if worn.looks.iter().any(|l| l.id == ready.id()) => {
                LookAsk::Remove {
                    site,
                    id: ready.id().into(),
                }
            }
            _ => LookAsk::Ready { url, ready },
        };
        self.browse(Ask::Look(ask), cx);
    }

    /// Those that need nobody to write them, those of this site, and what
    /// can be done with what it wears now.
    pub(super) fn looks_of_it(&self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let (of, worn) = self.looks_here().unwrap_or_default();
        let on = |id: &str| worn.looks.iter().any(|l| l.id == id && l.on && !worn.off);
        let ready = Ready::ALL.into_iter().map(|ready| {
            Button::new(("look", ready as usize), ready.name())
                .size(ButtonSize::Medium)
                .on(on(ready.id()))
                .on_press(self.on_shell(cx, move |s, _, cx| s.wear(ready, cx)))
        });
        let written = worn.looks.iter().filter(|l| l.ready.is_none());
        let written = written.enumerate().map(|(n, l)| {
            let (site, id, turns) = (of.clone(), l.id.clone(), !on(&l.id));
            Button::new(("look-own", n), l.name.clone())
                .size(ButtonSize::Medium)
                .on(!turns)
                .on_press(self.on_shell(cx, move |s, _, cx| {
                    let (site, id) = (site.clone(), id.clone());
                    s.browse(
                        Ask::Look(LookAsk::Switch {
                            site,
                            id,
                            on: turns,
                        }),
                        cx,
                    );
                }))
        });
        let each: Vec<_> = ready.chain(written).collect();
        let wears: Vec<_> = worn.looks.iter().filter(|l| on(&l.id)).collect();
        let tried = wears.iter().filter(|l| !l.kept);
        let tried: Vec<_> = tried.map(|l| l.id.clone()).collect();
        let quiet = |id: &'static str, name: &'static str| {
            Button::new(id, name)
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
        };
        let says = match (wears.is_empty(), tried.is_empty()) {
            (true, _) => "Only you see it.".to_owned(),
            (_, true) => format!("{of} always looks like this to you."),
            _ => "It lasts until you leave the site.".to_owned(),
        };
        let (keeps, bare) = (of.clone(), of);
        let all: Vec<_> = wears.iter().map(|l| l.id.clone()).collect();
        let keep = (!tried.is_empty()).then(|| {
            quiet("look-keep", "Keep it")
                .sign(Sign::Tick)
                .on_press(self.on_shell(cx, move |s, _, cx| {
                    for id in &tried {
                        let (site, id) = (keeps.clone(), id.clone());
                        s.browse(Ask::Look(LookAsk::Keep { site, id }), cx);
                    }
                }))
        });
        let off = (!all.is_empty()).then(|| {
            quiet("look-off", "As it was")
                .sign(Sign::Reload)
                .on_press(self.on_shell(cx, move |s, _, cx| {
                    for id in &all {
                        let (site, id) = (bare.clone(), id.clone());
                        s.browse(Ask::Look(LookAsk::Remove { site, id }), cx);
                    }
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap(space::s8())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(space::s8())
                    .children(each.into_iter().map(IntoElement::into_any_element)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_h(size::control_s())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .step(text::small())
                            .text_color(look.ink.secondary)
                            .child(says),
                    )
                    .children(keep)
                    .children(off),
            )
            .into_any_element()
    }
}
