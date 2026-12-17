use super::*;
use serde_json::json;

#[test]
fn task_output_at_80_and_120_columns() {
    let result = json!({"tasks":[
        {"id":"7K2Q1234","state":"running","title":"Fix login redirect","owner":"agent","due":"2025-12-03"},
        {"id":"9D1M1234","state":"needs_you","title":"Review the pricing page copy before sending the final changes to the launch team","owner":"agent"},
        {"id":"3FA01234","state":"ready","title":"Book flights 東京","owner":"you","due":"2025-12-05"}
    ]});
    for (width, expected) in [
        (80, include_str!("tasks-80.txt")),
        (120, include_str!("tasks-120.txt")),
    ] {
        let mut out = Vec::new();
        let human = Human {
            width,
            color: false,
            today: "2025-12-03".parse().unwrap(),
            now: "2025-12-03T10:00:00Z".parse().unwrap(),
        };
        human.render("tasks.list", &result, &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert_eq!(out, expected);
        assert!(out.lines().all(|line| line.width() <= width));
    }
}

#[test]
fn json_preserves_result_and_streams_single_lines() {
    let value = json!({"title":"two\nlines","text":"\u{1b}[2J"});
    let mut out = Vec::new();
    json(&value, &mut out).unwrap();
    assert_eq!(out.iter().filter(|&&byte| byte == b'\n').count(), 1);
    assert_eq!(serde_json::from_slice::<Value>(&out).unwrap(), value);
}

#[test]
fn strips_terminal_controls_and_counts_wide_characters() {
    assert_eq!(clean("x\u{1b}[2J\n\u{202e}id"), "x�[2J �id");
    assert_eq!(fit("東京駅", 5), "東京…");
}

#[test]
fn desk_help_and_output_describe_the_focused_task() {
    use clap::CommandFactory;

    let mut cli = crate::args::Cli::command();
    let desk = cli.find_subcommand_mut("desk").unwrap();
    assert!(desk
        .render_long_help()
        .to_string()
        .contains("Show what's in the workspace and focus a task"));
    assert!(desk
        .find_subcommand_mut("focus")
        .unwrap()
        .render_long_help()
        .to_string()
        .contains("Focus a task in the workspace"));

    let human = Human {
        width: 80,
        color: false,
        today: "2026-11-29".parse().unwrap(),
        now: "2026-11-29T12:00:00Z".parse().unwrap(),
    };
    let result = json!({"space":"Studio","stage":{"id":"7K2Q","title":"Draft"}});
    let mut out = Vec::new();
    human.render("desk.read", &result, &mut out).unwrap();
    assert!(String::from_utf8(out)
        .unwrap()
        .starts_with("Workspace · Studio\nFocused task  7K2Q  Draft\n"));

    let mut out = Vec::new();
    human
        .render("desk.focus", &json!({"ok":true}), &mut out)
        .unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "✓ Focused task in the workspace\n"
    );
}

#[test]
fn ids_remain_distinct_for_ulids_created_at_the_same_time() {
    let result = json!([
        {"id":"01J0123456XYZ123456789ABCD"},
        {"id":"01J0123456ABC123456789ABCD"},
        {"id":"01J1234567XYZ123456789ABCD"}
    ]);
    assert_eq!(list_id(&result[0], &result), "01J0123456X");
    assert_eq!(list_id(&result[1], &result), "01J0123456A");
    assert_eq!(list_id(&result[2], &result), "01J1");
}

#[test]
fn renders_today_in_rust_section_order_and_inbox_as_read_only() {
    let human = Human {
        width: 100,
        color: false,
        today: "2026-11-29".parse().unwrap(),
        now: "2026-11-29T12:00:00Z".parse().unwrap(),
    };
    let today = json!({"needs_you":1,"sections":[
        {"key":"overdue","total":1,"rows":[{"id":"1111","title":"Call","state":"ready","owner":"you"}]},
        {"key":"today","total":1,"rows":[{"id":"7K2Q1234","title":"Draft","state":"ready","owner":"both"}]},
        {"key":"finished","total":3,"rows":[{"id":"9D1M1234","title":"Review","state":"done","owner":"agent"}]},
        {"key":"ready","total":1,"rows":[{"id":"2222","title":"Send","state":"ready","owner":"you"}]},
    ]});
    for width in [40, 120] {
        let mut out = Vec::new();
        Human { width, ..human }
            .render("today", &today, &mut out)
            .unwrap();
        let rendered = String::from_utf8(out).unwrap();
        assert!(rendered.starts_with("Sunday 29 November\n1 decision in Inbox\nOverdue\n"));
        assert!(rendered.find("Draft").unwrap() < rendered.find("Finished for you").unwrap());
        assert!(rendered.contains("2 more\nReady\n"));
        assert!(rendered.lines().all(|line| line.width() <= width));
        if width == 120 {
            assert!(rendered.contains("you + agent"));
        }
    }

    let inbox = json!([{"kind":"needs_you","title":"Review","detail":{
        "text":"From GitHub\u{1b}[2J","untrusted":true},"options":["Open","Dismiss"]}]);
    let mut out = Vec::new();
    human.render("inbox.list", &inbox, &mut out).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "Needs you · Review\n  Untrusted text · From GitHub�[2J\n  Open · Dismiss\nAnswer in Zephium\n"
    );
}
