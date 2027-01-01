//! Searches as they are really found. `ZEPHIUM_CAPTURES` names a directory
//! of saved results pages, kept out of the repository: `<name>.json` with the
//! page's `url` and the `snapshot` the reader made of it, and `pictures.tsv`
//! with the address and the file of each small picture they show. What an
//! engine tells of the day on a page of its own is `<name>.news.json`. In `known`
//! lies what open sources say of the same things, in the parts a sheet takes.

use super::*;
use crate::shell::search;
use base64::Engine as _;
use std::sync::Arc;
use zephium_core::search::SearchEngine;
use zephium_host::product::CanvasEdit;
use zephium_search::{
    Access, HiddenPage, Kind, PageFailure, Reading, Request, ResultsPage, ResultsSource,
    Source as _, Subject,
};

/// A page of results, and the news to the same words.
struct Saved(String, Option<String>);

impl ResultsSource for Saved {
    fn load(&self, url: url::Url) -> Reading<Result<ResultsPage, PageFailure>> {
        let html = match url.query_pairs().any(|(k, v)| k == "tbm" && v == "nws") {
            true => self.1.clone(),
            false => Some(self.0.clone()),
        };
        Box::pin(async move {
            Ok(ResultsPage {
                url,
                html: html.ok_or(PageFailure::External)?,
                truncated: false,
            })
        })
    }

    /// What the page showed itself lies beside it.
    fn open(
        &self,
        url: url::Url,
        _: bool,
    ) -> Reading<Result<zephium_search::OpenResults, PageFailure>> {
        let page = self.load(url);
        Box::pin(async move {
            let shows: zephium_search::PagePictures = Box::new(|asked| {
                let list = listed();
                let tile = move |url: url::Url| {
                    let file = std::fs::read(list.get(url.as_str())?).ok()?;
                    let image = image::load_from_memory(&file).ok()?.to_rgba8();
                    Some(zephium_search::PageTile {
                        url,
                        width: image.width(),
                        height: image.height(),
                        rgba: image.into_raw(),
                    })
                };
                Box::pin(async move { asked.into_iter().filter_map(tile).collect() })
            });
            Ok(((page.await?, vec![]), Some(shows)))
        })
    }
}

/// The addresses of pictures and the files they lie in.
fn listed() -> HashMap<String, PathBuf> {
    let list = std::fs::read_to_string(captures().join("pictures.tsv")).unwrap_or_default();
    let lines = list.lines().filter_map(|line| line.split_once('\t'));
    let file = |(url, file): (&str, &str)| (url.to_owned(), file.into());
    lines.map(file).collect()
}

fn captures() -> PathBuf {
    std::env::var("ZEPHIUM_CAPTURES").unwrap_or_default().into()
}

/// The page keeps its marks as files. The reader hands on their pixels.
fn with_marks(snapshot: &str) -> String {
    let base64 = &base64::engine::general_purpose::STANDARD;
    let mut parts = snapshot.split("data:image/png;base64,");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (file, rest) = part.split_once('"').unwrap_or((part, ""));
        let side = zephium_core::icon::ICON_SIDE as u32;
        let pixels = base64
            .decode(file)
            .ok()
            .and_then(|bytes| image::load_from_memory(&bytes).ok())
            .map(|mark| mark.resize_exact(side, side, image::imageops::FilterType::Lanczos3))
            .and_then(|mark| zephium_core::icon::encode_rgba32(&mark.to_rgba8()));
        if let Some(pixels) = pixels {
            out.push_str(&format!(
                "data:{};base64,{pixels}",
                zephium_core::icon::RGBA32_MIME
            ));
        }
        out.push('"');
        out.push_str(rest);
    }
    out
}

/// A page of results with these pages: address, title and passage.
pub(super) fn named(query: &str, rows: &[[String; 3]]) -> anyhow::Result<Subject> {
    let rows = rows.iter().map(|[url, title, text]| {
        format!("<article><h2><a href='{url}'>{title}</a></h2><p>{text}</p></article>")
    });
    let page = HiddenPage {
        reader: &Saved(format!("<main>{}</main>", rows.collect::<String>()), None),
        engine: SearchEngine::DuckDuckGo,
    };
    let request = Request::new(query, zephium_search::Mode::Everything);
    let search = page.search(request, Access::Private, |_| {});
    Ok(tokio::runtime::Handle::current().block_on(search)?)
}

pub(super) fn found(name: &str) -> anyhow::Result<Subject> {
    if let Ok(rows) = std::fs::read(captures().join(format!("known/{name}.rows.json"))) {
        return named(name, &serde_json::from_slice::<Vec<[String; 3]>>(&rows)?);
    }
    let file = std::fs::read(captures().join(format!("{name}.json")))?;
    let page: serde_json::Value = serde_json::from_slice(&file)?;
    let text = |key: &str| page[key].as_str().unwrap_or_default();
    let url = url::Url::parse(text("url"))?;
    let engine = SearchEngine::of_results_url(&url).unwrap_or(SearchEngine::DuckDuckGo);
    let query = url
        .query_pairs()
        .find(|(key, _)| key == "q")
        .map(|(_, words)| words.into_owned())
        .unwrap_or_default();
    let read = |page: &serde_json::Value| {
        let html = page["snapshot"].as_str()?;
        Some(with_marks(
            html.trim_start_matches(|c: char| c.is_ascii_digit()),
        ))
    };
    let news = std::fs::read(captures().join(format!("{name}.news.json"))).ok();
    let news = news.and_then(|file| serde_json::from_slice(&file).ok());
    let page = HiddenPage {
        reader: &Saved(
            read(&page).unwrap_or_default(),
            news.as_ref().and_then(read),
        ),
        engine,
    };
    // The saved pages were asked for in this language.
    let request = Request {
        language: "en".into(),
        ..Request::new(&query, zephium_search::Mode::Everything)
    };
    let search = page.search(request, Access::Private, |_| {});
    Ok(tokio::runtime::Handle::current().block_on(search)?)
}

/// Searches for what a saved page was asked, as the field and the owner of
/// searches do it together.
pub(super) fn ask(bench: &mut Bench, name: &str, time: Option<&str>) -> anyhow::Result<CardId> {
    asked_for(bench, name, time, false).map(|(card, _)| card)
}

pub(in crate::shell) type Looks = Vec<(url::Url, gpui::RenderImage)>;

/// The pictures of a search.
fn looks(name: &str, subject: &Subject) -> Looks {
    let sheet = zephium_search::Sheet::new(subject);
    let shots = sheet.shots.iter().map(|s| &s.picture).take(12);
    let pages = sheet.pages.iter().filter_map(|p| p.picture.as_ref());
    let clips = sheet.clips.iter().filter_map(|c| c.picture.as_ref());
    let beside = sheet
        .wares
        .iter()
        .chain(&sheet.about_it)
        .chain(&sheet.nearby);
    let pages = pages.chain(beside.clone().filter_map(|p| p.picture.as_ref()));
    let icons = sheet.pages.iter().chain(beside);
    let icons = icons.filter_map(|p| p.icon.as_ref());
    let urls: Vec<url::Url> = shots
        .chain(pages)
        .chain(clips)
        .map(|p| &p.url)
        .chain(icons)
        .chain(sheet.badges())
        .filter(|url| matches!(url.scheme(), "https") && url.fragment() != Some("still"))
        .filter(|url| !zephium_search::only_page_shows(url))
        .cloned()
        .collect();
    pictures_at(name, urls, 640)
}

/// Pictures from their files, and those without one as the product reads them.
/// Where `ZEPHIUM_FETCH` names a folder they are read once and kept there.
pub(super) fn pictures_at(name: &str, urls: Vec<url::Url>, side: u32) -> Looks {
    let files = listed();
    let decode = |bytes: &[u8]| crate::media::decode(bytes, side);
    let kept = std::env::var_os("ZEPHIUM_FETCH").map(PathBuf::from);
    let kept = kept.filter(|folder| folder.is_dir());
    let file_of = |url: &url::Url| {
        let name = format!("{:016x}", search::key(url.as_str()));
        kept.as_ref().map(|folder| folder.join(name))
    };
    let mut out = Looks::new();
    let mut missing = Vec::new();
    for url in urls {
        let file = files.get(url.as_str()).cloned();
        let file = file.or_else(|| file_of(&url));
        match file.and_then(|file| std::fs::read(file).ok()) {
            Some(bytes) => out.extend(decode(&bytes).map(|image| (url, image))),
            None => missing.push(url),
        }
    }
    if std::env::var_os("ZEPHIUM_FETCH").is_none() || missing.is_empty() {
        return out;
    }
    let fetched = tokio::runtime::Handle::current().block_on(async {
        let reader = Arc::new(zephium_host::cards::public_pictures().await);
        let began = std::time::Instant::now();
        let mut reads = tokio::task::JoinSet::new();
        for url in missing {
            let reader = reader.clone();
            reads.spawn(async move {
                let picture = zephium_search::Picture {
                    url: url.clone(),
                    width: None,
                    height: None,
                    shape: None,
                };
                let read = tokio::time::timeout(Duration::from_secs(8), reader.fetch(&picture));
                match read.await {
                    Ok(Ok(read)) => Some((url, read.image().bytes.to_vec(), began.elapsed())),
                    why => {
                        println!("no picture at {url}: {:?}", why.map(|read| read.err()));
                        None
                    }
                }
            });
        }
        let all = reads.len();
        let there: Vec<_> = reads.join_all().await.into_iter().flatten().collect();
        let mut times: Vec<u128> = there.iter().map(|(_, _, t)| t.as_millis()).collect();
        times.sort();
        println!("{name}: {} of {all} pictures, ms {times:?}", there.len());
        there
    });
    for (url, bytes, _) in &fetched {
        if let Some(file) = file_of(url) {
            let _ = std::fs::write(file, bytes);
        }
    }
    let read = fetched.into_iter();
    out.extend(read.filter_map(|(url, bytes, _)| Some((url, decode(&bytes)?))));
    out
}

/// What the pages that stand large say of themselves, read as the product
/// reads it and kept beside the pictures.
fn leads(
    name: &str,
    subject: &Subject,
) -> Vec<(zephium_search::Page, zephium_search::Told, Looks, Looks)> {
    let Some(folder) = std::env::var_os("ZEPHIUM_FETCH").map(PathBuf::from) else {
        return Vec::new();
    };
    let sheet = zephium_search::Sheet::new(subject);
    let mut out = Vec::new();
    for page in search::SearchLayer::leading_pages(&sheet) {
        let Some(door) = page.door.clone() else {
            println!("{name}: no door to {}", page.site);
            continue;
        };
        let of = match &sheet.seek {
            zephium_search::form::Seek::Words => door.url.to_string(),
            seek => format!("{} {seek:?}", door.url),
        };
        let file = folder.join(format!("{:016x}.told", search::key(&of)));
        let there = std::fs::read(&file).ok();
        let told: Option<zephium_search::Told> = match there {
            Some(there) => serde_json::from_slice(&there).unwrap_or_default(),
            None => {
                let began = std::time::Instant::now();
                let told = tokio::runtime::Handle::current().block_on(async {
                    let reader = zephium_host::cards::public_pictures().await;
                    let reader = reader.with_films(true);
                    let read = reader.told(&door, &page.title, page.text.as_deref(), &sheet.seek);
                    tokio::time::timeout(Duration::from_secs(8), read).await
                });
                let told = told.ok().and_then(Result::ok);
                println!(
                    "{name}: {} said {} parts, picture {}, in {} ms",
                    door.url,
                    told.as_ref().map_or(-1, |told| told.words.len() as i64),
                    told.as_ref().is_some_and(|told| told.picture.is_some()),
                    began.elapsed().as_millis()
                );
                let _ = std::fs::write(&file, serde_json::to_vec(&told).unwrap_or_default());
                told
            }
        };
        if let Some(told) = told {
            let url = told.picture.iter().map(|picture| picture.url.clone());
            let looks = pictures_at(name, url.collect(), 1280);
            let marks = pictures_at(name, told.mark.iter().cloned().collect(), 192);
            out.push((page, told, looks, marks));
        }
    }
    out
}

/// What open sources know of it, asked once and kept, with the pictures of it.
/// Prices in the money of whoever draws this, at a rate that is made up.
fn sums(sheet: &zephium_search::Sheet) -> Vec<(String, String)> {
    let quote = |quote: &str, rate: f64| {
        let date = jiff::Zoned::now().date().to_string();
        serde_json::json!({"date": date, "base": "EUR", "quote": quote, "rate": rate})
    };
    let quotes = [quote("USD", 1.17), quote("PLN", 4.25), quote("GBP", 0.87)];
    let rates = serde_json::to_vec(&quotes).unwrap();
    let rates = zephium_search::Rates::parse(&rates);
    let home = zephium_search::Home::get().map_or_else(|| "PLN".into(), |home| home.currency);
    let sum = |price: &String| {
        let asks = zephium_search::foreign(price, &home)?;
        let sum = zephium_search::instant(&asks, rates.as_ref())?.rough()?;
        Some((price.clone(), sum))
    };
    let prices = sheet.picks.iter().filter_map(|pick| pick.price.as_ref());
    prices.filter_map(sum).collect()
}

fn sources_say(name: &str, subject: &Subject) -> (search::Told, Looks) {
    let none = || (search::Told::default(), Looks::default());
    let Some(folder) = std::env::var_os("ZEPHIUM_FETCH").map(PathBuf::from) else {
        return none();
    };
    let sheet = zephium_search::Sheet::new(subject);
    let form = zephium_search::form::Form::of(&sheet, zephium_search::form::Computer::Mac);
    let (wonders, two) = (form.wonders(&sheet), form.parts(&sheet));
    if let Some(town) = form.clock(&sheet) {
        let zone = zephium_host::cards::zone_of(&town);
        let told = search::Told {
            zone,
            ..Default::default()
        };
        return (told, Looks::default());
    }
    if wonders.is_empty() && two.is_none() {
        let told = search::Told {
            sums: sums(&sheet),
            ..Default::default()
        };
        return (told, Looks::default());
    }
    let folder = folder.join("known");
    let (things, rows) = tokio::runtime::Handle::current().block_on(async {
        let things = zephium_host::cards::public_things(folder.clone(), &wonders, "en").await;
        let rows = match &two {
            Some((two, kind)) => zephium_host::cards::public_apart(folder, two, *kind).await,
            None => None,
        };
        (things, rows.unwrap_or_default())
    });
    for ((asked, _), thing) in wonders.iter().zip(&things) {
        println!(
            "{name}: {asked} is {} {:?}",
            thing.name,
            thing.pictures.first()
        );
    }
    println!("{name}: {} rows apart", rows.0.len());
    let urls = things
        .iter()
        .filter_map(|thing| thing.pictures.first()?.parse().ok());
    let looks = pictures_at(name, urls.collect(), 720);
    let told = search::Told {
        things,
        rows: rows.0,
        by: rows.1,
        ..search::Told::default()
    };
    (told, looks)
}

/// Asks, and hands back the pictures when they are to come later.
fn asked_for(
    bench: &mut Bench,
    name: &str,
    time: Option<&str>,
    late: bool,
) -> anyhow::Result<(CardId, Looks)> {
    show(bench, name, found(name)?, time, late)
}

/// Shows what was found as an answer of its own.
pub(in crate::shell) fn show(
    bench: &mut Bench,
    name: &str,
    found: Subject,
    time: Option<&str>,
    late: bool,
) -> anyhow::Result<(CardId, Looks)> {
    let prepared = search::reads::Prepared::new(found);
    let subject = prepared.subject.clone();
    let asked = connect::maps::asked(&subject);
    let query = asked.query.to_string();
    // The day's rates, which the field asks for while the words are typed.
    let rates = include_bytes!("../../../../zephium-search/tests/fixtures/rates.json");
    let rate = zephium_search::Rates::parse(rates).and_then(|rates| {
        let noon = "2026-12-19T12:00:00+01:00[Europe/Warsaw]".parse().ok()?;
        let answer = zephium_search::answer_at(&query, Some(&rates), &noon)?;
        matches!(answer, zephium_search::InstantAnswer::Currency { .. })
            .then(|| (query.clone(), answer))
    });
    let (layer, scope) = bench.update(|s, _, cx| {
        s.field.rate = rate;
        s.begin_search(asked, cx);
        if let Some(time) = time {
            s.search.update(cx, |layer, cx| layer.set_time(time, cx));
        }
        (s.search.clone(), s.store.scope())
    })?;
    let runtime = tokio::runtime::Handle::current();
    let product = bench.product.as_ref();
    let product = product.ok_or_else(|| anyhow::anyhow!("no throwaway profile"))?;
    let open = || {
        CanvasEdit::Intent(Intent::Open {
            content: Open::Search(query.clone()),
            origin: Origin::Field,
        })
    };
    let refused = |e| anyhow::anyhow!("{e:?}");
    // What the window saves by itself may come in between.
    let keep = |edit: &dyn Fn() -> CanvasEdit| {
        runtime.block_on(async {
            for _ in 0..20 {
                let now = product.snapshot(scope.0).await.map_err(refused)?.revision;
                match product.edit(scope.0, now, edit()).await {
                    Err(zephium_host::product::Error::Conflict) => {}
                    kept => return kept.map_err(refused),
                }
            }
            anyhow::bail!("{name}: others keep writing")
        })
    };
    let opened = keep(&open)?;
    let card = opened.changes.iter().find_map(|change| match change {
        zephium_core::product::Change::Card(_, id) => Some(*id),
        _ => None,
    });
    let card = card.ok_or_else(|| anyhow::anyhow!("no card"))?;
    let Intent::SearchFinished { results, .. } = subject.archive(card)? else {
        anyhow::bail!("nothing to keep");
    };
    let finish = || CanvasEdit::FinishSearch {
        card,
        opened: opened.revision,
        title: subject.display_name(),
        results: results.clone(),
    };
    keep(&finish)?;
    bench.settle(|_| true, |s| s.card(card).is_some())?;
    let mut looks = looks(name, &subject);
    let leads = leads(name, &subject);
    let (told, known) = sources_say(name, &subject);
    bench.update(|s, _, cx| {
        layer.update(cx, |layer, cx| {
            if late {
                looks.iter().for_each(|(url, _)| layer.expect(url.clone()));
            } else {
                for (url, image) in looks.drain(..) {
                    layer.prime(url, image, cx);
                }
            }
        });
        s.fill_search(&layer, card, prepared, cx);
        layer.update(cx, |layer, cx| {
            layer.finish(None, cx);
            for (page, told, image, mark) in leads {
                let [image, mark] = [image, mark].map(|all| Some(all.into_iter().next()?.1));
                layer.prime_told(&page, told, image, mark, cx);
            }
            layer.wonder(cx);
            known.iter().for_each(|(url, _)| layer.expect(url.clone()));
            layer.know_things(told, cx);
            for (url, image) in known {
                layer.prime(url, image, cx);
            }
            // Two sentences of ours, as `ZEPHIUM_SHORT` has them, or on their
            // way where it has none.
            if let Ok(short) = std::env::var("ZEPHIUM_SHORT") {
                layer.be_brief(cx);
                if let Some(folder) = std::env::var_os("ZEPHIUM_TEXTS") {
                    texts(&PathBuf::from(folder).join(format!("{name}.json")), layer);
                }
                if !short.is_empty() {
                    layer.briefed(serde_json::from_str(&short).unwrap(), cx);
                }
            }
        });
    })?;
    Ok((card, looks))
}

/// Writes down what the pages say that two sentences are made of.
fn texts(out: &std::path::Path, layer: &search::SearchLayer) {
    let Some((question, doors)) = layer.brief_doors() else {
        return;
    };
    let pages: Vec<(String, String)> = tokio::runtime::Handle::current().block_on(async {
        let reader = zephium_host::cards::public_pictures().await;
        let reader = reader.with_films(true);
        let mut all = Vec::new();
        for page in doors {
            let text = match &page.door {
                Some(door) => reader.text(door).await.unwrap_or_default(),
                None => String::new(),
            };
            println!("{}: {} bytes", page.title, text.len());
            let text = if text.is_empty() { page.passage } else { text };
            all.push((page.title, text));
        }
        all
    });
    let asked = serde_json::json!({ "question": question, "pages": pages });
    std::fs::write(out, asked.to_string()).unwrap();
}

/// A search from its words to its last picture, and with every third
/// picture lost before and after somebody pressed something.
pub(super) fn arrival(shots: &mut Shots) -> anyhow::Result<()> {
    still(shots)?;
    let only = std::env::var("ZEPHIUM_ASKED").unwrap_or_default();
    for name in only.split(',').filter(|name| !name.is_empty()) {
        let (_, looks) = asked_for(shots.bench, name, None, true)?;
        shots.take(&format!("{name}-1-words"))?;
        let mut lost = Vec::new();
        for (n, (url, image)) in looks.into_iter().enumerate() {
            shots.bench.update(|s, _, cx| {
                s.search.update(cx, |layer, cx| match n % 3 {
                    1 => lost.push((url, image)),
                    _ => layer.prime(url, image, cx),
                })
            })?;
        }
        shots.take(&format!("{name}-2-some"))?;
        shots.bench.update(|s, _, cx| {
            s.search.update(cx, |layer, cx| {
                lost.iter().for_each(|(url, _)| layer.lose(url, cx));
            })
        })?;
        shots.take(&format!("{name}-3-lost"))?;
    }
    Ok(())
}

/// Nothing travels, and what the bench has no part for is not said.
fn still(shots: &mut Shots) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| {
        s.quiet(cx);
        s.set_travel(Duration::ZERO, cx)
    })
}

pub(super) fn ordinary(shots: &mut Shots) -> anyhow::Result<()> {
    still(shots)?;
    let only = std::env::var("ZEPHIUM_ASKED").unwrap_or_default();
    let names = if only.is_empty() {
        "e0502,en-question,en-place"
    } else {
        &only
    };
    for name in names.split(',') {
        ask(shots.bench, name, None)?;
        shots.take(name)?;
    }
    Ok(())
}

/// Two searches beside each other: the field for the second one, both, one of
/// them alone, and all of it from far.
pub(super) fn both(shots: &mut Shots) -> anyhow::Result<()> {
    still(shots)?;
    let only = std::env::var("ZEPHIUM_ASKED").unwrap_or_default();
    let mut names = only.split(',').filter(|name| !name.is_empty());
    while let (Some(one), Some(other)) = (names.next(), names.next()) {
        let card = ask(shots.bench, one, None)?;
        shots.take(&format!("{one}-1"))?;
        shots
            .bench
            .update(|s, w, cx| s.compare_in_field(card, w, cx))?;
        shots.take(&format!("{one}-2-field"))?;
        shots.bench.update(|s, w, cx| {
            s.compare_next(cx);
            s.field.close(w, cx);
        })?;
        ask(shots.bench, other, None)?;
        shots.take(&format!("{one}-3-both"))?;
        shots.bench.update(|s, _, cx| {
            s.search.update(cx, |layer, cx| layer.look_at(1, cx));
        })?;
        shots.take(&format!("{one}-4-alone"))?;
        shots.bench.update(|s, _, cx| {
            s.search.update(cx, |layer, cx| layer.back_to_both(cx));
            s.show_all(cx);
        })?;
        shots.take(&format!("{one}-5-far"))?;
    }
    Ok(())
}

/// One search is carried onto another, and is held against it.
pub(super) fn together(shots: &mut Shots) -> anyhow::Result<()> {
    still(shots)?;
    let only = std::env::var("ZEPHIUM_ASKED").unwrap_or_default();
    let names: Vec<_> = only.split(',').collect();
    let first = ask(shots.bench, names[0], None)?;
    let second = ask(shots.bench, names[1], None)?;
    let [to, from] = shots.bench.update(|s, _, cx| {
        let at = [first, second].map(|id| s.rows.laid.things[&crate::shell::canvas_id(id)]);
        let all = at[0].union(at[1]);
        let far = crate::shell::camera::fit(all, s.area(), 0.05, 1.);
        s.canvas.update(cx, |c, cx| c.set_camera(far, cx));
        let canvas = s.canvas.read(cx);
        [first, second].map(|id| {
            let layers = s.searches.iter().map(|stander| stander.layer.read(cx));
            let mut names = layers.filter(|layer| layer.card() == Some(id));
            let name = names.find_map(|layer| layer.a_name()).expect("it is there");
            let at = canvas.camera().screen(name, canvas.viewport());
            gpui::point(gpui::px(at.x), gpui::px(at.y))
        })
    })?;
    shots.rest()?;
    shots.take("01-apart")?;
    let goes = |shots: &mut Shots, from: gpui::Point<gpui::Pixels>, to, step: &str| {
        let to: gpui::Point<gpui::Pixels> = to;
        for n in 1..=10 {
            let part = n as f32 / 10.;
            let at = from + gpui::point((to.x - from.x) * part, (to.y - from.y) * part);
            super::tools::carry(shots, at)?;
            shots.film(&format!("{step}-{n:02}"), 1)?;
        }
        anyhow::Ok(())
    };
    // Carried over it, and let go elsewhere.
    super::tools::hand(shots, from, true)?;
    goes(shots, from, to, "02-goes")?;
    shots.rest()?;
    shots.take("02-over")?;
    let free = gpui::point(to.x * 1.4, from.y * 1.08);
    goes(shots, to, free, "03-leaves")?;
    super::tools::hand(shots, free, false)?;
    shots.film("04-grows", 24)?;
    shots.rest()?;
    shots.take("04-there")?;
    // And let go on it.
    super::tools::hand(shots, free, true)?;
    goes(shots, free, to, "05-back")?;
    super::tools::hand(shots, to, false)?;
    shots.point(gpui::Point::default())?;
    shots.rest()?;
    shots.take("06-held")
}

/// Pages chosen with the keyboard, one of them pointed at, and what is kept
/// of them and of the whole answer.
pub(super) fn several(shots: &mut Shots) -> anyhow::Result<()> {
    still(shots)?;
    let only = std::env::var("ZEPHIUM_ASKED").unwrap_or_default();
    for name in only.split(',').filter(|name| !name.is_empty()) {
        ask(shots.bench, name, None)?;
        let at = shots.bench.update(|s, _, cx| {
            let at = s.search.read(cx).a_page(2)?;
            let canvas = s.canvas.read(cx);
            let at = canvas.camera().screen(at, canvas.viewport());
            Some(gpui::point(gpui::px(at.x), gpui::px(at.y)))
        })?;
        if let Some(at) = at {
            shots.point(at)?;
            shots.take(&format!("{name}-1-pointed"))?;
        }
        shots.bench.update(|s, _, cx| {
            s.search.update(cx, |layer, cx| {
                layer.pick_pages(&[1, 3, 2], cx);
                layer.pick_figure(cx);
            });
        })?;
        shots.take(&format!("{name}-2-chosen"))?;
        shots.point(gpui::Point::default())?;
        let notes = |s: &Shell| {
            let is_note = |c: &&Arc<m::Card>| matches!(c.kind, m::CardKind::Note(_));
            s.cards().iter().filter(is_note).count()
        };
        let before = shots.bench.read(notes);
        shots.bench.update(|s, _, cx| {
            s.search.update(cx, |layer, cx| layer.note(cx));
        })?;
        shots.bench.settle(|_| true, |s| notes(s) > before)?;
        shots.take(&format!("{name}-3-noted"))?;
        shots.bench.update(|s, _, cx| {
            s.search.update(cx, |layer, cx| layer.note(cx));
        })?;
        shots.rest()?;
        shots.bench.update(|s, _, cx| s.show_everything(cx))?;
        shots.take(&format!("{name}-4-whole"))?;
        let note = shots.bench.read(|s| {
            let is_note = |c: &&Arc<m::Card>| matches!(c.kind, m::CardKind::Note(_));
            s.cards().iter().rfind(is_note).map(|c| c.id)
        });
        if let Some(note) = note {
            shots.bench.update(|s, w, cx| s.open_card(note, w, cx))?;
            shots.take(&format!("{name}-5-note"))?;
            shots.bench.update(|s, _, cx| s.show_panel(None, cx))?;
        }
    }
    Ok(())
}

/// How something is done: what offers it, all steps, and some of them alone.
/// The pages it is read from lie in `steps`: `<name>.<n>.html` in the order
/// they are opened, each with its address in `<name>.<n>.url`.
pub(super) fn guided(shots: &mut Shots) -> anyhow::Result<()> {
    still(shots)?;
    let only = std::env::var("ZEPHIUM_ASKED").unwrap_or_default();
    for name in only.split(',').filter(|name| !name.is_empty()) {
        ask(shots.bench, name, None)?;
        shots.take(&format!("{name}-1-offered"))?;
        let page = |n: usize| {
            let at = captures().join("steps").join(format!("{name}.{n}"));
            let url = std::fs::read_to_string(at.with_extension(format!("{n}.url"))).ok()?;
            let url = url::Url::parse(url.trim()).ok()?;
            let html = std::fs::read(at.with_extension(format!("{n}.html"))).ok()?;
            let told = zephium_search::steps::told(&url, &html);
            Some(zephium_host::cards::Guide { url, told })
        };
        // The bench has nobody who opens pages, and is answered first.
        let guides: Vec<_> = (1..).map_while(page).collect();
        let pictures = shots.bench.update(|s, _, cx| {
            s.search.update(cx, |layer, cx| {
                layer.ask_steps(cx);
                for guide in guides {
                    layer.learned(Some(guide), cx);
                }
                layer.step_pictures()
            })
        })?;
        for (url, image) in pictures_at(name, pictures, 640) {
            shots.bench.update(|s, _, cx| {
                s.search.update(cx, |layer, cx| layer.prime(url, image, cx));
            })?;
        }
        shots.bench.update(|s, _, cx| {
            s.search.update(cx, |layer, cx| layer.lay_again(cx));
        })?;
        let count = shots.bench.update(|s, _, cx| {
            s.search.update(cx, |layer, cx| {
                layer.end_alone(cx);
                layer.steps_count()
            })
        })?;
        shots.take(&format!("{name}-2-steps"))?;
        shots.bench.update(|s, _, cx| {
            s.search.update(cx, |layer, cx| layer.look_alone(None, cx));
        })?;
        for at in 0..count {
            if [0, 1, count / 2, count - 1].contains(&at) {
                shots.take(&format!("{name}-3-one-{at}"))?;
            }
            shots.bench.update(|s, _, cx| {
                s.search.update(cx, |layer, cx| layer.turn(true, cx));
            })?;
        }
    }
    Ok(())
}

/// The pointer on a page of a search, and the search handed to the agent.
pub(super) fn handed(shots: &mut Shots) -> anyhow::Result<()> {
    still(shots)?;
    let only = std::env::var("ZEPHIUM_ASKED").unwrap_or_default();
    let name = if only.is_empty() { "en-place" } else { &only };
    ask(shots.bench, name, None)?;
    shots.take("found")?;
    let page = shots.bench.update(|s, _, cx| {
        let at = s.search.read(cx).a_page(1)?;
        let canvas = s.canvas.read(cx);
        let at = canvas.camera().screen(at, canvas.viewport());
        Some(gpui::point(gpui::px(at.x), gpui::px(at.y)))
    })?;
    if let Some(page) = page {
        shots.point(page)?;
        shots.take("pointed")?;
        shots.point(gpui::Point::default())?;
    }
    shots.bench.update(|s, _, cx| {
        s.search.update(cx, |layer, cx| layer.hand_over(cx));
    })?;
    shots.take("handed")
}

/// The weather with another day chosen, an hour pointed at, and a page beside.
pub(super) fn weather(shots: &mut Shots) -> anyhow::Result<()> {
    still(shots)?;
    let only = std::env::var("ZEPHIUM_ASKED").unwrap_or_default();
    let name = if only.is_empty() { "en-weather" } else { &only };
    let card = ask(shots.bench, name, None)?;
    shots.take("now")?;
    let hour = shots.bench.update(|s, _, cx| {
        let at = s.search.read(cx).an_hour()?;
        let canvas = s.canvas.read(cx);
        let at = canvas.camera().screen(at, canvas.viewport());
        Some(gpui::point(gpui::px(at.x), gpui::px(at.y)))
    })?;
    if let Some(hour) = hour {
        shots.point(hour)?;
        shots.take("hour")?;
        shots.point(gpui::Point::default())?;
    }
    shots.bench.update(|s, _, cx| {
        s.search.update(cx, |layer, cx| layer.choose_day(4, cx));
    })?;
    shots.take("day")?;
    let page = shots
        .bench
        .update(|s, _, cx| s.search.read(cx).first_page())?;
    if let Some((title, url)) = page {
        open(shots.bench, card, &title, &url, "e0502")?;
        shots.bench.update(|s, _, cx| s.show_search(cx))?;
        shots.take("beside")?;
    }
    Ok(())
}

/// What an open source says of a thing, from its saved answer.
fn told(name: &str) -> anyhow::Result<zephium_search::Known> {
    use zephium_search::{Clip, Figure, Jump, Known, Page, Picture};
    let file = std::fs::read(captures().join("known").join(format!("{name}.json")))?;
    let all: serde_json::Value = serde_json::from_slice(&file)?;
    let list = |key: &str| all[key].as_array().cloned().unwrap_or_default();
    let text = |of: &serde_json::Value| of.as_str().map(str::to_owned);
    let url = |of: &serde_json::Value| url::Url::parse(of.as_str()?).ok();
    let jump = |j: &serde_json::Value| {
        Some(Jump {
            note: None,
            id: text(&j["name"])?,
            name: text(&j["name"])?,
            url: url(&j["url"])?,
            at: None,
        })
    };
    let clip = |c: &serde_json::Value| {
        Some(Clip {
            id: text(&c["url"])?,
            url: url(&c["url"])?,
            title: text(&c["title"])?,
            by: text(&c["by"])?,
            site: "YouTube".into(),
            icon: None,
            when: text(&c["when"]),
            length: None,
            picture: url(&c["picture"]).map(|url| Picture {
                url,
                width: None,
                height: None,
                shape: None,
            }),
        })
    };
    let voice = |v: &serde_json::Value| {
        Some(Page {
            door: None,
            id: text(&v["url"])?,
            url: url(&v["url"])?,
            at: url(&v["url"]),
            title: text(&v["title"])?,
            site: text(&v["site"])?,
            by: text(&v["by"]),
            icon: None,
            rating: None,
            text: None,
            when: text(&v["when"]),
            price: None,
            offers: None,
            picture: None,
            good: zephium_search::Good::default(),
            hours: None,
            passing: None,
            open: None,
            ask: None,
            is_story: false,
        })
    };
    let figure = |f: &serde_json::Value| {
        Some(Figure {
            value: text(&f["value"])?,
            note: text(&f["note"])?,
            of: url(&f["of"]),
            ask: None,
        })
    };
    let fact = |f: &serde_json::Value| Some((text(&f[0])?, text(&f[1])?));
    Ok(Known {
        home: url(&all["home"]),
        about: text(&all["about"]),
        words: text(&all["words"]),
        figures: list("figures").iter().filter_map(figure).collect(),
        facts: list("facts").iter().filter_map(fact).collect(),
        jumps: list("jumps").iter().filter_map(jump).collect(),
        shots: Vec::new(),
        clips: list("clips").iter().filter_map(clip).collect(),
        voices: list("voices").iter().filter_map(voice).collect(),
    })
}

/// The same searches with what open sources know of the thing. One without a
/// saved results page has the pages those sources name.
pub(super) fn known(shots: &mut Shots) -> anyhow::Result<()> {
    still(shots)?;
    let only = std::env::var("ZEPHIUM_ASKED").unwrap_or_default();
    for name in only.split(',').filter(|name| !name.is_empty()) {
        ask(shots.bench, name, None)?;
        let known = told(name)?;
        shots.bench.update(|s, _, cx| {
            s.search.update(cx, |layer, cx| layer.tell(known, cx));
        })?;
        shots.take(name)?;
    }
    Ok(())
}

/// Lets a page be opened from the result whose title begins with `title`.
fn open(
    bench: &mut Bench,
    search: CardId,
    title: &str,
    url: &str,
    file: &str,
) -> anyhow::Result<()> {
    let key = bench.update(|s, _, cx| s.search.read(cx).key_of(title))?;
    let key = key.ok_or_else(|| anyhow::anyhow!("no result {title}"))?;
    open_at(bench, search, key, title, url, file).map(|_| ())
}

/// The same for whatever goes by `key`.
fn open_at(
    bench: &mut Bench,
    search: CardId,
    key: u64,
    title: &str,
    url: &str,
    file: &str,
) -> anyhow::Result<Option<CardId>> {
    let before = bench.read(|s| s.cards().len());
    bench.update(|s, _, _| {
        s.enqueue(m::Ask::Edit(Intent::Open {
            content: Open::Batch(vec![(
                Open::Page {
                    url: url.into(),
                    title: title.into(),
                },
                None,
            )]),
            origin: Origin::Result(search, key),
        }));
    })?;
    bench.settle(|_| true, |s| s.cards().len() > before)?;
    let card = bench.read(|s| {
        let last = s.cards().iter().max_by_key(|c| c.id.bytes());
        last.map(|c| c.id)
    });
    let bytes = std::fs::read(captures().join("pages").join(format!("{file}.png")));
    let bytes = bytes.unwrap_or_default();
    let picture = |side| crate::media::decode(&bytes, side).map(Arc::new);
    if let (Some(card), Some(large), Some(small)) = (card, picture(1600), picture(900)) {
        bench.update(|s, _, cx| {
            s.pages.borrow_mut().pictures.insert(card, large);
            s.board.borrow_mut().media.set_picture(card, small, cx);
        })?;
    }
    Ok(card)
}

/// Sixty pictures a second of something that moves, each at its own moment.
fn moment(
    shots: &mut Shots,
    step: &str,
    frames: usize,
    began: std::time::Instant,
) -> anyhow::Result<()> {
    for n in 0..frames {
        let at = began + Duration::from_micros(16_667) * n as u32;
        zephium_canvas::clock::hold(Some(at));
        shots.film(&format!("{step}-{n:02}"), 1)?;
    }
    zephium_canvas::clock::hold(None);
    Ok(())
}

/// A page opened from what was found while everything makes room for it, and
/// closed again. `ZEPHIUM_PRESS` is what is pressed, or else the first page.
pub(super) fn opened(shots: &mut Shots) -> anyhow::Result<()> {
    let only = std::env::var("ZEPHIUM_ASKED").unwrap_or_default();
    let press = std::env::var("ZEPHIUM_PRESS").unwrap_or_default();
    let frames = std::env::var("ZEPHIUM_FRAMES").ok();
    let frames = frames.and_then(|n| n.parse().ok()).unwrap_or(24);
    for name in only.split(',').filter(|name| !name.is_empty()) {
        still(shots)?;
        let card = ask(shots.bench, name, None)?;
        shots.take(&format!("{name}-1"))?;
        let thing = shots
            .bench
            .update(|s, _, cx| s.search.read(cx).pressable(&press))?;
        let Some((key, title, url)) = thing else {
            let all = shots
                .bench
                .update(|s, _, cx| s.search.read(cx).all_pressable())?;
            println!("{name}: nothing called {press}, but {all:?}");
            continue;
        };
        shots.bench.update(|s, _, cx| {
            let tension = zephium_ui::motion::PANE;
            s.set_travel(zephium_ui::motion::settle_time(tension), cx);
        })?;
        let began = std::time::Instant::now();
        zephium_canvas::clock::hold(Some(began));
        let page = open_at(shots.bench, card, key, &title, &url, name)?;
        shots.bench.update(|s, _, cx| s.show_search(cx))?;
        moment(shots, &format!("{name}-2"), frames, began)?;
        shots.take(&format!("{name}-3"))?;
        let Some(page) = page else { continue };
        // Another search comes while it is open, and then the old one again.
        if let Ok(next) = std::env::var("ZEPHIUM_NEXT") {
            still(shots)?;
            ask(shots.bench, &next, None)?;
            shots.take(&format!("{name}-6"))?;
            shots.bench.update(|s, _, cx| {
                s.go_to_search(card, cx);
            })?;
            shots.take(&format!("{name}-7"))?;
            continue;
        }
        let began = std::time::Instant::now();
        zephium_canvas::clock::hold(Some(began));
        shots
            .bench
            .update(|s, window, cx| s.remove(vec![page], window, cx))?;
        shots.bench.settle(|_| true, |s| s.card(page).is_none())?;
        moment(shots, &format!("{name}-4"), frames, began)?;
        shots.take(&format!("{name}-5"))?;
    }
    Ok(())
}

/// All pictures of what was found, from a saved tab: `<name>-images.wall`
/// beside the saved pages. It opens, fills, is scrolled, one of it is looked
/// at, and it closes.
pub(super) fn wall(shots: &mut Shots) -> anyhow::Result<()> {
    use zephium_search::form::Grow;
    let only = std::env::var("ZEPHIUM_ASKED").unwrap_or_default();
    let press = std::env::var("ZEPHIUM_PRESS").unwrap_or_default();
    let frames = std::env::var("ZEPHIUM_FRAMES").ok();
    let frames = frames.and_then(|n| n.parse().ok()).unwrap_or(24);
    let of = match press.as_str() {
        "Videos" => Grow::Videos,
        "News" => Grow::News,
        "Shops" => Grow::Shops,
        _ => Grow::Images,
    };
    for name in only.split(',').filter(|name| !name.is_empty()) {
        still(shots)?;
        let original = found(name)?;
        ask(shots.bench, name, None)?;
        // The bench's own reads for nobody.
        let reader = zephium_host::cards::public_pictures();
        let reader = tokio::runtime::Handle::current().block_on(reader);
        let reader = reader.with_films(true);
        shots.bench.update(|s, _, cx| {
            s.search.update(cx, |layer, cx| {
                layer.set_reader(Some(reader));
                layer.lay_again(cx);
            });
        })?;
        shots.take(&format!("{name}-1"))?;
        let moves = |shots: &mut Shots| {
            shots.bench.update(|s, _, cx| {
                let tension = zephium_ui::motion::PANE;
                s.set_travel(zephium_ui::motion::settle_time(tension), cx);
            })
        };
        moves(shots)?;
        let act = |shots: &mut Shots,
                   step: &str,
                   act: &dyn Fn(
            &mut search::SearchLayer,
            &mut gpui::Context<search::SearchLayer>,
        )| {
            let began = std::time::Instant::now();
            zephium_canvas::clock::hold(Some(began));
            shots
                .bench
                .update(|s, _, cx| s.search.update(cx, |layer, cx| act(layer, cx)))?;
            moment(shots, &format!("{name}-{step}"), frames, began)
        };
        act(shots, "2", &|layer, cx| layer.grow(of, cx))?;
        shots.take(&format!("{name}-3"))?;
        let ticket = shots
            .bench
            .update(|s, _, cx| s.search.read(cx).wall_state())?;
        let Some((ticket, count)) = ticket else {
            println!("{name}: no wall");
            continue;
        };
        let tab = match of {
            Grow::Images => {
                let file = captures().join("tabs").join(format!("{name}-images.wall"));
                let tab = std::fs::read_to_string(file).ok();
                tab.map(|tab| (Saved(format!("<main></main>{tab}"), None), Kind::Image))
            }
            Grow::News => {
                let file = std::fs::read(captures().join(format!("{name}.news.json"))).ok();
                let tab = file.and_then(|f| serde_json::from_slice::<serde_json::Value>(&f).ok());
                tab.and_then(|tab| {
                    let html = tab["snapshot"].as_str()?;
                    let html = html.trim_start_matches(|c: char| c.is_ascii_digit());
                    Some((Saved(String::new(), Some(with_marks(html))), Kind::News))
                })
            }
            _ => None,
        };
        if let Some((tab, kind)) = tab {
            let page = HiddenPage {
                reader: &tab,
                engine: original.engine().unwrap_or(SearchEngine::Google),
            };
            let spread = page.spread(&original, kind);
            let (spread, subject) = tokio::runtime::Handle::current().block_on(spread)?;
            let urls = spread.pieces.iter().take(60);
            let urls = urls.filter_map(|p| Some(p.picture.as_ref()?.url.clone()));
            let looks = pictures_at(name, urls.collect(), 480);
            println!("{name}: {count} and {} more", spread.pieces.len());
            shots.bench.update(|s, _, cx| {
                s.search.update(cx, |layer, cx| {
                    for (url, image) in looks {
                        layer.prime(url, image, cx);
                    }
                    let found = search::reads::Prepared::new(subject);
                    layer.fill_wall(ticket, Ok((spread.pieces, found)), cx);
                });
            })?;
            shots.take(&format!("{name}-4"))?;
            act(shots, "5", &|layer, cx| layer.press_piece(1, cx))?;
            shots.take(&format!("{name}-6"))?;
            act(shots, "7", &|layer, cx| _ = layer.step_out(cx))?;
        }
        act(shots, "8", &|layer, cx| _ = layer.step_out(cx))?;
        shots.take(&format!("{name}-9"))?;
    }
    Ok(())
}

/// A long list grown in its place, and a page opened beside another.
pub(super) fn steps(shots: &mut Shots) -> anyhow::Result<()> {
    still(shots)?;
    ask(shots.bench, "en-question", None)?;
    let card = ask(shots.bench, "e0502", None)?;
    shots.take("first")?;
    shots.bench.update(|s, _, cx| {
        s.search.update(cx, |layer, cx| layer.show_more(cx));
    })?;
    shots.take("more")?;
    shots.bench.update(|s, _, cx| {
        s.search.update(cx, |layer, cx| layer.show_more(cx));
    })?;
    let (title, url, file) = DAY[2].2[0];
    open(shots.bench, card, title, url, file)?;
    shots.bench.update(|s, _, cx| s.show_search(cx))?;
    shots.take("beside")
}

/// What was opened from a search: its page's title, address and picture.
type Page = (&'static str, &'static str, &'static str);

/// Real searches in the order of a day. The hours are set, as they were all
/// asked at once here.
const DAY: &[(&str, &str, &[Page])] = &[
    ("08:04", "en-weather", &[]),
    ("08:31", "en-time", &[]),
    (
        "09:12",
        "e0502",
        &[
            (
                "E0502 - Error codes index",
                "https://doc.rust-lang.org/error_codes/E0502.html",
                "e0502",
            ),
            (
                "The best practice to solve error [E0502]",
                "https://users.rust-lang.org/t/the-best-practice-to-solve-error-e0502/9856",
                "users",
            ),
        ],
    ),
    ("09:40", "en-sum", &[]),
    ("10:02", "en-currency", &[]),
    ("10:15", "en-product", &[]),
    ("10:48", "en-definition", &[]),
    ("11:30", "en-question", &[]),
    (
        "12:20",
        "en-place",
        &[(
            "Eiffel Tower",
            "https://en.wikipedia.org/wiki/Eiffel_Tower",
            "eiffel",
        )],
    ),
    ("13:05", "en-units", &[]),
    (
        "14:10",
        "en-movie",
        &[(
            "Inception",
            "https://en.wikipedia.org/wiki/Inception",
            "inception",
        )],
    ),
    ("14:26", "fr-movie", &[]),
    ("15:32", "en-company", &[]),
    ("16:48", "en-show", &[]),
    (
        "17:20",
        "en-person",
        &[(
            "Marie Curie",
            "https://en.wikipedia.org/wiki/Marie_Curie",
            "curie",
        )],
    ),
];

pub(super) fn day(shots: &mut Shots) -> anyhow::Result<()> {
    still(shots)?;
    for (time, name, pages) in DAY {
        let card = ask(shots.bench, name, Some(time))?;
        if *name == "en-person" {
            shots.take("before")?;
        }
        for (title, url, file) in *pages {
            open(shots.bench, card, title, url, file)?;
        }
    }
    shots.bench.update(|s, _, cx| s.show_search(cx))?;
    shots.take("open")?;
    shots.bench.update(|s, _, cx| s.show_all(cx))?;
    shots.take("far")
}
