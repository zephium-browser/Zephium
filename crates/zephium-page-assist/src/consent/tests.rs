use super::*;
use crate::fixtures::observed_at;
use serde_json::json;

fn read(nodes: Vec<serde_json::Value>, origin: &str) -> SemanticObservation {
    let nodes: Vec<_> = nodes.iter().map(ToString::to_string).collect();
    observed_at(&nodes.join(","), origin).0
}

fn page(nodes: Vec<serde_json::Value>) -> SemanticObservation {
    read(nodes, "https://shop.example.com/cart")
}
fn node(observation: &SemanticObservation, key: usize) -> &SemanticNode {
    &observation.frames()[0].nodes()[key - 1]
}
fn at(x: u32) -> serde_json::Value {
    json!({"x": x, "y": 700, "w": 120, "h": 32})
}

fn choices(labels: &[&str], notice: &str) -> SemanticObservation {
    consent_page(labels, "Consent required", notice)
}

fn consent_page(labels: &[&str], heading: &str, notice: &str) -> SemanticObservation {
    let mut nodes = vec![
        json!({"k":1,"r":"document"}),
        json!({"k":2,"p":0,"r":"heading","l":1,"n":heading}),
        json!({"k":3,"p":0,"r":"dialog","n":"Cookies"}),
        json!({"k":4,"p":2,"r":"paragraph","t":notice}),
    ];
    nodes.extend(labels.iter().enumerate().map(|(i, name)| {
        json!({
            "k":5+i,"r":"button","p":2,"n":name,"o":1,"ak":1,"b":at(10+i as u32*100)
        })
    }));
    nodes.push(json!({"k":nodes.len()+1,"r":"button","p":0,"n":"Language","o":1,"ak":1,"b":at(8)}));
    read(nodes, "https://consent.google.com/")
}

#[test]
fn inflected_refusals_win_over_acceptance_in_european_languages() {
    for (refusal, acceptance) in [
        ("Odrzuć wszystko", "Zaakceptuj wszystko"),
        ("Alles ablehnen", "Allen zustimmen"),
        ("Decline optional tracking", "Allow all tracking"),
        ("Refuser les témoins", "Accepter les témoins"),
        ("Rechazar todas", "Aceptar todas"),
        ("Rifiuta tutti", "Accetta tutti"),
        ("Alles weigeren", "Akkoord"),
        ("Recusar todos", "Aceitar todos"),
        ("Odmítnout vše", "Souhlasím"),
        ("Avvisa alla", "Godkänn alla"),
        ("Accept essential tracking only", "Accept all"),
        (
            "Reject optional cookies and accept essential cookies",
            "Accept all and decline necessary cookies",
        ),
    ] {
        let (heading, notice) = match refusal {
            "Odrzuć wszystko" => (
                "Zanim przejdziesz do Google",
                "Używamy plików cookie i danych.",
            ),
            "Alles ablehnen" => (
                "Bevor Sie zu Google weitergehen",
                "Wir verwenden Cookies und Daten.",
            ),
            _ => ("Before you continue to Google", "We use cookies and data."),
        };
        let look = consent_page(&[acceptance, refusal], heading, notice);
        assert_eq!(
            super::refusal(&look),
            Some(node(&look, 6).reference()),
            "{refusal}"
        );
        assert_eq!(
            banner_choice(node(&look, 5), &look.frames()[0]),
            Some(Choice::Accept),
            "{acceptance}"
        );
    }
}

#[test]
fn nothing_is_clicked_unless_it_refuses() {
    // A refusal in words the rule does not know, an unrelated refusal, an
    // accept with settings: all are left alone.
    for labels in [
        &["Aceitar tudo", "Nein danke", "Settings"][..],
        &["Reject invitation", "Settings"],
        &["Accept", "Settings"],
        &["Accept all"],
    ] {
        assert_eq!(
            super::refusal(&choices(labels, "Cookies")),
            None,
            "{labels:?}"
        );
    }
    let unrelated = choices(&["Reject invitation", "Settings"], "Cookies");
    assert_eq!(
        banner_choice(node(&unrelated, 5), &unrelated.frames()[0]),
        None
    );
    let settings = choices(&["Accept", "Reject all"], "Cookies");
    assert_eq!(
        super::refusal(&settings),
        Some(node(&settings, 6).reference())
    );
    let notice = choices(&["Continue"], "We are placing cookies on your device.");
    assert_eq!(super::refusal(&notice), None);
    for notice in [
        "By continuing you agree to cookies.",
        "En continuant vous acceptez les cookies.",
        "Kontynuując wyrażasz zgodę.",
        "Cookie preferences",
        "We use cookies. Your next click opts you in.",
    ] {
        assert_eq!(
            super::refusal(&choices(&["Continue"], notice)),
            None,
            "{notice}"
        );
    }
}

#[test]
fn banners_in_more_languages_are_refused_and_never_accepted() {
    for (notice, refusal, acceptance) in [
        ("Vi bruger cookies.", "Afvis alle", "Accepter alle"),
        (
            "Vi bruger cookies.",
            "Kun nødvendige cookies",
            "Tillad alle",
        ),
        ("Vi bruker informasjonskapsler.", "Avvis alle", "Godta alle"),
        (
            "Käytämme evästeitä. Evästeet auttavat.",
            "Hylkää kaikki",
            "Hyväksy kaikki",
        ),
        (
            "Cookie-kat használunk. Cookie beállítások.",
            "Elutasítom",
            "Elfogadom",
        ),
        ("Folosim module cookie.", "Respinge tot", "Accept toate"),
        ("Çerez kullanıyoruz.", "Tümünü reddet", "Tümünü kabul et"),
        ("Χρησιμοποιούμε cookies.", "Απόρριψη όλων", "Αποδοχή όλων"),
        (
            "Мы используем файлы cookie.",
            "Отклонить все",
            "Принять все",
        ),
        (
            "Ми використовуємо файли cookie.",
            "Відхилити всі",
            "Прийняти всі",
        ),
        (
            "当サイトはクッキーを使用します。",
            "すべて拒否",
            "すべて同意する",
        ),
        ("本网站使用 cookie 改善体验。", "全部拒绝", "全部接受"),
        ("쿠키를 사용합니다.", "모두 거부", "모두 동의"),
    ] {
        let look = choices(&[acceptance, refusal], notice);
        assert_eq!(
            super::refusal(&look),
            Some(node(&look, 6).reference()),
            "{refusal}"
        );
        // With nothing but the acceptance, the banner stays.
        let only = choices(&[acceptance], notice);
        assert_eq!(super::refusal(&only), None, "{acceptance}");
        assert!(walled(&only));
    }
}

#[test]
fn a_results_banner_needs_a_visible_refusal() {
    for y in [20, 2000] {
        let look = page(vec![
            json!({"k":1,"r":"document"}),
            json!({"k":2,"r":"heading","p":0,"l":1,"n":"Flight results"}),
            json!({"k":3,"r":"dialog","p":0,"n":"Cookies"}),
            json!({"k":4,"r":"button","p":2,"n":"Odrzuć wszystko","o":1,"ak":1,"b":{"x":4,"y":y,"w":120,"h":32}}),
            json!({"k":5,"r":"paragraph","p":0,"t":"Dublin to Lisbon"}),
        ]);
        assert_eq!(super::refusal(&look).is_some(), y == 20);
    }
}

fn airbnb() -> SemanticObservation {
    let mut nodes = vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"heading","n":"Homes in Lisbon","l":1}),
        json!({"k":3,"p":0,"r":"group"}),
        json!({"k":4,"p":2,"r":"paragraph","t":"We use cookies and other technologies to personalize content."}),
        json!({"k":5,"p":2,"r":"group"}),
        json!({"k":6,"p":4,"r":"button","n":"Accept all","o":1,"ak":1,"b":at(10)}),
        json!({"k":7,"p":4,"r":"button","n":"Only necessary","o":1,"ak":1,"b":at(140)}),
        json!({"k":8,"p":4,"r":"button","n":"Manage preferences","o":1,"ak":1,"b":at(270)}),
        json!({"k":9,"p":0,"r":"button","n":"Accept invitation","o":1,"ak":1,"b":at(400)}),
    ];
    // Make the results page larger than its consent banner.
    nodes.extend((10..100).map(|k| json!({"k":k,"p":0,"r":"paragraph","t":"Entire home"})));
    page(nodes)
}

#[test]
fn a_cookie_banner_is_refused_by_rust_never_accepted() {
    let banner = airbnb();
    let snapshot = &banner.frames()[0];
    assert_eq!(super::refusal(&banner), Some(node(&banner, 7).reference()));
    assert_eq!(
        banner_choice(node(&banner, 6), snapshot),
        Some(Choice::Accept)
    );
    assert_eq!(
        banner_choice(node(&banner, 8), snapshot),
        Some(Choice::Settings)
    );
    // An accept outside any banner is no banner choice.
    assert_eq!(banner_choice(node(&banner, 9), snapshot), None);

    // A banner with only an accept is left alone.
    let accept_only = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"dialog","n":"Cookies"}),
        json!({"k":3,"p":1,"r":"paragraph","t":"This site uses cookies."}),
        json!({"k":4,"p":1,"r":"button","n":"Accept all cookies","o":1,"ak":1,"b":at(10)}),
    ]);
    assert_eq!(super::refusal(&accept_only), None);
    // A notice is left as it is: closing it refuses nothing.
    let notice = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"group"}),
        json!({"k":3,"p":1,"r":"paragraph","t":"We are placing cookies on your device."}),
        json!({"k":4,"p":1,"r":"button","n":"Continue","o":1,"ak":1,"b":at(10)}),
    ]);
    assert_eq!(super::refusal(&notice), None);
}

#[test]
fn continuing_is_not_an_acknowledgement_when_the_notice_makes_it_agreement() {
    let look = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"dialog","n":"Cookies"}),
        json!({"k":3,"p":1,"r":"paragraph","t":"By continuing you agree to optional cookies."}),
        json!({"k":4,"p":1,"r":"button","n":"Continue","o":1,"ak":1,"fc":true,"b":at(10)}),
    ]);
    assert_eq!(
        banner_choice(node(&look, 4), &look.frames()[0]),
        Some(Choice::Accept)
    );
    assert_eq!(super::refusal(&look), None);
}

#[test]
fn a_consent_heading_beside_results_is_a_banner() {
    let look = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"heading","l":1,"n":"Available flights"}),
        json!({"k":3,"p":0,"r":"dialog"}),
        json!({"k":4,"p":2,"r":"heading","l":2,"n":"Consent required"}),
        json!({"k":5,"p":2,"r":"button","n":"Reject all","o":1,"ak":1,"b":at(10)}),
    ]);
    assert!(!walled(&look));
    assert_eq!(super::refusal(&look), Some(node(&look, 5).reference()));
}

#[test]
fn a_long_privacy_dialog_is_a_banner() {
    let mut nodes = vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"dialog"}),
        json!({"k":3,"p":1,"r":"heading","n":"We value your privacy","l":2}),
        json!({"k":4,"p":1,"r":"button","n":"Accept all","o":1,"ak":1,"b":at(10)}),
        json!({"k":5,"p":1,"r":"button","n":"Reject all","o":1,"ak":1,"b":at(140)}),
    ];
    nodes.extend((6..95).map(|k| json!({"k":k,"p":1,"r":"paragraph","t":"Purpose"})));
    nodes.extend((95..100).map(|k| json!({"k":k,"p":0,"r":"paragraph","t":"Flight"})));
    let kayak = page(nodes);
    assert_eq!(super::refusal(&kayak), Some(node(&kayak, 5).reference()));
}

#[test]
fn a_flattened_banner_is_read_from_its_neighbours() {
    let mut nodes = vec![json!({"k":1,"r":"document","o":16})];
    nodes.extend((2..40).map(|k| json!({"k":k,"p":0,"r":"paragraph","t":"Flight"})));
    nodes.push(json!({"k":40,"p":0,"r":"textbox","n":"From","o":2}));
    nodes.extend((41..70).map(|k| json!({"k":k,"p":0,"r":"paragraph","t":"Flight"})));
    nodes.push(
        json!({"k":70,"p":0,"r":"paragraph","t":"KAYAK and its partners wish to use cookies."}),
    );
    nodes.push(json!({"k":71,"p":0,"r":"button","n":"Accept all","o":1,"ak":1,"b":at(10)}));
    nodes.push(json!({"k":72,"p":0,"r":"button","n":"Reject all","o":1,"ak":1,"b":at(140)}));
    nodes.push(json!({"k":73,"p":0,"r":"textbox","n":"","o":2}));
    let kayak = page(nodes);
    assert_eq!(super::refusal(&kayak), Some(node(&kayak, 72).reference()));
    // A control far from any cookie text is no banner's.
    assert_eq!(banner_choice(node(&kayak, 40), &kayak.frames()[0]), None);
}

#[test]
fn a_consent_page_is_a_banner_and_a_form_with_fields_is_not() {
    let google = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"heading","n":"Before you continue to Google","l":1}),
        json!({"k":3,"p":0,"r":"paragraph","t":"We use cookies and data to deliver and maintain Google services."}),
        json!({"k":4,"p":0,"r":"button","n":"Reject all","o":1,"ak":1,"b":at(10)}),
        json!({"k":5,"p":0,"r":"button","n":"Accept all","o":1,"ak":1,"b":at(140)}),
        json!({"k":6,"p":0,"r":"button","n":"More options","o":1,"ak":1,"b":at(270)}),
    ]);
    assert_eq!(super::refusal(&google), Some(node(&google, 4).reference()));
    let google = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"heading","n":"We use cookies","l":1}),
        json!({"k":3,"p":0,"r":"button","n":"Reject all","o":1,"ak":1,"b":at(10)}),
        json!({"k":4,"p":0,"r":"button","n":"Accept all","o":1,"ak":1,"b":at(140)}),
    ]);
    assert_eq!(super::refusal(&google), Some(node(&google, 3).reference()));
    let newsletter = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"group"}),
        json!({"k":3,"p":1,"r":"paragraph","t":"Get cookies recipes weekly."}),
        json!({"k":4,"p":1,"r":"textbox","n":"Email","o":2}),
        json!({"k":5,"p":1,"r":"button","n":"Continue","o":1,"ak":1,"b":at(10)}),
    ]);
    assert_eq!(super::refusal(&newsletter), None);
}

#[test]
fn a_wall_without_a_refusal_is_told_and_its_settings_only_refuse() {
    let wall = |labels: &[&str]| {
        let mut nodes = vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"dialog","n":"We ask for your consent","b":{"x":250,"y":60,"w":520,"h":560}}),
            json!({"k":3,"p":1,"r":"paragraph","t":"Information from your device (cookies, identifiers) is stored."}),
        ];
        nodes.extend(labels.iter().enumerate().map(
            |(i, name)| json!({"k":4+i,"p":1,"r":"button","n":name,"o":1,"ak":1,"b":at(260 + i as u32 * 130)}),
        ));
        page(nodes)
    };
    let first = wall(&["Consent", "Manage options"]);
    assert_eq!(super::refusal(&first), None);
    assert!(covered(&first));
    let inside = wall(&["Accept all", "Confirm choices", "Close"]);
    assert_eq!(super::refusal(&inside), None);
    let inside = wall(&["Accept all", "Reject all"]);
    assert_eq!(super::refusal(&inside), Some(node(&inside, 5).reference()));
    for (without, accept) in [
        ("Ohne Akzeptieren fortfahren", "Akzeptieren"),
        ("Continuer sans accepter", "Tout accepter"),
        ("Continua senza accettare", "Accetta tutti"),
    ] {
        let look = wall(&[accept, without]);
        assert_eq!(
            super::refusal(&look),
            Some(node(&look, 5).reference()),
            "{without}"
        );
    }
    let both = wall(&["Accept and continue without ads"]);
    assert_eq!(super::refusal(&both), None);
    // A frame is told by its name; a small notice covers nothing.
    let framed = |name: &str, h: u32| {
        page(vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"paragraph","t":"Flights"}),
            json!({"k":3,"p":0,"r":"frame_boundary","n":name,"b":{"x":0,"y":0,"w":1000,"h":h}}),
        ])
    };
    assert!(covered(&framed("SP Consent Message", 700)));
    assert!(!covered(&framed("Advertisement", 700)));
    assert!(!covered(&framed("SP Consent Message", 60)));
}
