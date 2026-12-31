//! The passwords in the card: found by site or name, and each opened where it
//! stands. What is secret comes only after the system has said who is here.

use super::super::history::with_menu;
use super::super::listed::{key, Drawn, Of};
use super::*;
use crate::shell::menu::Subject;
use gpui::Pixels;
use zephium_ui::parts::beside::Row;
use zephium_ui::parts::{offer::Offer, place::Empty};
use zephium_ui::sign::{Glyph, Sign};

/// Where one stands in the card.
#[derive(Default)]
pub(super) struct Stands {
    shown: Vec<Login>,
    open: Option<u64>,
}

impl Shell {
    pub(in crate::shell::places) fn password_rows_shown(&self) -> Vec<usize> {
        (0..self.everyday.passwords.beside.shown.len()).collect()
    }

    pub(in crate::shell) fn unfold_password(&mut self, at: usize, cx: &mut Context<Self>) {
        let state = &mut self.everyday.passwords;
        let Some(login) = state.beside.shown.get(at) else {
            return;
        };
        let id = login.id;
        state.beside.open = (state.beside.open != Some(id)).then_some(id);
        // It is seen only for as long as it is looked at.
        state.shown = None;
        self.listed_mut(Of::Passwords).at = Some(at);
        cx.notify();
    }

    pub(in crate::shell::places) fn fold_password(&mut self, cx: &mut Context<Self>) -> bool {
        let state = &mut self.everyday.passwords;
        state.shown = None;
        let some = state.beside.open.take().is_some();
        if some {
            cx.notify();
        }
        some
    }

    pub(in crate::shell::places) fn passwords_beside(
        &mut self,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.read_passwords(cx);
        let words = self.words_of(Of::Passwords, cx);
        let view = self.passwords();
        let (lock, logins) = view.map_or((Lock::Unread, Arc::default()), |v| {
            (v.lock, v.logins.clone())
        });
        let terms = words.to_lowercase();
        let terms: Vec<_> = terms.split_whitespace().take(12).collect();
        let found = logins.iter().filter(|l| list::matches(l, &terms));
        let found: Vec<_> = found.cloned().collect();
        let keys = found.iter().map(|l| key(l.id)).collect();
        self.everyday.passwords.beside.shown = found;
        self.listed_mut(Of::Passwords).asks(&words);
        self.listed_mut(Of::Passwords).lay(keys);
        let nothing = self.everyday.passwords.beside.shown.is_empty();
        let none = nothing
            .then(|| match lock {
                Lock::Lost => Some(
                    Empty::new(
                        "Your passwords can’t be opened",
                        "The key to them is not on this computer.",
                    )
                    .action(
                        Button::new("passwords-why", "What to do").on_press(act(cx, |s, _, cx| {
                            s.show_settings(SettingsGroup::Passwords, cx)
                        })),
                    ),
                ),
                Lock::Unread => None,
                _ if !words.is_empty() => Some(Empty::new(
                    "No password like that",
                    "Try the name of the site, or the name you sign in with.",
                )),
                _ => Some(
                    Empty::new(
                        "No passwords yet",
                        "Sign in to a site, and Zephium offers to save the password.",
                    )
                    .offers(vec![Offer::new(
                        "passwords-bring",
                        "Bring your passwords",
                        "From a file another browser saved",
                        "",
                    )
                    .lead(
                        Glyph::new(Sign::Download)
                            .size(size::icon_m())
                            .color(cx.look().ink.secondary),
                    )
                    .on_press(act(cx, |s, _, cx| {
                        s.show_settings(SettingsGroup::Passwords, cx)
                    }))
                    .into_any_element()]),
                ),
            })
            .flatten();
        let top = self.list_top(Of::Passwords, true, None, cx);
        let mut above = vec![top.into_any_element()];
        if !logins.is_empty() {
            let (find, _) = self.find_line(Of::Passwords, Vec::new(), window, cx);
            above.push(
                div()
                    .pt(space::s4())
                    .pb(space::s4())
                    .child(find)
                    .into_any_element(),
            );
        }
        self.draw_list(
            Drawn {
                of: Of::Passwords,
                side: true,
                width,
                broad: false,
                above,
                none,
            },
            |this, n, window, cx| this.password_beside(n, window, cx),
            cx,
        )
    }

    fn password_beside(
        &mut self,
        n: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let state = &self.everyday.passwords;
        let Some(login) = state.beside.shown.get(n).cloned() else {
            return div().into_any_element();
        };
        let id = login.id;
        let of = id as usize;
        let open = state.beside.open == Some(id);
        let here = self.listed(Of::Passwords).at == Some(n);
        let about = self.menu_subject(cx) == Some(Subject::Login(id));
        let url = format!("{}/", login.site.as_str());
        let lead = self
            .site_lead(&url, login.site.name())
            .draw(look.ink.secondary, &look);
        let name = login.site.name();
        let name = name.strip_prefix("www.").unwrap_or(name).to_owned();
        let mut row = Row::new(("login", of), name)
            .lead(lead)
            .cursor(
                open || here || about,
                here && window.last_input_was_keyboard(),
            )
            .on_press(act(cx, move |s, _, cx| s.unfold_password(n, cx)));
        if open {
            row = row.below(self.password_open(&login, cx));
        } else {
            row = row.under(named(&login)).does(
                Button::icon(("password-copy-beside", of), Sign::Copy, "Copy password")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |s, _, cx| s.want(id, Want::Copy, cx))),
            );
        }
        with_menu(row, Subject::Login(id), cx)
    }

    /// Its name and its secret, each with what copies it.
    fn password_open(&self, login: &Login, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let state = &self.everyday.passwords;
        let (id, of) = (login.id, login.id as usize);
        let shown = state.shown.as_ref().filter(|shown| shown.0 == id);
        let sign = |id: &'static str, sign, name: &'static str| {
            Button::icon((id, of), sign, name)
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
        };
        let line = |name: &'static str, value: gpui::Div| {
            div()
                .flex()
                .items_center()
                .gap(space::s4())
                .min_h(size::control_s())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .step(text::caption())
                                .text_color(look.ink.tertiary)
                                .child(name),
                        )
                        .child(value.step(text::body()).text_color(look.ink.primary)),
                )
        };
        let secret = match shown {
            Some((_, secret, _)) => div().child(SharedString::from(secret.as_str().to_owned())),
            None => div().text_color(look.ink.secondary).child("••••••••••"),
        };
        let seen = shown.is_some();
        let secret = line("Password", secret)
            .child(
                sign(
                    "password-see",
                    Sign::Show,
                    if seen { "Hide" } else { "Show" },
                )
                .on(seen)
                .busy(state.proving.then_some(Turning::Going))
                .on_press(act(cx, move |s, _, cx| {
                    let state = &mut s.everyday.passwords;
                    if state.shown.take_if(|shown| shown.0 == id).is_some() {
                        return cx.notify();
                    }
                    s.want(id, Want::Show, cx);
                })),
            )
            .child(
                sign("password-take", Sign::Copy, "Copy password")
                    .on_press(act(cx, move |s, _, cx| s.want(id, Want::Copy, cx))),
            );
        let name = (!login.name.is_empty()).then(|| {
            let name = login.name.clone();
            let value = div().min_w_0().one_line().child(name.clone());
            line("Username", value).child(
                sign("name-take", Sign::Copy, "Copy username")
                    .on_press(act(cx, move |s, _, cx| s.copy_name(name.clone(), cx))),
            )
        });
        let url = format!("{}/", login.site.as_str());
        let title = login.site.name().to_owned();
        div()
            // A press in here is not one on the row.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .flex()
            .flex_col()
            .gap(space::s6())
            .pl(size::icon_m() + space::s8())
            .pb(space::s6())
            .children(name)
            .child(secret)
            .child(
                div().flex().pt(space::s2()).child(
                    Button::new(("password-site", of), "Open the site")
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |s, w, cx| {
                            s.open_from_place(url.clone(), title.clone(), w, cx)
                        })),
                ),
            )
            .into_any_element()
    }

    pub(super) fn copy_name(&mut self, name: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(name));
        self.say(Sign::Copy, "Username copied", None, cx);
    }

    pub(in crate::shell) fn render_login_menu(&self, id: u64, cx: &Context<Self>) -> Option<Menu> {
        let login = self.passwords()?.logins.iter().find(|l| l.id == id)?;
        let url = format!("{}/", login.site.as_str());
        let title = login.site.name().to_owned();
        let mut copy = vec![self
            .item("login-copy", "Copy password", cx, move |s, _, cx| {
                s.want(id, Want::Copy, cx)
            })
            .sign(Sign::Key)];
        if !login.name.is_empty() {
            let name = login.name.clone();
            let run = move |s: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                s.copy_name(name.clone(), cx)
            };
            copy.push(
                self.item("login-name", "Copy username", cx, run)
                    .sign(Sign::Copy),
            );
        }
        let open = self
            .item("login-site", "Open the site", cx, move |s, w, cx| {
                s.open_from_place(url.clone(), title.clone(), w, cx)
            })
            .sign(Sign::Page);
        let remove = self
            .item("login-remove", "Remove", cx, move |s, _, cx| {
                s.remove_password(id, cx)
            })
            .sign(Sign::Delete)
            .danger();
        Some(
            Menu::new("login-menu", size::menu_wide())
                .group(copy)
                .group(vec![open])
                .group(vec![remove]),
        )
    }
}
