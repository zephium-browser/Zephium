use tauri_specta::Builder;
use zephium_ipc::agent_session::*;

pub(super) fn register_types(builder: Builder<tauri::Wry>) -> Builder<tauri::Wry> {
    builder
        .typ::<AgentProviderV1>()
        .typ::<AgentFolderV1>()
        .typ::<AgentStartV1>()
        .typ::<AgentSessionIdV1>()
        .typ::<AgentDiscoverV1>()
        .typ::<AgentDiscoverPageV1>()
        .typ::<AgentContinueV1>()
        .typ::<AgentSendInputV1>()
        .typ::<AgentSendV1>()
        .typ::<AgentAnswerV1>()
        .typ::<AgentConfigureV1>()
        .typ::<AgentItemsPageV1>()
        .typ::<AgentHandoffChipV1>()
        .typ::<AgentPairV1>()
        .typ::<AgentAcpV1>()
        .typ::<AgentSessionsChanged>()
        .typ::<AgentTilesChanged>()
        .typ::<AgentNeedsChanged>()
        .typ::<AgentStreamV1>()
        .typ::<AgentRefusalV1>()
}
