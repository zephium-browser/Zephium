//! Variable heights let names wrap and a revealed password expand its row.
//! Only the visible range builds settings controls, even after filtering.
use super::*;
use crate::shell::answer::grouped;
use gpui::{prelude::FluentBuilder as _, ListAlignment, ListState, Pixels};
use zephium_ui::{
    parts::{inline::InputEvent, SearchField},
    tokens::line,
};

pub(super) struct List {
    field: Entity<InputState>,
    _subscription: gpui::Subscription,
    source: Arc<[Login]>,
    query: String,
    matched: Option<Vec<usize>>,
    scroll: ListState,
}

pub(super) fn matches(login: &Login, words: &[&str]) -> bool {
    let site = login.site.name();
    let mut name = None;
    words.iter().all(|word| {
        site.contains(word)
            || name
                .get_or_insert_with(|| {
                    if login.variant.is_none() && !login.name.is_empty() {
                        login.name.to_lowercase()
                    } else {
                        named(login).to_lowercase()
                    }
                })
                .contains(word)
    })
}

impl List {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("Find a site or name"));
        let subscription = cx.subscribe(&field, |shell, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                shell.everyday.passwords.shown = None;
                cx.notify();
            }
        });
        Self {
            field,
            _subscription: subscription,
            source: Arc::default(),
            query: String::new(),
            matched: None,
            scroll: ListState::new(0, ListAlignment::Top, Default::default()),
        }
    }

    pub(super) fn find(&self, query: String, w: &mut Window, cx: &mut Context<Shell>) {
        self.field
            .update(cx, |field, cx| field.set_value(query, w, cx));
    }

    fn count(&self) -> usize {
        self.matched.as_ref().map_or(self.source.len(), Vec::len)
    }

    fn update(&mut self, source: Arc<[Login]>, cx: &Context<Shell>) {
        let query = self
            .field
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(128)
            .collect::<String>()
            .to_lowercase();
        let changed = query != self.query;
        if !changed && Arc::ptr_eq(&self.source, &source) {
            return;
        }
        self.matched = (!query.is_empty()).then(|| {
            let words: Vec<_> = query.split_whitespace().collect();
            source
                .iter()
                .enumerate()
                .filter_map(|(i, l)| matches(l, &words).then_some(i))
                .collect()
        });
        self.source = source;
        self.query = query;
        let mut top = self.scroll.logical_scroll_top();
        let count = self.count().max(1);
        // The settings and search field precede the variable-height rows.
        self.scroll
            .reset_with_uniform_height(count + 2, size::table_row());
        if changed {
            top.item_ix = 1;
            top.offset_in_item = Pixels::default();
        }
        top.item_ix = top.item_ix.min(count + 1);
        self.scroll.scroll_to(top);
    }

    fn at(&self, index: usize) -> Option<&Login> {
        self.source.get(match &self.matched {
            Some(items) => *items.get(index)?,
            None => index,
        })
    }
}

impl Shell {
    pub(in crate::shell::places) fn password_list(
        &mut self,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.store.link.private {
            return None;
        }
        let source = self.passwords()?.logins.clone();
        if source.len() <= INLINE {
            self.everyday.passwords.list = None;
            return None;
        }
        let list = self
            .everyday
            .passwords
            .list
            .get_or_insert_with(|| List::new(window, cx));
        list.update(source, cx);
        let scroll = list.scroll.clone();
        Some(
            gpui::list(
                scroll,
                cx.processor(move |shell, i, window, cx| shell.password_item(i, width, window, cx)),
            )
            .size_full()
            .pb(space::s32())
            .into_any_element(),
        )
    }

    fn password_item(
        &mut self,
        i: usize,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if i == 0 {
            return self.password_header(window, cx);
        }
        let Some(list) = &self.everyday.passwords.list else {
            return div().into_any_element();
        };
        let look = cx.look();
        let count = list.count();
        if i == 1 {
            let all = grouped(list.source.len() as u64);
            let label = if list.matched.is_some() {
                format!("{} of {all}", grouped(count as u64))
            } else {
                all
            };
            return div()
                .w_full()
                .flex()
                .flex_col()
                .gap(space::s8())
                .pb(space::s12())
                .child(
                    div()
                        .px(space::s12())
                        .step(text::label())
                        .text_color(look.ink.secondary)
                        .child(format!("Saved passwords · {label}")),
                )
                .child(SearchField::field(
                    &list.field,
                    "Find a site or name",
                    "",
                    width,
                ))
                .into_any_element();
        }
        let Some(login) = list.at(i - 2) else {
            return SettingRow::new("password-no-match", "No matching passwords")
                .about("Try another site or name.")
                .into_any_element();
        };
        let air = space::s12() - space::s2();
        div()
            .w_full()
            .flex()
            .flex_col()
            .bg(look.tone.raised)
            .when(i == 2, |el| el.rounded_t(radius::card()))
            .when(i == count + 1, |el| el.rounded_b(radius::card()))
            .when(i > 2, |el| {
                el.child(div().h(line::edge()).mx(space::s12()).bg(look.guide))
            })
            .child(div().py(air).child(self.login_row(login, cx)))
            .into_any_element()
    }
}

#[cfg(test)]
impl Shell {
    pub(in crate::shell) fn sample_password_search(
        &self,
        query: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.everyday
            .passwords
            .list
            .as_ref()
            .unwrap()
            .find(query.to_owned(), w, cx);
    }

    #[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
    pub(in crate::shell) fn sample_password_scroll(&self) -> ListState {
        self.everyday
            .passwords
            .list
            .as_ref()
            .unwrap()
            .scroll
            .clone()
    }
}
