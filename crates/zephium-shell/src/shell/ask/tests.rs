use super::*;

fn all() -> Vec<Question> {
    let dialog = |confirm, leaving| Question::Dialog {
        text: "words".into(),
        confirm,
        leaving,
    };
    vec![
        Question::Access(Access::Camera),
        Question::LocationOff,
        Question::SignIn { accounts: vec![] },
        Question::Certificate {
            problem: "Its certificate has expired".into(),
            can_continue: true,
        },
        Question::Download {
            name: "a.zip".into(),
            size: None,
            why: Why::ByItself,
        },
        Question::Download {
            name: "a.zip".into(),
            size: None,
            why: Why::Another,
        },
        Question::Download {
            name: "a.zip".into(),
            size: None,
            why: Why::Unsure,
        },
        Question::Files {
            multiple: false,
            kinds: vec![],
        },
        dialog(false, false),
        dialog(true, false),
        dialog(false, true),
        Question::Credentials {
            proxy: false,
            insecure: false,
            retry: false,
        },
        Question::Prompt {
            text: "words".into(),
            default: String::new(),
        },
        Question::Stuck,
    ]
}

#[test]
fn a_refusal_never_grants_anything_and_every_question_says_who_asks() {
    assert_eq!(primary(&Question::LocationOff).1, Answer::Deny);
    for question in all() {
        assert!(
            matches!(
                refusal(&question),
                Answer::Deny | Answer::Back | Answer::Cancel
            ),
            "{question:?}"
        );
        let a = Asking {
            pdf: None,
            remember: false,
            canvas_access: false,
            card: 1.into(),
            id: 1,
            site: "news.example".into(),
            question,
            inputs: vec![],
            account_start: 0,
            #[cfg(all(debug_assertions, feature = "check-app"))]
            buttons: Default::default(),
            _subs: vec![],
        };
        let (_, _, asks, means) = words(&a);
        assert!(asks.contains("news.example"), "{asks}");
        assert!(means.is_empty() || means.ends_with('.'), "{means}");
        assert!(!means.contains("expired Someone"), "{means}");
    }
}
