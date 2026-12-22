use crate::{
    catalog::Name,
    ports::{ClientKind, Profile},
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    io::{self, Write},
};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

pub const PROTOCOL: u32 = 2;
pub const REQUEST_BYTES: usize = 1024 * 1024;
pub const RESPONSE_BYTES: usize = 4 * 1024 * 1024;

/// Why a command did not happen, and what to do next. These words go to
/// another model as they are, so nothing a page or a person wrote belongs here.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case", deny_unknown_fields)]
pub enum Error {
    Unauthorized,
    Scope,
    Bound,
    Declined,
    Unanswered,
    NotFound,
    /// More than one thing ends in these letters.
    Ambiguous {
        ids: Vec<String>,
    },
    Invalid,
    Say {
        words: String,
    },
    Conflict,
    Stopped,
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
    pub fn say(words: impl Into<String>) -> Self {
        Self::Say {
            words: words.into(),
        }
    }
    pub fn message(&self) -> Cow<'static, str> {
        Cow::Borrowed(match self {
            Self::Unauthorized => {
                "The person took this program's access away. Tell them if you still need it."
            }
            Self::Scope => {
                "The person lets you look here, not work. They can change that in Zephium's Settings, under Connections."
            }
            Self::Bound => "That is outside what you were let into.",
            Self::Declined => "The person said no. Don't ask again. Go on without it or tell them what you need.",
            Self::Unanswered => "Nobody answered in Zephium. Tell the person a question is waiting there, then try again.",
            Self::NotFound => "Nothing here has that id. look shows what there is.",
            Self::Ambiguous { ids } => {
                return format!(
                    "More than one thing here ends like that. Use one of these: {}.",
                    ids.join(", ")
                )
                .into()
            }
            Self::Invalid => "Zephium can't use that. Check the command's help.",
            Self::Say { words } => return words.clone().into(),
            Self::Conflict => "That changed while you worked on it. Read it again, then try again.",
            Self::Stopped => "The person stopped this. Don't start it again unless they ask you to.",
            Self::RateLimited { retry_ms } => {
                return format!(
                    "Too fast. Try again in {} s.",
                    retry_ms.div_ceil(1000).max(1)
                )
                .into()
            }
            Self::TooLarge => "That is too much at once. Ask for less.",
            Self::Busy => "Zephium is busy. Try again in a moment.",
            Self::Unavailable => "That didn't work. Try again once; if it fails again, tell the person.",
            Self::Private => "Zephium keeps that to itself: it holds something private.",
            Self::ProfileClosed => "That profile isn't open in Zephium. Ask the person to open it.",
            Self::Upgrade => "The app and this command are from different versions. Ask the person to update Zephium.",
        })
    }
    /// One word for the record. Never what was asked for.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::Scope => "scope",
            Self::Bound => "bound",
            Self::Declined => "declined",
            Self::Unanswered => "unanswered",
            Self::NotFound => "not_found",
            Self::Ambiguous { .. } => "ambiguous",
            Self::Invalid | Self::Say { .. } => "invalid",
            Self::Conflict => "conflict",
            Self::Stopped => "stopped",
            Self::RateLimited { .. } => "rate_limited",
            Self::TooLarge => "too_large",
            Self::Busy => "busy",
            Self::Unavailable => "unavailable",
            Self::Private => "private",
            Self::ProfileClosed => "profile_closed",
            Self::Upgrade => "upgrade",
        }
    }
    pub fn reply(&self, id: Option<u64>) -> Value {
        json!({"jsonrpc":"2.0","id":id,"error":{
            "code": if self.code() == "invalid" { -32602 } else { -32000 },
            "message": self.message(),
            "data": self,
        }})
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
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
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    /// The name the person sees in the question.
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
/// Who this program is here and what it may do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Welcome {
    pub client: String,
    pub profile: Profile,
    pub work: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub action: Name,
    pub params: Value,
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
