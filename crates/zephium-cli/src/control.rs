use std::path::PathBuf;

use serde_json::Value;
use zephium_control::client::{self, Client, ClientError, ClientOptions};

use crate::{args::Channel, error::Failure, request::Call, session::Session};

pub struct Connection {
    pub channel: Channel,
    pub profile: Option<String>,
    pub grant: Option<PathBuf>,
}

impl Connection {
    fn options(self) -> ClientOptions {
        ClientOptions {
            identifier: self.channel.identifier().into(),
            profile: self.profile,
            grant: self.grant,
            name: self.channel.command().into(),
            version: crate::args::VERSION.into(),
        }
    }

    pub async fn connect(self, on_pairing: impl FnOnce()) -> Result<Connected, Failure> {
        let command = self.channel.command();
        let client = Client::connect(self.options(), on_pairing)
            .await
            .map_err(|error| failure(error, command))?;
        Ok(Connected { client, command })
    }

    pub async fn open(self, target: Value) -> Result<Value, Failure> {
        let command = self.channel.command();
        client::open(self.options(), target)
            .await
            .map_err(|error| failure(error, command))
    }

    pub async fn mcp(self) -> Result<(), Failure> {
        let command = self.channel.command();
        zephium_control::mcp::serve_stdio(self.options())
            .await
            .map_err(|error| failure(error, command))
    }
}

pub struct Connected {
    client: Client,
    command: &'static str,
}

impl Session for Connected {
    async fn call(&mut self, call: Call) -> Result<Value, Failure> {
        self.client
            .call(call.action, call.params)
            .await
            .map_err(|error| failure(error, self.command))
    }

    async fn subscribe(&mut self, topics: Vec<String>) -> Result<(), Failure> {
        self.client
            .subscribe(topics)
            .await
            .map_err(|error| failure(error, self.command))
    }

    async fn next_event(&mut self) -> Result<Option<Value>, Failure> {
        self.client
            .next_event()
            .await
            .map_err(|error| failure(error, self.command))
    }
}

fn failure(error: ClientError, command: &str) -> Failure {
    match error {
        ClientError::NotRunning => Failure::offline(command),
        ClientError::UntrustedEndpoint => {
            Failure::new(3, "Something else is listening where Zephium should be.")
        }
        ClientError::Refused { reason, data, .. } => Failure::refusal(&reason, &data),
        ClientError::InvalidGrant => Failure::new(
            4,
            "The session grant could not be used. Check access in Zephium.",
        ),
        _ => Failure::new(
            1,
            "The connection to Zephium failed. Open Zephium and try again.",
        ),
    }
}
