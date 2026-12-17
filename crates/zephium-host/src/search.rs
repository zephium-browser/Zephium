use super::*;
fn search_action_in_bounds(action: &zephium_ipc::SearchAction) -> bool {
    use zephium_ipc::SearchAction;

    match action {
        SearchAction::OpenDesk { .. } => true,
        SearchAction::FocusDeskSearch { id, .. } => {
            zephium_core::home::SearchId::parse(id).is_some()
        }
        SearchAction::OpenNote { id } => zephium_core::resources::valid_id(id),
        SearchAction::ActivateTab { id } => bounded(id, MAX_ITEM_ID_BYTES),
        SearchAction::OpenUrl { url } => bounded(url, MAX_NAVIGATION_INPUT_BYTES),
        // The launcher may only run registry commands. Context-menu actions
        // resolve against an armed target and are reachable from main chrome
        // alone; the panel must never be able to replay one.
        SearchAction::RunCommand { id } => {
            bounded(id, MAX_COMMAND_ID_BYTES) && zephium_core::commands::get(id).is_some()
        }
    }
}

pub fn newtab_search_context(
    caller: &Client,
    tab_id: String,
) -> Option<zephium_ipc::SearchContext> {
    let app = caller.clone();
    if !caller.current() || ItemId::parse(&tab_id).is_none() {
        return None;
    }
    static NEXT_SEARCH_SESSION: AtomicU64 = AtomicU64::new(1);
    let session = NEXT_SEARCH_SESSION
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
            value.checked_add(1)
        })
        .ok()?;
    let owner = app.scope();
    Some(zephium_ipc::SearchContext {
        window_id: owner.window_id.clone(),
        profile_id: owner.profile_id.clone(),
        space_id: owner.space_id.clone(),
        session_id: format!("newtab:{tab_id}:{session}"),
        request_id: session.to_string(),
        plain: None,
        source_moment: None,
    })
}

pub fn newtab_search(caller: &Client, query: String, context: zephium_ipc::SearchContext) -> bool {
    let app = caller.clone();
    let shell = caller.services.shell.clone();
    if !caller.current()
        || !bounded(&query, MAX_LAUNCHER_QUERY_BYTES)
        || !newtab_context_valid(caller, &context)
    {
        return false;
    }
    let accepted = shell.dispatch(Command::SearchScoped {
        query: query.clone(),
        context: Box::new(context.clone()),
        mini: false,
    });
    if accepted {
        search_providers::schedule(app, shell, query, context);
    }
    accepted
}

fn newtab_context_valid(caller: &Client, context: &zephium_ipc::SearchContext) -> bool {
    context.window_id == caller.scope().window_id
        && context.space_id == caller.scope().space_id
        && context.profile_id == caller.scope().profile_id
        && context
            .session_id
            .strip_prefix("newtab:")
            .and_then(|value| value.split_once(':'))
            .filter(|(_, nonce)| {
                !nonce.is_empty()
                    && nonce.len() <= 20
                    && nonce.bytes().all(|byte| byte.is_ascii_digit())
            })
            .and_then(|(id, _)| ItemId::parse(id))
            .is_some()
        && context
            .source_moment
            .as_deref()
            .is_none_or(zephium_core::work::threads::valid_moment)
        && bounded(&context.request_id, 64)
        && !context.request_id.is_empty()
        && bounded(&context.window_id, 64)
        && bounded(&context.profile_id, 64)
        && bounded(&context.space_id, 64)
}

pub fn newtab_cancel(caller: &Client, context: zephium_ipc::SearchContext) -> bool {
    let shell = caller.services.shell.clone();
    if !caller.current() || !newtab_context_valid(caller, &context) {
        return false;
    }
    search_providers::cancel(&context.session_id);
    shell.dispatch(Command::CancelSearch {
        session_id: context.session_id,
    })
}

pub fn newtab_run(
    caller: &Client,
    action: zephium_ipc::SearchAction,
    context: zephium_ipc::SearchContext,
) -> zephium_ipc::OperationAdmission {
    let app = caller.clone();
    let shell = caller.services.shell.clone();
    if !caller.current()
        || !newtab_context_valid(caller, &context)
        || !search_action_in_bounds(&action)
    {
        return rejected_operation();
    }
    dispatch_operation(
        &app,
        &shell,
        Command::RunSearchAction {
            context: Box::new(context),
            action,
            background: false,
            replace: None,
            new_mini: false,
        },
    )
}
