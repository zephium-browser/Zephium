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
        shown: vec![],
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
    // The rates of a day come whole, so nobody is told of any money.
    assert!(wants[1].leaves() && !Want::Money { of: "$".into() }.leaves());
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
fn a_sentence_speaks_of_one_of_several() {
    let all = |names: [&str; 3]| {
        let one = |name: &str| json!({"name":name,"price":"599 zł","why":name});
        let made = json!({"id":"one","items":names.map(one)});
        asked("choose", made).unwrap().made
    };
    let towns = all([
        "Stary Żoliborz, Warsaw",
        "Młynów, Warsaw",
        "Stary Mokotów, Warsaw",
    ]);
    let named = |says: &str| towns.named_in(says);
    assert_eq!(named("Start with Młynów: a direct way to Warsaw"), Some(1));
    assert_eq!(named("W Żoliborzu, a nie na Mokotowie"), Some(0));
    assert_eq!(named("Warsaw is the place to live"), None);
    let phones = all(["iPhone 17", "iPhone 17 Pro", "Pixel 10a"]);
    assert_eq!(phones.named_in("Take the iPhone 17 Pro"), Some(1));
    assert_eq!(phones.named_in("Take the iPhone 17 for her"), Some(0));
    assert_eq!(phones.named_in("The 10a rings louder"), Some(2));
}

#[test]
fn what_is_read_aloud_is_what_they_see() {
    let pages = [page("Ibis 153 zł. Central 148 zł. Breakfast 45 zł")];
    let stay = put(
        "choose",
        json!({"id":"stay","title":"Where to stay","per":"a night","items":[
            {"name":"Ibis","page":1,"price":"153 zł","why":"By the station","facts":{"Breakfast":"45 zł"}},
            {"name":"Central","page":1,"price":"148 zł","why":"With a kitchen","facts":{"Breakfast":"none"}},
            {"name":"Wawel","page":1,"why":"In the old town"}]}),
        &pages,
    );
    let all = put(
        "costs",
        json!({"id":"sum","items":[{"name":"Two nights","price":"= stay.price * 2"},{"name":"Breakfast","page":1,"price":"45 zł"}]}),
        &pages,
    );
    let made = [stay.made, all.made];
    let told = board(&made, &[]).aloud();
    let want = "[stay] Where to stay\n- Large, as the one to take: Ibis. By the station. Breakfast: 45 zł. 153 zł a night\n- Small: Central. With a kitchen. 148 zł a night\n- Small: Wawel. In the old town. no price\n\n[sum] costs\n- Two nights. 306 zł\n- Breakfast. 45 zł\n- Together: 351 zł";
    assert_eq!(told, want);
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

#[test]
fn a_reason_holds_against_what_stands_beside_it() {
    let pages = [page(
        "Ibis, 153 zł a night. Central, 148 zł a night. Wawel, 227 zł a night.",
    )];
    let choice = |why: &str, others: [&str; 2]| {
        let told = put(
            "choose",
            json!({"id":"stay","title":"Where to stay","items":[
                {"name":"Ibis","page":1,"price":"153 zł","why":why},
                {"name":"Central","page":1,"price":"148 zł","why":others[0]},
                {"name":"Wawel","page":1,"price":"227 zł","why":others[1]}]}),
            &pages,
        );
        let made = [told.made];
        let loose = board(&made, &[]).loose_reasons(&made[0]);
        loose
            .into_iter()
            .map(|(a, b)| format!("{} {}", a.name, b.name))
            .collect::<Vec<_>>()
    };
    let near = "Two minutes from the station";
    assert_eq!(
        choice(
            "Keeps arrival easy and leaves money for meals",
            ["With a kitchen", "In the old town"]
        ),
        ["Ibis Central"]
    );
    assert_eq!(
        choice(
            near,
            ["Cheaper, with a kitchen", "Cheaper, in the old town"]
        ),
        ["Wawel Ibis"]
    );
    assert!(choice(near, ["A little cheaper", "In the old town"]).is_empty());
}

#[test]
fn what_it_costs_is_open_until_somebody_says_it() {
    let pages = [page(
        "Alpha, tested. Beta for 400 zł, tested. Gamma is light.",
    )];
    let choice = |price: &str| {
        let told = put(
            "choose",
            json!({"id":"phone","items":[
                {"name":"Alpha","kind":"ware","page":1,"price":price,"why":"Choose for an enlarged home screen"},
                {"name":"Beta","page":1,"price":"400 zł","why":"Choose it if you type a lot"},
                {"name":"Gamma","page":1,"why":"Choose the light one instead"}]}),
            &pages,
        );
        [told.made]
    };
    let made = choice("");
    let open = board(&made, &[]).unpriced(&made[0], None);
    assert_eq!(open.map(|item| item.name.as_str()), Some("Alpha"));
    let whys = made[0].items().iter().map(|item| item.why.as_str());
    let want = [
        "An enlarged home screen",
        "Choose it if you type a lot",
        "The light one",
    ];
    assert_eq!(whys.collect::<Vec<_>>(), want);
    let made = choice("400 zł");
    assert!(board(&made, &[]).unpriced(&made[0], None).is_none());
}

#[test]
fn its_own_site_is_asked_before_one_that_tells_of_it() {
    let text = "Oceanário de Lisboa is open daily, 10 to 20. Entry 25 €.";
    let mut pages = [
        page(text),
        page(text),
        page("Lisbon hotels, 10 to 20. 25 €"),
    ];
    let hosts = ["lisbonbyboat.com", "www.oceanario.pt", "lisbon.com"];
    for (page, host) in pages.iter_mut().zip(hosts) {
        page.page = Some((format!("https://{host}/hours"), host.into()));
    }
    let seen = Evidence::new(&pages, "");
    assert_eq!(seen.own("Oceanário de Lisboa"), Some(2));
    assert_eq!(seen.own("Hotel Lisbon"), None);
    assert_eq!(seen.own("Boat Lisbon By Boat"), Some(1));
    let told = put(
        "days",
        json!({"id":"sunday","place":"Lisbon","days":[{"name":"Sunday","stops":[
            {"at":"10:00","name":"Oceanário de Lisboa","page":1,"price":"25 €","open":"10 to 20"}]}]}),
        &pages,
    );
    let What::Days(days) = &told.made.what else {
        panic!("no days");
    };
    let stop = &days.days[0].stops[0];
    let on = |value: &Value| match value {
        Value::Said { page, .. } => *page,
        Value::Sum { .. } => None,
    };
    assert_eq!([on(&stop.open), on(&stop.price)], [Some(2), Some(2)]);
}

/// What is paid in another money is told in theirs, and what is in two kinds
/// of money is added up in theirs.
#[test]
fn another_money_is_told_in_theirs() {
    let costs = json!({"block":"costs","id":"sum","title":"In all","items":[
        {"name":"Plan","price":{"text":"$7.99/month"}},{"name":"Key","price":{"text":"100 zł"}}]});
    let costs: Made = serde_json::from_value(costs).unwrap();
    let wants: Vec<_> = costs.wants();
    let dollars = Want::Money { of: "$".into() };
    assert!(wants.contains(&dollars));
    let got = [(
        dollars,
        Got::Worth {
            one: 4.,
            unit: "zł".into(),
        },
    )];
    let all = [costs];
    let board = Board {
        made: &all,
        got: &got,
        language: "en",
        works: false,
    };
    let told = |text: &str| board.in_theirs(text);
    assert_eq!(told("$7.99/month").unwrap(), "about 32 zł/month");
    assert_eq!(told("from $699 USD").unwrap(), "from about 2,800 zł");
    assert_eq!(
        told("$10 to $20 a seat").unwrap(),
        "about 40 zł to 80 zł a seat"
    );
    assert_eq!(told("100 zł"), None);
    assert_eq!(told("$10, or 20 €"), None);
    assert_eq!(told("10 GB"), None);
    let kit = board.kit(&all[0]);
    assert_eq!(kit.total.text(), Some("132 zł"));
    assert!((kit.shares[1] - 0.757).abs() < 0.01);
}

#[test]
fn a_place_is_called_as_on_a_map_and_stands_there_once() {
    let called = |names: [&str; 3]| {
        let items = names.map(|name| json!({"name":name,"kind":"place","why":"By the sea"}));
        let told = put("choose", json!({"id":"where","items":items}), &[]);
        let names = told.made.items().iter().map(|item| item.name.clone());
        names.collect::<Vec<_>>()
    };
    let two = "Gràcia, Barcelona — Fontana by the market";
    let names = called([
        "Poblenou, Barcelona — near the beach",
        "Gràcia, Barcelona — Lesseps near the park",
        two,
    ]);
    let want = [
        "Poblenou, Barcelona",
        "Lesseps, Barcelona",
        "Fontana by the market, Barcelona",
    ];
    assert_eq!(names, want);
    let twice = called([
        "Sants, Barcelona",
        "Sants (Barcelona)",
        "Poblenou, Barcelona",
    ]);
    assert_eq!(twice, ["Sants, Barcelona", "Poblenou, Barcelona"]);
}

#[test]
fn a_curve_is_worked_out_step_by_step_and_tells_where_two_meet() {
    let rides = json!({"id":"rides","says":"Rides","min":1,"max":9,"value":2});
    let rides = put("control", rides, &[]).made;
    let cost = json!({"id":"cost","step":"Month","upto":12,"lines":[
        {"name":"Own","start":"100 €","each":"= was + 5"},
        {"name":"Hired","start":"0 €","each":"= was + 10 * rides"}]});
    let mut made = [rides, put("curve", cost, &[]).made];
    let course = board(&made, &[]).course(&made[1]).unwrap();
    let ends = |course: &Courses| -> Vec<f64> {
        let last = course.lines.iter().map(|line| line.last().unwrap().0);
        last.collect()
    };
    assert_eq!(ends(&course), [160., 240.]);
    // 100 + 5 n is less than 20 n from the seventh on.
    let meets = course.meets.map(|at| course.names[at].as_str());
    assert_eq!(meets, Some("Month 7"));
    let told = board(&made, &[]).sum_of(&made[1]).unwrap();
    assert!(
        told.starts_with("Own: €100 to €160; Hired: €0 to €240; from Month 7"),
        "{told}"
    );
    made[0].turn(&Turn::Set(1_000_000)).unwrap();
    assert_eq!(board(&made, &[]).course(&made[1]).unwrap().meets, None);
    // What nothing answers is told to whoever put it up, and not drawn.
    let open = board(&made[1..], &[]).unanswered(&made[1]);
    assert!(open.iter().any(|why| why.contains("rides")), "{open:?}");
    assert_eq!(board(&made[1..], &[]).course(&made[1]), None);
    // What a page gives is taken as it stands.
    let years = json!({"id":"years","step":"Year","names":["2020","2021"],"lines":[
        {"name":"Visitors","points":["1200","900"]}]});
    let years = [put("curve", years, &[]).made];
    let course = board(&years, &[]).course(&years[0]).unwrap();
    assert_eq!((ends(&course), &*course.names[1]), (vec![900.], "2021"));
}

#[test]
fn what_stands_under_each_other_is_ordered_by_how_much_it_is() {
    for all in [
        ["45 min", "1 h 10 min", "2 h 5 min", "2 h 30 min"],
        ["89 zł", "149 zł", "1 200 zł", "on request"],
        ["3:07", "3:28", "10:05", "both"],
        ["Line 2", "Line 10", "line 11", "Square"],
    ] {
        let mut mixed = [all[2], all[0], all[3], all[1]];
        mixed.sort_by(|a, b| in_order(a, b));
        assert_eq!(mixed, all);
    }
}

#[test]
fn a_page_that_ranks_shows_no_thing() {
    for title in [
        "Ranking pralek ładowanych od góry: Electrolux EW7T4272P wygrywa",
        "TOP 10 pralek 2026",
        "Best top-loading washing machines",
        "Electrolux EW7T vs AEG LTR7",
        "Najlepsze pralki do 2000 zł",
    ] {
        assert!(ranks(title), "{title}");
    }
    for title in [
        "Electrolux EW7T4272P - najlepsza cena, opinie",
        "AEG LTR7E373AP, top-loader washing machine | Best Buy",
        "Test: Beko TB622EBCWPL",
    ] {
        assert!(!ranks(title), "{title}");
    }
}

#[test]
fn what_is_due_counts_from_a_day_they_can_set() {
    let put = |args| {
        call(
            "due",
            &args,
            Evidence::new(&[], "my landlord keeps my deposit"),
        )
    };
    let then = json!([
        {"months":1,"days":15,"name":"Hand it to the court"},
        {"months":1,"name":"Your money is due","page":1}]);
    let mut made = put(json!({"id":"days","says":"You moved out","then":then}))
        .unwrap()
        .made;
    made.turn(&Turn::Set(Due::number(jiff::civil::date(2027, 1, 31))))
        .unwrap();
    let What::Due(due) = &made.what else { panic!() };
    let days: Vec<_> = due
        .then
        .iter()
        .map(|falls| due.day(falls).unwrap().to_string())
        .collect();
    // A month after the last of January is the last of February.
    assert_eq!(days, ["2027-02-28", "2027-03-15"]);
    // The day they said is theirs, and stays.
    let said = json!({"id":"days","says":"You moved out","on":"2026-12-01","then":then});
    let mut said = put(said).unwrap().made;
    assert!(said.turn(&Turn::Set(20_000)).is_none());
    // How long something may take is a rule, and has its page.
    let then = json!([{"months":1,"name":"Your money is due"}]);
    assert!(put(json!({"id":"days","says":"You moved out","then":then})).is_err());
}

#[test]
fn a_letter_nobody_asked_for_is_one_to_send() {
    let words = "my landlord keeps my deposit";
    let put = |args| call("letter", &args, Evidence::new(&[], words)).map(|_| ());
    put(json!({"id":"letter","to":"[name]","body":"Please send back my deposit by [day]."}))
        .unwrap();
    assert!(put(json!({"id":"letter","body":"What one should know about deposits."})).is_err());
    assert!(put(json!({"id":"letter","to":"You","body":"Deposits are ".repeat(100)})).is_err());
}
