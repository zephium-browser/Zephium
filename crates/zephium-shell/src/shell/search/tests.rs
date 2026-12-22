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
fn found(query: &str, rows: &[(&str, &str)]) -> anyhow::Result<Arc<Subject>> {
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
        format!("<article><h2><a href='https://{url}'>{title}</a></h2></article>")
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

const KETTLES: &[(&str, &str)] = &[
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
        mark: None,
        placed: false,
    }
}

#[test]
fn a_search_shows_everything_at_once() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        begin(layer, "descale a kettle", cx);
        layer.fill(None, found("descale a kettle", KETTLES)?, cx);
        assert!(pages(layer).is_empty());
        layer.finish(None, cx);
        assert_eq!(pages(layer).len(), 3);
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
        // Its pages wait until they are asked for.
        assert!(pages(layer).is_empty());
        layer.show_more(cx);
        assert_eq!(pages(layer).len(), 3);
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

#[test]
fn a_page_beside_the_list_leaves_every_row_where_it_was() -> anyhow::Result<()> {
    with_map(|layer, cx| {
        layer.set_room(Point::new(1150., 800.), cx);
        let search = look(layer, "descale a kettle", KETTLES, cx)?;
        let before = pages(layer);
        let page = CardId::generate();
        let of = HashMap::from([(search, vec![opened(page, layer, "Citric acid")])]);
        layer.set_cards(of.clone(), Vec::new(), cx);
        let place = |r: &Rect| (r.origin, r.size.y);
        let after = pages(layer);
        assert!(before.iter().map(place).eq(after.iter().map(place)));
        assert_eq!(layer.seated().map(|(card, _)| card), Some(page));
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

impl SearchLayer {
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
