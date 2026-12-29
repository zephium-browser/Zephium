//! Profiles: what each is known by, making one, changing one and removing
//! one. Each is a browser of its own, in windows of its own.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    div, AnyElement, App, AppContext as _, BorrowAppContext as _, Context, Entity, Global,
    InteractiveElement as _, IntoElement, ParentElement, RenderImage, SharedString, Styled, Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_core::ids::ProfileId;
use zephium_core::profiles::{ProfileAvatar, ProfileAvatarStyle as Style};
use zephium_core::session::PersistedProfile;
use zephium_host::contract::Ask as Wish;
use zephium_host::profiles::{photo, ProfileAsk, ProfilesView};
use zephium_ui::parts::{
    to_render, Ask, Avatar, Body, Button, ButtonKind, ButtonSize, Face, FaceChoice, Menu, MenuItem,
    Opens, SettingRow, TextField, Tone, Turning,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, ActiveLook as _, People as Colours};

use super::{act, settings::Group};
use crate::shell::actions::{CloseProfile, OpenProfile};
use crate::shell::{side, Shell};

/// What the first profile is called until it is given a name: that one is
/// the person, not one of several.
const UNNAMED: &str = "Personal";

pub(in crate::shell) fn open_profile(id: ProfileId) -> impl Fn(&mut Window, &mut App) {
    // The flyout runs inside the active window's update. Looking it up
    // again through App at that point can silently drop the action.
    #[cfg(windows)]
    {
        move |window, cx| window.dispatch_action(Box::new(OpenProfile(id)), cx)
    }
    #[cfg(not(windows))]
    {
        move |_, cx| cx.dispatch_action(&OpenProfile(id))
    }
}

/// The profiles there are, for the Mac's menu bar.
#[derive(Default, PartialEq)]
pub(in crate::shell) struct People(pub Vec<(ProfileId, SharedString)>);
impl Global for People {}

/// A picture that was decoded, and which one it is.
type Seen = (u32, Arc<RenderImage>);

#[derive(Default)]
pub(in crate::shell) struct State {
    pictures: HashMap<ProfileId, Seen>,
    /// Pictures that were asked for once, read or not.
    asked: HashSet<(ProfileId, u32)>,
    sheet: Option<Sheet>,
}

impl State {
    pub(super) fn leave(&mut self) -> bool {
        self.sheet.take().is_some()
    }
}

/// What is asked over the profiles.
enum Sheet {
    Face(FaceSheet),
    Remove {
        id: ProfileId,
        name: SharedString,
        busy: bool,
    },
}

/// A profile being made or changed.
struct FaceSheet {
    /// None makes a new one.
    of: Option<ProfileId>,
    name: Entity<InputState>,
    chosen: Chosen,
    /// The face was touched, so it is kept with the name.
    changed: bool,
    error: Option<&'static str>,
    busy: bool,
    _typed: gpui::Subscription,
}

#[derive(Clone)]
struct Chosen {
    colour: Option<u8>,
    sign: Option<u8>,
    picture: Option<Arc<RenderImage>>,
    /// Where a new picture comes from; none keeps the one there is.
    from: Option<PathBuf>,
}

impl Chosen {
    fn face(&self) -> Face {
        match (&self.picture, self.sign, self.colour) {
            (Some(picture), ..) => Face::Picture(picture.clone()),
            (None, Some(sign), colour) => Face::sign(sign, colour.unwrap_or_default()),
            (None, None, Some(colour)) => Face::Coloured(colour),
            (None, None, None) => Face::Letter,
        }
    }
}

fn decoded(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let image = image::load_from_memory(bytes).ok()?;
    Some(to_render(image.into_rgba8()))
}

impl Shell {
    fn profiles(&self) -> Option<&ProfilesView> {
        Some(&self.everyday.view.as_ref()?.profiles.value)
    }

    fn face_of(&self, id: ProfileId) -> Face {
        let avatar = self
            .profiles()
            .and_then(|view| view.avatars.iter().find(|(p, _)| *p == id))
            .map(|(_, avatar)| avatar);
        match avatar {
            None => Face::Letter,
            Some(a) if a.revision == 0 => Face::Letter,
            Some(a) => match a.style {
                Style::Initials => Face::Coloured(a.color),
                Style::Symbol => Face::sign(a.symbol, a.color),
                Style::Photo => {
                    let picture = self.everyday.people.pictures.get(&id);
                    let picture = picture.filter(|(revision, _)| *revision == a.revision);
                    picture.map_or(Face::Letter, |(_, p)| Face::Picture(p.clone()))
                }
            },
        }
    }

    /// Whose window this is, by name and face. While there is one profile
    /// and nobody has named it, that is the person at this computer.
    pub(in crate::shell) fn whose(&self) -> (SharedString, Face) {
        if self.store.link.private {
            return ("Private window".into(), Face::Private);
        }
        let Some(view) = self.profiles() else {
            return (side::person_name().into(), Face::Letter);
        };
        let here = view.profiles.iter().find(|p| p.id == view.current);
        let face = self.face_of(view.current);
        match here {
            Some(here) if view.profiles.len() > 1 || here.name != UNNAMED => {
                (here.name.clone().into(), face)
            }
            _ => (side::person_name().into(), face),
        }
    }

    /// Another window may have added or changed one.
    pub(crate) fn read_people(&mut self, cx: &mut Context<Self>) {
        if !self.store.link.private && self.everyday.view.is_some() {
            self.browse_then(Wish::Profiles(ProfileAsk::Refresh), |_, _, _| {}, cx);
        }
    }

    pub(super) fn people_changed(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.profiles() else { return };
        if !self.store.link.private {
            let there = view.profiles.iter();
            let people = People(there.map(|p| (p.id, p.name.clone().into())).collect());
            if cx.try_global::<People>() != Some(&people) {
                cx.set_global(people);
                #[cfg(target_os = "macos")]
                crate::shell::refresh_menus(cx);
            }
        }
        self.read_pictures(cx);
    }

    /// The owner hands out one picture at a time.
    fn read_pictures(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.profiles() else { return };
        let known = |id: &ProfileId, revision: u32| {
            let picture = self.everyday.people.pictures.get(id);
            picture.is_some_and(|(seen, _)| *seen == revision)
        };
        if let Some((id, revision, bytes)) = view.photo.clone()
            && !known(&id, revision)
        {
            cx.spawn(async move |this, cx| {
                let read = tokio::task::spawn_blocking(move || decoded(&bytes));
                let Ok(Some(picture)) = read.await else {
                    return;
                };
                let _ = this.update(cx, |this, cx| {
                    let pictures = &mut this.everyday.people.pictures;
                    pictures.insert(id, (revision, picture));
                    cx.notify();
                });
            })
            .detach();
        }
        let asked = &self.everyday.people.asked;
        let next = view.avatars.iter().find(|(id, avatar)| {
            avatar.style == Style::Photo
                && !known(id, avatar.revision)
                && !asked.contains(&(*id, avatar.revision))
        });
        if let Some((id, revision)) = next.map(|(id, a)| (*id, a.revision)) {
            self.everyday.people.asked.insert((id, revision));
            self.browse_then(
                Wish::Profiles(ProfileAsk::Photo(id, revision)),
                |this, _, cx| this.read_pictures(cx),
                cx,
            );
        }
    }

    // The menu ----------------------------------------------------------------

    /// The profiles, once there is more than one, and the way to another.
    pub(super) fn profile_lines(&self, cx: &Context<Self>) -> Vec<MenuItem> {
        let mut lines = Vec::new();
        if let Some(view) = self.profiles().filter(|view| view.profiles.len() > 1) {
            lines.extend(view.profiles.iter().enumerate().map(|(n, p)| {
                let id = p.id;
                let avatar = Avatar::new(p.name.clone()).face(self.face_of(id));
                let item = MenuItem::new(("person-profile", n), p.name.clone()).avatar(avatar);
                if id == view.current {
                    // Already here: it only closes the menu.
                    item.ticked().on_press(|_, _| {})
                } else {
                    item.on_press(open_profile(id))
                }
            }));
        }
        lines.push(self.new_profile_line(cx));
        lines
    }

    fn new_profile_line(&self, cx: &Context<Self>) -> MenuItem {
        MenuItem::new("person-new-profile", "New profile…")
            .sign(Sign::Add)
            .on_press(act(cx, |this, window, cx| this.new_profile(window, cx)))
    }

    // The settings ------------------------------------------------------------

    pub(super) fn profile_rows(&self, cx: &Context<Self>) -> Vec<(String, AnyElement)> {
        let Some(view) = self.profiles() else {
            return Vec::new();
        };
        let head = SettingRow::new("profiles-about", "Keep things apart")
            .about(
                "Each profile is a browser of its own, with its own sign-ins, history, bookmarks \
                 and workspaces, in windows of its own.",
            )
            .control(
                Button::new("profiles-new", "New profile")
                    .on_press(act(cx, |this, window, cx| this.new_profile(window, cx))),
            );
        let mut rows = vec![(
            "new profile people accounts work".to_owned(),
            head.into_any_element(),
        )];
        for (n, p) in view.profiles.iter().enumerate() {
            rows.push((
                format!("profile {}", p.name),
                self.profile_row(n, p, view, cx),
            ));
        }
        for (i, rule) in view.links.iter().enumerate() {
            use zephium_host::profiles::LinkSource;
            let Some(profile) = view.profiles.iter().find(|p| p.id == rule.profile) else {
                continue;
            };
            let title = match &rule.source {
                LinkSource::Site(site) => format!("Links to {site}"),
                LinkSource::App { name, .. } => format!("Links from {name}"),
            };
            let rule = rule.clone();
            rows.push((
                format!("profile links {} {title}", profile.name),
                SettingRow::new(("link-rule", i), title)
                    .about(format!("Open in {} on this computer", profile.name))
                    .control(Button::new(("forget-link", i), "Forget").on_press(act(
                        cx,
                        move |s, _, cx| {
                            s.browse(Wish::Profiles(ProfileAsk::ForgetLink(rule.clone())), cx)
                        },
                    )))
                    .into_any_element(),
            ));
        }
        rows
    }

    fn profile_row(
        &self,
        n: usize,
        p: &PersistedProfile,
        view: &ProfilesView,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = p.id;
        let here = id == view.current;
        let button = |key: &'static str, name: &'static str| {
            Button::new((key, n), name)
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
        };
        let open = (!here).then(|| button("profile-open", "Open").on_press(open_profile(id)));
        let change = button("profile-change", "Change")
            .on_press(act(cx, move |this, window, cx| {
                this.change_profile(id, window, cx)
            }));
        // The one this window belongs to can't go while it is looked at.
        let more = (!here).then(|| {
            let name: SharedString = p.name.clone().into();
            let remove = MenuItem::new(("profile-remove", n), "Remove…")
                .sign(Sign::Delete)
                .danger()
                .on_press(act(cx, move |this, window, cx| {
                    this.ask_to_remove(id, name.clone(), window, cx)
                }));
            let menu = Menu::new(("profile-menu", n), size::menu_choices()).group(vec![remove]);
            Opens::new(
                ("profile-more", n),
                move |open, press| {
                    Button::icon(("profile-more-button", n), Sign::More, "More")
                        .size(ButtonSize::Small)
                        .on(open)
                        .on_press(move |window, cx| press(window, cx))
                },
                Body::Menu(menu),
            )
            .anchor(gpui::Anchor::TopRight)
        });
        // This window's own is called what the sidebar calls it.
        let name = if here {
            self.whose().0
        } else {
            p.name.clone().into()
        };
        let row = SettingRow::new(("profile", n), name.clone())
            .lead(
                Avatar::new(name)
                    .face(self.face_of(id))
                    .size(size::control_l()),
            )
            .control(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s4())
                    .children(open)
                    .child(change)
                    .children(more),
            );
        let row = if here { row.about("This window") } else { row };
        row.into_any_element()
    }

    // Making and changing one -------------------------------------------------

    pub fn new_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.link.private {
            return self.notice("Make a profile from a window that isn’t private.", cx);
        }
        let taken: Vec<u8> = self
            .profiles()
            .into_iter()
            .flat_map(|view| &view.avatars)
            .filter(|(_, a)| a.revision > 0)
            .map(|(_, a)| a.color)
            .collect();
        // Graphite is the quietest, so it is offered last.
        let mut free = (1..Colours::COUNT).chain([0]);
        let colour = free.find(|n| !taken.contains(n)).unwrap_or(1);
        let chosen = Chosen {
            colour: Some(colour),
            sign: None,
            picture: None,
            from: None,
        };
        self.profile_sheet(None, "", chosen, window, cx);
    }

    fn change_profile(&mut self, id: ProfileId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.profiles() else { return };
        let Some(p) = view.profiles.iter().find(|p| p.id == id) else {
            return;
        };
        let name = if id == view.current {
            self.whose().0.to_string()
        } else {
            p.name.clone()
        };
        let avatar = view.avatars.iter().find(|(p, _)| *p == id).map(|(_, a)| *a);
        let avatar = avatar.filter(|a| a.revision > 0);
        let chosen = Chosen {
            colour: avatar
                .filter(|a| a.style != Style::Photo)
                .map(|avatar| avatar.color),
            sign: avatar
                .filter(|a| a.style == Style::Symbol)
                .map(|avatar| avatar.symbol),
            picture: match self.face_of(id) {
                Face::Picture(picture) => Some(picture),
                _ => None,
            },
            from: None,
        };
        self.profile_sheet(Some(id), &name, chosen, window, cx);
    }

    fn profile_sheet(
        &mut self,
        of: Option<ProfileId>,
        name: &str,
        chosen: Chosen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_settings(Group::Account, cx);
        // The sheet's field has the keys, not the place it opens over.
        self.places.arriving = None;
        let name = name.to_owned();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Work, school, a client")
                .default_value(name)
        });
        let typed = cx.subscribe(&input, |this: &mut Self, _, e: &InputEvent, cx| match e {
            InputEvent::PressEnter { .. } => this.keep_profile(cx),
            InputEvent::Change => {
                if let Some(Sheet::Face(sheet)) = &mut this.everyday.people.sheet {
                    sheet.error = None;
                }
                cx.notify();
            }
            _ => {}
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        self.everyday.people.sheet = Some(Sheet::Face(FaceSheet {
            of,
            name: input,
            chosen,
            changed: of.is_none(),
            error: None,
            busy: false,
            _typed: typed,
        }));
        cx.notify();
    }

    fn choose_face(&mut self, choose: impl FnOnce(&mut Chosen), cx: &mut Context<Self>) {
        if let Some(Sheet::Face(sheet)) = &mut self.everyday.people.sheet {
            choose(&mut sheet.chosen);
            sheet.changed = true;
            sheet.error = None;
            cx.notify();
        }
    }

    fn choose_picture(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Use it".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.pop() else { return };
            let from = path.clone();
            let read = tokio::task::spawn_blocking(move || {
                let bytes = photo(&path)?;
                decoded(&bytes).ok_or("Choose another picture.")
            });
            let Ok(read) = read.await else { return };
            let _ = this.update(cx, |this, cx| match read {
                Ok(picture) => this.choose_face(
                    |chosen| {
                        chosen.picture = Some(picture);
                        chosen.from = Some(from);
                    },
                    cx,
                ),
                Err(words) => {
                    if let Some(Sheet::Face(sheet)) = &mut this.everyday.people.sheet {
                        sheet.error = Some(words);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Keeps what the sheet says. A new profile opens in its window.
    fn keep_profile(&mut self, cx: &mut Context<Self>) {
        let Some(Sheet::Face(sheet)) = &mut self.everyday.people.sheet else {
            return;
        };
        let name = sheet.name.read(cx).value().trim().to_owned();
        if name.is_empty() || sheet.busy {
            return;
        }
        sheet.busy = true;
        let of = sheet.of;
        cx.notify();
        // The list may have changed in another window since it was read.
        self.browse_then(
            Wish::Profiles(ProfileAsk::Refresh),
            move |this, done, cx| {
                let Some(view) = this.profiles().filter(|_| done.is_ok()) else {
                    return this.profile_kept(None, done, cx);
                };
                let ask = match of {
                    None => Some(ProfileAsk::Create(name)),
                    Some(id) => view
                        .profiles
                        .iter()
                        .any(|p| p.id == id && p.name != name)
                        .then_some(ProfileAsk::Rename(id, name)),
                };
                let before: Vec<_> = view.profiles.iter().map(|p| p.id).collect();
                let Some(ask) = ask else {
                    return this.keep_face(of, cx);
                };
                this.browse_then(
                    Wish::Profiles(ask),
                    move |this, done, cx| {
                        if done.is_err() {
                            return this.profile_kept(None, done, cx);
                        }
                        let made = this.profiles().and_then(|view| {
                            let mut all = view.profiles.iter().map(|p| p.id);
                            all.find(|id| !before.contains(id))
                        });
                        this.keep_face(of.or(made), cx);
                    },
                    cx,
                );
            },
            cx,
        );
    }

    fn keep_face(&mut self, of: Option<ProfileId>, cx: &mut Context<Self>) {
        let Some(id) = of else {
            return self.profile_kept(None, Ok(()), cx);
        };
        let revision = self
            .profiles()
            .and_then(|view| view.avatars.iter().find(|(p, _)| *p == id))
            .map_or(0, |(_, avatar)| avatar.revision);
        let Some(Sheet::Face(sheet)) = &self.everyday.people.sheet else {
            return;
        };
        let chosen = sheet.chosen.clone();
        // A picture that stays needs no second copy.
        let same = chosen.picture.is_some() && chosen.from.is_none();
        if !sheet.changed || same {
            return self.profile_kept(Some(id), Ok(()), cx);
        }
        let avatar = ProfileAvatar {
            style: match (&chosen.picture, chosen.sign) {
                (Some(_), _) => Style::Photo,
                (None, Some(_)) => Style::Symbol,
                (None, None) => Style::Initials,
            },
            color: chosen.colour.unwrap_or_default(),
            symbol: chosen.sign.unwrap_or_default(),
            revision,
        };
        self.browse_then(
            Wish::Profiles(ProfileAsk::Avatar(id, avatar, chosen.from)),
            move |this, done, cx| this.profile_kept(Some(id), done, cx),
            cx,
        );
    }

    fn profile_kept(
        &mut self,
        of: Option<ProfileId>,
        done: Result<(), &'static str>,
        cx: &mut Context<Self>,
    ) {
        let Some(Sheet::Face(sheet)) = &mut self.everyday.people.sheet else {
            return;
        };
        sheet.busy = false;
        match (done, of) {
            (Ok(()), Some(id)) => {
                let new = sheet.of.is_none();
                self.everyday.people.leave();
                if new {
                    cx.dispatch_action(&OpenProfile(id));
                }
            }
            // It is there, only its picture is not: the sheet now changes it.
            (Err(words), Some(id)) => {
                sheet.of = Some(id);
                sheet.error = Some(words);
            }
            (done, None) => sheet.error = done.err().or(Some("Couldn’t make the profile.")),
        }
        cx.notify();
    }

    // Removing one ------------------------------------------------------------

    fn ask_to_remove(
        &mut self,
        id: ProfileId,
        name: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.everyday.people.sheet = Some(Sheet::Remove {
            id,
            name,
            busy: false,
        });
        self.focus_place(window, cx);
        cx.notify();
    }

    pub(in crate::shell) fn remove_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Sheet::Remove { id, busy, .. }) = &mut self.everyday.people.sheet else {
            return;
        };
        if !std::mem::replace(busy, true) {
            cx.dispatch_action(&CloseProfile {
                profile: *id,
                asks: window.window_handle().window_id().as_u64(),
            });
        }
        cx.notify();
    }

    /// Its windows are closed, or why they are not. What it kept goes now.
    pub fn profile_closed(
        &mut self,
        id: ProfileId,
        done: Result<(), &'static str>,
        cx: &mut Context<Self>,
    ) {
        let asked = matches!(
            &self.everyday.people.sheet,
            Some(Sheet::Remove { id: asked, busy: true, .. }) if *asked == id
        );
        if !asked {
            return;
        }
        if let Err(words) = done {
            self.everyday.people.leave();
            return self.notice(words, cx);
        }
        let opens = self.profiles().is_some_and(|view| view.selected == id);
        let here = self.profiles().map(|view| view.current);
        // Zephium opens as another one from now on.
        let first = match here.filter(|_| opens) {
            Some(here) => ProfileAsk::Select(here),
            None => ProfileAsk::Refresh,
        };
        self.browse_then(
            Wish::Profiles(first),
            move |this, done, cx| {
                if done.is_err() {
                    return this.profile_gone(done, cx);
                }
                this.browse_then(
                    Wish::Profiles(ProfileAsk::Refresh),
                    move |this, _, cx| {
                        this.browse_then(
                            Wish::Profiles(ProfileAsk::Remove(id)),
                            move |this, done, cx| {
                                if done.is_ok() {
                                    crate::launcher::left(id, cx);
                                }
                                this.profile_gone(done, cx)
                            },
                            cx,
                        )
                    },
                    cx,
                )
            },
            cx,
        );
    }

    fn profile_gone(&mut self, done: Result<(), &'static str>, cx: &mut Context<Self>) {
        let sheet = self.everyday.people.sheet.take();
        let left = self.profiles().and_then(|view| view.cleanup_error);
        match (done.err().or(left), sheet) {
            (Some(words), _) => self.notice(words, cx),
            (None, Some(Sheet::Remove { name, .. })) => {
                self.say(Sign::Delete, format!("Removed “{name}”"), None, cx)
            }
            _ => {}
        }
    }

    pub(super) fn render_profile_sheet(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let leave = |name: &'static str| {
            Button::new("profile-no", name).on_press(act(cx, |this, window, cx| {
                this.everyday.people.leave();
                this.focus_place(window, cx);
                cx.notify();
            }))
        };
        let ask = match self.everyday.people.sheet.as_ref()? {
            Sheet::Face(sheet) => self.face_ask(sheet, leave("Cancel"), cx),
            Sheet::Remove { id, name, busy } => Ask::new(
                "profile-remove-ask",
                Sign::Delete,
                format!("Remove “{name}”?"),
            )
            .tone(Tone::Bad)
            .means(if self.profiles().is_some_and(|v| v.shared.contains(id)) {
                "This erases its history, bookmarks and workspaces here, and its sign-ins and site data in both Zephium 1.0 and 2.0. You can’t undo this."
            } else {
                "Its windows close. Its sign-ins, history, bookmarks and workspaces are erased from this computer and can’t be brought back."
            })
            .width(size::ask())
            .answer(leave("Keep it").disabled(*busy))
            .answer(
                Button::new("profile-yes", "Remove")
                    .kind(ButtonKind::Danger)
                    .busy(busy.then_some(Turning::Going))
                    .on_press(act(cx, |this, window, cx| this.remove_profile(window, cx))),
            ),
        };
        Some(
            div()
                .id("profile-sheet")
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(look.tone.well.opacity(0.75))
                .child(ask)
                .into_any_element(),
        )
    }

    fn face_ask(&self, sheet: &FaceSheet, no: Button, cx: &Context<Self>) -> Ask {
        let name = sheet.name.read(cx).value();
        // Until it has a name it has no letter either.
        let unnamed = name.trim().is_empty();
        let shown = if unnamed { "A" } else { name.trim() };
        let face = match sheet.chosen.face() {
            Face::Coloured(colour) if unnamed => Face::Sign(Sign::Person, colour),
            face => face,
        };
        let (title, means, yes) = match sheet.of {
            None => (
                "New profile",
                "A browser of its own: nothing you do in it mixes with this one.",
                "Make profile",
            ),
            Some(_) => ("Change profile", "", "Done"),
        };
        let wide = FaceChoice::width();
        let mut field = TextField::new(&sheet.name, "Name", wide);
        if let Some(words) = sheet.error {
            field = field.error(words);
        }
        let shell = cx.weak_entity();
        let colour = {
            let shell = shell.clone();
            move |n, _: &mut Window, cx: &mut App| {
                let _ = shell.update(cx, |this, cx| {
                    this.choose_face(
                        |chosen| {
                            chosen.picture = None;
                            chosen.colour = Some(n);
                        },
                        cx,
                    )
                });
            }
        };
        let sign = move |sign: Option<u8>, _: &mut Window, cx: &mut App| {
            let _ = shell.update(cx, |this, cx| {
                this.choose_face(
                    |chosen| {
                        chosen.picture = None;
                        chosen.sign = sign;
                        // A sign needs a ground to stand on.
                        chosen.colour.get_or_insert(1);
                    },
                    cx,
                )
            });
        };
        let chosen = &sheet.chosen;
        let pictured = chosen.picture.is_some();
        let letter = if pictured { None } else { Some(chosen.sign) };
        let choice = FaceChoice::new(
            "profile-face",
            shown,
            chosen.colour.filter(|_| !pictured),
            letter,
            colour,
            sign,
        );
        let photo = if pictured {
            "Another picture…"
        } else {
            "Use a picture…"
        };
        Ask::new("profile-ask", Sign::Person, title)
            .avatar(Avatar::new(shown.to_owned()).face(face).size(size::face()))
            .means(means)
            .inside(field)
            .inside(choice)
            .aside(
                Button::new("profile-photo", photo)
                    .kind(ButtonKind::Bare)
                    .sign(Sign::Picture)
                    .on_press(act(cx, |this, _, cx| this.choose_picture(cx))),
            )
            .answer(no)
            .answer(
                Button::new("profile-keep", yes)
                    .kind(ButtonKind::Main)
                    .disabled(unnamed)
                    .busy(sheet.busy.then_some(Turning::Going))
                    .on_press(act(cx, |this, _, cx| this.keep_profile(cx))),
            )
    }
}

#[cfg(debug_assertions)]
impl Shell {
    /// Writes the name in the sheet, as from the keyboard.
    pub fn name_profile(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Sheet::Face(sheet)) = &self.everyday.people.sheet {
            let name = name.to_owned();
            sheet
                .name
                .update(cx, |input, cx| input.set_value(name, window, cx));
            cx.notify();
        }
    }

    /// Asks to change the profile at `n`, or whether it should go.
    pub fn ask_about_profile(
        &mut self,
        n: usize,
        remove: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let there = self.profiles().and_then(|view| view.profiles.get(n));
        let Some((id, name)) = there.map(|p| (p.id, p.name.clone())) else {
            return;
        };
        if remove {
            self.ask_to_remove(id, name.into(), window, cx);
        } else {
            self.change_profile(id, window, cx);
        }
    }
}
