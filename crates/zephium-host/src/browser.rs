use super::*;
use zephium_app::PagePermissionPromptDecision;
use zephium_core::split::Axis;
static BLOCKER_STATUS_QUERY_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

struct AtomicFlagReset(&'static AtomicBool);

impl Drop for AtomicFlagReset {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

const BLOCKER_STATUS_QUERY_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(250);
pub(crate) const MAX_ITEM_ID_BYTES: usize = 64;
pub(crate) const MAX_NAVIGATION_INPUT_BYTES: usize = 8 * 1024;
// Search terms may expand to three bytes per input byte when percent-encoded;
// keep the resulting launcher action below the navigation ceiling as well.
pub(crate) const MAX_LAUNCHER_QUERY_BYTES: usize = 2 * 1024;
pub(crate) const MAX_COMMAND_ID_BYTES: usize = 128;
pub(crate) const MAX_PROFILE_NAME_BYTES: usize = 256;
pub(crate) const MAX_WINDOW_COORDINATE: f64 = 1_000_000.0;
pub(crate) fn bounded(value: &str, max_bytes: usize) -> bool {
    value.len() <= max_bytes
}

fn setting_value_allowed(key: &str, value: &str) -> bool {
    zephium_core::preferences::value_allowed(key, value)
}

pub fn tabs_bootstrap(caller: &Client) {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return;
    }
    shell.dispatch(Command::Bootstrap);
}

static BLOCKER_STATS_QUERY_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

pub async fn blocker_stats(
    caller: &Client,
    profile: String,
) -> Result<zephium_ipc::BlockerStatsView, crate::Unavailable> {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return Err(crate::Unavailable);
    }
    let Some(profile) = zephium_core::ids::ProfileId::parse(&profile) else {
        return Err(crate::Unavailable);
    };
    if BLOCKER_STATS_QUERY_IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err(crate::Unavailable);
    }
    let _guard = AtomicFlagReset(&BLOCKER_STATS_QUERY_IN_FLIGHT);
    let request = shell.blocker_statistics(profile);
    tokio::task::spawn_blocking(move || {
        request
            .recv_timeout(std::time::Duration::from_secs(2))
            .ok()
            .flatten()
    })
    .await
    .ok()
    .flatten()
    .ok_or(crate::Unavailable)
}

pub async fn blocker_status(
    caller: &Client,
) -> Result<zephium_ipc::BlockerStatusView, crate::Unavailable> {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return Ok(zephium_ipc::BlockerStatusView::unavailable());
    }
    if BLOCKER_STATUS_QUERY_IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Ok(zephium_ipc::BlockerStatusView::unavailable());
    }
    let _query_guard = AtomicFlagReset(&BLOCKER_STATUS_QUERY_IN_FLIGHT);
    let request = shell.focused_content_policy_status();
    let status =
        tokio::task::spawn_blocking(move || request.recv_timeout(BLOCKER_STATUS_QUERY_TIMEOUT))
            .await
            .unwrap_or_else(|_| zephium_ipc::BlockerStatusView::unavailable());
    Ok(status)
}

pub fn blocker_set_enabled(caller: &Client, enabled: bool) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_operation(
        caller,
        &shell,
        Command::SetFocusedContentBlockerEnabled(enabled),
    )
}

static BLOCKER_PICKER_QUERY_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

pub async fn blocker_picker(
    caller: &Client,
    context: zephium_ipc::BlockerSiteContext,
    action: zephium_ipc::BlockerPickerAction,
) -> Result<Option<zephium_ipc::BlockerPickerView>, crate::Unavailable> {
    let shell = caller.services.shell.clone();
    if !caller.current()
        || context.profile.len() > 64
        || context.tab.len() > 64
        || context.site.len() > 253
        || context.revision.len() != 16
        || match &action {
            zephium_ipc::BlockerPickerAction::Start => false,
            zephium_ipc::BlockerPickerAction::Read { session }
            | zephium_ipc::BlockerPickerAction::Preview { session, .. }
            | zephium_ipc::BlockerPickerAction::Stop { session } => session.len() != 16,
        }
        || BLOCKER_PICKER_QUERY_IN_FLIGHT
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return Ok(None);
    }
    let _guard = AtomicFlagReset(&BLOCKER_PICKER_QUERY_IN_FLIGHT);
    let request = shell.element_picker(context, action);
    Ok(tokio::task::spawn_blocking(move || {
        request
            .recv_timeout(std::time::Duration::from_secs(3))
            .ok()
            .flatten()
    })
    .await
    .ok()
    .flatten())
}

pub fn blocker_site_change(
    caller: &Client,
    context: zephium_ipc::BlockerSiteContext,
    action: zephium_ipc::BlockerSiteAction,
) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current()
        || context.profile.len() > 64
        || context.tab.len() > 64
        || context.site.len() > 253
        || context.revision.len() != 16
        || match &action {
            zephium_ipc::BlockerSiteAction::SaveSelection { session, selection } => {
                session.len() != 16 || selection.len() != 64
            }
            zephium_ipc::BlockerSiteAction::Pause { .. }
            | zephium_ipc::BlockerSiteAction::Retry => false,
            zephium_ipc::BlockerSiteAction::SetHideEnabled { id, .. }
            | zephium_ipc::BlockerSiteAction::RemoveHide { id } => id.len() != 16,
        }
    {
        return rejected_operation();
    }
    dispatch_operation(
        caller,
        &shell,
        Command::ChangeBlockerSite {
            context: Box::new(context),
            action,
        },
    )
}

pub fn blocker_retry(
    caller: &Client,
    failed_generation: String,
) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current()
        || failed_generation.len() != 16
        || !failed_generation
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return rejected_operation();
    }
    let Some(failed_generation) = u64::from_str_radix(&failed_generation, 16)
        .ok()
        .and_then(zephium_core::blocker::ContentPolicyGeneration::new)
    else {
        return rejected_operation();
    };
    dispatch_operation(
        caller,
        &shell,
        Command::RetryFocusedContentPolicy { failed_generation },
    )
}

pub fn blocker_refresh_sources(caller: &Client) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_operation(caller, &shell, Command::RefreshContentBlockerSources)
}

pub fn tabs_open(caller: &Client) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_operation(caller, &shell, Command::Open)
}

pub fn tabs_activate(caller: &Client, id: String) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_with_id(caller, &shell, &id, Command::Activate)
}

pub fn tabs_close(caller: &Client, id: String) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_with_id(caller, &shell, &id, Command::Close)
}

pub fn tabs_navigate(
    caller: &Client,
    id: String,
    input: String,
) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() || !bounded(&input, MAX_NAVIGATION_INPUT_BYTES) {
        return rejected_operation();
    }
    dispatch_with_id(caller, &shell, &id, |id| Command::Navigate { id, input })
}

/// Shows the folder with Zephium's local log and crash report.
pub fn diagnostics_show_logs(caller: &Client) -> bool {
    caller.current() && diagnostics::reveal()
}

pub fn tabs_answer_page_request(
    caller: &Client,
    id: String,
    request: u32,
    answer: zephium_ipc::PageRequestAnswer,
) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    let decision = match answer {
        zephium_ipc::PageRequestAnswer::Allow => zephium_app::PageRequestDecision::Allow,
        zephium_ipc::PageRequestAnswer::AlwaysAllow => {
            zephium_app::PageRequestDecision::AlwaysAllow
        }
        zephium_ipc::PageRequestAnswer::Dismiss => zephium_app::PageRequestDecision::Dismiss,
    };
    dispatch_with_id(caller, &shell, &id, |id| Command::AnswerPageRequest {
        id,
        request,
        decision,
    })
}

/// Answers the tab's sign-in prompt; no credentials cancels it. The typed
/// values move into storage wiped on drop and are never logged.
pub fn tabs_answer_sign_in(
    caller: &Client,
    id: String,
    request: u32,
    credentials: Option<zephium_ipc::SignInCredentials>,
) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    let credentials = credentials
        .map(|typed| zephium_core::http_auth::HttpCredentials::new(typed.username, typed.password));
    if !caller.current() {
        return rejected_operation();
    }
    // Malformed credentials cancel rather than leave the page waiting.
    let credentials = credentials.flatten();
    dispatch_with_id(caller, &shell, &id, |id| Command::AnswerHttpAuth {
        id,
        request,
        credentials,
    })
}

/// Continues past the certificate the tab refused, on a host on the
/// person's own network only, and loads the page again.
pub fn tabs_continue_past_certificate(
    caller: &Client,
    id: String,
) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_with_id(caller, &shell, &id, Command::ContinuePastCertificate)
}

/// Opens the page the filter lists refused anyway; its host stays allowed
/// until the app quits.
pub fn tabs_continue_past_block(
    caller: &Client,
    id: String,
    url: String,
) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    if !bounded(&url, MAX_NAVIGATION_INPUT_BYTES) {
        return rejected_operation();
    }
    dispatch_with_id(caller, &shell, &id, |id| Command::ContinuePastBlock {
        id,
        url,
    })
}

/// Leaves the page the filter lists refused.
pub fn tabs_leave_blocked_page(caller: &Client, id: String) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_with_id(caller, &shell, &id, Command::LeaveBlockedPage)
}

pub fn tabs_reload(caller: &Client, id: String) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_with_id(caller, &shell, &id, Command::Reload)
}

pub fn tab_set_muted(caller: &Client, id: String, muted: bool) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_with_id(caller, &shell, &id, |id| Command::SetTabMuted { id, muted })
}

pub fn media_player(
    caller: &Client,
    id: String,
    action: zephium_ipc::MediaPlayerAction,
) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_with_id(caller, &shell, &id, |id| Command::MediaPlayer {
        id,
        action,
    })
}

pub fn tabs_back(caller: &Client, id: String) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_with_id(caller, &shell, &id, Command::GoBack)
}

pub fn tabs_forward(caller: &Client, id: String) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_with_id(caller, &shell, &id, Command::GoForward)
}

pub fn tabs_split(caller: &Client, other: String) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_with_id(caller, &shell, &other, |other| Command::SplitWith {
        other,
        axis: Axis::Row,
    })
}

pub fn tabs_unsplit(caller: &Client) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_operation(caller, &shell, Command::Unsplit)
}

pub fn tabs_leave_split(caller: &Client, id: String) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() || !bounded(&id, MAX_ITEM_ID_BYTES) {
        return rejected_operation();
    }
    let Some(id) = ItemId::parse(&id) else {
        return rejected_operation();
    };
    dispatch_operation(caller, &shell, Command::LeaveSplit(id))
}
#[derive(Clone, Copy, Debug, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum PagePermissionPromptDecisionInput {
    AllowOnce,
    AlwaysAllow,
    DenyOnce,
    AlwaysDeny,
    Dismiss,
}

/// Answers only the exact Shell-projected foreground page request. Origin and
/// capability names are intentionally absent: chrome can choose a disposition
/// but cannot mint or alter authority.
pub fn page_permission_respond(
    caller: &Client,
    profile_id: String,
    item_id: String,
    request_id: String,
    decision: PagePermissionPromptDecisionInput,
) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current()
        || !bounded(&profile_id, MAX_ITEM_ID_BYTES)
        || !bounded(&item_id, MAX_ITEM_ID_BYTES)
    {
        return rejected_operation();
    }
    let Some(profile) =
        ProfileId::parse(&profile_id).filter(|profile| profile.to_string() == profile_id)
    else {
        return rejected_operation();
    };
    let Some(item) = ItemId::parse(&item_id).filter(|item| item.to_string() == item_id) else {
        return rejected_operation();
    };
    let Some(request) = fixed_nonzero_hex(&request_id)
        .and_then(zephium_core::permissions::PagePermissionRequestId::new)
    else {
        return rejected_operation();
    };
    let decision = match decision {
        PagePermissionPromptDecisionInput::AllowOnce => PagePermissionPromptDecision::AllowOnce,
        PagePermissionPromptDecisionInput::AlwaysAllow => PagePermissionPromptDecision::AlwaysAllow,
        PagePermissionPromptDecisionInput::DenyOnce => PagePermissionPromptDecision::DenyOnce,
        PagePermissionPromptDecisionInput::AlwaysDeny => PagePermissionPromptDecision::AlwaysDeny,
        PagePermissionPromptDecisionInput::Dismiss => PagePermissionPromptDecision::Dismiss,
    };
    dispatch_operation(
        caller,
        &shell,
        Command::RespondToPagePermissionPrompt {
            profile,
            item,
            request,
            decision,
        },
    )
}

/// Whether the expanded sidebar's address field is on screen to hold the
/// page-permission prompt. While it is not, the prompt is a window-modal
/// sheet and the page leaves the screen.
pub fn page_permission_card_host(caller: &Client, available: bool) {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return;
    }
    shell.dispatch(Command::SetPagePermissionCardHost(available));
}

/// Whether one of the browser's own dialogs is open over the window. Pages
/// are native views above chrome, so they leave the screen while it shows.
pub fn chrome_modal(caller: &Client, open: bool) {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return;
    }
    shell.dispatch(Command::SetChromeModal(open));
}

static SITE_PERMISSIONS_QUERY_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// The focused profile's saved site decisions, of `origin` only when given.
/// The actor picks the profile; chrome cannot name one.
pub async fn site_permissions(
    caller: &Client,
    origin: Option<String>,
) -> Result<zephium_ipc::SitePermissionsView, crate::Unavailable> {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return Err(crate::Unavailable);
    }
    let origin = match origin {
        Some(origin) => Some(
            zephium_core::permissions::PageOrigin::parse_exact(&origin)
                .map_err(|_| crate::Unavailable)?,
        ),
        None => None,
    };
    if SITE_PERMISSIONS_QUERY_IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err(crate::Unavailable);
    }
    let _guard = AtomicFlagReset(&SITE_PERMISSIONS_QUERY_IN_FLIGHT);
    let request = shell.site_permissions(origin);
    tokio::task::spawn_blocking(move || {
        request
            .recv_timeout(std::time::Duration::from_secs(5))
            .ok()
            .flatten()
    })
    .await
    .ok()
    .flatten()
    .ok_or(crate::Unavailable)
}

/// Changes one saved decision of the focused profile; no decision forgets it,
/// so the site is asked again.
pub fn site_permission_set(
    caller: &Client,
    origin: String,
    kind: zephium_ipc::SitePermissionKindView,
    decision: Option<zephium_ipc::SitePermissionDecisionView>,
    scheme: Option<String>,
) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    use zephium_core::permissions::{RememberedPagePermission, SitePermissionKind as Kind};
    use zephium_ipc::SitePermissionKindView as View;
    if !caller.current() {
        return rejected_operation();
    }
    let Ok(origin) = zephium_core::permissions::PageOrigin::parse_exact(&origin) else {
        return rejected_operation();
    };
    let kind = match kind {
        View::Camera => Kind::Camera,
        View::Microphone => Kind::Microphone,
        View::Geolocation => Kind::Geolocation,
        View::Notifications => Kind::Notifications,
        View::ClipboardRead => Kind::ClipboardRead,
        View::Midi => Kind::Midi,
        View::Sensors => Kind::Sensors,
        View::LocalFonts => Kind::LocalFonts,
        View::AutomaticDownloads => Kind::AutomaticDownloads,
        View::Popups => Kind::Popups,
        View::Downloads => Kind::Downloads,
        View::AppLinks => Kind::AppLinks,
    };
    if !site_permission_scheme_admitted(kind, scheme.as_deref()) {
        return rejected_operation();
    }
    let decision = decision.map(|decision| match decision {
        zephium_ipc::SitePermissionDecisionView::Allow => RememberedPagePermission::Allow,
        zephium_ipc::SitePermissionDecisionView::Block => RememberedPagePermission::Deny,
    });
    dispatch_operation(
        caller,
        &shell,
        Command::SetSitePermission {
            origin,
            kind,
            decision,
            scheme,
        },
    )
}

/// Only an application link grant names a scheme, and only one an
/// application link could use; every other kind names none.
fn site_permission_scheme_admitted(
    kind: zephium_core::permissions::SitePermissionKind,
    scheme: Option<&str>,
) -> bool {
    match kind {
        zephium_core::permissions::SitePermissionKind::AppLinks => {
            scheme.is_some_and(zephium_core::navigation::app_link_scheme)
        }
        _ => scheme.is_none(),
    }
}

pub fn profiles_delete(caller: &Client, profile: String) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() || !bounded(&profile, MAX_ITEM_ID_BYTES) {
        return rejected_operation();
    }
    let Some(parsed) = ProfileId::parse(&profile).filter(|parsed| parsed.to_string() == profile)
    else {
        return rejected_operation();
    };
    dispatch_operation(caller, &shell, Command::DeleteProfile(parsed))
}
const SETTING_KEYS: &[&str] = zephium_core::preferences::KEYS;

pub fn browser_open_url(
    caller: &Client,
    url: String,
    new_tab: bool,
) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current()
        || !bounded(&url, MAX_NAVIGATION_INPUT_BYTES)
        || !zephium_core::navigation::is_allowed_str(&url)
    {
        return rejected_operation();
    }
    dispatch_operation(
        caller,
        &shell,
        Command::OpenUrl {
            input: url,
            new_tab,
        },
    )
}

pub async fn download_call(
    caller: &Client,
    expected_profile: String,
    call: zephium_core::downloads::DownloadCall,
) -> zephium_core::downloads::DownloadResponse {
    let app = caller.clone();
    use zephium_core::downloads::{DownloadCompletion, DownloadError, DownloadResponse};
    let failed = |error| DownloadResponse::Error { error };
    if !caller.current() {
        return failed(DownloadError::Unavailable);
    }
    if !call.validate() {
        return failed(DownloadError::Invalid);
    }
    let Some(profile) =
        ProfileId::parse(&expected_profile).filter(|id| id.to_string() == expected_profile)
    else {
        return failed(DownloadError::Invalid);
    };
    static ADMISSION: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let Ok(permit) = ADMISSION.try_acquire() else {
        return failed(DownloadError::Capacity);
    };
    let (send, receive) = tokio::sync::oneshot::channel();
    let interactive = matches!(call, zephium_core::downloads::DownloadCall::ChooseDirectory);
    let shell = app.services.shell.clone();
    if !shell.dispatch(Command::DownloadCall {
        expected_profile: profile,
        call: Box::new(call),
        done: DownloadCompletion::new(move |response| {
            let _permit = permit;
            let _ = send.send(response);
        }),
    }) {
        return failed(DownloadError::Unavailable);
    }
    match tokio::time::timeout(
        std::time::Duration::from_secs(if interactive { 24 * 60 * 60 } else { 15 }),
        receive,
    )
    .await
    {
        Ok(Ok(response)) => response,
        _ => failed(DownloadError::Unavailable),
    }
}

pub async fn history_call(
    caller: &Client,
    expected_profile: String,
    call: zephium_ipc::HistoryCall,
) -> zephium_ipc::HistoryResponse {
    let app = caller.clone();
    use zephium_ipc::{HistoryError, HistoryResponse};
    let failed = |error| HistoryResponse::Error { error };
    if !caller.current() {
        return failed(HistoryError::Unavailable);
    }
    if !call.validate() {
        return failed(HistoryError::Invalid);
    }
    let Some(expected_profile) =
        ProfileId::parse(&expected_profile).filter(|id| id.to_string() == expected_profile)
    else {
        return failed(HistoryError::Invalid);
    };
    let shell = app.services.shell.clone();
    static HISTORY_ADMISSION: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let Ok(permit) = HISTORY_ADMISSION.try_acquire() else {
        return failed(HistoryError::Capacity);
    };
    let (send, receive) = tokio::sync::oneshot::channel();
    if !shell.dispatch(Command::HistoryCall {
        expected_profile,
        call: Box::new(call),
        done: zephium_app::HistoryCompletion::new(move |response| {
            let _permit = permit;
            let _ = send.send(response);
        }),
    }) {
        return failed(HistoryError::Unavailable);
    }
    match tokio::time::timeout(std::time::Duration::from_secs(8), receive).await {
        Ok(Ok(response)) => response,
        _ => failed(HistoryError::Unavailable),
    }
}

/// Clears what the focused profile's pages stored, or lists and removes it
/// site by site. Clearing can take a while on a large cache, so the wait is
/// longer than a history read's.
pub async fn browsing_data_call(
    caller: &Client,
    expected_profile: String,
    call: zephium_ipc::BrowsingDataCall,
) -> zephium_ipc::BrowsingDataResponse {
    let app = caller.clone();
    use zephium_ipc::{BrowsingDataError, BrowsingDataResponse};
    let failed = |error| BrowsingDataResponse::Error { error };
    if !caller.current() {
        return failed(BrowsingDataError::Unavailable);
    }
    if !call.validate() {
        return failed(BrowsingDataError::Invalid);
    }
    let Some(expected_profile) =
        ProfileId::parse(&expected_profile).filter(|id| id.to_string() == expected_profile)
    else {
        return failed(BrowsingDataError::Invalid);
    };
    static ADMISSION: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let Ok(permit) = ADMISSION.try_acquire() else {
        return failed(BrowsingDataError::Capacity);
    };
    let (send, receive) = tokio::sync::oneshot::channel();
    let shell = app.services.shell.clone();
    if !shell.dispatch(Command::BrowsingDataCall {
        expected_profile,
        call: Box::new(call),
        done: zephium_app::BrowsingDataCompletion::new(move |response| {
            let _permit = permit;
            let _ = send.send(response);
        }),
    }) {
        return failed(BrowsingDataError::Unavailable);
    }
    match tokio::time::timeout(std::time::Duration::from_secs(45), receive).await {
        Ok(Ok(response)) => response,
        _ => failed(BrowsingDataError::Unavailable),
    }
}

/// Finds `query` in the page in front, stepping forward or back when it
/// repeats; no query ends the search. Results arrive as `zephium:find`.
pub fn page_find(caller: &Client, query: Option<String>, forward: bool) -> bool {
    let shell = caller.services.shell.clone();
    use zephium_core::ports::engine::{FindRequest, MAX_FIND_QUERY_BYTES};
    if !caller.current()
        || query
            .as_deref()
            .is_some_and(|query| query.is_empty() || query.len() > MAX_FIND_QUERY_BYTES)
    {
        return false;
    }
    shell.dispatch(Command::Find(
        query.map(|query| FindRequest { query, forward }),
    ))
}

/// The Bookmarks panel's reads and writes, scoped to the focused profile.
pub async fn bookmark_call(
    caller: &Client,
    expected_profile: String,
    call: zephium_ipc::BookmarkCall,
) -> zephium_ipc::BookmarkResponse {
    let app = caller.clone();
    use zephium_ipc::{BookmarkError, BookmarkResponse};
    let failed = |error| BookmarkResponse::Error { error };
    if !caller.current() {
        return failed(BookmarkError::Unavailable);
    }
    if !call.validate() {
        return failed(BookmarkError::Invalid);
    }
    let Some(expected_profile) =
        ProfileId::parse(&expected_profile).filter(|id| id.to_string() == expected_profile)
    else {
        return failed(BookmarkError::Invalid);
    };
    let shell = app.services.shell.clone();
    static ADMISSION: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let Ok(permit) = ADMISSION.try_acquire() else {
        return failed(BookmarkError::Capacity);
    };
    let (send, receive) = tokio::sync::oneshot::channel();
    if !shell.dispatch(Command::BookmarkCall {
        expected_profile,
        call: Box::new(call),
        done: zephium_app::BookmarkCompletion::new(move |response| {
            let _permit = permit;
            let _ = send.send(response);
        }),
    }) {
        return failed(BookmarkError::Unavailable);
    }
    match tokio::time::timeout(std::time::Duration::from_secs(8), receive).await {
        Ok(Ok(response)) => response,
        _ => failed(BookmarkError::Unavailable),
    }
}

pub async fn time_call(
    caller: &Client,
    expected_profile: String,
    call: zephium_ipc::TimeCall,
) -> zephium_ipc::TimeResponse {
    let app = caller.clone();
    use zephium_ipc::{TimeError, TimeResponse};
    let failed = |error| TimeResponse::Error { error };
    if !caller.current() {
        return failed(TimeError::Unavailable);
    }
    if !call.validate() {
        return failed(TimeError::Invalid);
    }
    let Some(expected_profile) =
        ProfileId::parse(&expected_profile).filter(|id| id.to_string() == expected_profile)
    else {
        return failed(TimeError::Invalid);
    };
    let shell = app.services.shell.clone();
    static ADMISSION: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let Ok(permit) = ADMISSION.try_acquire() else {
        return failed(TimeError::Capacity);
    };
    let (send, receive) = tokio::sync::oneshot::channel();
    if !shell.dispatch(Command::TimeCall {
        expected_profile,
        call: Box::new(call),
        done: zephium_app::TimeCompletion::new(move |response| {
            let _permit = permit;
            let _ = send.send(response);
        }),
    }) {
        return failed(TimeError::Unavailable);
    }
    match tokio::time::timeout(std::time::Duration::from_secs(8), receive).await {
        Ok(Ok(response)) => response,
        _ => failed(TimeError::Unavailable),
    }
}

pub async fn zoom_call(
    caller: &Client,
    expected_profile: String,
    call: zephium_ipc::ZoomCall,
) -> zephium_ipc::ZoomResponse {
    let app = caller.clone();
    use zephium_ipc::{ZoomError, ZoomResponse};
    let failed = |error| ZoomResponse::Error { error };
    if !caller.current() {
        return failed(ZoomError::Unavailable);
    }
    if !call.validate() {
        return failed(ZoomError::Invalid);
    }
    let Some(expected_profile) =
        ProfileId::parse(&expected_profile).filter(|id| id.to_string() == expected_profile)
    else {
        return failed(ZoomError::Invalid);
    };
    let shell = app.services.shell.clone();
    static ADMISSION: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let Ok(permit) = ADMISSION.try_acquire() else {
        return failed(ZoomError::Capacity);
    };
    let (send, receive) = tokio::sync::oneshot::channel();
    if !shell.dispatch(Command::ZoomCall {
        expected_profile,
        call: Box::new(call),
        done: zephium_app::ZoomCompletion::new(move |response| {
            let _permit = permit;
            let _ = send.send(response);
        }),
    }) {
        return failed(ZoomError::Unavailable);
    }
    match tokio::time::timeout(std::time::Duration::from_secs(8), receive).await {
        Ok(Ok(response)) => response,
        _ => failed(ZoomError::Unavailable),
    }
}

pub fn focus_control(
    caller: &Client,
    control: zephium_ipc::FocusControl,
) -> zephium_ipc::OperationAdmission {
    let app = caller.clone();
    let shell = caller.services.shell.clone();
    if !caller.current() || !control.validate() {
        return rejected_operation();
    }
    dispatch_operation(&app, &shell, Command::Focus(control))
}

pub fn search_shortcut_defaults(caller: &Client) -> Vec<zephium_core::search::SearchShortcut> {
    if !caller.current() {
        return Vec::new();
    }
    zephium_core::search::ShortcutRegistry::default()
        .entries()
        .to_vec()
}

fn setting_value_for_frame(key: &str, stored: Option<String>) -> Option<String> {
    if key == "search.shortcuts" {
        return stored.map(|value| {
            if value.is_empty() {
                return value;
            }
            let Some(registry) = zephium_core::search::ShortcutRegistry::from_setting(&value)
            else {
                return String::new();
            };
            registry.to_setting().unwrap_or(value)
        });
    }
    stored
}

pub async fn setting_get(caller: &Client, key: String) -> Option<String> {
    if !caller.current() {
        return None;
    }
    if !SETTING_KEYS.contains(&key.as_str()) {
        return None;
    }

    if key == "work.screenshots" {
        return Some(zephium_app::work_screenshots::enabled().to_string());
    }
    // A synchronous command runs on the main thread, and the store may be
    // busy for seconds (an import, a deletion); the read waits off it.
    let store = caller.services.store.clone();
    tokio::task::spawn_blocking(move || {
        let stored = store.app_setting(&key);
        setting_value_for_frame(&key, stored)
    })
    .await
    .ok()
    .flatten()
}

pub fn setting_set(caller: &Client, key: String, value: String) -> zephium_ipc::OperationAdmission {
    let app = caller.clone();
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }

    if SETTING_KEYS.contains(&key.as_str()) && setting_value_allowed(&key, &value) {
        if key == "work.screenshots" {
            let Some(change) = zephium_app::work_screenshots::begin_preference(value == "true")
            else {
                return rejected_operation();
            };
            return dispatch_operation(&app, &shell, Command::SetWorkScreenshots(change));
        }

        if matches!(key.as_str(), "ai.enabled" | "work.enabled") {
            let owner = &app.services;
            return owner
                .operations
                .preference(&key, &value, || {
                    dispatch_operation(
                        &app,
                        &shell,
                        Command::SetAppSetting {
                            key: key.clone(),
                            value: value.clone(),
                        },
                    )
                })
                .unwrap_or_else(|_| rejected_operation());
        }
        return dispatch_operation(&app, &shell, Command::SetAppSetting { key, value });
    }
    rejected_operation()
}
fn fixed_nonzero_hex(value: &str) -> Option<u64> {
    if value.len() != 16
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return None;
    }
    let parsed = u64::from_str_radix(value, 16).ok()?;
    (parsed != 0).then_some(parsed)
}

use zephium_core::extensions::{
    ExtensionActionRevision, ExtensionButtonMenuRow, ExtensionPopupAnchor,
    ExtensionRuntimeGeneration, ExtensionRuntimeInstance,
};
use zephium_core::geometry::Rect;
fn point_in_bounds(x: f64, y: f64) -> bool {
    x.is_finite()
        && y.is_finite()
        && x.abs() <= MAX_WINDOW_COORDINATE
        && y.abs() <= MAX_WINDOW_COORDINATE
}

fn extension_popup_anchor_in_bounds(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    window_width: f64,
    window_height: f64,
) -> Option<ExtensionPopupAnchor> {
    let values = [x, y, width, height, window_width, window_height];
    if values.iter().any(|value| !value.is_finite())
        || x < 0.0
        || y < 0.0
        || width <= 0.0
        || height <= 0.0
        || window_width <= 0.0
        || window_height <= 0.0
        || window_width > MAX_WINDOW_COORDINATE
        || window_height > MAX_WINDOW_COORDINATE
    {
        return None;
    }
    let right = x + width;
    let bottom = y + height;
    if !right.is_finite() || !bottom.is_finite() || right > window_width || bottom > window_height {
        return None;
    }
    ExtensionPopupAnchor::new(Rect::new(x, y, width, height)).ok()
}

fn extension_menu_label(label: &str) -> String {
    // A bare `&` would become a Windows mnemonic.
    plain_extension_menu_label(label).replace('&', "&&")
}

fn plain_extension_menu_label(label: &str) -> String {
    let label: String = label
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect();
    if label.is_empty() {
        "Extension".into()
    } else {
        label
    }
}

/// A browser entry on an extension's toolbar button menu.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionButtonChoice {
    Pin,
    Unpin,
    Options,
    Manage,
    Remove,
}

impl ExtensionButtonChoice {
    fn name(self) -> &'static str {
        match self {
            Self::Pin => "pin",
            Self::Unpin => "unpin",
            Self::Options => "options",
            Self::Manage => "manage",
            Self::Remove => "remove",
        }
    }
}

/// One row of an extension's toolbar button menu. The frame builds the list,
/// the same on every platform; native only draws it and relays the choice.
#[derive(Clone, Debug, serde::Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExtensionButtonMenuEntry {
    Item {
        choice: ExtensionButtonChoice,
        label: String,
        enabled: bool,
    },
    Separator,
}

const EXTENSION_MENU_COMMAND: &str = "extension.menu=";
const EXTENSION_BUTTON_MENU_ENTRIES: usize = 8;
/// Far above any localized entry; refused before the label is normalized.
const EXTENSION_MENU_LABEL_BYTES: usize = 256;

/// The rows to draw, each choice named `extension.menu=<choice>:<install>`.
/// None for a list the frame could not have built: a malformed install, no
/// choice, too many rows, a choice offered twice, or an oversized label.
fn extension_button_menu_rows(
    install_id: &str,
    entries: &[ExtensionButtonMenuEntry],
    windows_mnemonics: bool,
) -> Option<Vec<ExtensionButtonMenuRow>> {
    let install = ExtensionInstallId::parse(install_id)
        .filter(|install| install.to_string() == install_id)?;
    if entries.len() > EXTENSION_BUTTON_MENU_ENTRIES {
        return None;
    }
    let mut offered = Vec::new();
    let mut rows = Vec::new();
    for entry in entries {
        match entry {
            ExtensionButtonMenuEntry::Item {
                choice,
                label,
                enabled,
            } => {
                if offered.contains(choice) || label.len() > EXTENSION_MENU_LABEL_BYTES {
                    return None;
                }
                offered.push(*choice);
                rows.push(ExtensionButtonMenuRow::Item {
                    id: format!("{EXTENSION_MENU_COMMAND}{}:{install}", choice.name()),
                    label: if windows_mnemonics {
                        extension_menu_label(label)
                    } else {
                        plain_extension_menu_label(label)
                    },
                    enabled: *enabled,
                });
            }
            // A rule only between rows.
            ExtensionButtonMenuEntry::Separator => {
                if matches!(rows.last(), Some(ExtensionButtonMenuRow::Item { .. })) {
                    rows.push(ExtensionButtonMenuRow::Separator);
                }
            }
        }
    }
    if rows.last() == Some(&ExtensionButtonMenuRow::Separator) {
        rows.pop();
    }
    (!offered.is_empty()).then_some(rows)
}
use zephium_core::ids::ExtensionInstallId;
fn window_point(x: f64, y: f64) -> Option<(f64, f64)> {
    point_in_bounds(x, y).then_some((x, y))
}
pub fn extension_action(
    caller: &Client,
    install_id: &str,
    runtime_generation: &str,
    action_revision: &str,
    anchor: Rect,
    menu_entries: Option<&[ExtensionButtonMenuEntry]>,
) -> zephium_ipc::OperationAdmission {
    let profile_id = caller.scope().profile_id.as_str();
    let (anchor_x, anchor_y, anchor_width, anchor_height) =
        (anchor.x, anchor.y, anchor.width, anchor.height);
    let Some(window) = caller.services.size.lock().ok().and_then(|size| *size) else {
        return rejected_operation();
    };
    let shell = &caller.services.shell;
    if !caller.current()
        || !bounded(profile_id, MAX_ITEM_ID_BYTES)
        || !bounded(install_id, MAX_ITEM_ID_BYTES)
    {
        return rejected_extension_action("caller-or-identity-boundary");
    }
    let Some(profile) =
        ProfileId::parse(profile_id).filter(|profile| profile.to_string() == profile_id)
    else {
        return rejected_extension_action("profile-identity");
    };
    let Some(install) =
        ExtensionInstallId::parse(install_id).filter(|install| install.to_string() == install_id)
    else {
        return rejected_extension_action("install-identity");
    };
    let menu = if let Some(entries) = menu_entries {
        let Some(rows) = extension_button_menu_rows(install_id, entries, false) else {
            return rejected_extension_action("invalid-menu-entries");
        };
        Some(Arc::from(rows))
    } else {
        None
    };
    let Some(generation) =
        fixed_nonzero_hex(runtime_generation).and_then(ExtensionRuntimeGeneration::new)
    else {
        return rejected_extension_action("runtime-generation");
    };
    let Some(revision) = fixed_nonzero_hex(action_revision).and_then(ExtensionActionRevision::new)
    else {
        return rejected_extension_action("action-revision");
    };
    if anchor_x < 0.0 || anchor_y < 0.0 {
        return rejected_extension_action("negative-anchor");
    }
    let Some((window_anchor_x, window_anchor_y)) = window_point(anchor_x, anchor_y) else {
        return rejected_extension_action("chrome-origin");
    };
    let Some(anchor) = extension_popup_anchor_in_bounds(
        window_anchor_x,
        window_anchor_y,
        anchor_width,
        anchor_height,
        window.width,
        window.height,
    ) else {
        return rejected_extension_action("window-anchor-bounds");
    };

    dispatch_operation(
        caller,
        shell,
        Command::InvokeExtensionAction {
            runtime: ExtensionRuntimeInstance::new(profile, install, generation),
            revision,
            anchor,
            menu,
        },
    )
}
fn rejected_extension_action(_stage: &str) -> zephium_ipc::OperationAdmission {
    rejected_operation()
}
pub fn sidebar_set_width(caller: &Client, width: f64, animate: bool) -> bool {
    caller.current()
        && width.is_finite()
        && (zephium_core::layout::MIN_SIDEBAR_WIDTH..=zephium_core::layout::MAX_SIDEBAR_WIDTH)
            .contains(&width)
        && caller
            .services
            .shell
            .dispatch(Command::SetSidebarWidth(width, animate))
}
pub fn sidebar_set_hidden(caller: &Client, hidden: bool) -> bool {
    caller.current()
        && caller
            .services
            .shell
            .dispatch(Command::SetSidebarHidden(hidden))
}

pub fn tab_set_desk(
    caller: &Client,
    tab: ItemId,
    desk: Option<zephium_core::work::WorkEnvironmentId>,
) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_operation(caller, &shell, Command::set_tab_desk(tab, desk))
}

pub fn tab_drag_over(caller: &Client, x: Option<f64>, y: Option<f64>) {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return;
    }
    let point = match (x, y) {
        (None, None) => None,
        (Some(x), Some(y)) => match window_point(x, y) {
            Some(point) => Some(point),
            None => return,
        },
        _ => return,
    };
    shell.dispatch(Command::DragOver { point });
}

pub fn tab_drop(caller: &Client, id: String, x: f64, y: f64) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    let Some((x, y)) = window_point(x, y) else {
        return rejected_operation();
    };
    dispatch_with_id(caller, &shell, &id, |id| Command::DropTab { id, x, y })
}

pub fn divider_grab(caller: &Client, x: f64, y: f64) {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return;
    }
    let Some((x, y)) = window_point(x, y) else {
        return;
    };
    shell.dispatch(Command::DividerGrab { x, y });
}

pub fn divider_drag(caller: &Client, x: f64, y: f64) {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return;
    }
    let Some((x, y)) = window_point(x, y) else {
        return;
    };
    shell.dispatch(Command::DividerDrag { x, y });
}

pub fn divider_release(
    caller: &Client,
    x: Option<f64>,
    y: Option<f64>,
) -> zephium_ipc::OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return rejected_operation();
    }
    let final_pointer = match (x, y) {
        (Some(x), Some(y)) => {
            let Some((x, y)) = window_point(x, y) else {
                return rejected_operation();
            };
            (Some(x), Some(y))
        }
        (None, None) => (None, None),
        _ => return rejected_operation(),
    };
    dispatch_operation(
        caller,
        &shell,
        Command::DividerRelease {
            x: final_pointer.0,
            y: final_pointer.1,
        },
    )
}

fn work_pane_rect(rect: zephium_ipc::WorkPaneRect) -> Option<zephium_core::geometry::Rect> {
    (point_in_bounds(rect.x, rect.y)
        && rect.width.is_finite()
        && rect.height.is_finite()
        && rect.width > 0.0
        && rect.height > 0.0
        && rect.width <= MAX_WINDOW_COORDINATE
        && rect.height <= MAX_WINDOW_COORDINATE)
        .then(|| zephium_core::geometry::Rect::new(rect.x, rect.y, rect.width, rect.height))
}

/// Shows the transient Work browser pane over a Space tab or a fresh tab at
/// an explicit trusted URL. The rect is the chrome's measured hole.
pub fn work_pane_show(
    caller: &Client,
    desk: String,
    target: zephium_ipc::WorkPaneTarget,
    rect: zephium_ipc::WorkPaneRect,
) -> zephium_ipc::OperationAdmission {
    if !caller.current() {
        return rejected_operation();
    }
    let (Some(desk), Some(rect)) = (
        zephium_core::work::WorkEnvironmentId::parse(&desk),
        work_pane_rect(rect),
    ) else {
        return rejected_operation();
    };
    let target = match target {
        zephium_ipc::WorkPaneTarget::Tab { id } => {
            if !bounded(&id, MAX_ITEM_ID_BYTES) {
                return rejected_operation();
            }
            match ItemId::parse(&id) {
                Some(id) => zephium_app::WorkPaneTarget::Tab(id),
                None => return rejected_operation(),
            }
        }
        zephium_ipc::WorkPaneTarget::Url { url } => {
            if !trusted_web_url(&url) {
                return rejected_operation();
            }
            zephium_app::WorkPaneTarget::Url(url)
        }
    };
    dispatch_operation(
        caller,
        &caller.services.shell,
        Command::WorkPaneShow { desk, target, rect },
    )
}

pub fn work_pane_set_rect(caller: &Client, rect: zephium_ipc::WorkPaneRect, generation: u32) {
    if !caller.current() {
        return;
    }
    let Some(rect) = work_pane_rect(rect) else {
        return;
    };
    caller
        .services
        .shell
        .dispatch(Command::WorkPaneSetRect { rect, generation });
}

pub fn work_pane_hide(caller: &Client, generation: u32) -> zephium_ipc::OperationAdmission {
    if !caller.current() {
        return rejected_operation();
    }
    dispatch_operation(
        caller,
        &caller.services.shell,
        Command::WorkPaneHide { generation },
    )
}
