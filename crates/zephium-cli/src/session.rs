use std::{ffi::OsString, io::Write, path::PathBuf};

use serde_json::Value;

use crate::{
    error::Failure,
    render::{self, Human},
    request::{self, Call, Request},
};

pub fn grant(explicit: Option<PathBuf>, env: Option<OsString>) -> Option<PathBuf> {
    explicit.or_else(|| env.map(PathBuf::from))
}

pub trait Session {
    async fn call(&mut self, call: Call) -> Result<Value, Failure>;
    async fn subscribe(&mut self, topics: Vec<String>) -> Result<(), Failure>;
    async fn next_event(&mut self) -> Result<Option<Value>, Failure>;
}

pub async fn run(
    client: &mut impl Session,
    request: Request,
    output: &Output,
    out: &mut impl Write,
    progress: &mut impl Write,
) -> Result<(), Failure> {
    let (topics, follow) = match request {
        Request::Call(call) => {
            if call.needs_confirmation() && !output.quiet {
                writeln!(progress, "Waiting for you in Zephium… (Ctrl-C cancels)")?;
            }
            let action = call.action;
            let result = client.call(call).await?;
            return output.write(action, &result, out);
        }
        Request::Watch(topics) => (topics, None),
        Request::Follow(call) => (request::follow_topics(), Some(call)),
        Request::Open(_) => unreachable!(),
    };
    client.subscribe(topics).await?;

    let session = if let Some(call) = follow {
        let snapshot = client.call(call).await?;
        Some(
            snapshot["id"]
                .as_str()
                .ok_or_else(|| Failure::new(1, "Zephium did not return a session ID."))?
                .to_owned(),
        )
    } else {
        None
    };

    while let Some(event) = client.next_event().await? {
        if session
            .as_deref()
            .is_none_or(|id| event["session"].as_str() == Some(id))
        {
            render::json(&event, out)?;
        }
    }
    Ok(())
}

pub struct Output {
    pub json: bool,
    pub quiet: bool,
    pub human: Human,
}

impl Output {
    pub fn write(&self, action: &str, result: &Value, out: &mut impl Write) -> Result<(), Failure> {
        let capture = action == "tasks.capture";
        if self.json
            || (!self.quiet && (action.starts_with("browser.") || action.starts_with("workspace.")))
        {
            render::json(if capture { &result["reading"] } else { result }, out)?;
        } else if !self.quiet {
            self.human.render(action, result, out)?;
            out.flush()?;
        }
        if capture && result.get("task").is_none() {
            return Err(Failure::usage(""));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::VecDeque;

    struct FakeServer {
        response: Option<Result<Value, Failure>>,
        calls: Vec<Call>,
        topics: Vec<String>,
        events: VecDeque<Value>,
    }

    impl FakeServer {
        fn replying(response: Result<Value, Failure>) -> Self {
            Self {
                response: Some(response),
                calls: Vec::new(),
                topics: Vec::new(),
                events: VecDeque::new(),
            }
        }
    }

    impl Session for FakeServer {
        async fn call(&mut self, call: Call) -> Result<Value, Failure> {
            self.calls.push(call);
            self.response.take().unwrap()
        }
        async fn subscribe(&mut self, topics: Vec<String>) -> Result<(), Failure> {
            self.topics = topics;
            Ok(())
        }
        async fn next_event(&mut self) -> Result<Option<Value>, Failure> {
            Ok(self.events.pop_front())
        }
    }

    fn output() -> Output {
        Output {
            json: true,
            quiet: false,
            human: Human {
                width: 80,
                color: false,
                today: "2025-12-03".parse().unwrap(),
                now: "2025-12-03T10:00:00Z".parse().unwrap(),
            },
        }
    }

    #[test]
    fn grant_precedence_and_empty_grant_refusal_path() {
        let env = Some(OsString::from("session.grant"));
        assert_eq!(
            grant(None, env.clone()),
            Some(PathBuf::from("session.grant"))
        );
        assert_eq!(
            grant(Some("explicit.grant".into()), env),
            Some(PathBuf::from("explicit.grant"))
        );
        assert_eq!(grant(None, None), None);
        assert_eq!(grant(None, Some(OsString::new())), Some(PathBuf::new()));
    }

    #[tokio::test]
    async fn call_preserves_action_result_and_confirm_refusal() {
        let result = json!({"tasks": [{"id":"7K2Q001"}],"cursor":null});
        let mut client = FakeServer::replying(Ok(result.clone()));
        let mut out = Vec::new();
        let mut progress = Vec::new();
        run(
            &mut client,
            Request::Call(Call {
                action: "tasks.list",
                params: json!({"space":"Work"}),
            }),
            &output(),
            &mut out,
            &mut progress,
        )
        .await
        .unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&out).unwrap(), result);
        assert_eq!(client.calls[0].action, "tasks.list");
        assert_eq!(client.calls[0].params, json!({"space":"Work"}));
        assert!(progress.is_empty());

        out.clear();
        let mut client =
            FakeServer::replying(Err(Failure::refusal("confirm_declined", &Value::Null)));
        let denied = run(
            &mut client,
            Request::Call(Call {
                action: "tabs.close",
                params: json!({"tab":"12AB"}),
            }),
            &output(),
            &mut out,
            &mut progress,
        )
        .await
        .unwrap_err();
        assert_eq!(denied.code, 5);
        assert!(out.is_empty());
        assert!(String::from_utf8(progress)
            .unwrap()
            .contains("Ctrl-C cancels"));
    }

    #[tokio::test]
    async fn follows_only_events_for_the_resolved_session() {
        let mut client = FakeServer::replying(Ok(json!({"id":"01J098765"})));
        let matching =
            json!({"topic":"agents","session":"01J098765","kind":"state","state":"needs_you"});
        client.events = VecDeque::from([
            json!({"topic":"agents","session":"01J012345","kind":"state"}),
            matching.clone(),
        ]);
        let mut out = Vec::new();
        run(
            &mut client,
            Request::Follow(Call {
                action: "agents.read",
                params: json!({"session":"01J098"}),
            }),
            &output(),
            &mut out,
            &mut Vec::new(),
        )
        .await
        .unwrap();
        assert_eq!(client.topics, ["agents"]);
        assert_eq!(client.calls[0].params, json!({"session":"01J098"}));
        assert_eq!(serde_json::from_slice::<Value>(&out).unwrap(), matching);
    }
}

#[cfg(test)]
mod capture_output_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn capture_prints_reading_and_returns_usage_for_ambiguity() {
        let human = Human {
            width: 100,
            color: false,
            today: "2026-11-29".parse().unwrap(),
            now: "2026-11-29T12:00:00Z".parse().unwrap(),
        };
        let mut output = Output {
            json: false,
            quiet: false,
            human,
        };
        let mut out = Vec::new();
        let reading = json!({"title":"Reply to the sponsor","area":"1234","area_name":"YouTube","date":"2026-11-30"});
        output
            .write(
                "tasks.capture",
                &json!({"task":{},"reading":reading}),
                &mut out,
            )
            .unwrap();
        assert_eq!(
            out,
            b"Added \"Reply to the sponsor\" to YouTube \xc2\xb7 Tomorrow\n"
        );

        let reading = json!({"title":"Draft","ambiguities":[{"candidates":[{"label":"Work Media","id":"7K2Q"}]}]});
        let result = json!({"reading":reading});
        out.clear();
        let error = output
            .write("tasks.capture", &result, &mut out)
            .unwrap_err();
        assert_eq!(error.code, 2);
        assert!(String::from_utf8(out)
            .unwrap()
            .contains("Work Media · 7K2Q"));

        output.json = true;
        let mut out = Vec::new();
        let error = output
            .write("tasks.capture", &result, &mut out)
            .unwrap_err();
        assert_eq!(error.code, 2);
        assert_eq!(serde_json::from_slice::<Value>(&out).unwrap(), reading);
    }
}
