use crate::{valid_url, Error, Reason, Step, Workflow};
use url::{form_urlencoded, Url};

fn tracking(name: &str) -> bool {
    name.starts_with("utm_")
        || matches!(
            name,
            "gclid"
                | "dclid"
                | "fbclid"
                | "msclkid"
                | "mc_cid"
                | "mc_eid"
                | "_ga"
                | "igshid"
                | "gbraid"
                | "wbraid"
        )
}

fn secret_name(name: &str) -> bool {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|part| {
            matches!(
                part,
                "token"
                    | "code"
                    | "key"
                    | "sig"
                    | "signature"
                    | "session"
                    | "sessionid"
                    | "password"
                    | "passwd"
                    | "pwd"
                    | "secret"
                    | "auth"
                    | "authorization"
                    | "credential"
                    | "apikey"
                    | "accesskey"
                    | "accesstoken"
                    | "refreshtoken"
                    | "idtoken"
                    | "otp"
                    | "jwt"
            )
        })
}

fn opaque(value: &str) -> bool {
    value
        .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/')))
        .any(|s| {
            let b = s.as_bytes();
            b.len() >= 24
                && (b.iter().all(u8::is_ascii_hexdigit)
                    || (b.iter().filter(|c| c.is_ascii_digit()).count() >= 2
                        && b.iter().any(u8::is_ascii_alphabetic)
                        && !s.split(['-', '_']).any(|part| {
                            part.len() >= 3 && part.bytes().all(|c| c.is_ascii_alphabetic())
                        }))
                    || (b.len() >= 32
                        && b.iter().filter(|c| c.is_ascii_uppercase()).count() >= 5
                        && b.iter().any(u8::is_ascii_lowercase)))
        })
}

// Inspect decoded names and values, but keep the exact encoding, order and
// duplicates of filters. Re-encoding a search can change its meaning.
fn filtered(raw: &str) -> Result<String, Error> {
    let mut keep = Vec::new();
    for pair in raw.split('&') {
        if let Some((name, value)) = form_urlencoded::parse(pair.as_bytes()).next() {
            let lower = name.to_ascii_lowercase();
            if tracking(&lower) {
                continue;
            }
            if secret_name(&lower)
                || opaque(&name)
                || opaque(&value)
                || value
                    .to_ascii_lowercase()
                    .split(['?', '&', '#', ';'])
                    .any(|s| s.split_once('=').is_some_and(|(key, _)| secret_name(key)))
            {
                return Err(Reason::SecretAddress.into());
            }
        }
        keep.push(pair);
    }
    Ok(keep.join("&"))
}

pub(crate) fn address(raw: &str) -> Result<String, Error> {
    if raw.len() > 8192 {
        return Err(Reason::InvalidAddress.into());
    }
    let mut url = Url::parse(raw).map_err(|_| Reason::InvalidAddress)?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Reason::SecretAddress.into());
    }
    if !valid_url(raw) || !matches!(url.scheme(), "http" | "https") {
        return Err(Reason::InvalidAddress.into());
    }
    for segment in url.path().split('/') {
        for (k, v) in form_urlencoded::parse(segment.as_bytes()) {
            // Documents, commits and boards carry long ids in their path.
            if !v.is_empty() && secret_name(&k.to_ascii_lowercase()) {
                return Err(Reason::SecretAddress.into());
            }
        }
    }
    if let Some(query) = url.query() {
        let clean = filtered(query)?;
        url.set_query((!clean.is_empty()).then_some(&clean));
    }
    if let Some(fragment) = url.fragment() {
        let (prefix, pairs) = fragment
            .split_once('?')
            .map_or(("", fragment), |(p, q)| (&fragment[..=p.len()], q));
        if opaque(prefix) {
            return Err(Reason::SecretAddress.into());
        }
        let clean = if pairs.contains('=') {
            filtered(pairs)?
        } else {
            if form_urlencoded::parse(pairs.as_bytes()).any(|(s, _)| opaque(&s)) {
                return Err(Reason::SecretAddress.into());
            }
            pairs.to_owned()
        };
        let hash = format!("{prefix}{clean}");
        url.set_fragment((!hash.is_empty()).then_some(&hash));
    }
    if url.as_str().len() > 8192 {
        return Err(Reason::InvalidAddress.into());
    }
    Ok(url.into())
}

// Edited definitions can enter without going through the picker.
pub(crate) fn sanitize(w: &mut Workflow) -> Result<(), Error> {
    for (index, step) in w.steps.iter_mut().enumerate() {
        let url = match step {
            Step::Visit(url) | Step::Open { url, .. } | Step::Ask { url, .. } => url,
            Step::Action { at, .. } | Step::Read(at) => &mut at.url,
            Step::Instruction(_) => continue,
        };
        *url = address(url).map_err(|e| e.at(index))?;
    }
    for c in &mut w.collects {
        c.at.url = address(&c.at.url)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visits_preserve_filters_but_never_persist_credentials() {
        let base = "https://site.example/@team/send/reset/%E6%9D%B1%E4%BA%AC";
        let wanted = format!("{base}?q=is%3Aopen+label%3Abug&q=two#section");
        assert_eq!(
            address(&format!(
                "{base}?utm_source=x&q=is%3Aopen+label%3Abug&fbclid=1&q=two#section"
            )),
            Ok(wanted)
        );
        let document = "https://docs.example/document/d/1a5J6Y3gd9DKH4KlLiusvCZX22X1j8/edit";
        assert_eq!(address(document), Ok(document.into()));
        for tail in [
            "?%74oken=a",
            "?access_token=a",
            "?code=1",
            "?apiKey=x",
            "?sig=x",
            "#session=x",
            "?password=a",
            "#/search?%73ession=abc",
            "?next=%2Fapp%3Ftoken%3Dsecret",
            "?q=ab6759a98e69f7cadda941b10e15d8f6",
        ] {
            assert_eq!(
                address(&format!("{base}{tail}")).map_err(|e| e.at(3)),
                Err(Error::Step {
                    index: 3,
                    why: Reason::SecretAddress
                })
            );
        }
    }
}
