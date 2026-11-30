use url::Url;
use zephium_map::{
    reading::{reading, Block, Reading, MAX_BLOCKS, MAX_TEXT_BYTES},
    Doc, DocLimits,
};
fn read(body: &str) -> Option<Reading> {
    let doc = Doc::from_html(
        &Url::parse("https://journal.example.com/post").unwrap(),
        body.as_bytes(),
        None,
        DocLimits::ARTICLE,
    )
    .unwrap();
    reading(&doc)
}
fn paragraph() -> String {
    "Arctic foxes grow a dense winter coat. ".repeat(18)
}
#[test]
fn an_article_keeps_inline_order_and_only_exposes_indexes() {
    let body=format!("<title>Arctic fox</title><meta property='og:image' content='/hero.jpg'><nav><p>Outside {0}</p></nav><main><h1>Habitat</h1><p>{0}<strong>North</strong> and <em>south</em> <a href='/field-guide' >field guide</a> <code>fox</code>.</p><blockquote>Quotation</blockquote><ol><li>One</li><li>Two</li></ol><pre><code class='language-rust'>fn test() {{}}</code></pre><hr><figure><img src='/fox.jpg' width='800' height='400' alt='Fox'><figcaption>Winter coat</figcaption></figure><table><tr><th>Season</th></tr><tr><td>Winter</td></tr></table><aside><p>Excluded {0}</p></aside></main>",paragraph());
    let r = read(&body).unwrap();
    assert_eq!(r.title, "Arctic fox");
    assert_eq!(
        r.image(r.lead_picture.unwrap()).unwrap().path(),
        "/hero.jpg"
    );
    assert!(matches!(&r.blocks[0],Block::Heading{level:2,text} if text=="Habitat"));
    let Block::Paragraph(runs) = &r.blocks[1] else {
        panic!()
    };
    assert!(runs
        .iter()
        .any(|run| run.strong && run.text.trim() == "North"));
    assert!(runs
        .iter()
        .any(|run| run.emphasis && run.text.trim() == "south"));
    assert!(runs.iter().any(|run| run.code && run.text.trim() == "fox"));
    let i = runs.iter().find_map(|run| run.link).unwrap();
    assert_eq!(r.link(i).unwrap().path(), "/field-guide");
    assert!(r.image(u16::MAX).is_none() && r.link(u16::MAX).is_none());
    assert!(r.blocks.iter().any(|b| matches!(b, Block::Quote(_))));
    assert!(r
        .blocks
        .iter()
        .any(|b| matches!(b,Block::List{ordered:true,items} if items.len()==2)));
    assert!(r
        .blocks
        .iter()
        .any(|b| matches!(b,Block::Code{language:Some(lang),..} if lang=="rust")));
    assert!(r.blocks.contains(&Block::Rule));
    assert!(r.blocks.iter().any(|b|matches!(b,Block::Image{index,caption:Some(c),ratio_milli:Some(2000),..} if c=="Winter coat" && r.image(*index).unwrap().path()=="/fox.jpg")));
    assert!(r
        .blocks
        .iter()
        .any(|b| matches!(b,Block::Table{header,rows} if header==&["Season"] && rows.len()==1)));
    let visible = format!("{:?}", r.blocks);
    assert_eq!(visible.matches("Winter coat").count(), 1);
    assert!(!["Outside", "Excluded", "://", "/field-guide", "fox.jpg"]
        .iter()
        .any(|s| visible.contains(s)));
}

#[test]
fn docs_forum_and_product_pages_choose_content_and_refuse_empty_or_walled_pages() {
    for element in ["article", "section", "div"] {
        let r = read(&format!(
            "<nav>{}</nav><{element}><p>{}</p></{element}><footer>Boilerplate</footer>",
            paragraph(),
            paragraph()
        ))
        .unwrap();
        assert_eq!(r.blocks.len(), 1);
    }
    for html in [
        include_str!("fixtures/shell.html"),
        include_str!("fixtures/wall.html"),
        "<main><p>Short</p></main>",
    ] {
        assert!(read(html).is_none());
    }
    assert!(read(&format!("<main><dialog><p>{0}</p></dialog><form><p>{0}</p></form><p>We use cookies {0}</p><p hidden>{0}</p><p class='sponsored'>{0}</p></main>",paragraph())).is_none());
}
#[test]
fn article_limits_bound_serialized_text_tables_images_and_links() {
    let p = paragraph();
    let r = read(&format!(
        "<main>{}</main>",
        format!("<p>{p}</p>").repeat(300)
    ))
    .unwrap();
    assert!(r.truncated && r.blocks.len() <= MAX_BLOCKS);
    assert!(
        r.blocks
            .iter()
            .filter_map(|b| if let Block::Paragraph(r) = b {
                Some(r.iter().map(|r| r.text.len()).sum::<usize>())
            } else {
                None
            })
            .sum::<usize>()
            <= MAX_TEXT_BYTES
    );
    let links = (0..410)
        .map(|i| format!("<p><a href='/r/{i}'>Reference {i}</a></p>"))
        .collect::<String>();
    let imgs = (0..18)
        .map(|i| format!("<img src='/i/{i}'>"))
        .collect::<String>();
    let cells = format!("<td>{}</td>", "x".repeat(140)).repeat(10);
    let table = format!("<table>{}</table>", format!("<tr>{cells}</tr>").repeat(28));
    let r = read(&format!("<main><p>{p}</p>{table}{imgs}{links}</main>")).unwrap();
    assert!(r.truncated && r.image(12).is_none() && r.link(400).is_none());
    assert!(r.blocks.iter().any(|b|matches!(b,Block::Table{rows,..} if rows.len()==24 && rows.iter().all(|r|r.len()==8 && r.iter().all(|s|s.len()<=120)))));
}

#[test]
fn reading_threshold_counts_unicode_characters() {
    assert!(read(&format!("<main><p>{}</p></main>", "雪".repeat(599))).is_none());
    assert!(read(&format!(
        "<main><ul><li><p>{}</p></li></ul></main>",
        "雪".repeat(599)
    ))
    .is_none());
    assert!(read(&format!("<main><p>{}</p></main>", "雪".repeat(600))).is_some());
}

#[test]
fn a_cookie_recipe_is_prose_while_consent_controls_are_excluded() {
    let recipe = "Mix the cookie dough before baking. ".repeat(22);
    let r = read(&format!(
        "<main><p>Manage cookies for this site.</p><div class='cookie-recipe'><p>{recipe}</p></div></main>"
    ))
    .unwrap();
    assert_eq!(r.blocks.len(), 1);
    assert!(
        matches!(&r.blocks[0], Block::Paragraph(runs) if runs[0].text.contains("cookie dough"))
    );
}

#[test]
fn retail_chrome_is_removed_before_styled_runs_and_reading_targets_are_built() {
    let fixture = include_str!("fixtures/standing-desk.html");
    let r = read(&fixture.replace("</main>", &format!("<p>{}</p></main>", paragraph()))).unwrap();
    let Block::Paragraph(runs) = &r.blocks[0] else {
        panic!()
    };
    assert_eq!(
        runs.iter().map(|r| r.text.as_str()).collect::<String>(),
        "A standing desk (sit–stand) adjusts in height as needed, so the same surface can serve both sitting and standing work."
    );
    assert_eq!(
        r.image(r.lead_picture.unwrap()).unwrap().path(),
        "/desk.jpg"
    );
    assert!(r.published.is_none());
    assert!(r.image(1).is_none());
    let text = format!("{:?}", r.blocks);
    for dropped in [
        "Black Friday",
        "citations",
        "Related pages",
        "Subscribe",
        "Print options",
        "Catalog housekeeping",
        "[edit]",
    ] {
        assert!(!text.contains(dropped));
    }
    let fake = format!(
        "<main><div role='note'><p>{}</p></div><div class='ambox'><p>{}</p></div></main>",
        paragraph(),
        paragraph()
    );
    assert!(read(&fake).is_none());
}

#[test]
fn punctuation_across_inline_boundaries_preserves_styles_links_and_verbatim_code() {
    let r = read(&format!("<main><p>One <em>,</em> two ; three : four <strong>!</strong> ( <a href='/five'>five</a> ) ? six .</p><p>{}</p><pre>(  keep  )</pre></main>", paragraph())).unwrap();
    let Block::Paragraph(runs) = &r.blocks[0] else {
        panic!()
    };
    assert_eq!(
        runs.iter().map(|run| run.text.as_str()).collect::<String>(),
        "One, two; three: four! (five)? six."
    );
    assert!(runs.iter().any(|r| r.emphasis && r.text == ","));
    assert!(runs.iter().any(|r| r.strong && r.text == "!"));
    assert!(runs.iter().any(|r| r.link.is_some() && r.text == "five"));
    assert!(r
        .blocks
        .iter()
        .any(|b| matches!(b, Block::Code {text,..} if text == "(  keep  )")));
}

#[test]
fn a_review_keeps_one_byline_and_starts_with_the_article() {
    let prose = paragraph();
    let byline = r#"<div class="article-byline">By
        <a rel="author" href="/staff/nick"><img src="/avatar.jpg" alt="Nick DeSimone">
        <span>Nick DeSimone</span><span class="visually-hidden">Nick DeSimone</span></a>
        <div class="author-tooltip"><p>Nick DeSimone is a pasta-obsessed writer.</p></div>
        <p>Nick also writes about cookware.</p></div>"#;
    for (meta, expected) in [
        ("", "Nick DeSimone"),
        (
            r#"<script type="application/ld+json">{"@type":"Article","author":{"name":"Nicholas DeSimone"}}</script>"#,
            "Nicholas DeSimone",
        ),
    ] {
        let r = read(&format!(
            "{meta}<main><div class='byline' role='navigation'>Unrelated credit</div><article><h1>According to Our Tests</h1>{byline}
            <p class='author-bio'>About the reviewer.</p><p>{prose}</p></article></main>"
        ))
        .unwrap();
        assert_eq!(r.byline.as_deref(), Some(expected));
        let [Block::Heading { text, .. }, Block::Paragraph(runs)] = r.blocks.as_slice() else {
            panic!("{:?}", r.blocks)
        };
        assert_eq!(text, "According to Our Tests");
        assert_eq!(runs[0].text, prose.trim());
        assert!(r.image(0).is_none() && r.link(0).is_none());
    }
}

#[test]
fn an_implicitly_closed_byline_keeps_the_following_prose_and_its_author_reference() {
    let body = format!("<main><p>By <img src='/portrait' alt='Nick DeSimone'><a href='/writer'>Nick DeSimone<span class='sr-only'>Nick DeSimone</span></a>
        <p class='contributor author-bio'>About the reviewer.
        <p>We interviewed <a class='author' rel='author' href='/writer'>Nick DeSimone</a> about the tests. {}</main>", paragraph());
    let r = read(&body).unwrap();
    assert_eq!(r.byline.as_deref(), Some("Nick DeSimone"));
    let [Block::Paragraph(runs)] = r.blocks.as_slice() else {
        panic!("{:?}", r.blocks)
    };
    let linked = runs.iter().find(|r| r.link.is_some()).unwrap();
    assert_eq!(linked.text.trim(), "Nick DeSimone");
    assert_eq!(r.link(linked.link.unwrap()).unwrap().path(), "/writer");
    assert!(runs[0].text.starts_with("We interviewed"));
    assert!(r.image(0).is_none());
}

#[test]
fn author_metadata_alone_cannot_make_a_page_readable() {
    let credit = format!(
        "<p itemprop='author'>{}</p><div class='author-bio'>{}</div>",
        paragraph(),
        paragraph()
    );
    let html = format!(
        "<main>{credit}<div class='byline'><div><p>{}</p></div></div><p>Short.</p></main>",
        paragraph()
    );
    for limits in [
        DocLimits::ARTICLE,
        DocLimits {
            depth: 3,
            ..DocLimits::ARTICLE
        },
        DocLimits {
            arena_depth: 4,
            ..DocLimits::ARTICLE
        },
    ] {
        let doc = Doc::from_html(
            &Url::parse("https://journal.example.com/post").unwrap(),
            html.as_bytes(),
            None,
            limits,
        )
        .unwrap();
        assert!(reading(&doc).is_none());
    }
}

#[test]
fn short_pages_still_supply_the_quick_look_glance() {
    let source = b"<title>Field guide</title><meta name='description' content='A short description of the field guide.'>";
    let doc = Doc::from_html(
        &Url::parse("https://journal.example.com/guide").unwrap(),
        source,
        None,
        DocLimits::ARTICLE,
    )
    .unwrap();
    let (article, glance) = zephium_map::reading::reading_with_glance(&doc).unwrap();
    assert!(article.is_none());
    assert_eq!(glance.title.as_deref(), Some("Field guide"));
    assert!(glance.has_content());
}
