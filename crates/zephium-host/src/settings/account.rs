//! Only display data leaves the account client. The OS vault is never queried
//! on a temporary profile or from the foreground thread.
use crate::account::session;
use std::sync::Arc;
use zephium_account::AccountError;
use zephium_core::work::model::{WorkModelProvider, WorkModelReasoning};
use zephium_store::SqliteStore;

/// Only the issuing window can finish a challenge. The token stays inside Service.
#[derive(Clone)]
pub struct Challenge {
    service: Arc<zephium_account::Service>,
    owner: zephium_core::ids::WindowId,
    deletion: bool,
}
pub enum Request {
    Send(String),
    DeleteCode(String),
    Submit(Challenge, zeroize::Zeroizing<String>),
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
    pub id: String,
    pub person: String,
    pub email: String,
    pub plan: Option<String>,
    pub usage: Option<String>,
    pub devices: Option<Vec<Device>>,
    pub billing: bool,
    pub paid: bool,
}
pub enum Reply {
    Code(Challenge, u32),
    Wait(u32),
    Verified,
    Deleted,
    Out,
    In(Summary),
    Payment(url::Url),
    Models(Vec<Model>),
}
pub struct Model {
    pub id: String,
    pub name: String,
    /// Who made it.
    pub maker: WorkModelProvider,
    pub about: Option<String>,
    /// The plan that opens it, when the person has a smaller one.
    pub plan: Option<String>,
    pub recommended: bool,
    /// How hard it can be told to think, least first.
    pub levels: Vec<WorkModelReasoning>,
}
/// How a level is kept among the settings.
pub fn level(level: WorkModelReasoning) -> &'static str {
    match level {
        WorkModelReasoning::Low => "low",
        WorkModelReasoning::Medium => "medium",
        WorkModelReasoning::High => "high",
        WorkModelReasoning::XHigh => "xhigh",
        WorkModelReasoning::Max => "max",
    }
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
/// The models a service offers to answer with.
fn offered(catalog: zephium_agentic::lead::CloudCatalog) -> Vec<Model> {
    use zephium_core::work::model::WorkModelRole;
    catalog
        .models
        .into_iter()
        .filter(|r| {
            (r.available || r.plan_min.is_some())
                && r.entry.roles.contains(&WorkModelRole::Lead)
                && r.entry.supports.tools
                && r.entry.id.len() <= 160
                && !r.entry.id.starts_with(':')
        })
        .take(64)
        .map(|r| Model {
            name: clean(&r.entry.display_name),
            maker: r.upstream,
            about: r.description.as_deref().map(clean),
            plan: r.plan_min.filter(|_| !r.available).map(|p| clean(&p)),
            recommended: r.entry.recommended,
            levels: if r.entry.supports.reasoning {
                zephium_agentic::lead::models::efforts(r.upstream, &r.entry.model.model)
            } else {
                Vec::new()
            },
            id: r.entry.id,
        })
        .collect()
}

/// What the service on this computer offers. It asks for no account, as when
/// it answers.
pub(crate) async fn local_models(origin: &str) -> Option<Vec<Model>> {
    let session = zephium_agentic::lead::LeadSecret::new(
        zephium_core::ids::ResourceId::generate().to_string(),
    )
    .ok()?;
    tokio::time::timeout(
        std::time::Duration::from_secs(20),
        zephium_agentic::lead::fetch_cloud_catalog(origin, &session),
    )
    .await
    .ok()?
    .ok()
    .map(offered)
}

pub(crate) async fn request(
    store: Arc<SqliteStore>,
    window: zephium_core::ids::WindowId,
    request: Request,
) -> Result<Reply, AccountError> {
    // The vault has one session per origin. Two windows cannot replace it
    // concurrently or finish a deletion against a newly signed-in account.
    static CHANGE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _change = match request {
        Request::Read | Request::Models => None,
        _ => Some(CHANGE.try_lock().map_err(|_| AccountError::Unavailable)?),
    };
    let hosted = session(&store).ok_or(AccountError::Unavailable)?;
    let account = &hosted.0;
    match request {
        Request::Send(email) => {
            if account.signed_in() {
                return Err(AccountError::Invalid);
            }
            account.send_code(&email).await?;
            let wait = account
                .view()
                .resend_in
                .unwrap_or_default()
                .saturating_add(1);
            return Ok(Reply::Code(
                Challenge {
                    service: account.clone(),
                    owner: window,
                    deletion: false,
                },
                wait,
            ));
        }
        Request::Submit(challenge, code) => {
            if challenge.owner != window
                || account.origin() != challenge.service.origin()
                || account.signed_in() != challenge.deletion
            {
                return Err(AccountError::InvalidCode);
            }
            if challenge.deletion {
                if !challenge.service.same_session(account)? {
                    return Err(AccountError::InvalidCode);
                }
                challenge.service.delete_account(&code).await?;
                return Ok(Reply::Deleted);
            }
            challenge.service.verify_session(&code).await?;
            return if challenge.service.signed_in() {
                Ok(Reply::Verified)
            } else {
                Ok(Reply::Out)
            };
        }
        _ if !account.signed_in() => return Ok(Reply::Out),
        Request::DeleteCode(id) => {
            account.refresh(true).await?;
            if !account
                .view()
                .profile
                .is_some_and(|p| !id.is_empty() && p.id == id)
            {
                return Err(AccountError::SignedOut);
            }
            account.send_deletion_code().await?;
            return Ok(Reply::Code(
                Challenge {
                    service: account.clone(),
                    owner: window,
                    deletion: true,
                },
                60,
            ));
        }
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
            let key = hosted
                .credential()
                .secret()
                .await
                .map_err(|_| AccountError::Vault)?;
            let catalog =
                match zephium_agentic::lead::fetch_cloud_catalog(&hosted.base(), &key).await {
                    Ok(list) => list,
                    Err(zephium_core::work::model::WorkModelError::Unauthorized) => {
                        account.refresh(true).await?;
                        return Err(AccountError::Unavailable);
                    }
                    Err(_) => return Err(AccountError::Unavailable),
                };
            return Ok(Reply::Models(offered(catalog)));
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
        id: profile.id,
        person: profile.name.as_deref().map(clean).unwrap_or_default(),
        email: clean(&profile.email),
        plan,
        usage: v.usage.as_ref().and_then(usage),
        devices,
        billing: v.billing.as_ref().is_some_and(|b| b.sells()) && !v.custom_server,
        paid: v.billing.is_some_and(|b| b.paid),
    }))
}
