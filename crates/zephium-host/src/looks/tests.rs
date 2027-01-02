use super::*;
use std::sync::Mutex;

type Worn = Arc<Mutex<Vec<(String, String)>>>;

fn open(path: &Path) -> (Looks, Worn) {
    let worn = Worn::default();
    let seen = worn.clone();
    let looks = new(
        Some(path.into()),
        Box::new(move |site, css| seen.lock().unwrap().push((site.into(), css.to_string()))),
    );
    (looks, worn)
}

async fn ask(looks: &Looks, ask: LookAsk) -> Result<u64> {
    looks.ask(ask).unwrap().await.unwrap()
}

fn put(url: &str, id: &str, css: String) -> LookAsk {
    LookAsk::Put {
        url: url.into(),
        id: id.into(),
        name: "Softer".into(),
        css,
    }
}

#[tokio::test]
async fn a_kept_look_survives_a_restart_in_its_own_profile_and_site() {
    let dir = tempfile::tempdir().unwrap();
    let (mine, theirs) = (ProfileId::generate(), ProfileId::generate());
    let (looks, _) = open(&file(dir.path(), mine));
    let url = "https://docs.example.com/a";
    ask(&looks, put(url, "softer", "p{color:#222}".into()))
        .await
        .unwrap();
    ask(
        &looks,
        LookAsk::Ready {
            url: url.into(),
            ready: Ready::Larger,
        },
    )
    .await
    .unwrap();
    ask(
        &looks,
        LookAsk::Keep {
            site: "example.com".into(),
            id: "softer".into(),
        },
    )
    .await
    .unwrap();
    assert!(looks.drain().await);

    let (again, _) = open(&file(dir.path(), mine));
    let state = again.latest().value.clone();
    let kept = &state.of("https://example.com/b").unwrap().looks;
    assert_eq!(kept.len(), 1, "the one only tried is gone");
    assert_eq!(kept[0].id, "softer");
    assert!(state.of("https://example.org/").is_none());
    assert_eq!(state.sheets().count(), 1);
    let (other, _) = open(&file(dir.path(), theirs));
    assert!(other.latest().value.sites.is_empty());

    assert!(forget(dir.path(), mine));
    assert!(load(&file(dir.path(), mine)).sites.is_empty());
}

#[tokio::test]
async fn too_much_is_refused_in_words_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (looks, worn) = open(&file(dir.path(), ProfileId::generate()));
    let url = "https://example.com/";
    let rules = |n: usize| {
        (0..n)
            .map(|i| format!("p.a{i}{{color:#222222;margin:1px}}\n"))
            .collect::<String>()
    };
    // The validator and the engine hold the same line.
    assert_eq!(css::MAX_OUTPUT_BYTES, MAX_PAGE_STYLE_BYTES);
    assert_eq!(css::validate(&rules(700)), Err(css::Rejection::TooLarge));
    let big = put(url, "a", rules(700));
    assert_eq!(ask(&looks, big).await, Err(BIG));
    ask(&looks, put(url, "a", rules(200))).await.unwrap();
    ask(&looks, put(url, "b", rules(200))).await.unwrap();
    assert_eq!(ask(&looks, put(url, "c", rules(200))).await, Err(HEAVY));
    assert_eq!(looks.latest().value.of(url).unwrap().looks.len(), 2);
    assert_eq!(worn.lock().unwrap().len(), 2);
    assert!(worn
        .lock()
        .unwrap()
        .iter()
        .all(|(_, css)| css.len() <= MAX_PAGE_STYLE_BYTES));
    ask(
        &looks,
        LookAsk::Left {
            site: "example.com".into(),
        },
    )
    .await
    .unwrap();
    assert!(looks.latest().value.sites.is_empty());
    assert_eq!(worn.lock().unwrap().last().unwrap().1, "");
}

#[test]
fn every_ready_look_fits_together() {
    let all: usize = Ready::ALL.iter().map(|r| r.css().len() + 1).sum();
    assert!(all < MAX_PAGE_STYLE_BYTES / 2);
}
