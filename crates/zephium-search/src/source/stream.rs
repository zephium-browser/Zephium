use crate::*;
use serde::Deserialize;
use zephium_core::product::bounded;

const FRAME: usize = 512 * 1024;

#[derive(Deserialize)]
struct Start {
    search: String,
    expect: Vec<Kind>,
}
#[derive(Deserialize)]
pub(super) struct Items {
    pub part: Kind,
    items: Vec<Item>,
    more: Option<String>,
}
#[derive(Deserialize)]
struct Failed {
    part: Kind,
    retry: bool,
}
#[derive(Deserialize)]
struct Done {
    cost: serde_json::Value,
}

pub(super) fn json<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    if bytes.len() > FRAME {
        return Err(Error::Limit);
    }
    serde_json::from_slice(bytes).map_err(|_| Error::Protocol)
}

impl Items {
    pub fn apply(self, subject: &mut Subject) -> Result<()> {
        if self.items.len() > 128 || self.more.as_deref().is_some_and(|s| !bounded(s, 2048)) {
            return Err(Error::Limit);
        }
        if self.items.iter().any(|i| i.kind != self.part) {
            return Err(Error::Protocol);
        }
        let start = subject
            .hits()
            .iter()
            .flat_map(Hit::records)
            .filter(|r| r.part == self.part)
            .count();
        let records = self
            .items
            .into_iter()
            .enumerate()
            .map(|(i, item)| Record {
                source: FromSource::Server,
                rank: start + i + 1,
                part: self.part,
                item,
                evidence: Evidence::Ranked,
            })
            .collect();
        subject.append(records)?;
        if let Some(cursor) = self.more {
            subject.cursors.insert(self.part, cursor);
        } else {
            subject.cursors.remove(&self.part);
        }
        subject.failed.remove(&self.part);
        Ok(())
    }
}

pub(super) struct Stream {
    subject: Subject,
    search: Option<String>,
    bytes: usize,
    frames: usize,
    line: Vec<u8>,
    event: String,
    data: Vec<u8>,
    cr: bool,
    started: bool,
    done: bool,
}

impl Stream {
    pub fn new(request: Request) -> Result<Self> {
        Ok(Self {
            subject: Subject::new(request)?,
            search: None,
            bytes: 0,
            frames: 0,
            line: vec![],
            event: String::new(),
            data: vec![],
            cr: false,
            started: false,
            done: false,
        })
    }

    pub fn push(&mut self, chunk: &[u8], publish: &mut impl FnMut(&Subject)) -> Result<bool> {
        if chunk.len() > MAX_BYTES - self.bytes {
            return Err(Error::Limit);
        }
        self.bytes += chunk.len();
        for &b in chunk {
            if self.cr && b == b'\n' {
                self.cr = false;
                continue;
            }
            self.cr = b == b'\r';
            if !matches!(b, b'\r' | b'\n') {
                if self.line.len() >= FRAME {
                    return Err(Error::Limit);
                }
                self.line.push(b);
                continue;
            }
            // One byte order mark may open the stream.
            if !std::mem::replace(&mut self.started, true) && self.line.starts_with(b"\xef\xbb\xbf")
            {
                self.line.drain(..3);
            }
            if self.line.is_empty() {
                if !self.data.is_empty() {
                    self.dispatch()?;
                    publish(&self.subject);
                    self.data.clear();
                }
                self.event.clear();
                continue;
            }
            let line = std::str::from_utf8(&self.line).map_err(|_| Error::Protocol)?;
            let (field, value) = line.split_once(':').unwrap_or((line, ""));
            let value = value.strip_prefix(' ').unwrap_or(value);
            match field {
                "event" if value.len() <= 32 => self.event = value.to_owned(),
                "data" => {
                    if self.data.len() + value.len() + 1 > FRAME {
                        return Err(Error::Limit);
                    }
                    self.data.extend_from_slice(value.as_bytes());
                    self.data.push(b'\n');
                }
                "event" => return Err(Error::Limit),
                _ => {}
            }
            self.line.clear();
        }
        Ok(self.done)
    }

    fn dispatch(&mut self) -> Result<()> {
        if self.done || self.search.is_none() != (self.event == "start") {
            return Err(Error::Protocol);
        }
        self.frames += 1;
        if self.frames > 1024 {
            return Err(Error::Limit);
        }
        match self.event.as_str() {
            "start" => {
                let Start { search, expect } = json(&self.data)?;
                if !bounded(&search, 256) || expect.len() > 13 {
                    return Err(Error::Protocol);
                }
                self.search = Some(search);
                self.subject.expected = expect;
            }
            "items" => json::<Items>(&self.data)?.apply(&mut self.subject)?,
            "part_failed" => {
                let Failed { part, retry } = json(&self.data)?;
                self.subject.failed.insert(part, retry);
            }
            "entity" => {
                let entity: Entity = json(&self.data)?;
                if self.subject.entity.is_some() || !entity.valid() {
                    return Err(Error::Protocol);
                }
                self.subject.entity_at = self.subject.hits().len();
                self.subject.entity = Some(entity);
            }
            "done" => {
                let done: Done = json(&self.data)?;
                if !done.cost.is_object() {
                    return Err(Error::Protocol);
                }
                self.subject.cost = Some(done.cost);
                self.done = true;
            }
            _ => return Err(Error::Protocol),
        }
        Ok(())
    }

    pub fn finish(self) -> Result<(Subject, String)> {
        if !self.done {
            return Err(Error::Protocol);
        }
        Ok((self.subject, self.search.ok_or(Error::Protocol)?))
    }
}

/// Read the same byte stream as the live transport, without network access.
pub fn replay<'a>(
    request: Request,
    chunks: impl IntoIterator<Item = &'a [u8]>,
    mut publish: impl FnMut(&Subject),
) -> Result<Subject> {
    let mut stream = Stream::new(request)?;
    for chunk in chunks {
        stream.push(chunk, &mut publish)?;
    }
    Ok(stream.finish()?.0)
}
