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
        json!({"id":"all","items":[{"name":"Room","price":"= stay.price * nights"}]}),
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
