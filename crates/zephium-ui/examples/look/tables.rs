//! The table in its hardest states, each as it lies in a card on the canvas.

use gpui::{
    div, point, px, size, AnyWindowHandle, App, AppContext as _, Context, Entity, Focusable as _,
    IntoElement, ParentElement, Pixels, Render, Size, Styled, Window,
};

use zephium_ui::material::{Lit, Reach, Relief};
use zephium_ui::parts::table::{Table, TableAt, TableColumn, TableData};
use zephium_ui::tokens::{radius, space, ActiveLook as _, Depth, Look, Mode};

use crate::studio::Studio;

/// Cards side by side on the canvas, each holding one table.
struct Cards(Vec<(Entity<Table>, Size<Pixels>)>);

impl Render for Cards {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        div()
            .size_full()
            .flex()
            .items_start()
            .gap(space::s24())
            .p(space::s24())
            .bg(look.tone.well)
            .children(self.0.iter().map(|(table, size)| {
                div()
                    .flex_none()
                    .w(size.width)
                    .h(size.height)
                    .bg(look.tone.raised)
                    .shadow(look.shadow(Depth::Card))
                    .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
                    .p(space::s8())
                    .child(table.clone())
            }))
    }
}

fn products() -> TableData {
    let names = [
        "Name",
        "Price",
        "Memory",
        "Storage",
        "Screen",
        "Weight",
        "Battery",
        "Why it is here",
    ];
    let rows: [[&str; 8]; 9] = [
        [
            "MacBook Air 13",
            "$999",
            "16 GB",
            "256 GB",
            "13.6\"",
            "1.24 kg",
            "18 h",
            "Light enough to carry all day",
        ],
        [
            "MacBook Pro 14 with the larger chip",
            "$1,999",
            "24 GB",
            "1 TB",
            "14.2\"",
            "1.6 kg",
            "22 h",
            "For the video work\nPorts on both sides",
        ],
        [
            "ThinkPad X1 Carbon Gen 13",
            "$1,729",
            "32 GB",
            "1 TB",
            "14\"",
            "0.99 kg",
            "15 h",
            "The keyboard",
        ],
        [
            "Framework Laptop 13",
            "$1,099",
            "16 GB",
            "512 GB",
            "13.5\"",
            "1.3 kg",
            "11 h",
            "Can be repaired at home, parts are sold one by one and the guides are good",
        ],
        [
            "Zenbook S 14",
            "$1,499",
            "32 GB",
            "1 TB",
            "14\"",
            "1.2 kg",
            "16 h",
            "",
        ],
        [
            "Surface Laptop",
            "$1,199",
            "16 GB",
            "512 GB",
            "13.8\"",
            "1.34 kg",
            "20 h",
            "Touch screen",
        ],
        [
            "XPS 13", "$1,399", "16 GB", "512 GB", "13.4\"", "1.19 kg", "14 h", "—",
        ],
        [
            "Swift Go 14",
            "$849",
            "16 GB",
            "512 GB",
            "14\"",
            "1.32 kg",
            "10 h",
            "Cheapest that will do",
        ],
        ["", "", "", "", "", "", "", ""],
    ];
    TableData {
        columns: names.into_iter().map(TableColumn::new).collect(),
        rows: rows
            .iter()
            .map(|row| row.iter().map(|cell| (*cell).to_owned()).collect())
            .collect(),
    }
}

fn many() -> TableData {
    let mut data = products();
    data.rows = (1..=2_000)
        .map(|n| {
            let mut row = data.rows[n % 8].clone();
            row[0] = format!("{n}. {}", row[0]);
            row
        })
        .collect();
    data
}

/// One card for each table, as large as asked, or as large as the table is.
fn cards(
    of: Vec<(TableData, f32, Option<Size<Pixels>>)>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Cards> {
    let cards = of
        .into_iter()
        .map(|(data, scale, room)| {
            let table = cx.new(|cx| Table::new(data, cx));
            table.update(cx, |table, cx| table.set_scale(scale, cx));
            let size = room.unwrap_or_else(|| {
                let natural = table.update(cx, |table, _| table.natural_size(window));
                let around = space::s8() * 2.;
                size(natural.width + around, natural.height + around)
            });
            (table, size)
        })
        .collect();
    cx.new(|_| Cards(cards))
}

/// Draws the cards, does something with the first table once it has been laid
/// out, and draws what came of it.
fn picture(
    studio: &mut Studio,
    name: String,
    room: Size<Pixels>,
    of: Vec<(TableData, f32, Option<Size<Pixels>>)>,
    act: impl FnOnce(&mut Table, &mut Window, &mut Context<Table>),
) -> anyhow::Result<()> {
    let window = studio
        .cx
        .open_window(room, |window, cx| cards(of, window, cx))?;
    let handle: AnyWindowHandle = window.into();
    studio.cx.run_until_parked();
    studio.refresh(handle)?;
    let table = studio
        .cx
        .update(|cx| window.entity(cx).map(|cards| cards.read(cx).0[0].0.clone()))?;
    studio.cx.update_window(handle, |_, window, cx| {
        table.update(cx, |table, cx| act(table, window, cx));
    })?;
    for _ in 0..3 {
        studio.cx.run_until_parked();
        studio.refresh(handle)?;
    }
    let image = studio.cx.capture_screenshot(handle)?;
    studio
        .cx
        .update_window(handle, |_, window, _| window.remove_window())?;
    studio.save(&name, &image)
}

fn keyboard(window: &mut Window, table: &Table, cx: &mut Context<Table>) {
    window.focus(&table.focus_handle(cx), cx);
}

pub fn write(studio: &mut Studio, mode: Mode, name: &str) -> anyhow::Result<()> {
    picture(
        studio,
        format!("table-new-{name}"),
        size(px(1130.), px(240.)),
        vec![
            (TableData::default(), 1., None),
            (TableData::default(), 1., None),
        ],
        |table, window, cx| keyboard(window, table, cx),
    )?;
    picture(
        studio,
        format!("table-full-{name}"),
        size(px(1440.), px(420.)),
        vec![(products(), 1., None)],
        |table, window, cx| {
            keyboard(window, table, cx);
            table.choose(TableAt::cell(2, 1), TableAt::cell(4, 3), cx);
            table.point_at(Some(5), cx);
        },
    )?;
    picture(
        studio,
        format!("table-writing-{name}"),
        size(px(1000.), px(420.)),
        vec![(products(), 1., Some(size(px(952.), px(360.))))],
        |table, window, cx| table.write(TableAt::cell(1, 7), window, cx),
    )?;
    // Menus come out at once, so that one can be pictured.
    studio.wear(Look {
        reduce_motion: true,
        ..Look::new(mode)
    });
    picture(
        studio,
        format!("table-menu-{name}"),
        size(px(760.), px(520.)),
        vec![(products(), 1., Some(size(px(712.), px(360.))))],
        |table, window, cx| {
            let from = point(px(300.), px(56.));
            table.open_menu(TableAt::name(1), from, window, cx);
        },
    )?;
    studio.wear(Look::new(mode));
    picture(
        studio,
        format!("table-scales-{name}"),
        size(px(1120.), px(440.)),
        vec![
            (products(), 0.6, Some(size(px(420.), px(230.)))),
            (products(), 1.5, Some(size(px(628.), px(380.)))),
        ],
        |table, window, cx| {
            keyboard(window, table, cx);
            table.choose(TableAt::cell(1, 7), TableAt::cell(1, 7), cx);
        },
    )?;
    picture(
        studio,
        format!("table-long-{name}"),
        size(px(720.), px(440.)),
        vec![(many(), 1., Some(size(px(672.), px(392.))))],
        |table, window, cx| {
            keyboard(window, table, cx);
            table.choose(TableAt::cell(1_204, 2), TableAt::cell(1_204, 2), cx);
        },
    )?;
    Ok(())
}
