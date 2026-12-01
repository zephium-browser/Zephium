use super::*;
use serde_json::json;

#[test]
fn task_output_at_80_and_120_columns() {
    let result = json!({"tasks":[
        {"id":"7K2Q1234","state":"running","title":"Fix login redirect","owner":"agent","due":"2025-12-03"},
        {"id":"9D1M1234","state":"needs_you","title":"Review the pricing page copy before sending the final changes to the launch team","owner":"agent"},
        {"id":"3FA01234","state":"todo","title":"Book flights 東京","owner":"you","due":"2025-12-05"}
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
