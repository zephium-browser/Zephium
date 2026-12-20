//! Only display data leaves the account client. The OS vault is never queried
//! on a temporary profile or from the foreground thread.
use crate::account::card_session;
use std::sync::Arc;
use zephium_account::AccountError;
use zephium_store::SqliteStore;

pub enum Request {
    Read,
    SignOut,
    Revoke(String),
    Payment,
    Models,
}
pub struct Device {
    pub id: String,
    pub name: String,
    pub current: bool,
}
pub struct Summary {
    pub person: String,
    pub email: String,
    pub plan: Option<String>,
    pub usage: Option<String>,
    pub devices: Option<Vec<Device>>,
    pub billing: bool,
    pub paid: bool,
}
pub enum Reply {
    Out,
    In(Summary),
    Payment(url::Url),
    Models(Vec<Model>),
}
pub struct Model {
    pub id: String,
    pub name: String,
    pub thinks: bool,
}
fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(160)
        .collect()
}
fn usage(u: &zephium_account::wire::Usage) -> Option<String> {
    let used = u.allowance.used_units.as_deref()?.parse::<u64>().ok()?;
    let scale = u.credit_units()?;
    let amount = |n: u64| {
        let hundredths = u128::from(n) * 100 / u128::from(scale);
        if hundredths == 0 && n > 0 {
            return "less than 0.01".to_owned();
        }
        format!("{}.{:02}", hundredths / 100, hundredths % 100)
    };
    let total = u
        .allowance
        .total_units
        .as_deref()
        .and_then(|v| v.parse().ok())
        .map(|n| format!(" of {}", amount(n)))
        .unwrap_or_default();
    let period = if u.one_time_allowance() {
        "one-time allowance"
    } else {
        "current allowance"
    };
    Some(format!(
        "{}{} credits used from your {period}.",
        amount(used),
        total
    ))
}
pub(crate) async fn request(
    store: Arc<SqliteStore>,
    request: Request,
) -> Result<Reply, AccountError> {
    let Some(hosted) = card_session(&store) else {
        return Ok(Reply::Out);
    };
    let account = &hosted.0;
    match request {
        Request::SignOut => {
            account.sign_out().await?;
            return Ok(Reply::Out);
        }
        Request::Revoke(id) => {
            if !account
                .sessions()
                .await?
                .iter()
                .any(|d| d.id == id && !d.current)
            {
                return Err(AccountError::Invalid);
            }
            account.revoke_session(&id).await?;
        }
        Request::Payment => return account.portal().await.map(Reply::Payment),
        Request::Models => {
            use zephium_core::work::model::WorkModelRole;
            let key = hosted
                .credential()
                .secret()
                .await
                .map_err(|_| AccountError::Vault)?;
            let catalog = zephium_agentic::lead::fetch_cloud_catalog(&hosted.base(), &key)
                .await
                .map_err(|_| AccountError::Unavailable)?;
            return Ok(Reply::Models(
                catalog
                    .models
                    .into_iter()
                    .filter(|r| {
                        r.available
                            && r.entry.roles.contains(&WorkModelRole::Lead)
                            && r.entry.supports.tools
                            && r.entry.id.len() <= 160
                            && !r.entry.id.starts_with(':')
                    })
                    .take(64)
                    .map(|r| Model {
                        id: r.entry.id,
                        name: clean(&r.entry.display_name),
                        thinks: r.entry.supports.reasoning,
                    })
                    .collect(),
            ));
        }
        Request::Read => {}
    }
    account.refresh(true).await?;
    let devices = match account.sessions().await {
        Ok(v) => Some(
            v.into_iter()
                .take(64)
                .map(|d| Device {
                    id: d.id,
                    name: d
                        .device
                        .as_deref()
                        .map(clean)
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "Device".into()),
                    current: d.current,
                })
                .collect(),
        ),
        Err(AccountError::SignedOut) => return Ok(Reply::Out),
        Err(_) => None,
    };
    let v = account.view();
    let profile = v.profile.ok_or(AccountError::SignedOut)?;
    let plan = account
        .plan()
        .or_else(|| v.billing.as_ref()?.subscription.plan.clone())
        .map(|s| clean(&s));
    Ok(Reply::In(Summary {
        person: profile.name.as_deref().map(clean).unwrap_or_default(),
        email: clean(&profile.email),
        plan,
        usage: v.usage.as_ref().and_then(usage),
        devices,
        billing: v.billing.as_ref().is_some_and(|b| b.sells()) && !v.custom_server,
        paid: v.billing.is_some_and(|b| b.paid),
    }))
}
