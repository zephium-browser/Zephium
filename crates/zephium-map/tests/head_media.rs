use url::Url;
use zephium_map::{site::read_site, Doc, DocLimits};

fn doc(head: &str) -> Doc {
    let url = Url::parse("https://acme.example/docs/").unwrap();
    let html = format!("<html><head><title>Acme</title>{head}</head><body><nav><a href='/a'>A</a></nav></body></html>");
    Doc::from_html(&url, html.as_bytes(), None, DocLimits::SITE_PAGE).unwrap()
}

fn icon(head: &str) -> Option<String> {
    doc(head).head().icon.as_ref().map(Url::to_string)
}

fn image(head: &str) -> Option<String> {
    doc(head).head().image.as_ref().map(Url::to_string)
}

#[test]
fn a_touch_icon_wins_the_first_of_each_kind_is_kept_and_vectors_are_never_chosen() {
    assert_eq!(
        icon("<link rel=icon href='/a.png'><link rel='shortcut icon' href='b.png'>").as_deref(),
        Some("https://acme.example/a.png")
    );
    assert_eq!(
        icon("<link rel=icon href='/plain.png'><link rel=apple-touch-icon href='/touch.png'><link rel=apple-touch-icon-precomposed href='/late.png'>").as_deref(),
        Some("https://acme.example/touch.png")
    );
    assert_eq!(
        icon("<link rel=icon type='image/svg+xml' href='/mark'><link rel='shortcut icon' href='b.png'>").as_deref(),
        Some("https://acme.example/docs/b.png")
    );
    for refused in [
        "<link rel=icon type='image/svg+xml' href='/a'>",
        "<link rel=icon href='/mark.SVG?v=2'>",
        "<link rel=icon href='data:image/png;base64,iVBORw0KGgo='>",
        "<link rel=icon href='https://user:pw@cdn.example/a.png'>",
        "<link rel=icon href='http://cdn.example/a.png'>",
        "<link rel=icon href='javascript:alert(1)'>",
        "<link rel=icon href='  '>",
        "<link rel=stylesheet href='/a.png'>",
    ] {
        assert_eq!(icon(refused), None, "{refused}");
    }
}

#[test]
fn og_image_wins_over_twitter_and_only_https_addresses_are_kept() {
    assert_eq!(
        image("<meta name='twitter:image' content='/t.jpg'><meta property='og:image' content='https://cdn.example/o.jpg'><meta property='og:image' content='/late.jpg'>").as_deref(),
        Some("https://cdn.example/o.jpg")
    );
    assert_eq!(
        image("<meta name='twitter:image' content='/t.jpg'><meta name='twitter:image' content='/u.jpg'>").as_deref(),
        Some("https://acme.example/t.jpg")
    );
    for refused in [
        "<meta property='og:image' content='data:image/png;base64,iVBORw0KGgo='>",
        "<meta property='og:image' content='https://user:secret@cdn.example/o.jpg'>",
        "<meta property='og:image' content='http://cdn.example/o.jpg'>",
        "<meta property='og:image' content='file:///etc/hosts'>",
        "<meta property='og:title' content='https://cdn.example/o.jpg'>",
    ] {
        assert_eq!(image(refused), None, "{refused}");
    }
}

#[test]
fn image_src_is_the_fallback_after_open_graph_and_twitter() {
    let linked = "<link rel='IMAGE_SRC' href='cover.jpg'><link rel=image_src href='/later.png'>";
    let twitter = "<meta name='twitter:image' content='/twitter.png'>";
    let og = "<meta property='og:image' content='/og.png'>";
    assert_eq!(
        image(linked).as_deref(),
        Some("https://acme.example/docs/cover.jpg")
    );
    assert_eq!(
        image(&format!("{linked}{twitter}")).as_deref(),
        Some("https://acme.example/twitter.png")
    );
    assert_eq!(
        image(&format!("{twitter}{linked}{og}")).as_deref(),
        Some("https://acme.example/og.png")
    );
    assert!(image("<link rel=image_src href='http://acme.example/cover.jpg'>").is_none());
}

#[test]
fn an_address_too_long_to_keep_leaves_the_page_reading_as_it_was() {
    let long = format!(
        "https://cdn.example/{}.jpg",
        "a".repeat(zephium_map::key::MAX_URL_BYTES)
    );
    let ignored = doc(&format!(
        "<meta name='description' content='{long}'><link rel=preload href='{long}'>"
    ));
    let named = doc(&format!(
        "<meta property='og:image' content='{long}'><link rel=icon href='{long}'>"
    ));
    assert!(named.head().image.is_none() && named.head().icon.is_none());
    assert_eq!(named.truncated(), ignored.truncated());
    assert_eq!(named.head().title, ignored.head().title);
}

#[test]
fn a_place_carries_what_its_page_names_and_omits_it_when_there_is_none() {
    let marked = doc("<link rel=icon href='/i.png'><meta property='og:image' content='/o.png'>");
    let place = read_site(&marked, &Default::default()).unwrap();
    assert_eq!(
        place.icon.as_deref().map(Url::as_str),
        Some("https://acme.example/i.png")
    );
    assert_eq!(
        place.picture.as_deref().map(Url::as_str),
        Some("https://acme.example/o.png")
    );
    let bare = read_site(&doc(""), &Default::default()).unwrap();
    let json = serde_json::to_value(&bare).unwrap();
    assert!(json.get("icon").is_none() && json.get("picture").is_none());
}
