use crate::Error;
use reqwest::header::HeaderMap;
use std::time::UNIX_EPOCH;

pub(crate) fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok().filter(|v| v.len() <= 256)
}
#[derive(Debug, Default)]
pub struct Rate {
    pub remaining: Option<u32>,
    pub limit: Option<u32>,
    pub reset_ms: Option<i64>,
    pub resume_ms: i64,
}

impl Rate {
    pub fn slow(&self) -> bool {
        matches!((self.remaining,self.limit),(Some(left),Some(max)) if u64::from(left)*10<u64::from(max))
    }
    pub(crate) fn observe(
        &mut self,
        status: u16,
        headers: &HeaderMap,
        now: i64,
    ) -> Result<(), Error> {
        if let Some(n) = header(headers, "x-ratelimit-remaining").and_then(|v| v.parse().ok()) {
            self.remaining = Some(n);
            self.limit = header(headers, "x-ratelimit-limit").and_then(|v| v.parse().ok());
        }
        let reset = header(headers, "x-ratelimit-reset")
            .and_then(|v| v.parse::<i64>().ok())
            .and_then(|s| s.checked_mul(1000));
        if reset.is_some() {
            self.reset_ms = reset;
        }
        let retry = header(headers, "retry-after").and_then(|v| {
            v.parse::<u32>()
                .ok()
                .map(|s| now.saturating_add(i64::from(s) * 1000))
                .or_else(|| {
                    let d = httpdate::parse_http_date(v)
                        .ok()?
                        .duration_since(UNIX_EPOCH)
                        .ok()?;
                    i64::try_from(d.as_millis()).ok()
                })
        });
        match status {
            200..=299 | 304 => Ok(()),
            401 => Err(Error::SignedOut),
            429 | 403 if status == 429 || retry.is_some() || reset.is_some() => {
                self.resume_ms = retry
                    .into_iter()
                    .chain(reset)
                    .max()
                    .unwrap_or(now.saturating_add(60_000))
                    .max(now.saturating_add(1000));
                Err(Error::Rate(self.resume_ms))
            }
            403 => Err(Error::Forbidden),
            404 | 410 => Err(Error::NotFound),
            500..=599 => Err(Error::Unavailable),
            _ => Err(Error::Invalid),
        }
    }
}
