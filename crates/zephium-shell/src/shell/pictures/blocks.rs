//! The blocks a piece of work is made of, each put up by the call that an
//! agent would make. `ZEPHIUM_BLOCKS` names a folder with one `<name>.json`
//! for each: what was asked, the pages behind it, the calls, and what the
//! sources said. With `ZEPHIUM_FETCH` pictures are read once and kept there.

use std::time::Duration;

use gpui::{
    div, AnyElement, AppContext as _, Entity, IntoElement, ParentElement as _, Styled as _,
};
use serde_json::Value;
use zephium_canvas::{Seen, Stands as _};
use zephium_host::cards::runs::blocks::{call, Evidence, Got, Made, Sight, Want};
use zephium_ui::tokens::ActiveLook as _;

use super::Shots;
use crate::shell::answer::Source;
use crate::shell::made::{Head, MadeView};

thread_local! {
    static SHOWN: std::cell::RefCell<Option<Entity<MadeView>>> = const { std::cell::RefCell::new(None) };
}

/// What lies over the canvas while a piece of work is drawn by itself.
pub(in crate::shell) fn layer(cx: &gpui::App) -> Option<AnyElement> {
    let view = SHOWN.with_borrow(Clone::clone)?;
    let wants = view.read(cx).wants(cx);
    let look = cx.look();
    let edge = zephium_ui::tokens::space::s32() * 1.5;
    let el = div()
        .absolute()
        .inset_0()
        .bg(look.tone.well)
        .overflow_hidden();
    let at = div().absolute().left(edge).top(edge);
    let at = at.w(gpui::px(wants.wide)).h(gpui::px(wants.high));
    Some(el.child(at.child(view)).into_any_element())
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// The picture a page names as its own, kept beside the others.
fn named_by(page: &str) -> Option<String> {
    let folder = std::path::PathBuf::from(std::env::var_os("ZEPHIUM_FETCH")?);
    let key = crate::shell::search::key(page);
    let file = folder.join(format!("{key:016x}.named"));
    if let Ok(kept) = std::fs::read_to_string(&file) {
        return Some(kept).filter(|k| !k.is_empty());
    }
    let page = url::Url::parse(page).ok()?;
    let named = tokio::runtime::Handle::current().block_on(async {
        let reader = zephium_host::cards::public_pictures().await;
        let read = tokio::time::timeout(Duration::from_secs(8), reader.of_page(&page));
        read.await.ok()?.ok().map(|p| p.url.to_string())
    });
    println!("{page}: {named:?}");
    let _ = std::fs::write(&file, named.clone().unwrap_or_default());
    named
}

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    let Some(folder) = std::env::var_os("ZEPHIUM_BLOCKS") else {
        return Ok(());
    };
    let only = std::env::var("ZEPHIUM_ASKED").unwrap_or_default();
    let mut files: Vec<_> = std::fs::read_dir(folder)?
        .flatten()
        .map(|f| f.path())
        .collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "json"));
    files.sort();
    for file in files {
        let name = file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if !only.is_empty() && !only.split(',').any(|o| o == name) {
            continue;
        }
        let told: Value = serde_json::from_slice(&std::fs::read(&file)?)?;
        draw(shots, &name, &told)?;
    }
    SHOWN.with_borrow_mut(|shown| *shown = None);
    Ok(())
}

fn draw(shots: &mut Shots, name: &str, told: &Value) -> anyhow::Result<()> {
    let icons = crate::shell::icons::Icons::default();
    let sources: Vec<Source> = list(&told["sources"])
        .iter()
        .map(|s| Source {
            card: None,
            site: text(&s["site"]).into(),
            icon: icons.bundled(&text(&s["host"])),
            title: text(&s["title"]).into(),
            url: Some(text(&s["url"]).into()).filter(|u: &gpui::SharedString| !u.is_empty()),
            live: false,
            entered: false,
            picture: None,
        })
        .collect();
    let made = made_of(name, told)?;
    let got: Vec<(Want, Got)> = serde_json::from_value(told["got"].clone()).unwrap_or_default();
    let stock = Stock::of(name, &got, told);
    let zoom = told["zoom"].as_f64().unwrap_or(1.) as f32;
    let head = Head {
        says: text(&told["says"]).into(),
        why: text(&told["why"]).into(),
        open: text(&told["open"]).into(),
    };
    let works = told["works"].as_bool().unwrap_or(false);
    let view = shots.bench.update(|_, _, cx| {
        let view = cx.new(MadeView::new);
        view.update(cx, |view, cx| {
            for (block, step) in told["steps"].as_object().into_iter().flatten() {
                view.stand_at(block, step.as_u64().unwrap_or(0) as usize);
            }
            let seen = Seen {
                zoom,
                near: true,
                ..Seen::default()
            };
            view.seen(seen, cx);
            view.show(head, made, got, sources, works, cx);
            stock.give(view, cx);
        });
        view
    })?;
    SHOWN.with_borrow_mut(|shown| *shown = Some(view));
    std::thread::sleep(zephium_ui::tokens::motion::open() * 2);
    shots.take(name)
}

/// What a run kept, or what comes of the calls it would make.
pub(in crate::shell) fn made_of(name: &str, told: &Value) -> anyhow::Result<Vec<Made>> {
    // What a run kept is drawn as it stood.
    let mut made: Vec<Made> = serde_json::from_value(told["made"].clone()).unwrap_or_default();
    for one in list(&told["calls"]) {
        let (called, args) = (text(&one[0]), &one[1]);
        // The words of the person hold every figure here, so nothing is a
        // guess that was not meant as one.
        let words = args.to_string();
        let put = call(&called, args, Evidence::new(&[], &words));
        let put = put.map_err(|why| anyhow::anyhow!("{name}, {called}: {why}"))?;
        let mut block = put.made;
        restore_pages(&mut block, args);
        made.push(block);
    }
    Ok(made)
}

/// The pictures and maps of a piece of work, read once and kept.
pub(super) struct Stock {
    pictures: Vec<(bool, String, image::RgbaImage)>,
    atlas: Option<std::sync::Arc<zephium_host::maps::Atlas>>,
}

impl Stock {
    pub fn of(name: &str, got: &[(Want, Got)], told: &Value) -> Self {
        let mut wanted: Vec<(bool, String, String)> = vec![];
        for (_, got) in got {
            let picture = |url: &String| (false, url.clone(), url.clone());
            let sight = |sight: &Sight| match sight {
                Sight::Picture(url) => Some(picture(url)),
                Sight::On { page } => Some((true, page.clone(), named_by(page)?)),
            };
            match got {
                Got::Thing(thing) => wanted.extend(thing.pictures.iter().take(1).map(picture)),
                Got::Seen(all) => wanted.extend(all.iter().filter_map(sight)),
                Got::Shown(all) => {
                    let all = all.iter().flat_map(|clip| &clip.pictures);
                    wanted.extend(all.filter_map(sight));
                }
                _ => {}
            }
        }
        for source in list(&told["sources"]) {
            let page = text(&source["url"]);
            let own = source["picture"].as_str().map(str::to_owned);
            let own = own.or_else(|| named_by(&page));
            let own = own.filter(|url| !zephium_host::cards::runs::blocks::is_sign(url));
            wanted.extend(own.map(|url| (true, page, url)));
        }
        let urls = wanted
            .iter()
            .filter_map(|(.., url)| url::Url::parse(url).ok());
        let read = super::search::pictures_at(name, urls.collect(), 640).into_iter();
        let read: Vec<_> = read
            .filter_map(|(url, image)| Some((url, straight(&image)?)))
            .collect();
        let pictures = wanted.into_iter().filter_map(|(page, of, url)| {
            let url = url::Url::parse(&url).ok()?;
            let (_, image) = read.iter().find(|(at, _)| *at == url)?;
            Some((page, of, image.clone()))
        });
        let pictures = pictures.collect();
        let kept = std::env::var_os("ZEPHIUM_FETCH").map(std::path::PathBuf::from);
        let atlas = kept.map(|kept| {
            let atlas = zephium_host::cards::public_atlas(kept.join("maps"));
            std::sync::Arc::new(tokio::runtime::Handle::current().block_on(atlas))
        });
        Self { pictures, atlas }
    }

    pub fn give(&self, view: &mut MadeView, cx: &mut gpui::Context<MadeView>) {
        let dark = cx.look().is_dark();
        for (page, url, image) in &self.pictures {
            view.picture(*page, url, image.clone(), dark);
        }
        view.set_atlas(self.atlas.clone());
        view.draw_maps(cx);
    }
}

/// As it was before it was made ready for painting.
fn straight(image: &gpui::RenderImage) -> Option<image::RgbaImage> {
    let size = image.size(0);
    let (wide, high) = (size.width.0 as u32, size.height.0 as u32);
    let mut out = image::RgbaImage::from_raw(wide, high, image.as_bytes(0)?.to_vec())?;
    out.pixels_mut().for_each(|p| p.0.swap(0, 2));
    Some(out)
}

/// The pages things were seen on, which a call without its pages drops.
fn restore_pages(made: &mut Made, args: &Value) {
    let mut kept = serde_json::to_value(&*made).unwrap_or_default();
    fn merge(into: &mut Value, from: &Value) {
        match (into, from) {
            (Value::Object(into), Value::Object(from)) => {
                for said in ["page", "rating"] {
                    if let Some(value) = from.get(said) {
                        into.insert(said.into(), value.clone());
                    }
                }
                for (key, value) in from {
                    if let Some(own) = into.get_mut(key) {
                        merge(own, value);
                    }
                }
            }
            (Value::Array(into), Value::Array(from)) => {
                into.iter_mut().zip(from).for_each(|(a, b)| merge(a, b));
            }
            _ => {}
        }
    }
    merge(&mut kept, args);
    if let Ok(whole) = serde_json::from_value(kept) {
        *made = whole;
    }
}
