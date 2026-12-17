use super::*;
use zephium_ipc::work::*;

enum Operation {
    Read,
    Present(WorkHumanPageIdV1, WorkHumanRegionV1),
    Continue(WorkHumanPageIdV1, WorkHumanAccountV1),
    Release(WorkHumanPageIdV1),
    Extend(WorkHumanPageIdV1),
}
async fn human_command(
    caller: &Client,
    expected_profile: String,
    work: WorkId,
    operation: Operation,
) -> WorkHumanResponseV1 {
    let app = caller.clone();
    let result = async {
        if !caller.current() {
            return Err(WorkError::Unavailable);
        }
        let profile = selected_work(&app, &expected_profile, work).await?;

        {
            let owner = &app.services;
            let browser = &owner.providers.browser;
            let accepted = match operation {
                Operation::Read => false,
                Operation::Present(id, region) => {
                    browser.present_human_page(profile, work, id, region)?;
                    true
                }
                Operation::Continue(id, account) => {
                    browser.continue_human_page(profile, work, id, account)?;
                    true
                }
                Operation::Release(id) => {
                    browser.release_human_page(profile, work, id)?;
                    true
                }
                Operation::Extend(id) => {
                    browser.extend_human_page(profile, work, id)?;
                    true
                }
            };
            Ok((accepted, browser.human_pages(profile, work)?))
        }
    }
    .await;
    let (accepted, pages, error) = match result {
        Ok((accepted, pages)) => (accepted, pages, None),
        Err(error) => (false, Vec::new(), Some(error.into())),
    };
    WorkHumanResponseV1 {
        version: 1,
        profile: expected_profile,
        work,
        accepted,
        pages,
        error,
    }
}

pub async fn work_human_pages(
    caller: &Client,
    expected_profile: String,
    work: WorkId,
) -> WorkHumanResponseV1 {
    human_command(caller, expected_profile, work, Operation::Read).await
}

pub async fn work_human_present(
    caller: &Client,
    expected_profile: String,
    work: WorkId,
    page: WorkHumanPageIdV1,
    region: WorkHumanRegionV1,
) -> WorkHumanResponseV1 {
    human_command(
        caller,
        expected_profile,
        work,
        Operation::Present(page, region),
    )
    .await
}

pub async fn work_human_continue(
    caller: &Client,
    expected_profile: String,
    work: WorkId,
    page: WorkHumanPageIdV1,
    account: WorkHumanAccountV1,
) -> WorkHumanResponseV1 {
    human_command(
        caller,
        expected_profile,
        work,
        Operation::Continue(page, account),
    )
    .await
}

pub async fn work_human_release(
    caller: &Client,
    expected_profile: String,
    work: WorkId,
    page: WorkHumanPageIdV1,
) -> WorkHumanResponseV1 {
    human_command(caller, expected_profile, work, Operation::Release(page)).await
}

pub async fn work_human_extend(
    caller: &Client,
    expected_profile: String,
    work: WorkId,
    page: WorkHumanPageIdV1,
) -> WorkHumanResponseV1 {
    human_command(caller, expected_profile, work, Operation::Extend(page)).await
}

pub async fn work_human_check(
    caller: &Client,
    expected_profile: String,
    work: WorkId,
    page: WorkHumanPageIdV1,
) -> WorkHumanCheckResponseV1 {
    let app = caller.clone();
    let outcome = async {
        if !caller.current() {
            return WorkHumanCheckOutcomeV1::Unavailable;
        }
        let Ok(profile) = selected_work(&app, &expected_profile, work).await else {
            return WorkHumanCheckOutcomeV1::Unavailable;
        };

        {
            app.services
                .providers
                .browser
                .check_human_page(profile, work, page)
                .await
        }
    }
    .await;
    WorkHumanCheckResponseV1 {
        version: 1,
        profile: expected_profile,
        work,
        page,
        outcome,
    }
}
