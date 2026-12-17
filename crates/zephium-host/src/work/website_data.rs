//! Settings: Work's own website data, the cookies and storage of the sites
//! Work visited without the person's session.
use crate::Client;

/// Clears Work's website data for the profile. The profile's own browsing
/// data is untouched. True when Work's store is empty afterwards.
pub async fn work_clear_website_data(caller: &Client, expected_profile: String) -> bool {
    let app = caller.clone();
    if !caller.current() {
        return false;
    }
    let Some(profile) = zephium_core::ids::ProfileId::parse(&expected_profile).filter(|id| {
        id.to_string() == expected_profile && expected_profile == caller.scope().profile_id
    }) else {
        return false;
    };
    clear(&app, profile).await
}

async fn clear(app: &Client, profile: zephium_core::ids::ProfileId) -> bool {
    let answer = app.services.engine.clear_work_website_data(profile);
    tokio::task::spawn_blocking(move || {
        answer
            .recv_timeout(std::time::Duration::from_secs(15))
            .unwrap_or(false)
    })
    .await
    .unwrap_or(false)
}
