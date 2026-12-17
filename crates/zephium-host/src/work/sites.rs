//! Settings list of sites the agent may work on as the person.
use super::*;
use zephium_core::ids::ProfileId;
use zephium_core::work::WorkError;
use zephium_ipc::work::{WorkSiteAccessResponseV1, WorkSiteChangeV1, WorkSiteRowV1};

async fn sites(
    caller: &Client,
    expected_profile: String,
    change: Option<WorkSiteChangeV1>,
) -> WorkSiteAccessResponseV1 {
    let app = caller.clone();
    let result = async {
        if !caller.current() {
            return Err(WorkError::Unavailable);
        }
        if !app.current() {
            return Err(WorkError::Shutdown);
        }
        let profile = ProfileId::parse(&expected_profile)
            .filter(|id| {
                id.to_string() == expected_profile && expected_profile == caller.scope().profile_id
            })
            .ok_or(WorkError::Invalid)?;

        {
            use zephium_app::work_sites::*;
            let shell = &app.services.shell;
            let entries = match change {
                Some(change) => set_standing(shell, profile, change.site, change.access).await?,
                None => standing(shell, profile).await?,
            };
            Ok(entries
                .into_iter()
                .map(|entry| WorkSiteRowV1 {
                    name: site_name(&entry.site),
                    sensitive: is_sensitive(&entry.site),
                    site: entry.site,
                    access: entry.access,
                })
                .collect())
        }
    }
    .await;
    let (sites, error) = match result {
        Ok(sites) => (sites, None),
        Err(error) => (Vec::new(), Some(error.into())),
    };
    WorkSiteAccessResponseV1 {
        version: 1,
        profile: expected_profile,
        sites,
        error,
    }
}

pub async fn work_sites(caller: &Client, expected_profile: String) -> WorkSiteAccessResponseV1 {
    sites(caller, expected_profile, None).await
}

pub async fn work_set_site(
    caller: &Client,
    expected_profile: String,
    change: WorkSiteChangeV1,
) -> WorkSiteAccessResponseV1 {
    sites(caller, expected_profile, Some(change)).await
}

async fn screenshot_sites(
    caller: &Client,
    expected_profile: String,
    change: Option<zephium_ipc::work::WorkScreenshotSiteChangeV1>,
) -> zephium_ipc::work::WorkScreenshotSitesResponseV1 {
    let app = caller.clone();
    let result = async {
        if !caller.current() {
            return Err(WorkError::Unavailable);
        }
        if !app.current() {
            return Err(WorkError::Shutdown);
        }
        let profile = ProfileId::parse(&expected_profile)
            .filter(|id| {
                id.to_string() == expected_profile && expected_profile == caller.scope().profile_id
            })
            .ok_or(WorkError::Invalid)?;

        {
            use zephium_app::work_screenshots::sites;
            let shell = &app.services.shell;
            let entries = match change {
                Some(change) => {
                    sites::set_standing(shell, profile, change.origin, change.allow).await?
                }
                None => sites::standing(shell, profile).await?,
            };
            Ok(entries
                .into_iter()
                .map(|entry| zephium_ipc::work::WorkScreenshotSiteRowV1 {
                    // Exact origin, including port, stays visible. Do not broaden a
                    // screenshot grant to the vendor's registrable domain label.
                    name: entry.origin.clone(),
                    origin: entry.origin,
                    unconfirmed: entry.unconfirmed,
                })
                .collect())
        }
    }
    .await;
    let (sites, error) = match result {
        Ok(sites) => (sites, None),
        Err(error) => (Vec::new(), Some(error.into())),
    };
    zephium_ipc::work::WorkScreenshotSitesResponseV1 {
        version: 1,
        profile: expected_profile,
        sites,
        error,
    }
}

pub async fn work_screenshot_sites(
    caller: &Client,
    expected_profile: String,
) -> zephium_ipc::work::WorkScreenshotSitesResponseV1 {
    screenshot_sites(caller, expected_profile, None).await
}

pub async fn work_set_screenshot_site(
    caller: &Client,
    expected_profile: String,
    change: zephium_ipc::work::WorkScreenshotSiteChangeV1,
) -> zephium_ipc::work::WorkScreenshotSitesResponseV1 {
    screenshot_sites(caller, expected_profile, Some(change)).await
}
