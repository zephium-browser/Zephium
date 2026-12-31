use super::*;

#[test]
fn modes_follow_the_words() {
    assert_eq!(Mode::guess("macbook air m5 price"), Some(Mode::Shopping));
    // Nothing is offered that has nothing to show.
    assert_eq!(Mode::guess("Apple stock"), None);
    assert_eq!(
        Mode::guess("espresso machine under 300"),
        Some(Mode::Shopping)
    );
    assert_eq!(Mode::guess("gpui"), None);
}

use super::super::tests::with_map;
use zephium_core::search::SearchEngine;
use zephium_search::{Access, HiddenPage, PageFailure, Reading, Request, ResultsPage, Source as _};

/// A results page made of its rows: an address and a title each.
pub(in crate::shell) fn found(query: &str, rows: &[(&str, &str)]) -> anyhow::Result<Arc<Subject>> {
    struct Page(String);
    impl zephium_search::ResultsSource for Page {
        fn load(&self, url: url::Url) -> Reading<Result<ResultsPage, PageFailure>> {
            let html = self.0.clone();
            Box::pin(async move {
                Ok(ResultsPage {
                    url,
                    html,
                    truncated: false,
                })
            })
        }
    }
    let rows = rows.iter().map(|(url, title)| {
        format!("<article><h2><a href='https://{url}'>{title}</a></h2><p>What there is to know about it.</p></article>")
    });
    let page = HiddenPage {
        reader: &Page(format!("<main>{}</main>", rows.collect::<String>())),
        engine: SearchEngine::DuckDuckGo,
    };
    let request = Request::new(query, zephium_search::Mode::Everything);
    let search = page.search(request, Access::Private, |_| {});
    Ok(Arc::new(
        tokio::runtime::Handle::current().block_on(search)?,
    ))
}

pub(in crate::shell) const KETTLES: &[(&str, &str)] = &[
    ("one.example/a", "Descale it with vinegar"),
    ("two.example/b", "Citric acid for a kettle"),
    ("three.example/c", "How often to do it"),
];

/// A window beside the sidebar.
const ROOM: Point = Point { x: 1116., y: 760. };

fn begin(layer: &mut SearchLayer, query: &str, cx: &mut Context<SearchLayer>) {
    let search = Search {
        query: query.to_owned().into(),
        mode: Mode::Everything,
    };
    layer.begin(search, Point::new(40., 60.), ROOM, cx);
}

fn look(
    layer: &mut SearchLayer,
    query: &str,
    rows: &[(&str, &str)],
    cx: &mut Context<SearchLayer>,
) -> anyhow::Result<CardId> {
    let card = CardId::generate();
    begin(layer, query, cx);
    layer.fill(Some(card), found(query, rows)?, cx);
    layer.finish(None, cx);
    Ok(card)
}

/// Where the pages of the open search are.
fn pages(layer: &SearchLayer) -> Vec<Rect> {
    let spots = layer.laid.spots.iter();
    let pages = spots.filter(|(spot, ..)| matches!(spot, Spot::Page(_)));
    pages.map(|(_, _, r)| *r).collect()
}

fn opened(card: CardId, layer: &SearchLayer, title: &str) -> Opened {
    Opened {
        card,
        key: layer.key_of(title).unwrap_or_default(),
        title: title.to_owned().into(),
        url: None,
        mark: None,
        placed: false,
    }
}

#[test]
fn a_search_shows_everything_at_once() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        begin(layer, "descale a kettle", cx);
        layer.fill(None, found("descale a kettle", KETTLES)?, cx);
        let shown = pages(layer);
        assert_eq!(shown.len(), 3);
        // Its end moves nothing.
        layer.finish(None, cx);
        assert_eq!(pages(layer), shown);
        Ok(())
    })
}

#[test]
fn what_the_app_works_out_waits_for_nothing_and_stays() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        begin(layer, "17*23", cx);
        let said = |layer: &SearchLayer| {
            let said = layer.sheet().and_then(|s| s.said.clone());
            said.map(|s| s.said)
        };
        assert_eq!(said(layer).as_deref(), Some("391"));
        layer.fill(None, found("17*23", KETTLES)?, cx);
        layer.finish(None, cx);
        assert_eq!(said(layer).as_deref(), Some("391"));
        // It is right without them.
        assert!(pages(layer).is_empty());
        Ok(())
    })
}

#[test]
fn the_next_search_folds_the_last_and_both_come_back() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        let first = look(layer, "descale a kettle", KETTLES, cx)?;
        let second = look(layer, "eiffel tower", &[("tower.example/", "Tower")], cx)?;
        assert!(layer.folded(first) && !layer.folded(second));
        assert!(layer.reopen_card(first, cx));
        assert!(layer.folded(second) && !layer.folded(first));
        assert_eq!(pages(layer).len(), 3);
        // The earlier one still lies over the later one.
        let at = |layer: &SearchLayer, card| {
            let mut seats = layer.seats().into_iter();
            seats.find(|(c, _)| *c == card).map(|(_, r)| r.origin.y)
        };
        assert!(at(layer, first) < at(layer, second));
        Ok(())
    })
}

#[test]
fn searches_about_one_thing_gather_under_the_first() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        let row = &[("films.example/", "Inception")];
        look(layer, "inception movie", row, cx)?;
        look(layer, "descale a kettle", KETTLES, cx)?;
        look(layer, "inception cast", row, cx)?;
        layer.fold(cx);
        let follows: Vec<_> = layer
            .laid
            .folded
            .iter()
            .map(|f| (f.at, f.follows))
            .collect();
        assert_eq!(follows, [(0, None), (2, Some(0)), (1, None)]);
        Ok(())
    })
}

/// 1280 across with the sidebar kept, as it first opens.
#[test]
fn a_first_window_has_room_for_a_page_beside_the_list() {
    let breadth = place::breadth(Point::new(882., 700.));
    assert!(!breadth.is_one());
    // What is known has no room beside the words, and stands under them.
    assert_eq!(breadth.known(), None);
}

#[test]
fn what_was_found_makes_room_for_a_page_and_comes_back_as_it_was() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        layer.set_room(Point::new(1150., 800.), cx);
        let search = look(layer, "descale a kettle", KETTLES, cx)?;
        let form = layer.laid.spots.clone();
        let page = CardId::generate();
        let first = opened(page, layer, "Descale it with vinegar");
        let of = HashMap::from([(search, vec![first.clone()])]);
        layer.set_cards(of, Vec::new(), Vec::new(), HashMap::new(), cx);
        let after = pages(layer);
        assert_eq!(after.len(), 3);
        assert_eq!(layer.seated().map(|(card, _)| card), Some(page));
        // Another page in its place moves no row of the list.
        let second = opened(CardId::generate(), layer, "Citric acid for a kettle");
        let of = HashMap::from([(search, vec![second])]);
        layer.set_cards(of, Vec::new(), Vec::new(), HashMap::new(), cx);
        assert_eq!(pages(layer), after);
        layer.set_cards(HashMap::new(), Vec::new(), Vec::new(), HashMap::new(), cx);
        assert_eq!(layer.laid.spots, form);
        let of = HashMap::from([(search, vec![first])]);
        layer.set_cards(of, Vec::new(), Vec::new(), HashMap::new(), cx);
        // It lies clear of the list.
        let beside = layer.seats().into_iter().find(|(card, _)| *card == page);
        let beside = beside.map(|(_, r)| r).unwrap_or_default();
        assert!(after.iter().all(|r| !layer.world(*r).overlaps(beside)));
        // There is no room for it in a narrow window.
        layer.set_room(Point::new(600., 800.), cx);
        assert_eq!(layer.seated(), None);
        Ok(())
    })
}

#[test]
fn a_day_shows_its_own_hours() -> anyhow::Result<()> {
    use zephium_search::answers::{Day, Hour, TemperatureUnit, Weather};
    use zephium_ui::parts::found::Scale;
    let hour = |i: usize| Hour {
        at: format!("{:02}:00", i % 24),
        day: i / 24,
        temperature: (i / 24) as i16 * 10,
        rain: Some(if i / 24 == 1 { 60 } else { 0 }),
        wind: None,
    };
    let day = |i: i16| Day {
        name: format!("day {i}"),
        condition: Some("Rain".into()),
        low: i * 10,
        high: i * 10 + 5,
    };
    let weather = Weather {
        place: "Lyon".into(),
        at: "Tuesday 00:00".into(),
        condition: "Clear".into(),
        temperature: 0,
        unit: TemperatureUnit::Celsius,
        rain: Some(0),
        humidity: None,
        wind: None,
        hourly: (0..48).map(hour).collect(),
        days: (0..3).map(day).collect(),
    };
    with_map(|layer, cx| {
        look(layer, "weather in lyon", KETTLES, cx)?;
        if let Some(now) = &mut layer.now {
            let mut sheet = (*now.row.sheet).clone();
            sheet.weather = Some(weather);
            now.row.sheet = Arc::new(sheet);
        }
        layer.lay(cx);
        let one = Scale(1.);
        let shown = |layer: &SearchLayer| {
            let course = layer.course(one).unwrap();
            let first = course.moments[0].clone();
            (course.name, course.moments.len(), first.at, first.shown)
        };
        assert_eq!(
            shown(layer),
            ("Next 24 hours".into(), 24, "Now".into(), "0°".into())
        );
        let before = pages(layer);
        layer.press(Spot::Day(1), cx);
        let day = ("Day 1".into(), 24, "00:00".into(), "10°".into());
        assert_eq!(shown(layer), day);
        // Nothing else moves, and only the day is chosen.
        assert_eq!(pages(layer), before);
        assert!(layer.shelf(Spot::Day(1)).open && !layer.shelf(Spot::Day(0)).open);
        // The third has no hours, so it is not there to be pressed.
        let days = layer.laid.spots.iter();
        assert_eq!(days.filter(|s| matches!(s.0, Spot::Day(_))).count(), 2);
        layer.press(Spot::Day(2), cx);
        assert_eq!(shown(layer), day);
        assert_eq!(
            layer.span_name(1).unwrap(),
            "Day 1, Rain, 10° to 15°, rain 60%"
        );
        Ok(())
    })
}

#[test]
fn a_press_never_lands_on_what_came_under_it() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        look(layer, "descale a kettle", KETTLES, cx)?;
        let first = layer.laid.spots.iter().find(|(s, ..)| *s == Spot::Page(0));
        let (spot, id, _) = *first.unwrap();
        assert!(layer.is_there(spot, id));
        look(layer, "eiffel tower", &[("tower.example/", "Tower")], cx)?;
        assert!(!layer.is_there(spot, id));
        Ok(())
    })
}

/// A search for a thing with this many pictures, none of which is there yet.
fn pictured(
    layer: &mut SearchLayer,
    count: usize,
    size: Option<u32>,
    cx: &mut Context<SearchLayer>,
) -> anyhow::Result<Vec<url::Url>> {
    look(layer, "eiffel tower", &[("tower.example/", "Tower")], cx)?;
    let at = |i| format!("https://pictures.example/{i}").parse::<url::Url>();
    let urls = (0..count).map(at).collect::<Result<Vec<_>, _>>()?;
    urls.iter().for_each(|url| layer.expect(url.clone()));
    if let Some(now) = &mut layer.now {
        let mut sheet = (*now.row.sheet).clone();
        sheet.thing = true;
        sheet.shots = urls
            .iter()
            .map(|url| zephium_search::Shot {
                id: url.path().to_owned(),
                name: String::new(),
                picture: zephium_search::Picture {
                    url: url.clone(),
                    width: size,
                    height: size,
                    shape: None,
                },
                page: None,
            })
            .collect();
        now.row.sheet = Arc::new(sheet);
        layer.lay(cx);
    }
    Ok(urls)
}

/// The pictures of the open search and where each stands.
fn shots(layer: &SearchLayer) -> Vec<(url::Url, Rect)> {
    let shots = layer.sheet().map(|s| s.shots.as_slice());
    let shots = shots.unwrap_or_default();
    let of = layer.laid.spots.iter().filter_map(|(spot, _, r)| {
        let Spot::Shot(n) = spot else { return None };
        let shot = shots.get(*layer.laid.band.get(*n)?)?;
        Some((shot.picture.url.clone(), *r))
    });
    of.collect()
}

/// All that can be read or pressed besides the pictures.
fn others(layer: &SearchLayer) -> Vec<(Spot, Rect)> {
    let spots = layer.laid.spots.iter();
    let others = spots.filter(|(spot, ..)| !matches!(spot, Spot::Shot(_)));
    others.map(|(spot, _, r)| (*spot, *r)).collect()
}

#[test]
fn a_picture_that_does_not_come_leaves_no_hole() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        pictured(layer, 8, Some(900), cx)?;
        let before = shots(layer);
        assert!(before.len() > 2);
        layer.lose(&before[1].0, cx);
        let after = shots(layer);
        // The others close up. A row they no longer fill is left out.
        assert!(after.len() > 1 && after.iter().all(|(url, _)| *url != before[1].0));
        for (i, (_, one)) in after.iter().enumerate() {
            assert!(after[..i].iter().all(|(_, other)| !one.overlaps(*other)));
        }
        // Once somebody looks around nothing moves for it any more.
        if let Some(now) = &mut layer.now {
            now.touched = true;
        }
        let page = others(layer);
        layer.lose(&after[1].0, cx);
        assert_eq!(shots(layer), after);
        assert_eq!(others(layer), page);
        Ok(())
    })
}

#[test]
fn a_picture_that_comes_moves_nothing() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        let urls = pictured(layer, 4, Some(900), cx)?;
        let (before, page) = (shots(layer), others(layer));
        assert!(!before.is_empty());
        for url in &urls {
            let image = crate::media::render(image::RgbaImage::new(300, 450));
            layer.prime(url.clone(), image, cx);
        }
        layer.lay(cx);
        assert_eq!(shots(layer), before);
        assert_eq!(others(layer), page);
        Ok(())
    })
}

/// Where the picture stands that its own page gives of itself.
fn own_place(layer: &SearchLayer) -> Option<Rect> {
    let mut spots = layer.laid.spots.iter();
    spots.find_map(|(spot, _, r)| matches!(spot, Spot::Own).then_some(*r))
}

#[test]
fn its_own_picture_has_a_place_before_it_comes_and_none_if_it_does_not() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        // An engine has a small one, which stands there when there is no other.
        pictured(layer, 1, Some(200), cx)?;
        let site: url::Url = "https://tower.example/".parse()?;
        let picture = zephium_search::Picture {
            url: site.join("shared.png")?,
            width: None,
            height: None,
            shape: None,
        };
        let told = zephium_search::Told {
            picture: Some(picture),
            words: vec![zephium_search::Passage::Words("The tower.".into())],
            ..Default::default()
        };
        let mut own = 0;
        if let Some(now) = &mut layer.now {
            let mut sheet = (*now.row.sheet).clone();
            sheet.official = true;
            let page = &mut sheet.pages[0];
            own = key(page.url.as_str());
            page.door = Some(zephium_search::Door {
                url: site,
                is_sure: true,
            });
            now.row.sheet = Arc::new(sheet);
        }
        layer.lay(cx);
        assert!(own_place(layer).is_none() && shots(layer).len() == 1);
        layer.hears(own, Some(told.clone()), true, cx);
        let kept = own_place(layer);
        assert!(kept.is_some());
        let image = image::RgbaImage::from_fn(1200, 630, |x, y| {
            image::Rgba([(x % 251) as u8, (y % 241) as u8, 90, 255])
        });
        let ready = reads::Ready::new(Arc::new(crate::media::render(image)));
        let read = told::Pictured {
            picture: Some(ready),
            mark: None,
        };
        layer.sees(own, read, cx);
        assert_eq!(own_place(layer), kept);
        // None that can be shown: the place goes to the other one.
        layer.hears(own, Some(told), true, cx);
        assert_eq!(own_place(layer), kept);
        layer.sees(own, Default::default(), cx);
        assert!(own_place(layer).is_none() && shots(layer).len() == 1);
        Ok(())
    })
}

#[cfg(windows)]
#[test]
fn a_consent_question_belongs_to_its_wall_and_keeps_the_branch() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        let runtime = tokio::runtime::Handle::current();
        let reader = runtime.block_on(zephium_host::cards::public_pictures());
        layer.set_reader(Some(reader.with_films(true)));
        let urls = pictured(layer, 8, Some(600), cx)?;
        for url in urls {
            let image = crate::media::render(image::RgbaImage::new(600, 600));
            layer.prime(url, image, cx);
        }
        layer.lay(cx);
        layer.grow(zephium_search::form::Grow::Images, cx);
        let (ticket, count) = layer.wall_state().expect("open wall");
        let consent = || Err(Error::Wall(zephium_search::Wall::Consent));
        layer.fill_wall(ticket + 1, consent(), cx);
        assert!(!layer.wall_key("tab", false, cx));
        layer.fill_wall(ticket, consent(), cx);
        assert!(layer.wall_key("tab", false, cx));
        assert!(layer.wall_key("enter", false, cx));
        assert!(layer.wall_key("tab", false, cx));
        assert_eq!(layer.wall_state(), Some((ticket, count)));
        Ok(())
    })
}

#[test]
fn a_wall_goes_out_of_its_branch_and_back_one_step_at_a_time() -> anyhow::Result<()> {
    use zephium_search::form::Grow;
    use zephium_search::{Piece, Subject};
    super::super::bench::run(|b| {
        b.update(|s, _, cx| {
            s.set_travel(Duration::ZERO, cx);
            // They are never asked for anything here.
            let runtime = tokio::runtime::Handle::current();
            let reader = |films| {
                let reader = runtime.block_on(zephium_host::cards::public_pictures());
                Some(reader.with_films(films))
            };
            let (private, reader) = (reader(false), reader(true));
            s.search.update(cx, |layer, cx| {
                let there = |layer: &SearchLayer| {
                    let mut all = layer.laid.spots.iter().map(|(spot, _, r)| (*spot, *r));
                    let grow = all.clone().find(|(spot, _)| matches!(spot, Spot::Grow(_)));
                    (grow, all.find(|(spot, _)| *spot == Spot::Shot(1)))
                };
                // In a private window nothing more is asked for.
                layer.set_reader(private);
                let urls = pictured(layer, 8, Some(600), cx)?;
                assert!(there(layer).0.is_none());
                layer.set_reader(reader);
                for url in &urls {
                    let image = crate::media::render(image::RgbaImage::new(600, 600));
                    layer.prime(url.clone(), image, cx);
                }
                layer.lay(cx);
                let before = there(layer);
                let (Some((grow, _)), Some(_)) = before else {
                    anyhow::bail!("no branch of pictures: {:?}", layer.laid.spots);
                };
                layer.press(grow, cx);
                let (ticket, count) = layer.wall_state().unwrap_or_default();
                assert!(layer.is_spread() && layer.is_beside() && count == 8);
                assert_eq!(there(layer), (None, None));
                // All of them stand beside the search.
                let size = layer.page_size();
                let slot = layer.slot_in_wall(key("/0")).unwrap_or_default();
                assert!(slot.origin.x > 40. + layer.laid.slim && slot.size.x > 0.);
                // What comes goes on after them, each only once.
                let piece = |url: &str| -> anyhow::Result<Piece> {
                    let url: url::Url = url.parse()?;
                    let picture = zephium_search::Picture {
                        url: url.clone(),
                        width: Some(900),
                        height: Some(600),
                        shape: None,
                    };
                    let mut piece = Piece::of_clip(&film(&url));
                    (piece.clip, piece.picture, piece.full) = (None, Some(picture), Some(url));
                    Ok(piece)
                };
                let more = [urls[0].as_str(), "https://pictures.example/new"];
                let more = more.map(piece).into_iter().collect::<Result<Vec<_>, _>>()?;
                let subject: Arc<Subject> = found("eiffel tower", &[("tower.example/", "Tower")])?;
                let came = |more| Ok((more, reads::Prepared::new((*subject).clone())));
                layer.fill_wall(ticket + 1, came(more.clone()), cx);
                assert_eq!(layer.wall_state(), Some((ticket, 8)));
                layer.fill_wall(ticket, came(more), cx);
                assert_eq!(layer.wall_state(), Some((ticket, 9)));
                assert_eq!(layer.slot_in_wall(key("/0")), Some(slot));
                assert_eq!(layer.page_size(), size);
                // From the large one to the wall, and from there to the search.
                layer.press_piece(8, cx);
                assert!(layer.wall_key("left", false, cx) && layer.step_out(cx));
                assert!(layer.is_spread());
                assert!(layer.wall_key("escape", false, cx) && !layer.is_spread());
                assert_eq!(there(layer), before);
                assert!(!layer.step_out(cx) && layer.wall_state().is_none());
                // One of the branch is large at once, and all are behind it.
                layer.press(Spot::Shot(1), cx);
                assert!(layer.is_spread() && layer.has_large());
                assert!(layer.wall_key("escape", false, cx) && layer.is_spread());
                assert!(!layer.has_large());
                assert!(layer.wall_key("escape", false, cx) && !layer.is_spread());
                // It is known now, and gone with its search.
                layer.grow(Grow::Images, cx);
                assert_eq!(layer.wall_state().map(|(_, count)| count), Some(9));
                layer.set_reader(None);
                look(layer, "descale a kettle", KETTLES, cx)?;
                assert!(layer.wall_state().is_none() && !layer.is_beside());
                Ok(())
            })
        })?
    })
}

#[test]
fn the_wall_of_shops_holds_what_came_with_the_search() -> anyhow::Result<()> {
    use zephium_search::form::Grow;
    super::super::bench::run(|b| {
        b.update(|s, _, cx| {
            s.set_travel(Duration::ZERO, cx);
            s.search.update(cx, |layer, cx| {
                pictured(layer, 1, None, cx)?;
                let lay = |layer: &mut SearchLayer, count: usize, cx: &mut Context<SearchLayer>| {
                    if let Some(now) = &mut layer.now {
                        let mut sheet = (*now.row.sheet).clone();
                        let page = sheet.pages.first().cloned();
                        let page = page.ok_or_else(|| anyhow::anyhow!("no page"))?;
                        let ware = |i: usize| zephium_search::Page {
                            id: format!("ware/{i}"),
                            title: format!("Shop {i}"),
                            price: Some(format!("${i}99.00")),
                            ..page.clone()
                        };
                        sheet.wares = (1..=count).map(ware).collect();
                        // Of a question it says what there is to buy.
                        (sheet.thing, sheet.official) = (false, false);
                        now.row.sheet = Arc::new(sheet);
                    }
                    layer.lay(cx);
                    anyhow::Ok(layer.walls_of())
                };
                assert_eq!(lay(layer, 2, cx)?, []);
                assert_eq!(lay(layer, 9, cx)?, [Grow::Shops]);
                layer.grow(Grow::Shops, cx);
                assert_eq!(layer.wall_state().map(|(_, count)| count), Some(9));
                assert_eq!(layer.wall_came(), Some(true));
                Ok(())
            })
        })?
    })
}

fn films(layer: &SearchLayer) -> Vec<Rect> {
    let spots = layer.laid.spots.iter();
    spots
        .filter_map(|(spot, _, rect)| match spot {
            Spot::Side(g, _) => (layer.laid.sides.get(*g))
                .filter(|(kind, _)| *kind == super::place::Beside::Clips)
                .map(|_| *rect),
            _ => None,
        })
        .collect()
}

fn film(url: &url::Url) -> zephium_search::Clip {
    zephium_search::Clip {
        id: url.path().to_owned(),
        url: url.clone(),
        title: "How a kettle is descaled".to_owned(),
        by: "Somebody".to_owned(),
        site: "YouTube".to_owned(),
        icon: None,
        when: None,
        length: Some("3:23".to_owned()),
        picture: Some(zephium_search::Picture {
            url: url.clone(),
            width: None,
            height: None,
            shape: None,
        }),
    }
}

#[test]
fn films_are_cards_that_stay_where_they_are_when_their_stills_come() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        look(layer, "descale a kettle", KETTLES, cx)?;
        let at = |i| format!("https://stills.example/{i}").parse::<url::Url>();
        let urls = (0..3).map(at).collect::<Result<Vec<_>, _>>()?;
        urls.iter().for_each(|url| layer.expect(url.clone()));
        if let Some(now) = &mut layer.now {
            let mut sheet = (*now.row.sheet).clone();
            sheet.films_lead = true;
            sheet.clips = urls.iter().map(film).collect();
            now.row.sheet = Arc::new(sheet);
            layer.lay(cx);
        }
        let (before, page) = (films(layer), pages(layer));
        assert!(before.len() >= 2);
        for card in &before {
            // In a film's shape, all of them in one line over the pages.
            assert!(card.size.y > card.size.x * 9. / 16.);
            assert_eq!(card.origin.y, before[0].origin.y);
            assert!(card.origin.y < page[0].origin.y);
        }
        let image = crate::media::render(image::RgbaImage::new(148, 83));
        layer.prime(urls[0].clone(), image, cx);
        layer.lose(&urls[1], cx);
        layer.lay(cx);
        assert_eq!(films(layer), before);
        assert_eq!(pages(layer), page);
        Ok(())
    })
}

/// A search for a thing this high.
fn tower(
    layer: &mut SearchLayer,
    name: &str,
    high: &str,
    cx: &mut Context<SearchLayer>,
) -> anyhow::Result<CardId> {
    let site = format!("{name}.example/");
    let card = look(layer, name, &[(&site, name)], cx)?;
    if let Some(now) = &mut layer.now {
        let mut sheet = (*now.row.sheet).clone();
        sheet.thing = true;
        sheet.facts = vec![("Height".into(), high.into())];
        now.row.sheet = Arc::new(sheet);
        layer.lay(cx);
    }
    Ok(card)
}

#[test]
fn two_searches_stay_together_until_they_are_taken_apart() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        let first = tower(layer, "moor", "300 m", cx)?;
        look(layer, "descale a kettle", KETTLES, cx)?;
        let second = tower(layer, "fenn", "150 m", cx)?;
        let kettle = layer.trail[1].card().unwrap();
        // A list of pages is nothing to hold a tower against.
        layer.compare(kettle, cx);
        assert!(layer.both().is_none());
        layer.compare(first, cx);
        let both = layer.both().map(|both| both.map(Row::card));
        assert_eq!(both, Some([Some(second), Some(first)]));
        assert_eq!(layer.pairs, [[second, first]]);
        let rows = &layer.laid.halves.as_ref().unwrap().pair.rows;
        assert_eq!((rows[0].amounts, rows[0].share), (true, None));
        // One of them alone, and back.
        layer.look_at(1, cx);
        assert_eq!((layer.card(), layer.both().is_none()), (Some(first), true));
        assert!(layer.back_to_both(cx));
        let both = layer.both().map(|both| both.map(Row::card));
        assert_eq!(both, Some([Some(second), Some(first)]));
        // They fold to one line, which brings both back.
        layer.fold(cx);
        assert_eq!(layer.laid.folded.len(), 2);
        assert!(layer.reopen_card(first, cx) && layer.both().is_some());
        // The workspace tells of them a moment later, and that is no news.
        layer.set_cards(HashMap::new(), Vec::new(), Vec::new(), HashMap::new(), cx);
        assert_eq!(layer.pairs, [[second, first]]);
        let pairs = vec![[second, first]];
        layer.set_cards(HashMap::new(), Vec::new(), pairs, HashMap::new(), cx);
        assert!(layer.tied.is_empty() && layer.both().is_some());
        layer.take_apart(cx);
        assert!(layer.both().is_none() && layer.pairs.is_empty());
        layer.fold(cx);
        assert_eq!(layer.laid.folded.len(), 3);
        Ok(())
    })
}

#[test]
fn the_next_search_comes_beside_the_one_it_is_for() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        tower(layer, "moor", "300 m", cx)?;
        layer.compare_next();
        begin(layer, "fenn", cx);
        // The first one stands there while the other is looked for.
        assert!(layer.both().is_some());
        let card = CardId::generate();
        layer.fill(Some(card), found("fenn", KETTLES)?, cx);
        layer.finish(None, cx);
        // Nothing of it can be held against a tower, so it stands alone.
        assert!(layer.both().is_none() && layer.pairs.is_empty());
        assert_eq!(layer.card(), Some(card));
        assert_eq!(pages(layer).len(), 3);
        Ok(())
    })
}

#[test]
fn chosen_pages_keep_their_order_until_another_search() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        look(layer, "descale a kettle", KETTLES, cx)?;
        let order = |layer: &SearchLayer| [0, 1, 2].map(|i| layer.pick_of(Spot::Page(i)));
        layer.pick_pages(&[2, 0, 1], cx);
        assert_eq!(order(layer), [Some(1), Some(2), Some(0)]);
        layer.pick(Spot::Page(2), cx);
        assert_eq!(order(layer), [Some(0), Some(1), None]);
        // What is not a page cannot be chosen.
        layer.pick(Spot::Name, cx);
        assert_eq!(layer.picked.len(), 2);
        look(layer, "eiffel tower", &[("tower.example/", "Tower")], cx)?;
        assert!(layer.picked.is_empty());
        Ok(())
    })
}

impl SearchLayer {
    /// Chooses these of its pages, one after another.
    pub(in crate::shell) fn pick_pages(&mut self, pages: &[usize], cx: &mut Context<Self>) {
        for page in pages {
            self.pick(Spot::Page(*page), cx);
        }
    }

    /// Chooses the first of its figures that leads to a page.
    pub(in crate::shell) fn pick_figure(&mut self, cx: &mut Context<Self>) {
        let mut spots = self.laid.spots.iter().map(|(spot, ..)| *spot);
        if let Some(spot) = spots.find(|spot| matches!(spot, Spot::Mark(_))) {
            self.pick(spot, cx);
        }
    }

    /// What stands for the page whose title begins like this.
    pub(in crate::shell) fn key_of(&self, title: &str) -> Option<u64> {
        let mut pages = self.sheet()?.pages.iter();
        pages
            .find(|p| p.title.starts_with(title))
            .map(|p| key(&p.id))
    }

    /// Presses the first thing under its pages, which shows the rest of them.
    pub(in crate::shell) fn show_more(&mut self, cx: &mut Context<Self>) {
        self.press(Spot::Foot(0), cx);
    }

    /// Shows the hours of another day.
    pub(in crate::shell) fn choose_day(&mut self, day: usize, cx: &mut Context<Self>) {
        self.press(Spot::Day(day), cx);
    }

    /// Where on the canvas the ninth of the hours stands.
    pub(in crate::shell) fn an_hour(&self) -> Option<Point> {
        let (corner, place) = self.laid.open.as_ref()?;
        let at = self.world(place.course.translated(*corner));
        (at.size.x > 0.).then(|| Point::new(at.origin.x + at.size.x * 0.38, at.center().y))
    }

    /// Where on the canvas the middle of one of its pages is.
    pub(in crate::shell) fn a_page(&self, n: usize) -> Option<Point> {
        Some(self.world(self.rect(Spot::Page(n))?).center())
    }

    /// Hands the open search to the agent, as its foot does.
    pub(in crate::shell) fn hand_over(&mut self, cx: &mut Context<Self>) {
        let mut below = self.laid.below.iter();
        if let Some(i) = below.position(|below| matches!(below, place::Below::Agent)) {
            self.press(Spot::Foot(i), cx);
        }
    }

    pub(in crate::shell) fn first_page(&self) -> Option<(String, String)> {
        let page = self.sheet()?.pages.first()?;
        Some((page.title.clone(), page.url.to_string()))
    }

    /// Presses the line of the last one that was folded.
    pub(in crate::shell) fn open_past(&mut self, cx: &mut Context<Self>) {
        if let Some(last) = self.laid.folded.last().map(|folded| folded.at) {
            self.press(Spot::Past(last), cx);
        }
    }

    pub(in crate::shell) fn all_pressable(&self) -> Vec<String> {
        let spots = self.laid.spots.iter();
        spots
            .filter_map(|(spot, ..)| Some(self.thing(*spot)?.2.to_string()))
            .collect()
    }

    /// What can be pressed that is called so: its key, its name and address.
    pub(in crate::shell) fn pressable(&self, name: &str) -> Option<(u64, String, String)> {
        let mut spots = self.laid.spots.iter();
        spots.find_map(|(spot, ..)| {
            let (key, url, title, _) = self.thing(*spot)?;
            let is_it = match name.is_empty() {
                true => matches!(spot, Spot::Page(_)),
                false => title.starts_with(name),
            };
            is_it.then(|| (key, title.to_string(), url.to_string()))
        })
    }

    /// Tells the open search what else is known of its thing.
    pub(in crate::shell) fn tell(&mut self, known: zephium_search::Known, cx: &mut Context<Self>) {
        if let Some(now) = &mut self.now {
            let mut sheet = (*now.row.sheet).clone();
            sheet.know(known);
            now.row.sheet = Arc::new(sheet);
            self.lay(cx);
        }
    }

    /// Lets the open search have been asked at another hour of today.
    pub(in crate::shell) fn set_time(&mut self, time: &str, cx: &mut Context<Self>) {
        let time = time.parse::<jiff::civil::Time>();
        let zone = jiff::tz::TimeZone::system();
        if let (Some(now), Ok(time)) = (&mut self.now, time)
            && let Ok(at) = rows::today().to_datetime(time).to_zoned(zone)
        {
            now.row.time = at.timestamp().as_millisecond();
            self.lay(cx);
        }
    }
}

/// How a kettle is descaled, as a page may tell it.
pub(in crate::shell) fn a_guide(ways: usize) -> zephium_host::cards::Guide {
    let list = |n: usize| {
        format!(
            "<h2>With acid {n}</h2><h3>What you need</h3><ul><li>one lemon,</li>
             <li>a clean cloth</li></ul><h3>Steps</h3><ol>
             <li>Fill it with water to the line.</li>
             <li>Add the lemon and let it boil.</li>
             <li>Pour it out and rinse it twice.</li></ol>"
        )
    };
    let html: String = (0..ways).map(list).collect();
    let url = url::Url::parse("https://one.example/a").unwrap();
    let html = format!("<h1>Descale a kettle</h1>{html}");
    let told = zephium_search::steps::told(&url, html.as_bytes());
    zephium_host::cards::Guide { url, told }
}

const HOW: &[(&str, &str)] = &[
    ("one.example/a", "How to descale a kettle"),
    ("two.example/b", "How to descale a kettle with acid"),
    ("three.example/c", "Kettles through the years"),
];

fn spots(layer: &SearchLayer, of: impl Fn(&Spot) -> bool) -> usize {
    layer.laid.spots.iter().filter(|(s, ..)| of(s)).count()
}

fn steps(layer: &SearchLayer) -> usize {
    spots(layer, |s| matches!(s, Spot::Step(_)))
}

fn offers(layer: &SearchLayer) -> bool {
    spots(layer, |s| *s == Spot::Steps) == 1
}

#[test]
fn steps_stand_here_once_they_are_asked_for_and_go_again() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        look(layer, "kettle", KETTLES, cx)?;
        assert!(!offers(layer), "nobody asked how");
        look(layer, "how to descale a kettle", HOW, cx)?;
        assert!(offers(layer) && steps(layer) == 0);
        // Pressed twice it is let be, and what still comes changes nothing.
        layer.press(Spot::Steps, cx);
        layer.press(Spot::Steps, cx);
        layer.learned(Some(a_guide(1)), cx);
        assert!(!layer.has_steps());

        layer.press(Spot::Steps, cx);
        layer.learned(Some(a_guide(2)), cx);
        assert_eq!((steps(layer), pages(layer).len()), (3, 0));
        assert!(!layer.is_alone());
        assert_eq!(spots(layer, |s| matches!(s, Spot::Kind(_))), 2);
        layer.press(Spot::Kind(1), cx);
        assert_eq!(steps(layer), 3);

        // What to have ready is looked at first. The last one stays.
        layer.look_alone(None, cx);
        for at in [0, 1, 2, 3, 3] {
            assert_eq!(layer.alone_at(), Some(at));
            layer.turn(true, cx);
        }
        layer.turn(false, cx);
        assert_eq!(layer.alone_at(), Some(2));
        assert!(layer.end_alone(cx) && !layer.end_alone(cx));
        assert!(layer.leave_steps(cx) && !layer.leave_steps(cx));
        assert_eq!((steps(layer), pages(layer).len()), (0, 3));
        assert!(offers(layer));
        Ok(())
    })
}

/// The same with a picture of each step.
fn a_shown_guide(ways: usize) -> zephium_host::cards::Guide {
    let mut guide = a_guide(ways);
    let Some(zephium_search::steps::Told::Steps(how)) = &mut guide.told else {
        return guide;
    };
    for (i, way) in how.ways.iter_mut().enumerate() {
        for (at, step) in way.steps.iter_mut().enumerate() {
            step.picture = guide.url.join(&format!("/{i}-{at}.jpg")).ok();
        }
    }
    guide
}

fn a_tile(url: &url::Url, width: u32, height: u32) -> zephium_search::PageTile {
    zephium_search::PageTile {
        url: url.clone(),
        width,
        height,
        rgba: vec![90; (width * height * 4) as usize],
    }
}

#[test]
fn pictures_of_the_steps_come_from_the_page_or_not_at_all() -> anyhow::Result<()> {
    let ready = |url: &url::Url, side| {
        let drawn = reads::Ready::drawn(a_tile(url, side, side));
        tokio::runtime::Builder::new_multi_thread()
            .build()
            .map(|on| on.block_on(drawn))
    };
    with_map(|layer, cx| {
        look(layer, "how to descale a kettle", HOW, cx)?;
        layer.press(Spot::Steps, cx);
        let wanted = layer.learned(Some(a_shown_guide(2)), cx);
        // Those of the way that stands here are taken first.
        let names: Vec<&str> = wanted.iter().map(url::Url::path).collect();
        let first = ["/0-0.jpg", "/0-1.jpg", "/0-2.jpg"];
        assert_eq!((&names[..3], names.len()), (&first[..], 6));
        assert!(layer.awaits_steps() && !layer.reads.is_lost(&wanted[0]));

        // One that is too small says nothing, and one may never come.
        assert!(ready(&wanted[1], 12)?.is_none());
        layer.step_picture(wanted[0].clone(), ready(&wanted[0], 400)?, cx);
        layer.step_picture(wanted[1].clone(), None, cx);
        layer.step_picture(wanted[2].clone(), None, cx);
        assert!(layer.reads.still(&wanted[0]).is_some());
        assert!(layer.reads.is_lost(&wanted[1]) && !layer.awaits_steps());

        // The pages stand here again, and what still comes is let go.
        layer.leave_steps(cx);
        layer.step_picture(wanted[3].clone(), ready(&wanted[3], 400)?, cx);
        assert!(layer.reads.still(&wanted[3]).is_none() && !layer.reads.reading());
        Ok(())
    })
}

#[test]
fn steps_that_lost_their_pictures_are_offered_again() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        for (guide, stays) in [(a_shown_guide(1), false), (a_guide(1), true)] {
            look(layer, "how to descale a kettle", HOW, cx)?;
            layer.press(Spot::Steps, cx);
            layer.learned(Some(guide), cx);
            assert!(layer.has_steps());
            let how = layer.now.as_mut().map(|now| &mut now.row.how);
            let how = how.expect("a search is open");
            how.rest();
            how.wake(|_| false);
            assert_eq!(layer.has_steps(), stays);
        }
        Ok(())
    })
}

#[test]
fn many_ways_to_do_it_stand_behind_one_more() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        look(layer, "how to descale a kettle", HOW, cx)?;
        layer.press(Spot::Steps, cx);
        layer.learned(Some(a_guide(12)), cx);
        let kinds = |layer: &SearchLayer| {
            let kind = |spot: &Spot| match spot {
                Spot::Kind(i) => Some(*i),
                _ => None,
            };
            let spots = layer.laid.spots.iter();
            spots.filter_map(|(s, ..)| kind(s)).collect::<Vec<_>>()
        };
        assert_eq!(kinds(layer), [0, 1, 2, 3, 4]);
        layer.press(Spot::Rest, cx);
        assert_eq!(kinds(layer).len(), 12);
        layer.press(Spot::Kind(9), cx);
        layer.press(Spot::Rest, cx);
        // The one that is told never hides.
        assert_eq!(kinds(layer), [0, 1, 2, 3, 9]);
        assert_eq!(steps(layer), 3);
        Ok(())
    })
}

#[test]
fn a_page_without_steps_says_so_and_the_next_one_is_offered() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        look(layer, "how to descale a kettle", HOW, cx)?;
        let mut bare = a_guide(0);
        for left in [true, false] {
            layer.press(Spot::Steps, cx);
            bare.told = None;
            layer.learned(Some(bare.clone()), cx);
            assert_eq!(offers(layer), left);
            assert!(layer
                .steps_said()
                .is_some_and(|said| said.contains("no steps")));
            assert_eq!(pages(layer).len(), 3);
        }
        Ok(())
    })
}

#[test]
fn a_narrow_place_begins_with_one_at_a_time() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        let search = Search {
            query: "how to descale a kettle".into(),
            mode: Mode::Everything,
        };
        layer.begin(search, Point::new(40., 60.), Point::new(420., 700.), cx);
        layer.fill(None, found("how to descale a kettle", HOW)?, cx);
        layer.finish(None, cx);
        layer.press(Spot::Steps, cx);
        layer.learned(Some(a_guide(1)), cx);
        assert_eq!(layer.alone_at(), Some(0));
        layer.end_alone(cx);
        assert_eq!(steps(layer), 3);
        // Folded and opened again, all of them are there.
        layer.look_alone(Some(1), cx);
        look(layer, "eiffel tower", &[("tower.example/", "Tower")], cx)?;
        assert!(!layer.is_alone());
        Ok(())
    })
}

/// A shop's page: two things that are sold and a few results.
struct Shop;

impl zephium_search::ResultsSource for Shop {
    fn load(&self, url: url::Url) -> Reading<Result<ResultsPage, PageFailure>> {
        let ware = |name: &str| {
            format!(
                r#"{{"name":"Kettle {name}","price":"$40","picture":"https://encrypted-tbn1.gstatic.com/shopping?q={name}"}}"#
            )
        };
        let html = format!(
            "<main><article><h2><a href='https://one.example/a'>The best kettles</a></h2></article></main><!--answers:[{{\"kind\":\"goods\",\"all\":[{},{}]}}]-->",
            ware("one"),
            ware("two")
        );
        Box::pin(async move {
            Ok(ResultsPage {
                url,
                html,
                truncated: false,
            })
        })
    }

    fn open(
        &self,
        url: url::Url,
        _: bool,
    ) -> Reading<Result<zephium_search::OpenResults, PageFailure>> {
        let page = self.load(url);
        Box::pin(async move {
            let shows: zephium_search::PagePictures = Box::new(|_| Box::pin(async { vec![] }));
            Ok(((page.await?, vec![]), Some(shows)))
        })
    }
}

#[test]
fn what_is_sold_leaves_no_empty_places_when_its_pictures_do_not_come() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        let page = HiddenPage {
            reader: &Shop,
            engine: SearchEngine::Google,
        };
        let mut steps = Vec::new();
        let request = Request::new("kettle", zephium_search::Mode::Everything);
        let search = page.search(request, Access::Private, |s| steps.push(s.clone()));
        let end = tokio::runtime::Handle::current().block_on(search)?;
        let views = |layer: &SearchLayer| {
            let spots = layer.laid.form.iter().flat_map(|form| &form.spots);
            let wares = spots.filter(|(spot, ..)| {
                matches!(spot, Spot::Side(g, _) if layer.laid.sides[*g].0 == place::Beside::Wares)
            });
            wares.map(|(_, _, view)| view.clone()).collect::<Vec<_>>()
        };
        begin(layer, "kettle", cx);
        let first = steps.pop().unwrap();
        assert_eq!(first.awaits().len(), 2);
        layer.fill(Some(CardId::generate()), Arc::new(first), cx);
        assert_eq!(views(layer), [form::View::Goods, form::View::Goods]);
        layer.fill(None, Arc::new(end), cx);
        assert_eq!(views(layer), []);
        Ok(())
    })
}
