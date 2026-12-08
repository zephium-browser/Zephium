use std::{path::PathBuf, process::Command};

use serde_json::{json, Value};
use tokio::sync::broadcast;
use zephium_control::{
    catalog::Name,
    client::{Client, ConnectError, ConnectOptions},
    ports::{ClientKind, Event},
    transport::Identity,
    wire::{ClientInfo, Error, Topic},
};

use crate::{error::Failure, request::Call, session::Session};

#[derive(Clone)]
pub struct Connection {
    pub identity: Identity,
    pub profile: Option<String>,
    pub grant: Option<PathBuf>,
}

impl Connection {
    fn command(&self) -> &'static str {
        if self.identity == Identity::DEV {
            "zephium-dev"
        } else {
            "zephium"
        }
    }

    pub async fn connect(self, on_pairing: impl FnOnce()) -> Result<Connected, Failure> {
        let command = self.command();
        self.join(on_pairing).await.map_err(|e| failure(e, command))
    }

    async fn join(self, on_pairing: impl FnOnce()) -> Result<Connected, ConnectError> {
        let command = self.command();
        let options = ConnectOptions {
            identity: self.identity,
            profile: self.profile,
            client: ClientInfo {
                kind: if self.grant.is_some() {
                    ClientKind::Session
                } else {
                    ClientKind::Cli
                },
                name: command.to_owned(),
                version: crate::args::VERSION.to_owned(),
            },
            grant: self.grant,
        };
        let client = Client::connect_with_pairing(options, on_pairing).await?;
        Ok(Connected {
            client,
            events: None,
        })
    }

    async fn foreground(&self, reveal: Option<&str>) -> Result<(), Failure> {
        #[cfg(target_os = "macos")]
        let mut launch = {
            let mut command = Command::new("/usr/bin/open");
            if reveal.is_some() {
                command.arg("-n");
            }
            command.args(["-b", self.identity.identifier()]);
            if let Some(argument) = reveal {
                command.args(["--args", argument]);
            }
            command
        };
        #[cfg(windows)]
        let mut launch = {
            let exe = std::env::current_exe()?.canonicalize()?;
            let parent = exe.parent().ok_or_else(|| refused(Error::Unavailable))?;
            let dir = if parent.ends_with("bin") {
                parent.parent().ok_or_else(|| refused(Error::Unavailable))?
            } else {
                parent
            };
            let program = if crate::identity::target(None, || Ok(exe.clone()))
                .ok()
                .as_ref()
                == Some(&self.identity)
            {
                dir.join("zephium-desktop.exe")
            } else {
                let discovery = self
                    .identity
                    .control_dir()
                    .and_then(|dir| zephium_control::files::ControlFiles::open(dir, false))
                    .and_then(|files| files.discovery())
                    .map_err(|_| refused(Error::Unavailable))?;
                let _peer = zephium_control::transport::connect(self.identity.clone(), &discovery)
                    .await
                    .map_err(|_| refused(Error::Unavailable))?;
                if !crate::identity::verified_install(&discovery.exe, &self.identity) {
                    return Err(refused(Error::Unavailable));
                }
                discovery.exe
            };
            let mut command = Command::new(program);
            if let Some(argument) = reveal {
                command.arg(argument);
            }
            command
        };
        launch
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(target_os = "macos")]
        if !launch.status()?.success() {
            return Err(refused(Error::Unavailable));
        }
        #[cfg(windows)]
        launch.spawn()?;
        Ok(())
    }

    pub async fn open(self, target: Value) -> Result<Value, Failure> {
        if self.grant.is_some() {
            return Err(refused(Error::Scope));
        }
        self.foreground(None).await?;
        if target.as_object().is_none_or(|v| v.is_empty()) {
            return Ok(json!({"ok":true}));
        }
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        let c = loop {
            match self.clone().join(|| {}).await {
                Ok(c) => break c.client,
                Err(ConnectError::NotRunning) if tokio::time::Instant::now() < deadline => {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
                Err(e) => return Err(failure(e, self.command())),
            }
        };
        if let Some(tab) = target.get("tab") {
            return c
                .call(Name::TabsFocus, json!({"tab":tab}))
                .await
                .map_err(refused);
        }
        if let Some(task) = target.get("task") {
            return c
                .call(Name::DeskFocus, json!({"task":task}))
                .await
                .map_err(refused);
        }
        let status = c.call(Name::Status, json!({})).await.map_err(refused)?;
        let profile = status["profile"]
            .as_str()
            .ok_or_else(|| refused(Error::Unavailable))?;
        let space = status["space"]
            .as_str()
            .ok_or_else(|| refused(Error::Unavailable))?;
        let destination = if let Some(id) = target.get("session") {
            let row = c
                .call(Name::AgentsRead, session_lookup(id))
                .await
                .map_err(refused)?;
            c.call(Name::DeskFocus, json!({"task":row["task"]}))
                .await
                .map_err(refused)?;
            row["id"]
                .as_str()
                .ok_or_else(|| refused(Error::NotFound))?
                .to_owned()
        } else if target.get("inbox") == Some(&Value::Bool(true)) {
            "needs".into()
        } else {
            return Err(refused(Error::Invalid));
        };
        self.foreground(Some(&format!(
            "--zephium-reveal={profile}/{space}/{destination}"
        )))
        .await?;
        Ok(json!({"ok":true}))
    }

    pub fn mcp(self) -> Result<(), Failure> {
        let command = self.command();
        zephium_control::mcp::serve_stdio(self.identity, self.profile, self.grant)
            .map_err(|e| failure(e, command))
    }
}

fn session_lookup(id: &Value) -> Value {
    json!({"session":id,"last":1})
}

pub struct Connected {
    client: Client,
    events: Option<broadcast::Receiver<Event>>,
}

impl Session for Connected {
    async fn call(&mut self, call: Call) -> Result<Value, Failure> {
        let name = Name::ALL
            .iter()
            .find(|name| name.wire() == call.action)
            .ok_or_else(|| refused(Error::Invalid))?;
        self.client.call(*name, call.params).await.map_err(refused)
    }

    async fn subscribe(&mut self, topics: Vec<String>) -> Result<(), Failure> {
        let topics: Vec<Topic> =
            serde_json::from_value(json!(topics)).map_err(|_| refused(Error::Invalid))?;
        self.events = Some(self.client.subscribe(&topics).await.map_err(refused)?);
        Ok(())
    }

    async fn next_event(&mut self) -> Result<Option<Value>, Failure> {
        match self
            .events
            .as_mut()
            .ok_or_else(|| refused(Error::Invalid))?
            .recv()
            .await
        {
            Ok(event) => Ok(Some(json!(event))),
            Err(broadcast::error::RecvError::Closed) => Ok(None),
            Err(broadcast::error::RecvError::Lagged(_)) => Err(refused(Error::Busy)),
        }
    }
}

fn refused(error: Error) -> Failure {
    let data = json!(&error);
    let mut failure = Failure::refusal(data["reason"].as_str().unwrap_or("unavailable"), &data);
    failure.wire = Some(error);
    failure
}

fn failure(error: ConnectError, command: &str) -> Failure {
    match error {
        ConnectError::NotRunning => Failure::offline(command),
        ConnectError::Untrusted => {
            Failure::new(3, "Something else is listening where Zephium should be.")
        }
        ConnectError::Control(reason) => refused(reason),
    }
}

#[cfg(test)]
mod session_reveal_tests {
    use super::*;

    #[test]
    fn reveal_metadata_lookup_is_admitted_by_the_catalog() {
        assert!(Name::AgentsRead
            .parse(session_lookup(&json!("01ARZ3NDEKTSV4RRFFQ69G5FAV")))
            .is_ok());
        assert!(Name::AgentsRead.parse(session_lookup(&json!(""))).is_err());
    }
}
