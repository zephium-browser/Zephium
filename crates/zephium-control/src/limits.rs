use crate::{
    catalog::{Class, Name},
    wire::Error,
};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::time::Instant;

struct Bucket {
    capacity: u32,
    period: Duration,
    credit: u128,
    at: Instant,
}
impl Bucket {
    fn new(capacity: u32, per_token: Duration) -> Self {
        Self {
            capacity,
            period: per_token,
            credit: u128::from(capacity) * per_token.as_nanos(),
            at: Instant::now(),
        }
    }
    fn retry_ms(&mut self, now: Instant) -> u64 {
        let unit = self.period.as_nanos();
        self.credit =
            (self.credit + (now - self.at).as_nanos()).min(u128::from(self.capacity) * unit);
        self.at = now;
        unit.saturating_sub(self.credit).div_ceil(1_000_000) as u64
    }
    fn take(&mut self) {
        self.credit -= self.period.as_nanos();
    }
}
struct Client {
    connections: u8,
    confirms: u8,
    used: Instant,
    calls: Bucket,
    writes: Bucket,
    web: Bucket,
    pages: Bucket,
}
impl Default for Client {
    fn default() -> Self {
        Self {
            connections: 0,
            confirms: 0,
            used: Instant::now(),
            calls: Bucket::new(40, Duration::from_millis(50)),
            writes: Bucket::new(5, Duration::from_millis(200)),
            web: Bucket::new(6, Duration::from_secs(10)),
            pages: Bucket::new(30, Duration::from_secs(2)),
        }
    }
}
#[derive(Default)]
struct State {
    clients: HashMap<String, Client>,
    confirms: u8,
    denials: HashMap<String, VecDeque<Instant>>,
}
#[derive(Clone, Default)]
pub(crate) struct Capacity(Arc<Mutex<State>>);
pub(crate) struct Permit {
    cap: Capacity,
    id: String,
    confirm: bool,
}
impl Drop for Permit {
    fn drop(&mut self) {
        let mut s = self.cap.0.lock().unwrap();
        let c = s.clients.get_mut(&self.id).unwrap();
        c.used = Instant::now();
        if self.confirm {
            c.confirms -= 1;
            s.confirms -= 1
        } else {
            c.connections -= 1
        }
    }
}
impl Capacity {
    pub fn connect(&self, id: &str) -> Result<Permit, Error> {
        let mut s = self.0.lock().unwrap();
        let now = Instant::now();
        s.clients
            .retain(|_, c| c.connections > 0 || now - c.used < Duration::from_secs(60));
        if s.clients.len() >= 4096 && !s.clients.contains_key(id) {
            return Err(Error::Busy);
        }
        let c = s.clients.entry(id.into()).or_default();
        if c.connections >= 4 {
            return Err(Error::Busy);
        }
        c.connections += 1;
        Ok(Permit {
            cap: self.clone(),
            id: id.into(),
            confirm: false,
        })
    }
    pub fn confirm(&self, id: &str) -> Result<Permit, Error> {
        let mut s = self.0.lock().unwrap();
        if s.confirms >= 16 {
            return Err(Error::Busy);
        }
        let c = s.clients.get_mut(id).ok_or(Error::Unauthorized)?;
        if c.confirms >= 2 {
            return Err(Error::Busy);
        }
        c.confirms += 1;
        s.confirms += 1;
        Ok(Permit {
            cap: self.clone(),
            id: id.into(),
            confirm: true,
        })
    }
    pub fn rate(&self, id: &str, name: Option<Name>) -> Result<(), Error> {
        let mut s = self.0.lock().unwrap();
        let c = s.clients.get_mut(id).ok_or(Error::Unauthorized)?;
        let now = Instant::now();
        let write = name.is_some_and(|n| n.class() != Class::Read);
        let mut retry_ms = c.calls.retry_ms(now);
        if write {
            retry_ms = retry_ms.max(c.writes.retry_ms(now));
        }
        let special = match name {
            Some(Name::SearchWeb) => Some(&mut c.web),
            Some(
                Name::PagesRead
                | Name::WorkspacePage
                | Name::BrowserRead
                | Name::BrowserSnapshot
                | Name::BrowserWait
                | Name::BrowserScreenshot,
            ) => Some(&mut c.pages),
            _ => None,
        };
        if let Some(bucket) = special {
            retry_ms = retry_ms.max(bucket.retry_ms(now));
            if retry_ms == 0 {
                bucket.take();
            }
        }
        if retry_ms != 0 {
            return Err(Error::RateLimited { retry_ms });
        }
        if write {
            c.writes.take();
        }
        c.calls.take();
        c.used = now;
        Ok(())
    }
    pub fn pair(&self, key: &str) -> Result<(), Error> {
        let mut s = self.0.lock().unwrap();
        let now = Instant::now();
        let window = Duration::from_secs(600);
        s.denials.retain(|_, times| {
            if times.len() == 3 {
                return now - *times.back().unwrap() < window;
            }
            times.retain(|t| now - *t < window);
            !times.is_empty()
        });
        if s.denials.get(key).is_some_and(|t| t.len() == 3) {
            Err(Error::Unauthorized)
        } else if s.denials.len() >= 256 && !s.denials.contains_key(key) {
            Err(Error::Busy)
        } else {
            Ok(())
        }
    }
    pub fn denied(&self, key: String) {
        let now = Instant::now();
        let mut state = self.0.lock().unwrap();
        let history = state.denials.entry(key).or_default();
        history.retain(|t| now - *t < Duration::from_secs(600));
        history.push_back(now);
    }
}
