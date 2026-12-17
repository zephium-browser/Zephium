use crate::{
    catalog::{types::Profile, Name},
    ports::ClientKind,
    ScopeSet,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{self, Write};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

pub const PROTOCOL: u32 = 1;
pub const REQUEST_BYTES: usize = 1024 * 1024;
pub const RESPONSE_BYTES: usize = 4 * 1024 * 1024;
pub const MCP_TEXT: usize = 64 * 1024;
pub const MCP_STRUCTURED: usize = 256 * 1024;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case", deny_unknown_fields)]
pub enum Error {
    Unauthorized,
    Scope,
    Bound,
    #[serde(rename = "bound", skip_deserializing)]
    TaskDone,
    ConfirmDeclined,
    ConfirmTimeout,
    NotFound,
    Ambiguous {
        candidates: Vec<String>,
    },
    Invalid,
    Conflict,
    TakenOver,
    RateLimited {
        retry_ms: u64,
    },
    TooLarge,
    Busy,
    Unavailable,
    Private,
    ProfileClosed,
    Upgrade,
}
impl Error {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Unauthorized => "Unauthorized.",
            Self::Scope => "The client lacks the required scope.",
            Self::TaskDone => "Only you can mark a task done",
            Self::Bound => "Outside the session grant.",
            Self::ConfirmDeclined => "Declined in Zephium",
            Self::ConfirmTimeout => "The request expired.",
            Self::NotFound => "Not found.",
            Self::Ambiguous { .. } => "The identifier is ambiguous.",
            Self::Invalid => "Invalid request.",
            Self::Conflict => "The revision has changed.",
            Self::TakenOver => "The person took over this tab.",
            Self::RateLimited { .. } => "Rate limited.",
            Self::TooLarge => "The message is too large.",
            Self::Busy => "Zephium is busy.",
            Self::Unavailable => "Unavailable.",
            Self::Private => "Private profile.",
            Self::ProfileClosed => "The profile is closed.",
            Self::Upgrade => "Unsupported protocol version.",
        }
    }
    pub fn reply(&self, id: Option<u64>) -> Value {
        let data = match self {
            Self::TaskDone => json!(Self::Bound),
            Self::Ambiguous { candidates } => {
                let ids: Vec<_> = candidates
                    .iter()
                    .filter(|id| id.len() == 26 && ulid::Ulid::from_string(id).is_ok())
                    .take(100)
                    .collect();
                json!({"reason":"ambiguous","candidates":ids})
            }
            _ => json!(self),
        };
        json!({"jsonrpc":"2.0","id":id,"error":{"code": if *self==Self::Invalid {-32602} else {-32000},"message":self.message(),"data":data}})
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}
impl std::error::Error for Error {}

#[derive(Serialize, Deserialize)]
pub enum Version {
    #[serde(rename = "2.0")]
    Two,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub jsonrpc: Version,
    pub id: u64,
    pub method: String,
    pub params: Value,
}
#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum Incoming {
    Request(Request),
    Cancel(CancelNotification),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CancelNotification {
    #[serde(rename = "jsonrpc")]
    _version: Version,
    #[serde(rename = "method")]
    _method: CancelMethod,
    pub params: CancelParams,
}
#[derive(Deserialize)]
enum CancelMethod {
    #[serde(rename = "cancel")]
    Cancel,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CancelParams {
    pub id: u64,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientInfo {
    pub kind: ClientKind,
    pub name: String,
    pub version: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairKind {
    Cli,
    Mcp,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    pub kind: PairKind,
    pub name: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hello {
    pub protocol: u32,
    pub client: ClientInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<crate::auth::Token>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pair: Option<Pair>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HelloResult {
    pub client: String,
    pub profile: Profile,
    pub scopes: ScopeSet,
    #[serde(default)]
    pub permission_tool: bool,
    pub limits: Limits,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub workspace: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub request_bytes: usize,
    pub response_bytes: usize,
    pub in_flight: u32,
    pub calls_per_second: u32,
    pub writes_per_second: u32,
    pub burst: u32,
    pub search_per_minute: u32,
    pub pages_per_minute: u32,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            request_bytes: REQUEST_BYTES,
            response_bytes: RESPONSE_BYTES,
            in_flight: 8,
            calls_per_second: 20,
            writes_per_second: 5,
            burst: 40,
            search_per_minute: 6,
            pages_per_minute: 30,
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub action: Name,
    pub params: Value,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    Tasks,
    Agents,
    Needs,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subscribe {
    pub topics: Vec<Topic>,
}
#[derive(Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Permission {
    pub tool_name: crate::catalog::types::Title,
    pub input: serde_json::Map<String, Value>,
    pub tool_use_id: Option<crate::catalog::types::Title>,
}

pub fn decode<T: DeserializeOwned>(v: Value) -> Result<T, Error> {
    serde_json::from_value(v).map_err(|_| Error::Invalid)
}
pub fn reply(id: u64, result: Result<Value, Error>) -> Value {
    match result {
        Ok(v) => json!({"jsonrpc":"2.0","id":id,"result":v}),
        Err(e) => e.reply(Some(id)),
    }
}
pub struct Lines<R> {
    reader: R,
    pending: Vec<u8>,
    limit: usize,
}
impl<R: AsyncBufRead + Unpin> Lines<R> {
    pub fn new(reader: R, limit: usize) -> Self {
        Self {
            reader,
            pending: Vec::new(),
            limit,
        }
    }
    #[cfg(windows)]
    pub(crate) async fn peer_closed(mut self) {
        while let Ok(bytes) = self.reader.fill_buf().await {
            let count = bytes.len();
            if count == 0 {
                break;
            }
            self.reader.consume(count);
            tokio::task::consume_budget().await;
        }
    }
    pub async fn next<T: DeserializeOwned>(&mut self) -> Result<Option<T>, Error> {
        loop {
            let bytes = self
                .reader
                .fill_buf()
                .await
                .map_err(|_| Error::Unavailable)?;
            if bytes.is_empty() {
                return if self.pending.is_empty() {
                    Ok(None)
                } else {
                    Err(Error::Invalid)
                };
            }
            let newline = bytes.iter().position(|&b| b == b'\n');
            let count = newline.map_or(bytes.len(), |n| n + 1);
            if count > self.limit - self.pending.len() {
                return Err(Error::TooLarge);
            }
            self.pending.extend_from_slice(&bytes[..count]);
            self.reader.consume(count);
            if newline.is_some() {
                let raw = std::mem::take(&mut self.pending);
                return serde_json::from_slice(&raw)
                    .map(Some)
                    .map_err(|_| Error::Invalid);
            }
        }
    }
}
struct Bounded {
    bytes: Vec<u8>,
    limit: usize,
}
impl Write for Bounded {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if b.len() > self.limit - self.bytes.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.bytes.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
pub(crate) fn encode(v: &impl Serialize, limit: usize) -> Result<Vec<u8>, Error> {
    let mut out = Bounded {
        bytes: Vec::new(),
        limit,
    };
    serde_json::to_writer(&mut out, v).map_err(|_| Error::TooLarge)?;
    Ok(out.bytes)
}
pub async fn send<W: AsyncWrite + Unpin>(
    w: &mut W,
    v: &impl Serialize,
    limit: usize,
) -> Result<(), Error> {
    let mut bytes = encode(v, limit.checked_sub(1).ok_or(Error::TooLarge)?)?;
    bytes.push(b'\n');
    w.write_all(&bytes).await.map_err(|_| Error::Unavailable)?;
    w.flush().await.map_err(|_| Error::Unavailable)
}
