use super::*;
use serde_json::json;

fn page(nodes: Vec<serde_json::Value>) -> SemanticObservation {
    let wire = nodes
        .iter()
        .map(serde_json::Value::to_string)
        .collect::<Vec<_>>()
        .join(",");
    crate::fixtures::observed(&wire).0
}
fn effect(observation: &SemanticObservation, key: u64, kind: SemanticActionKind) -> SiteEffect {
    effect_key(observation, key, kind, None)
}
fn effect_key(
    observation: &SemanticObservation,
    key: u64,
    kind: SemanticActionKind,
    press: Option<SemanticPressKey>,
) -> SiteEffect {
    let snapshot = observation.frames().first().unwrap();
    let node = &snapshot.nodes()[usize::try_from(key - 1).unwrap()];
    classify(kind, press, node, snapshot)
}

#[test]
fn unknown_clicks_and_keyboard_activations_require_confirmation() {
    let unknown = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"button","n":"送信する","o":9,"ak":1,"fc":true,
                "b":{"x":1,"y":1,"w":100,"h":30}}),
    ]);
    for (kind, key) in [
        (SemanticActionKind::Click, None),
        (SemanticActionKind::Press, Some(SemanticPressKey::Enter)),
        (SemanticActionKind::Press, Some(SemanticPressKey::Space)),
    ] {
        assert_eq!(
            effect_key(&unknown, 2, kind, key),
            SiteEffect::Commit(Consequence::Save)
        );
    }
}
#[test]
fn unnamed_controls_require_an_observed_effect_for_click_and_keyboard() {
    let unknown = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"button","o":9,"ak":1,"fc":true,
                "b":{"x":1,"y":1,"w":100,"h":30}}),
    ]);
    let disclosure = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"button","o":9,"ak":6,"fc":true,"b":{"x":1,"y":1,"w":100,"h":30}}),
    ]);
    assert_eq!(
        effect(&disclosure, 2, SemanticActionKind::Click),
        SiteEffect::Read
    );
    for (kind, key) in [
        (SemanticActionKind::Click, None),
        (SemanticActionKind::Press, Some(SemanticPressKey::Enter)),
        (SemanticActionKind::Press, Some(SemanticPressKey::Space)),
    ] {
        assert_eq!(effect_key(&unknown, 2, kind, key), SiteEffect::Unknown);
    }
}
#[test]
fn committing_controls_are_held_and_drafting_proceeds() {
    let slack = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"textbox","n":"Message #design","o":10}),
        json!({"k":3,"p":0,"r":"button","n":"Send now","o":1,"ak":1}),
        json!({"k":4,"p":0,"r":"button","n":"Emoji","o":1,"ak":6}),
        json!({"k":5,"p":0,"r":"link","n":"#general","o":1,"ak":4}),
        json!({"k":6,"p":0,"r":"tab","n":"Threads","o":1}),
    ]);
    assert_eq!(
        effect(&slack, 3, SemanticActionKind::Click),
        SiteEffect::Commit(Consequence::Communication)
    );
    assert_eq!(
        effect(&slack, 4, SemanticActionKind::Click),
        SiteEffect::Read
    );
    assert_eq!(
        effect(&slack, 5, SemanticActionKind::Click),
        SiteEffect::Read
    );
    assert_eq!(
        effect(&slack, 6, SemanticActionKind::Click),
        SiteEffect::Read
    );
    assert_eq!(
        effect(&slack, 2, SemanticActionKind::Fill),
        SiteEffect::Draft
    );
    assert_eq!(
        effect_key(
            &slack,
            2,
            SemanticActionKind::Press,
            Some(SemanticPressKey::Enter)
        ),
        SiteEffect::Commit(Consequence::Communication)
    );
    let booking = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"button","n":"Request to book","o":1,"ak":1}),
        json!({"k":3,"p":0,"r":"button","n":"Apply filters","o":1,"ak":1}),
        json!({"k":4,"p":0,"r":"dialog","n":"Delete this page?"}),
        json!({"k":5,"p":3,"r":"paragraph","t":"This cannot be undone."}),
        json!({"k":6,"p":3,"r":"button","n":"Yes","o":1,"ak":1}),
        json!({"k":7,"p":3,"r":"button","n":"Cancel","o":1,"ak":1}),
    ]);
    assert_eq!(
        effect(&booking, 2, SemanticActionKind::Click),
        SiteEffect::Commit(Consequence::Purchase)
    );
    assert_eq!(
        effect(&booking, 3, SemanticActionKind::Click),
        SiteEffect::Commit(Consequence::Save)
    );
    assert_eq!(
        effect(&booking, 6, SemanticActionKind::Click),
        SiteEffect::Commit(Consequence::Destructive)
    );
    assert_eq!(
        effect(&booking, 7, SemanticActionKind::Click),
        SiteEffect::Read
    );
    let search = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"landmark","lm":"search"}),
        json!({"k":3,"p":1,"r":"searchbox","n":"Where","o":2}),
        json!({"k":4,"p":1,"r":"button","n":"Search","o":1,"ak":2}),
    ]);
    assert_eq!(
        effect(&search, 3, SemanticActionKind::Fill),
        SiteEffect::Read
    );
    assert_eq!(
        effect(&search, 4, SemanticActionKind::Click),
        SiteEffect::Read
    );
    assert_eq!(
        effect_key(
            &search,
            3,
            SemanticActionKind::Press,
            Some(SemanticPressKey::Enter)
        ),
        SiteEffect::Read
    );
}

#[test]
fn rich_editors_draft_until_their_own_control_commits() {
    // Slack's composer with its Send button out of the observation, and
    // Linear's new-issue dialog of rich editors with its Create button.
    let apps = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"textbox","n":"Message to design","o":11,"fs":1,"es":[1,2,false]}),
        json!({"k":3,"p":0,"r":"button","n":"Create new issue","o":1,"ak":1}),
        json!({"k":4,"p":0,"r":"dialog","n":"New issue"}),
        json!({"k":5,"p":3,"r":"textbox","n":"Issue title","o":11,"fs":1,"es":[1,2,false]}),
        json!({"k":6,"p":3,"r":"textbox","n":"Add description…","o":11,"fs":1,"es":[1,2,false]}),
        json!({"k":7,"p":3,"r":"button","n":"Team: Backlog","o":1,"ak":1}),
        json!({"k":8,"p":3,"r":"button","n":"Create issue","o":1,"ak":1}),
        json!({"k":9,"p":0,"r":"textbox","n":"Block 1","o":11,"fs":1,"es":[1,2,false]}),
    ]);
    let tasks = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"button","n":"Delete task","o":1,"ak":1}),
        json!({"k":3,"p":0,"r":"group","n":"Quick add"}),
        json!({"k":4,"p":2,"r":"textbox","n":"Task name","o":11,"fs":1,"es":[1,2,false]}),
        json!({"k":5,"p":2,"r":"button","n":"Remove date","o":1,"ak":1}),
        json!({"k":6,"p":2,"r":"button","n":"Add task","o":1,"ak":1}),
    ]);
    assert_eq!(
        effect(&tasks, 4, SemanticActionKind::Fill),
        SiteEffect::Draft,
        "an inline editor drafts until its own Add button",
    );
    assert_eq!(
        effect(&tasks, 6, SemanticActionKind::Click),
        SiteEffect::Commit(Consequence::Save),
        "an empty field cannot prove what its Add button does",
    );
    let drafted = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"button","n":"Share","o":1,"ak":1}),
        json!({"k":3,"p":0,"r":"group","n":"Quick add"}),
        json!({"k":4,"p":2,"r":"textbox","n":"Task name","o":11,"fs":1,"es":[1,2,false],
                "v":{"k":"text","value":"Zephium test"}}),
        json!({"k":5,"p":2,"r":"button","n":"Add task","o":1,"ak":1}),
    ]);
    assert_eq!(
        effect(&drafted, 5, SemanticActionKind::Click),
        SiteEffect::Commit(Consequence::Save),
        "Add task in an inline editor holding a draft makes the task",
    );
    assert_eq!(
        effect_key(
            &drafted,
            4,
            SemanticActionKind::Press,
            Some(SemanticPressKey::Enter)
        ),
        SiteEffect::Commit(Consequence::Save),
        "Enter in the editor saves the task, never shares the page",
    );
    let quick = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"dialog","n":"Quick Add"}),
        json!({"k":3,"p":1,"r":"combobox","n":"Task name","o":11,"fs":1,
                "v":{"k":"text","value":"Zephium test tomorrow"}}),
        json!({"k":4,"p":1,"r":"button","n":"Cancel","o":1,"ak":1}),
        json!({"k":5,"p":1,"r":"button","n":"Add task","o":1,"ak":1}),
    ]);
    assert_eq!(
        effect_key(
            &quick,
            3,
            SemanticActionKind::Press,
            Some(SemanticPressKey::Enter)
        ),
        SiteEffect::Commit(Consequence::Save),
        "Enter in a suggesting quick-add box makes the task",
    );
    // A task list whose tasks carry Comment buttons, with the add row's
    // own button out of the look.
    let listed = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"button","n":"Comment","o":1,"ak":1}),
        json!({"k":3,"p":0,"r":"group","n":"Quick add"}),
        json!({"k":4,"p":2,"r":"textbox","n":"Task name","o":11,"fs":1,"es":[1,2,false],
                "v":{"k":"text","value":"Zephium test"}}),
    ]);
    assert_eq!(
        effect_key(
            &listed,
            4,
            SemanticActionKind::Press,
            Some(SemanticPressKey::Enter)
        ),
        SiteEffect::Commit(Consequence::Save),
        "a Comment button elsewhere does not make a task a message",
    );
    assert_eq!(
        effect_key(
            &tasks,
            4,
            SemanticActionKind::Press,
            Some(SemanticPressKey::Enter)
        ),
        SiteEffect::Commit(Consequence::Save),
        "Enter makes the drafted task, whatever else the editor offers to remove",
    );
    assert_eq!(
        effect(&apps, 2, SemanticActionKind::Fill),
        SiteEffect::Draft
    );
    assert_eq!(
        effect_key(
            &apps,
            2,
            SemanticActionKind::Press,
            Some(SemanticPressKey::Enter),
        ),
        SiteEffect::Commit(Consequence::Communication),
        "a named composer still sends when its Send button is outside the look",
    );
    assert_eq!(
        effect(&apps, 3, SemanticActionKind::Click),
        SiteEffect::Commit(Consequence::Save)
    );
    assert_eq!(
        effect(&apps, 5, SemanticActionKind::Fill),
        SiteEffect::Draft
    );
    assert_eq!(
        effect(&apps, 6, SemanticActionKind::Fill),
        SiteEffect::Draft
    );
    assert_eq!(
        effect(&apps, 7, SemanticActionKind::Click),
        SiteEffect::Commit(Consequence::Save)
    );
    assert_eq!(
        effect(&apps, 8, SemanticActionKind::Click),
        SiteEffect::Commit(Consequence::Save)
    );
    // A page of blocks still saves as it is typed.
    assert_eq!(
        effect(&apps, 9, SemanticActionKind::Fill),
        SiteEffect::Commit(Consequence::Edit)
    );
}

#[test]
fn form_facts_let_queries_through_and_hold_posts() {
    let forms = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"textbox","n":"Find","o":10,"ff":13}),
        json!({"k":3,"p":0,"r":"button","n":"Go","o":1,"ak":2,"ff":13}),
        json!({"k":4,"p":0,"r":"button","n":"Apply","o":1,"ak":2,"ff":5}),
        json!({"k":5,"p":0,"r":"button","n":"Continue","o":1,"ak":2,"ff":6}),
        json!({"k":6,"p":0,"r":"button","n":"Go","o":1,"ak":2,"ff":1}),
    ]);
    assert_eq!(
        effect(&forms, 2, SemanticActionKind::Fill),
        SiteEffect::Read
    );
    assert_eq!(
        effect_key(
            &forms,
            2,
            SemanticActionKind::Press,
            Some(SemanticPressKey::Enter)
        ),
        SiteEffect::Read
    );
    assert_eq!(
        effect(&forms, 3, SemanticActionKind::Click),
        SiteEffect::Read
    );
    assert_eq!(
        effect(&forms, 4, SemanticActionKind::Click),
        SiteEffect::Read
    );
    assert_eq!(
        effect(&forms, 5, SemanticActionKind::Click),
        SiteEffect::Commit(Consequence::Save)
    );
    // A GET to another origin is not the page's own query.
    assert_eq!(
        effect(&forms, 6, SemanticActionKind::Click),
        SiteEffect::Commit(Consequence::Save)
    );
}

#[test]
fn a_field_named_for_search_searches_and_enter_on_a_control_is_its_click() {
    let shop = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"landmark","lm":"banner"}),
        json!({"k":3,"p":1,"r":"textbox","n":"Czego szukasz?","o":10}),
        json!({"k":4,"p":1,"r":"button","n":"Zamknij powiadomienie","o":9,"ak":1}),
        json!({"k":5,"p":1,"r":"link","n":"Laptopy","o":9,"u":"https://example.test/laptopy"}),
        json!({"k":6,"p":1,"r":"textbox","n":"Message","o":10}),
        json!({"k":7,"p":1,"r":"button","n":"Delete account","o":9,"ak":1}),
    ]);
    let enter = |key: u64| {
        effect_key(
            &shop,
            key,
            SemanticActionKind::Press,
            Some(SemanticPressKey::Enter),
        )
    };
    assert_eq!(enter(3), SiteEffect::Read);
    assert_eq!(enter(4), SiteEffect::Read);
    assert_eq!(enter(5), SiteEffect::Read);
    assert_eq!(enter(7), SiteEffect::Commit(Consequence::Destructive));
    assert!(matches!(enter(6), SiteEffect::Commit(_)));
}

#[test]
fn putting_something_in_a_cart_saves_and_placing_the_order_buys() {
    assert_eq!(commit_words(" add to cart "), Some(Consequence::Save));
    assert_eq!(commit_words(" dodaj do koszyka "), Some(Consequence::Save));
    assert_eq!(commit_words(" place order "), Some(Consequence::Purchase));
    assert_eq!(commit_words(" buy now "), Some(Consequence::Purchase));
}

#[test]
fn message_names_do_not_lower_purchase_or_destructive_enter_effects() {
    for (control, consequence) in [
        ("Pay", Consequence::Purchase),
        ("Delete", Consequence::Destructive),
    ] {
        let look = page(vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"textbox","n":"Message","o":10}),
            json!({"k":3,"p":0,"r":"button","n":control,"o":1}),
        ]);
        assert_eq!(
            effect_key(
                &look,
                2,
                SemanticActionKind::Press,
                Some(SemanticPressKey::Enter)
            ),
            SiteEffect::Commit(consequence),
        );
    }
}

#[test]
fn an_unknown_checkout_date_button_requires_generic_confirmation() {
    let widget = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"button","n":"Change dates; Check-in: Add date; Checkout: Add date","o":1,"ak":1}),
        json!({"k":3,"p":0,"r":"button","n":"Reserve","o":1,"ak":1}),
    ]);
    assert_eq!(
        effect(&widget, 2, SemanticActionKind::Click),
        SiteEffect::Commit(Consequence::Save)
    );
    assert_eq!(
        effect(&widget, 3, SemanticActionKind::Click),
        SiteEffect::Commit(Consequence::Purchase)
    );
}

#[test]
fn a_cookie_banner_choice_is_a_read_and_never_held() {
    let banner = page(vec![
        json!({"k":1,"r":"document","o":16,"fc":true}),
        json!({"k":2,"p":0,"r":"group","fc":true}),
        json!({"k":3,"p":1,"r":"paragraph","t":"We use cookies to personalise content.","fc":true}),
        json!({"k":4,"p":1,"r":"button","n":"Reject All","o":1,"ak":2,"ff":6,"fc":true,
                "b":{"x":1,"y":1,"w":100,"h":30}}),
        json!({"k":5,"p":1,"r":"button","n":"Accept All","o":1,"ak":2,"ff":6,"fc":true,
                "b":{"x":120,"y":1,"w":100,"h":30}}),
    ]);
    assert_eq!(
        effect(&banner, 4, SemanticActionKind::Click),
        SiteEffect::Read
    );
}
#[test]
fn location_buttons_with_unknown_handlers_require_confirmation() {
    let location = page(vec![
        json!({"k":1,"r":"document","o":16}),
        json!({"k":2,"p":0,"r":"dialog","n":"Choose your location"}),
        json!({"k":3,"p":1,"r":"paragraph","t":"Delivery options and speeds vary by location"}),
        json!({"k":4,"p":1,"r":"textbox","n":"Enter a US zip code","o":10,"v":{"k":"text","value":"10001"}}),
        json!({"k":5,"p":1,"r":"button","n":"Apply","o":1,"ak":1}),
        json!({"k":6,"p":1,"r":"button","n":"Done","o":1,"ak":1}),
        json!({"k":7,"p":1,"r":"button","n":"Continue","o":1,"ak":1}),
    ]);
    for key in [5, 6, 7] {
        assert!(
            matches!(
                effect(&location, key, SemanticActionKind::Click),
                SiteEffect::Commit(Consequence::Save)
            ),
            "{key}"
        );
    }
    assert!(matches!(
        effect(&location, 4, SemanticActionKind::Fill),
        SiteEffect::Draft | SiteEffect::Read
    ));
}

#[test]
fn only_specific_browsing_controls_can_skip_confirmation() {
    let click = |label: &str| {
        let look = page(vec![
            json!({"k":1,"r":"document","o":16}),
            json!({"k":2,"p":0,"r":"button","n":label,"o":9,"ak":1,"fc":true,
                "b":{"x":1,"y":1,"w":100,"h":30}}),
        ]);
        let snapshot = look.frames().first().unwrap();
        classify_for(
            SemanticActionKind::Click,
            None,
            &snapshot.nodes()[1],
            snapshot,
            true,
        )
    };
    for label in ["Menu", "Apply filters", "Next page", "Load more"] {
        assert_eq!(click(label), SiteEffect::Read, "{label}");
    }
    for label in [
        "Menu and buy",
        "Download",
        "Register",
        "Accept terms",
        "Send",
        "Post",
        "Continue",
    ] {
        assert!(matches!(click(label), SiteEffect::Commit(_)), "{label}");
    }
}
