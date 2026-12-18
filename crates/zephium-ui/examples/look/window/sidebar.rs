//! The sidebar: your apps, a space with its workspaces, what the open one
//! holds, and what is always there.

use gpui::{div, img, App, IntoElement, ParentElement, RenderOnce, Styled, Window};

use super::pages::Page;
use super::pictures::Pictures;
use super::Scene;
use crate::controls::{
    AppTile, Avatar, Badge, Button, ButtonSize, RunState, TabRow, Tone, Typed as _,
};
use crate::glyph::Sign;
use crate::tokens::{radius, size, space, text, ActiveLook as _};

#[derive(IntoElement)]
pub struct Sidebar {
    pub scene: Scene,
    pub pictures: Pictures,
}

impl RenderOnce for Sidebar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let pictures = &self.pictures;
        let site = |page: Page| {
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w(size::ICON_M)
                .child(
                    img(pictures.icon(page))
                        .size(size::MARK)
                        .rounded(radius::MARK * 0.7),
                )
        };
        let lights = div().flex().items_center().gap(space::S8).children(
            look.window_buttons
                .map(|color| div().size(size::WINDOW_BUTTON).rounded_full().bg(color)),
        );
        let top = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(size::SIDEBAR_TOP)
            .pl(space::S6 + space::S2)
            .child(lights)
            .child(Button::icon(
                "hide-sidebar",
                Sign::Sidebar,
                "Hide the sidebar",
            ));
        let wide = (size::SIDEBAR - space::S8 * 2. - space::S6 * 4.) / 5.;
        let tiles = div().flex().flex_none().gap(space::S6).children(
            pictures
                .apps
                .iter()
                .take(5)
                .enumerate()
                .map(|(i, app)| AppTile::new(app.clone()).width(wide).news(i == 0)),
        );
        let space_row = div()
            .flex()
            .flex_none()
            .items_center()
            .h(size::ROW)
            .pl(space::S8)
            .pr((size::CONTROL_M - size::CONTROL_S) / 2.)
            .step(text::SMALL)
            .text_color(look.ink.tertiary)
            .child("Personal")
            .child(div().flex_1())
            .child(
                Button::icon("new-workspace", Sign::Add, "New workspace").size(ButtonSize::Small),
            );
        let quiet = self.scene == Scene::Quiet;
        let mut list = vec![
            TabRow::new("today", "Today")
                .sign(Sign::Today)
                .end("Fri 18")
                .chosen(quiet),
            TabRow::new("headphones", "Headphones")
                .sign(Sign::Headphones)
                .chosen(!quiet)
                .end("12"),
        ];
        if !quiet {
            list.extend([
                TabRow::new("checking", "Checking prices")
                    .inside(1)
                    .run(RunState::Working(super::CAUGHT))
                    .end("0:42"),
                TabRow::new("answer", "Which pair to take")
                    .inside(1)
                    .sign(Sign::Answer)
                    .strong(),
                TabRow::new("shops", "Shops")
                    .inside(1)
                    .sign(Sign::Folder)
                    .group(true),
                TabRow::new("sony", Page::Sony.title())
                    .inside(2)
                    .picture(site(Page::Sony)),
                TabRow::new("bose", Page::Bose.title())
                    .inside(2)
                    .picture(site(Page::Bose)),
                TabRow::new("sennheiser", Page::Sennheiser.title())
                    .inside(2)
                    .picture(site(Page::Sennheiser)),
                TabRow::new("reviews", "Reviews")
                    .inside(1)
                    .sign(Sign::Folder)
                    .end("3")
                    .group(false),
                TabRow::new("matters", "What matters")
                    .inside(1)
                    .sign(Sign::Note),
            ]);
        }
        list.extend([
            TabRow::new("tokyo", "Tokyo in January").sign(Sign::Trip),
            TabRow::new("zephium", "Zephium 2.0").sign(Sign::Workspace),
            TabRow::new("video", "GPUI video").sign(Sign::Film),
        ]);
        let foot = div()
            .flex()
            .flex_col()
            .flex_none()
            .child(
                div()
                    .relative()
                    .child(
                        TabRow::new("needs-you", "Needs you")
                            .sign(Sign::NeedsYou)
                            .strong(),
                    )
                    .child(
                        div()
                            .absolute()
                            .right(space::S8)
                            .top((size::ROW - size::BADGE) / 2.)
                            .child(Badge::new("1", Tone::Wait)),
                    ),
            )
            .child(TabRow::new("tasks", "Tasks").sign(Sign::Task).end("3"))
            .child(TabRow::new("system", "System").sign(Sign::Settings))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S8)
                    .mt(space::S8)
                    .h(size::CONTROL_L)
                    .pl(space::S6)
                    .child(Avatar::new("Crynta"))
                    .child(
                        div()
                            .flex_1()
                            .step(text::BODY)
                            .text_color(look.ink.primary)
                            .child("Crynta"),
                    )
                    .child(Button::icon("profile", Sign::Unfold, "Profile")),
            );
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(size::SIDEBAR)
            .h_full()
            .px(space::S8)
            .pb(space::S8)
            .child(top)
            .child(tiles)
            .child(div().flex_none().h(space::S12))
            .child(space_row)
            .children(list)
            .child(div().flex_1())
            .child(foot)
    }
}
