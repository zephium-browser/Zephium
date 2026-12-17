use super::*;
use serde_json::{json, Value};

fn payload() -> Value {
    json!({"kind":"create","draft":{"name":"Watch releases","enabled":true,"trigger":{"version":"v1","trigger":{"kind":"page_change","url":"https://example.com/releases","selector":"#stable","threshold":10}},"recipe":{"version":"v1","instruction":"Summarize changes","desk":WorkEnvironmentId::from(1)},"location":"local","grants":[]}})
}
fn draft() -> AutomationDraft {
    let AutomationCall::Create { draft } = serde_json::from_value(payload()).unwrap() else {
        panic!()
    };
    draft
}
#[test]
fn ipc_rejects_malformed_and_privileged_fields() {
    for (pointer, value) in [
        ("/draft/recipe/version", json!("v2")),
        ("/draft/recipe/desk", json!("bad")),
        ("/draft/trigger/trigger/kind", json!("arbitrary")),
        ("/draft/trigger/trigger/threshold", json!(-1)),
    ] {
        let mut p = payload();
        *p.pointer_mut(pointer).unwrap() = value;
        assert!(serde_json::from_value::<AutomationCall>(p).is_err());
    }
    for key in ["id", "area", "owner", "output", "revision"] {
        let mut p = payload();
        p["draft"][key] = json!("override");
        assert!(serde_json::from_value::<AutomationCall>(p).is_err());
    }
    for (pointer, value) in [
        ("/draft/name", json!("x".repeat(161))),
        ("/draft/recipe/instruction", json!("x".repeat(4097))),
        (
            "/draft/trigger/trigger/url",
            json!("https://user:pass@example.com"),
        ),
        ("/draft/trigger/trigger/selector", json!("x".repeat(129))),
        ("/draft/trigger/trigger/threshold", json!(101)),
        (
            "/draft/grants",
            json!(vec![
                json!({"origin":"https://example.com","scope":"signed_in_read"});
                17
            ]),
        ),
    ] {
        let mut p = payload();
        *p.pointer_mut(pointer).unwrap() = value;
        assert!(!serde_json::from_value::<AutomationCall>(p).unwrap().valid());
    }
    let mut p = payload();
    p["draft"]["grants"] = json!([{"origin":"https://example.com","scope":"send"}]);
    assert!(serde_json::from_value::<AutomationCall>(p).is_err());
}

#[test]
fn site_grants_are_exact_and_never_approve_outward_effects() {
    let mut d = draft();
    assert!(d.validate());
    assert_eq!(
        d.authorize("https://example.com/path", Access::PublicRead),
        Ok(())
    );
    assert_eq!(
        d.authorize("https://example.com/path", Access::SignedInRead),
        Err(AutomationRefusal::GrantRequired)
    );
    d.grants.push(AutomationGrant {
        origin: "https://example.com".into(),
        scope: AutomationScope::SignedInRead,
    });
    assert!(d.validate());
    assert!(d
        .authorize("https://example.com/path", Access::SignedInRead)
        .is_ok());
    for site in [
        "https://sub.example.com",
        "https://example.com.evil.com",
        "https://example.com:8443",
    ] {
        assert_eq!(
            d.authorize(site, Access::PublicRead),
            Err(AutomationRefusal::GrantRequired)
        );
        assert_eq!(
            d.authorize(site, Access::SignedInRead),
            Err(AutomationRefusal::GrantRequired)
        );
    }
    for action in [Access::Outward, Access::Irreversible] {
        assert_eq!(
            d.authorize("https://example.com", action),
            Err(AutomationRefusal::ApprovalRequired)
        );
    }
    assert_eq!(
        d.authorize("file:///example.com", Access::PublicRead),
        Err(AutomationRefusal::Invalid)
    );
    d.grants.push(AutomationGrant {
        origin: "https://private.example.com".into(),
        scope: AutomationScope::SignedInRead,
    });
    assert_eq!(
        d.authorize("https://private.example.com/", Access::PublicRead),
        Err(AutomationRefusal::GrantRequired)
    );
    d.grants.push(d.grants[0].clone());
    assert!(!d.validate());
}
#[test]
fn reserved_triggers_and_location_survive_but_refuse_execution() {
    let mut d = draft();
    for trigger in [
        TriggerV1::Mail,
        TriggerV1::Calendar,
        TriggerV1::Github,
        TriggerV1::SiteOpen,
        TriggerV1::NewResults {
            query: "work".into(),
            engine: SearchEngine::Bing,
        },
    ] {
        d.trigger = AutomationTrigger::V1(trigger);
        assert!(d.validate());
        assert_eq!(d.runnable(), Err(AutomationRefusal::TriggerUnavailable));
    }
    d.location = RunLocation::Cloud;
    assert_eq!(d.runnable(), Err(AutomationRefusal::CloudUnavailable));
    d.enabled = false;
    assert_eq!(d.runnable(), Err(AutomationRefusal::Disabled));
    for (hour, minute, weekdays) in [
        (24, 0, vec![]),
        (0, 60, vec![]),
        (10, 15, vec![1, 1]),
        (10, 15, vec![8]),
    ] {
        d.trigger = AutomationTrigger::V1(TriggerV1::Schedule {
            hour,
            minute,
            weekdays,
        });
        assert!(!d.validate());
    }
}
