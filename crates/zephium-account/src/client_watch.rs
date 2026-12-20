use super::*;

pub enum WatchCall {
    List,
    Create(String, Value),
    Change(String, Value),
    Delete(String),
    Findings(u64),
    Seen(u64, bool),
}

impl Client {
    pub async fn watches(
        &self,
        token: &AccountToken,
        call: WatchCall,
    ) -> Result<Value, AccountError> {
        let mut headers = HeaderMap::new();
        let base = "/v1/watches";
        let target = |id: String| {
            if id.len() != 36 || !id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
                return Err(AccountError::Invalid);
            }
            Ok(self.origin.join(&format!("{base}/{id}")))
        };
        let (method, url, body) = match call {
            WatchCall::List => (Method::GET, self.origin.join(base), None),
            WatchCall::Create(key, body) => {
                headers.insert(
                    "idempotency-key",
                    HeaderValue::from_str(&key).map_err(|_| AccountError::Invalid)?,
                );
                (Method::POST, self.origin.join(base), Some(body))
            }
            WatchCall::Change(id, body) => (Method::PATCH, target(id)?, Some(body)),
            WatchCall::Delete(id) => (Method::DELETE, target(id)?, None),
            WatchCall::Findings(cursor) => {
                let mut url = self.origin.join(&format!("{base}/findings"));
                url.query_pairs_mut()
                    .append_pair("cursor", &cursor.to_string());
                (Method::GET, url, None)
            }
            WatchCall::Seen(id, ignore) => {
                let action = if ignore { "ignore" } else { "seen" };
                (
                    Method::POST,
                    self.origin.join(&format!("{base}/findings/{id}/{action}")),
                    None,
                )
            }
        };
        if let Some(value) = &body
            && value.to_string().len() > 8192
        {
            return Err(AccountError::Invalid);
        }
        let reply = self.send(method, url, Some(token), body, headers).await?;
        if reply.status == StatusCode::NO_CONTENT {
            return Ok(Value::Null);
        }
        let value: Value =
            serde_json::from_slice(&reply.body).map_err(|_| AccountError::Protocol)?;
        if value["schema_version"] != 1 {
            return Err(AccountError::Protocol);
        }
        Ok(value)
    }
}
