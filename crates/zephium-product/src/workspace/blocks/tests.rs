use super::*;
use serde_json::json;

fn page(text: &str) -> Source {
    Source {
        card: CardId::generate(),
        changed: 1,
        kind: CardKind::Page(zephium_core::ids::ItemId::generate()),
        detail: None,
        text: text.into(),
        page: Some(("https://shop.example/".into(), "Shop".into())),
        read_ms: None,
        dated: None,
        picture: None,
        entered: false,
        extraction: WorkArtifactId::generate(),
    }
}

fn put(name: &str, args: serde_json::Value, pages: &[Source]) -> Told {
    call(name, &args, Evidence::new(pages, "for 1500 EUR, please"))
        .unwrap_or_else(|e| panic!("{e}"))
}

fn board<'a>(made: &'a [Made], got: &'a [(Want, Got)]) -> Board<'a> {
    Board {
        made,
        got,
        language: "en",
        works: false,
    }
}

#[test]
fn another_part_changes_the_sum_and_what_holds() {
    let pages = [page(
        "Card A €600, length 304 mm. Card B €900, length 340 mm. Case €100, room for 330 mm",
    )];
    let told = put(
        "set",
        json!({"id":"build","limit":"1500 EUR","items":[
            {"id":"card","name":"Card A","page":1,"price":"€600","facts":{"Length":"304 mm"},
             "others":[{"name":"Card B","page":1,"price":"€900","facts":{"Length":"340 mm"}}]},
            {"id":"case","name":"Case","page":1,"price":"€100","facts":{"Room":"330 mm"},"count":2}],
            "checks":[{"says":"The card fits","holds":"card.length <= case.room"}]}),
        &pages,
    );
    assert!(told.notes.is_empty(), "{:?}", told.notes);
    let mut made = [told.made];
    let kit = board(&made, &[]).kit(&made[0]);
    assert_eq!(kit.total.text(), Some("€800"));
    assert_eq!(kit.left, Some(("€700".into(), false)));
    assert_eq!(kit.checks[0].1, Some(true));
    made[0].turn(&Turn::Swap { item: 0, now: 1 }).unwrap();
    let kit = board(&made, &[]).kit(&made[0]);
    assert_eq!(kit.total.text(), Some("€1,100"));
    assert_eq!(kit.checks[0].1, Some(false));
    assert!(made[0].turn(&Turn::Swap { item: 0, now: 2 }).is_none());
    let kept = serde_json::to_string(&made[0]).unwrap();
    assert_eq!(serde_json::from_str::<Made>(&kept).unwrap(), made[0]);
}

#[test]
fn no_price_is_guessed_and_every_other_figure_says_that_it_is() {
    let told = put(
        "compare",
        json!({"id":"two","take":"a","by":[{"name":"Price","better":"less"},{"name":"Battery","better":"more"}],
            "items":[{"id":"a","name":"A","page":1,"price":"€10","facts":{"Battery":"30 h"}},
                     {"id":"b","name":"B","price":"€77","facts":{"Battery":"40 h"}}]}),
        &[page("A costs €10 and runs 30 h.")],
    );
    assert_eq!(told.notes.len(), 2);
    let made = [told.made];
    let rows = board(&made, &[]).rows(&made[0]);
    assert_eq!(rows[0].cells[1].value, Cell::None);
    assert!(matches!(
        &rows[1].cells[0].value,
        Cell::Is {
            page: Some(1),
            guess: false,
            ..
        }
    ));
    assert!(matches!(
        &rows[1].cells[1].value,
        Cell::Is { guess: true, .. }
    ));
    assert!(rows[1].cells[1].best && !rows[1].cells[0].best);
}

#[test]
fn what_hangs_on_a_control_follows_it() {
    let pages = [page("Room €80 a night. Train €42.")];
    let mut made = [
        put("control", json!({"id":"people","says":"People","min":1,"max":8,"value":2}), &pages).made,
        put("costs", json!({"id":"trip","items":[
            {"id":"room","name":"Room","price":"€80","count":"= people / 2"},
            {"id":"train","name":"Train","price":"€42","count":"= people"},
            {"id":"food","name":"Food","price":"€30"}]}), &pages).made,
        put("chart", json!({"id":"per","line":"= trip.total / people","rows":[{"name":"Train","value":"€42"}]}), &pages).made,
    ];
    let total = |made: &[Made]| {
        board(made, &[])
            .kit(&made[1])
            .total
            .text()
            .map(str::to_owned)
    };
    assert_eq!(total(&made).as_deref(), Some("€194"));
    made[0].turn(&Turn::Set(4_200_000)).unwrap();
    assert_eq!(total(&made).as_deref(), Some("€358"));
    let (_, line) = board(&made, &[]).amounts(&made[2]);
    assert_eq!(line.unwrap().says, "€89.50");
}

#[test]
fn a_question_leads_on_and_back() {
    let args = json!({"id":"why","questions":[
        {"id":"smell","asks":"Does it smell sour?","answers":[{"says":"Yes","to":"old"},{"says":"No","to":"warm"}]},
        {"id":"warm","asks":"Is it warm?","answers":[{"says":"Yes","to":"old"},{"says":"No","to":"cold"}]}],
        "ends":[{"id":"old","says":"It is past it","does":"Begin again"},{"id":"cold","says":"Too cold","does":"Wait"}]});
    let mut made = put("find_out", args.clone(), &[]).made;
    let end = |made: &Made| match &made.what {
        What::FindOut(find) => find.stands().1.map(|e| e.id.clone()),
        _ => None,
    };
    made.turn(&Turn::Say(1)).unwrap();
    assert_eq!(end(&made), None);
    made.turn(&Turn::Say(1)).unwrap();
    assert_eq!(end(&made).as_deref(), Some("cold"));
    assert!(made.turn(&Turn::Say(0)).is_none());
    made.turn(&Turn::Back(0)).unwrap();
    made.turn(&Turn::Say(0)).unwrap();
    assert_eq!(end(&made).as_deref(), Some("old"));
    let mut wrong = args;
    wrong["questions"][0]["answers"][0]["to"] = "nowhere".into();
    assert!(call("find_out", &wrong, Evidence::new(&[], "")).is_err());
}

#[test]
fn sums_that_go_round_in_a_circle_come_to_nothing() {
    let made = [put(
        "costs",
        json!({"id":"a","items":[{"id":"x","name":"X","price":"= y.price"},{"id":"y","name":"Y","price":"= x.price"}]}),
        &[],
    )
    .made];
    let board = board(&made, &[]);
    assert_eq!(board.kit(&made[0]).total, Cell::None);
    assert!(!board.unanswered(&made[0]).is_empty());
}

#[test]
fn only_the_name_of_a_thing_is_asked_for() {
    let made = put(
        "days",
        json!({"id":"trip","place":"Porto","days":[
            {"date":"2027-03-12","stops":[{"name":"Livraria Lello","seen":true},{"name":"Rest"}]},
            {"date":"2027-03-14","stops":[{"name":"call anna@example.com","seen":true}]}]}),
        &[],
    )
    .made;
    let wants = made.wants();
    assert_eq!(wants.len(), 2);
    assert!(
        matches!(&wants[0], Want::Weather { from, to, .. } if from == "2027-03-12" && to == "2027-03-14")
    );
    assert_eq!(wants[1].told(), "Livraria Lello Porto");
}

#[test]
fn what_is_chosen_and_moved_reaches_everything_that_hangs_on_it() {
    let sources = [page(
        "Casa dos Lóios\nRated 9.1\n€118 a night\nMercado do Bolhão rooms\n€94 a night",
    )];
    let stay = put(
        "choose",
        json!({"id":"stay","per":"a night","items":[
            {"name":"Casa dos Lóios","page":1,"price":"€118","rating":"9.1"},
            {"name":"Bolhão rooms","page":1,"price":"€94","rating":"9.9"}
        ]}),
        &sources,
    );
    assert_eq!(stay.notes.len(), 1, "{:?}", stay.notes);
    let nights = put(
        "control",
        json!({"id":"nights","says":"Staying","unit":"nights","min":1,"max":7,"value":3}),
        &sources,
    );
    let costs = put(
        "costs",
        json!({"id":"all","items":[
            {"name":"Room","price":"= stay.price * nights"},
            {"name":"Meals","price":"= stay.price * nights * 0"},
            {"name":"Tax"}]}),
        &sources,
    );
    assert!(costs.made.hangs_on("nights") && !stay.made.hangs_on("nights"));
    let mut made = [stay.made, nights.made, costs.made];
    let total = |made: &[Made]| board(made, &[]).kit(&made[2]).total;
    assert_eq!(total(&made).text(), Some("€354"));
    made[0].turn(&Turn::Take(1)).unwrap();
    made[1].turn(&Turn::Set(2_000_000)).unwrap();
    assert_eq!(total(&made).text(), Some("€188"));
}

#[test]
fn what_is_only_words_is_sent_back_and_what_was_announced_makes_room() {
    let call = |name: &str, args: serde_json::Value| {
        tools::call(name, &args, Evidence::new(&[], "anything")).map(|told| told.made)
    };
    let one = json!({"id":"all","items":[{"name":"Room","price":"€100"},{"name":"Train"}]});
    assert!(call("costs", one).unwrap_err().contains("One amount"));
    let words = json!({"id":"both","take":"a","by":[{"name":"Fit"},{"name":"Range"}],"items":[
        {"id":"a","name":"A","facts":{"Fit":"Already does what you want it to do at home"}},
        {"id":"b","name":"B","facts":{"Fit":"Good"}}]});
    let What::Compare(compare) = call("compare", words).unwrap().what else {
        unreachable!()
    };
    // The one word stays, and nobody said anything of the other measure.
    assert_eq!(compare.by.len(), 1);
    assert!(compare.items[0].facts.is_empty() && compare.items[1].facts.len() == 1);
    let works = json!({"id":"w","parts":[{"id":"a","name":"A","what":"x"},{"id":"b","name":"B","what":"y"}],
        "ways":[{"from":"a","to":"b"}]});
    assert!(call("works", works).unwrap_err().contains("follow"));
    let planned = |id: &str, block: &str| Planned {
        id: id.into(),
        block: block.into(),
        ..Planned::default()
    };
    let read = Planned::read(vec![
        planned("Stay", "choose"),
        planned("stay", "choose"),
        planned("nights", "control"),
        planned("drawn", "svg"),
    ]);
    assert_eq!(read.unwrap(), [planned("stay", "choose")]);
}

#[test]
fn a_sum_follows_what_is_chosen_and_a_ticket_has_a_clock() {
    let call = |name: &str, args: serde_json::Value| {
        tools::call(name, &args, Evidence::new(&[], "anything")).map(|told| told.made)
    };
    let stay = json!({"id":"stay","title":"The room","items":[
        {"id":"inn","name":"The Inn","price":"€80"},{"id":"mill","name":"The Mill","price":"€60"}]});
    let stay = call("choose", stay).unwrap();
    let twice = json!({"id":"phone","title":"The phone","items":[
        {"name":"One 5 — black","price":"€80"},{"name":"One 5 (silver)","price":"€81"}]});
    assert!(call("choose", twice).unwrap_err().contains("same thing"));
    let costs = json!({"id":"all","items":[
        {"name":"The Inn, 2 nights","price":"= inn.price * 2"},{"name":"Food","price":"€40"}]});
    let mut costs = call("costs", costs).unwrap();
    costs.follow(std::slice::from_ref(&stay));
    assert!(costs.hangs_on("stay"));
    assert_eq!(costs.items()[0].name, "The room, 2 nights");
    assert!(costs.same_as(&costs.clone()) && !costs.same_as(&stay));
    let leg = |leaves: &str| {
        json!({"id":"way","ways":[{"by":"Train","price":"€20","legs":[
            {"day":"2027-01-08","leaves":leaves,"from":"A","lands":"10:57","to":"B"}]}]})
    };
    assert!(call("journey", leg("Afternoon, first at 6"))
        .unwrap_err()
        .contains("no ticket"));
    assert!(call("journey", leg("8:35")).is_ok());
}

fn asked(name: &str, args: serde_json::Value) -> std::result::Result<Told, String> {
    call(name, &args, Evidence::new(&[], "which one"))
}

#[test]
fn one_or_the_other_is_held_side_by_side() {
    let two = json!({"id":"where","items":[
        {"name":"Lisbon","kind":"place","facts":{"Sea":"30 min by train","Way there":"4 h"}},
        {"name":"Porto","kind":"place","facts":{"Sea":"20 min by tram","Fado":"little"}}],
        "from":"2027-03-12","to":"2027-03-15"});
    let made = asked("choose", two).unwrap().made;
    let What::Compare(compare) = &made.what else {
        panic!("{made:?}")
    };
    assert_eq!(compare.take, "lisbon");
    let weather = |place: &str, high: f32, rain: f32| {
        let want = Want::Weather {
            place: place.into(),
            from: "2027-03-12".into(),
            to: "2027-03-15".into(),
        };
        let day = zephium_core::thing::Day {
            date: "2027-03-12".into(),
            low: 10.,
            high,
            rain: Some(rain),
            ..Default::default()
        };
        let days = vec![day];
        let weather = zephium_core::thing::Weather {
            days,
            usual: true,
            ..Default::default()
        };
        (want, Got::Weather(Box::new(weather)))
    };
    let got = [weather("Lisbon", 18.2, 0.3), weather("Porto", 15.9, 0.5)];
    assert!(got.iter().all(|(want, _)| made.wants().contains(want)));
    let all = [made];
    let board = Board {
        made: &all,
        got: &got,
        language: "en",
        works: false,
    };
    let rows = board.rows(&all[0]);
    let told: Vec<_> = { rows.iter() }
        .map(|row| {
            let cells = row
                .cells
                .iter()
                .map(|c| (c.value.text().unwrap_or(""), c.best));
            (row.name.as_str(), cells.collect::<Vec<_>>())
        })
        .collect();
    // What only one of them answers is not asked between two.
    assert_eq!(
        told,
        [
            (
                "Usually in March",
                vec![("10–18 °C", true), ("10–16 °C", false)]
            ),
            (
                "Rain",
                vec![("3 days in 10", true), ("5 days in 10", false)]
            ),
            (
                "Sea",
                vec![("30 min by train", false), ("20 min by tram", false)]
            ),
        ]
    );
}

#[test]
fn what_they_need_it_for_is_answered() {
    let phones = |facts: serde_json::Value| {
        let one = |name: &str| json!({"name":name,"kind":"ware","price":"599 zł","facts":facts});
        let made = json!({"id":"phone","items":[one("One"),one("Two"),one("Three")]});
        asked("choose", made).unwrap().made
    };
    let needs = ["Photos".to_owned(), "Large keys".to_owned()];
    let made = phones(json!({"Screen":"6.7 inches","Storage":"128 GB"}));
    assert_eq!(made.silent_on(&needs), ["Photos", "Large keys"]);
    let made = phones(json!({"Photos":"weak at night","Storage":"128 GB"}));
    assert_eq!(made.silent_on(&needs), ["Large keys"]);
}

#[test]
fn a_choice_says_how_good_each_is_at_what_they_need() {
    let phone = json!({"id":"phone","items":[
        {"name":"Harbour A16","price":"599 zł","facts":{"Easy to use":"large keys on the first screen"}},
        {"name":"Tide 8200","role":"Senior-focused alternative","why":"Alternative to investigate for simpler use",
         "facts":{"Easy to use":"Senior-focused"}},
        {"name":"Smart 6","price":"499 zł","why":"Costs less and rings louder","facts":{"Photos":"weak at night"}}]});
    let pages = [page("Harbour A16 599 zł. Smart 6 499 zł.")];
    let told = put("choose", phone, &pages);
    let What::Choose(choose) = &told.made.what else {
        panic!()
    };
    let names: Vec<_> = choose.items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["Harbour A16", "Smart 6"], "{:?}", told.notes);
    // One of them is open for the one that is to be taken, though the other
    // answers it.
    let needs = ["Photos".to_owned(), "Easy to use".to_owned()];
    assert_eq!(told.made.silent_on(&needs), Vec::<&str>::new());
    let (item, open) = told.made.open_on(None, &needs).unwrap();
    assert_eq!((item.name.as_str(), open), ("Harbour A16", vec!["Photos"]));
}

#[test]
fn what_stands_there_from_before_is_not_put_up_again() {
    let cities = |facts: [serde_json::Value; 2]| {
        let [lisbon, porto] = facts;
        json!({"id":"rain","items":[{"name":"Lisbon","facts":lisbon},{"name":"Porto","facts":porto}]})
    };
    let before = cities([json!({"Hills":"many"}), json!({"Hills":"steep"})]);
    let before = [asked("choose", before).unwrap().made];
    let mut again = asked(
        "choose",
        cities([json!({"Hills":"many"}), json!({"Hills":"steep"})]),
    )
    .unwrap()
    .made;
    assert!(again.after(&before).is_some());
    // Something new of them stands without their pictures.
    let mut new = asked(
        "choose",
        cities([json!({"Indoors":"12"}), json!({"Indoors":"5"})]),
    )
    .unwrap()
    .made;
    assert_eq!(new.after(&before), None);
    assert!(matches!(&new.what, What::Compare(compare) if compare.known));
    let rain = json!({"id":"rain","items":[{"name":"Oceanário"},{"name":"Museu do Azulejo"},{"name":"Gulbenkian"}]});
    assert_eq!(asked("choose", rain).unwrap().made.after(&before), None);
}

#[test]
fn an_opinion_is_no_part() {
    let idea =
        json!({"id":"idea","item":{"name":"A familiar home screen","why":"Avoid a button phone"}});
    assert!(asked("thing", idea).is_err());
    let one = json!({"id":"one","item":{"name":"Vistula","kind":"place"}});
    assert!(asked("thing", one).is_ok());
}

#[test]
fn the_sky_over_one_of_several_stands_with_all_of_them() {
    let places = |id: &str| {
        let two = json!({"id":id,"items":[{"name":"Lisbon","kind":"place","facts":{"Hills":"many"}},
            {"name":"Porto","kind":"place","facts":{"Hills":"steep"}}]});
        asked("choose", two).unwrap().made
    };
    let sky = json!({"id":"sky","place":"Porto","from":"2027-03-12","to":"2027-03-15"});
    let sky = asked("weather", sky).unwrap().made;
    let days = |made: &Made| {
        let wants = made.wants();
        let skies = wants
            .iter()
            .filter(|w| matches!(w, Want::Weather { from, .. } if from == "2027-03-12"));
        skies.count()
    };
    // The days were said of one alone before the others came.
    let mut made = places("where");
    assert_eq!(
        made.take_days(std::slice::from_ref(&sky)).as_deref(),
        Some("sky")
    );
    assert_eq!(days(&made), 2);
    // Put up anew it keeps them.
    let mut again = places("where");
    assert_eq!(again.take_days(std::slice::from_ref(&made)), None);
    assert_eq!(days(&again), 2);
    assert!(made.holds_place("Lisbon") && !made.holds_place("Faro"));
    assert!(!made.days_at("2027-03-12", "2027-03-15") && made.days_at("2027-04-01", "2027-04-02"));
}
