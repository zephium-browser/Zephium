use serde_json::{json, Value};
use url::Url;
use zephium_map::{
    destinations::Kind,
    glance::{glance_at, DateFact, Fact, Glance, TextSource},
    Doc, DocLimits,
};
const NOW: u64 = 1_735_689_600; // 2025-01-01 UTC
fn doc(html: &str) -> Doc {
    Doc::from_html(
        &Url::parse("https://example.com/read").unwrap(),
        html.as_bytes(),
        None,
        DocLimits::GLANCE,
    )
    .unwrap()
}
fn data(value: Value) -> Glance {
    glance_at(
        &doc(&format!(
            "<script type='application/ld+json'>{value}</script>"
        )),
        NOW,
    )
}
#[test]
fn head_precedence_and_visible_lead_are_bounded() {
    let html="<html lang='pl'><head><title>Atlas</title><meta property='og:description' content='Fallback'><meta name='description' content='Preferred'><meta property='og:type' content='article'><meta property='article:published_time' content='2024-12-31T18:32:01+01:00'><meta property='og:image:width' content='640'><meta property='og:image:height' content='360'><meta property='og:video' content='/play'></head><main><time datetime='2023-01-01'></time></main></html>";
    let page = doc(html);
    assert_eq!(page.head().language.as_deref(), Some("pl"));
    assert_eq!(page.head().image_size, Some((640, 360)));
    assert!(page.head().video);
    let g = glance_at(&page, NOW);
    assert_eq!(g.text_source, TextSource::Description);
    assert_eq!(g.text.as_deref(), Some("Preferred"));
    assert_eq!(g.published.unwrap().as_str(), "2024-12-31");
    let text = "本棚のそばで青い鳥が歌う。".repeat(70);
    let g=glance_at(&doc(&format!("<p>{}</p><main><time itemprop='datePublished' datetime='2024-02-29'></time><p>We use cookies {text}</p><p hidden>{text}</p><p aria-label='Sponsored'>{text}</p><p>{text}</p></main>","Outside ".repeat(30))),NOW);
    assert_eq!(g.text_source, TextSource::Lead);
    assert!(text.starts_with(g.text.as_deref().unwrap()));
    assert!(g.text.unwrap().len() <= 300 && g.readable);
    assert_eq!(g.published.unwrap().as_str(), "2024-02-29");
}
#[test]
fn typed_facts_and_image_fallback() {
    let product = data(
        json!({"@graph":[{"@type":"Product","offers":[{"price":"9.9900","priceCurrency":"EUR","availability":"https://schema.org/InStock"}],"aggregateRating":{"ratingValue":"8.2","bestRating":"10","reviewCount":"32"},"image":{"url":"/product.jpg"}}]}),
    );
    assert_eq!(product.kind, Some(Kind::Product));
    assert!(product.facts.iter().any(|f|matches!(f,Fact::Price{amount,currency} if amount.as_str()=="9.9900" && currency.as_str()=="EUR")));
    assert!(product.facts.contains(&Fact::Rating {
        tenths: 41,
        count: Some(32)
    }));
    assert!(product.facts.contains(&Fact::InStock(true)));
    assert_eq!(product.picture.unwrap().path(), "/product.jpg");
    let price = data(
        json!({"@type":"Product","offers":{"lowPrice":"12.20","highPrice":17,"priceCurrency":"USD"}}),
    );
    assert!(matches!(&price.facts[..], [Fact::PriceRange { .. }]));
    for name in ["Article", "BlogPosting", "NewsArticle", "Book"] {
        let g = data(
            json!({"@type":name,"author":{"name":"Grace"},"datePublished":"2024-12-31","dateModified":"2025-01-01"}),
        );
        assert_eq!(g.author.as_deref(), Some("Grace"));
        assert_eq!(g.published.unwrap().as_str(), "2025-01-01");
        assert!(!g.facts.iter().any(|f| matches!(f, Fact::Date { .. })));
        assert_eq!(g.kind, (name != "Book").then_some(Kind::Article));
    }
    let video = data(
        json!({"@type":"VideoObject","duration":"PT2M15S","thumbnailUrl":"/thumb.jpg","uploadDate":"2024-01-02"}),
    );
    assert_eq!(video.kind, Some(Kind::Video));
    assert!(video.facts.contains(&Fact::Duration { seconds: 135 }));
    assert_eq!(video.picture.unwrap().path(), "/thumb.jpg");
    let recipe =
        data(json!({"@type":"Recipe","totalTime":"PT48H","aggregateRating":{"ratingValue":4.6}}));
    assert_eq!(recipe.kind, Some(Kind::Recipe));
    assert!(recipe.facts.contains(&Fact::Rating {
        tenths: 46,
        count: None
    }));
    assert!(recipe.facts.contains(&Fact::Duration { seconds: 172800 }));
    let event = data(json!({"@type":"Event","startDate":"2027-01-01","location":{"name":"York"}}));
    assert!(event.facts.contains(&Fact::Location("York".into())));
    assert!(event.facts.iter().any(|f| matches!(
        f,
        Fact::Date {
            which: DateFact::Starts,
            ..
        }
    )));
    for name in ["LocalBusiness", "Place"] {
        let g = data(json!({"@type":name,"address":{"addressLocality":"Paris"}}));
        assert_eq!(g.kind, Some(Kind::Place));
        assert!(g.facts.contains(&Fact::Location("Paris".into())));
    }
    let software = data(
        json!({"@type":"SoftwareApplication","softwareVersion":"2.1","offers":{"price":4,"priceCurrency":"GBP"}}),
    );
    assert_eq!(software.kind, Some(Kind::Software));
    assert!(software.facts.contains(&Fact::Version("2.1".into())));
}
#[test]
fn invalid_and_hostile_metadata_cannot_supply_facts() {
    for (price, code) in [
        ("1.00001", "USD"),
        ("999999999999999999999", "USD"),
        ("10", "ZZZ"),
        ("-1", "USD"),
        ("NaN", "EUR"),
        ("0", "EUR"),
    ] {
        let g = data(
            json!({"@type":"Product","offers":{"price":price,"priceCurrency":code},"aggregateRating":{"ratingValue":"NaN"}}),
        );
        assert!(g.facts.is_empty() && g.kind.is_none());
    }
    for bad in [
        "1989-12-31",
        "2024-02-30",
        "2025-01-02",
        "2024-12-01Txx:11",
        "2024-01-01T20:20:20Zgarbage",
        "1899-01-01",
    ] {
        let g = data(
            json!({"@type":"Article","author":{"name":"https://example.com/private"},"datePublished":bad}),
        );
        assert!(g.published.is_none() && g.author.is_none() && g.facts.is_empty());
    }
    let g = data(
        json!([[{"@type":"Recipe","totalTime":"PT49H","aggregateRating":{"ratingValue":3,"bestRating":0},"image":"data:text/html,no"}]]),
    );
    assert!(g.facts.is_empty() && g.picture.is_none());
    assert!(data(json!({"@type":"Event","startDate":"2027-01-02"}))
        .facts
        .is_empty());
    let raw = format!(
        "<script type='application/ld+json'>{{\"@type\":\"Book\",\"author\":\"{}\"}}</script>",
        "x".repeat(10 * 1024 * 1024)
    );
    let url = Url::parse("https://example.com").unwrap();
    assert!(Doc::from_html(&url, raw.as_bytes(), None, DocLimits::GLANCE).is_err());
    let prefix = Doc::from_html(
        &url,
        &raw.as_bytes()[..DocLimits::GLANCE.input_bytes as usize],
        None,
        DocLimits::GLANCE,
    )
    .unwrap();
    assert!(glance_at(&prefix, NOW).facts.is_empty());
}

#[test]
fn picture_uses_social_then_structured_data_and_never_the_legacy_link() {
    let json =
        r#"<script type="application/ld+json">{"@type":"Article","image":"/article.jpg"}</script>"#;
    for (head, image) in [
        ("<link rel='image_src' href='/old.jpg'>", "/article.jpg"),
        ("<meta name='twitter:image' content='/tweet.jpg'>", "/tweet.jpg"),
        ("<meta property='og:image' content='/og.jpg'><meta name='twitter:image' content='/tweet.jpg'>", "/og.jpg"),
    ] {
        assert_eq!(glance_at(&doc(&format!("{head}{json}")),NOW).picture.unwrap().path(),image);
    }
}

#[test]
fn standing_desk_glance_uses_the_first_clean_paragraph_and_content_picture() {
    let g = glance_at(&doc(include_str!("fixtures/standing-desk.html")), NOW);
    assert_eq!(g.text_source, TextSource::Lead);
    assert_eq!(
        g.text.as_deref(),
        Some("A standing desk (sit–stand) adjusts in height as needed, so the same surface can serve both sitting and standing work.")
    );
    assert_eq!(g.picture.unwrap().path(), "/desk.jpg");
    assert!(g.published.is_none());
}

#[test]
fn dates_require_publication_or_modification_metadata() {
    for body in [
        "<main><time datetime='2024-12-12'>Offer ends</time></main>",
        "<meta name='date' content='2024-12-12'>",
        "<main><time itemprop='dateModified' datetime='yesterday'></time></main>",
        "<meta property='article:modified_time' content='2025-02-30'>",
        "<script type='application/ld+json'>{\"@type\":\"VideoObject\",\"uploadDate\":\"2024-12-12\"}</script>",
    ] {
        assert!(glance_at(&doc(body), NOW).published.is_none());
    }
    for body in [
        "<meta property='article:modified_time' content='2024-12-12'>",
        "<main><time itemprop='dateModified' datetime='2024-12-12'></time></main>",
        "<script type='application/ld+json'>{\"@type\":\"WebPage\",\"dateModified\":\"2024-12-12\"}</script>",
    ] {
        let g = glance_at(&doc(body), NOW);
        assert_eq!(g.published.unwrap().as_str(), "2024-12-12");
        assert!(g.facts.is_empty());
    }
}

#[test]
fn pictures_select_only_admitted_sources_in_priority_order() {
    let sized =
        "<main><img src='/small' width='10'><img width='800' height='450' src='/desk'></main>";
    for (meta, path) in [
        ("<meta property='og:image:secure_url' content='/secure'><meta name='twitter:image' content='/twitter'>", "/secure"),
        ("<meta property='og:image' content='https://127.0.0.1/test'><meta name='twitter:image' content='/twitter'>", "/twitter"),
        ("<script type='application/ld+json'>{\"@type\":\"WebPage\",\"image\":[null,{\"url\":\"http://example.com/bad\",\"contentUrl\":\"/ld\"}]}</script>", "/ld"),
        ("<script type='application/ld+json'>{bad}</script>", "/desk"),
    ] {
        let g = glance_at(&doc(&format!("{meta}{sized}")), NOW);
        assert_eq!(g.picture.unwrap().path(), path);
    }
    let head = "<link rel='icon' href='/favicon'><link rel='apple-touch-icon' sizes='76x76' href='/small'><link rel='apple-touch-icon' sizes='180x180' href='/touch'><link rel='apple-touch-icon' sizes='999x99' href='/bad'>";
    let g = glance_at(&doc(&format!("{head}<main><img srcset='data:image/png;base64,aaaa 640w, /bad -8w, https://127.0.0.1/img 900w, /zero 0w, /huge 99999999999999w'><img width='512' height='1' src='/tracker'></main>")), NOW);
    assert!(g.picture.is_none());
    assert_eq!(g.icon.unwrap().path(), "/touch");
    let g = glance_at(
        &doc("<main><img width='320' height='180' srcset='/low 1x, /high 2x, /bad NaNx'></main>"),
        NOW,
    );
    assert_eq!(g.picture.unwrap().path(), "/high");
}

#[test]
fn source_set_work_is_bounded_and_clipped_descriptors_never_supply_a_target() {
    let thirty_two = "/tiny.jpg 8w, ".repeat(32);
    let oversized = format!("/hero.jpg 640w, {}", "x".repeat(8192));
    for set in [format!("{thirty_two}/past-limit.jpg 640w"), oversized] {
        let g = glance_at(
            &doc(&format!(
                "<main><img width='400' height='220' src='/fallback.jpg' srcset='{set}'></main>"
            )),
            NOW,
        );
        assert_eq!(g.picture.unwrap().path(), "/fallback.jpg");
    }
    let head = "<meta property='og:image:secure_url' content='/alt'><meta property='og:image' content='/main'><meta name='description' content='Desk ( guide ) .'>";
    let g = glance_at(&doc(head), NOW);
    assert_eq!(g.text.as_deref(), Some("Desk (guide)."));
    assert_eq!(g.picture.unwrap().path(), "/main");
}

#[test]
fn review_cards_skip_disclosures_byline_and_promotional_copy() {
    let boilerplate = [
        "Gear Lab is reader-supported. When you purchase through links on our site, we may earn an affiliate commission.",
        "We independently evaluate all of our recommendations. If you click on links we provide, we may receive compensation.",
        "To receive the latest gear reviews and exclusive subscriber offers, sign up for our newsletter today.",
        "This website uses cookies to remember your preferences and help us improve your experience.",
        "Last updated November 18, 2024 by the consumer electronics writers and editors on our testing team.",
        "By Jane Evans, senior editor for home electronics and a member of our independent testing team.",
    ];
    let lead = "By the end of our two-week test, the smaller drill had driven twice as many screws on a single charge.";
    let paragraphs = boilerplate.map(|s| format!("<p>{s}</p>")).join("");
    for text in [None, Some(lead), Some("The smaller drill lasted longer.")] {
        let page = doc(&format!(
            "<meta name='description' content='{}'><main>{paragraphs}<p>{}",
            boilerplate[0],
            text.unwrap_or("")
        ));
        assert_eq!(glance_at(&page, NOW).text.as_deref(), text);
    }
}

#[test]
fn newest_valid_article_date_across_sources_is_shown_once() {
    for modified in ["2024-02-01", "2024-99-40", "tomorrow", "2025-02-01"] {
        let page = doc(&format!(
            r#"<meta property="article:modified_time" content="{modified}">
            <script type="application/ld+json">{{"@type":"Article","datePublished":"2024-12-01"}}</script>"#
        ));
        let g = glance_at(&page, NOW);
        assert_eq!(g.published.unwrap().as_str(), "2024-12-01");
        assert!(g.facts.is_empty());
    }
}

#[test]
fn a_lead_keeps_the_words_of_its_links() {
    let page = doc("<main><article><p>Our favorite espresso machine is the <a href='/bambino'>Breville Bambino Plus</a>. It is easy to use and has excellent temperature control for its size and price.</p></article></main>");
    assert_eq!(
        glance_at(&page, NOW).text.as_deref(),
        Some("Our favorite espresso machine is the Breville Bambino Plus. It is easy to use and has excellent temperature control for its size and price.")
    );
}

#[test]
fn a_lead_drops_a_pronunciation_but_keeps_other_asides() {
    let page = doc("<main><article><p>Nvidia Corporation (/ ɛ n. ˈ v ɪ d. i. ə /, en- VID -ee-ə) is an American multinational technology company (founded in 1993) headquartered in Santa Clara, California.</p></article></main>");
    assert_eq!(
        glance_at(&page, NOW).text.as_deref(),
        Some("Nvidia Corporation is an American multinational technology company (founded in 1993) headquartered in Santa Clara, California.")
    );
}

#[test]
fn a_page_names_its_own_profiles_once_each_and_never_a_share_link() {
    let body = "Graphics cards for gaming and creators. ".repeat(20);
    let html = format!(
        "<html><head><script type='application/ld+json'>{{\"@type\":\"Organization\",\"sameAs\":[\"https://www.linkedin.com/company/nvidia\",\"http://www.instagram.com/nvidia\"]}}</script></head>\
         <header><a href='https://twitter.com/intent/tweet?text=hi'>Share</a><a href='https://x.com/nvidia'>X</a></header>\
         <main><p>{body}</p><a href='https://www.youtube.com/watch?v=abcdefghijk'>Watch</a><a href='https://twitter.com/someoneelse'>Quote</a></main>\
         <footer><a href='https://www.youtube.com/@NVIDIA'>YouTube</a><a href='https://github.com/NVIDIA'>GitHub</a><a href='https://github.com/NVIDIA/cuda-samples'>Samples</a><a href='https://discord.gg/nvidia'>Discord</a></footer></html>"
    );
    let social = glance_at(&doc(&html), NOW).social;
    let named: Vec<_> = social
        .iter()
        .map(|profile| (profile.network, profile.url.as_str().to_owned()))
        .collect();
    use zephium_map::results::Network::*;
    assert_eq!(
        named,
        [
            (
                LinkedIn,
                "https://www.linkedin.com/company/nvidia".to_owned()
            ),
            (Twitter, "https://x.com/nvidia".to_owned()),
            (YouTube, "https://www.youtube.com/@NVIDIA".to_owned()),
            (GitHub, "https://github.com/NVIDIA".to_owned()),
            (Discord, "https://discord.gg/nvidia".to_owned()),
        ]
    );
}

#[test]
fn a_check_in_front_of_a_page_lends_it_no_words() {
    let html = "<html><head><title>Just a moment...</title><meta name='description' content='Checking your browser before accessing the site.'></head><main><p>This should only take a few seconds. If you have issues, please do contact us, we want to help. Verify you are human by completing the action below.</p><img src='https://example.com/check.png' width='800' height='600'></main></html>";
    let g = glance_at(&doc(html), NOW);
    assert_eq!((g.title, g.text, g.picture), (None, None, None));
    assert!(!g.readable);
}
