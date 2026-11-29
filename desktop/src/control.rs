use tauri_specta::Builder;
use zephium_ipc::control::*;

pub(super) fn register_types(builder: Builder<tauri::Wry>) -> Builder<tauri::Wry> {
    builder
        .typ::<ControlConfirmV1>()
        .typ::<ControlPairV1>()
        .typ::<ControlSettingsV1>()
        .typ::<ControlPairAnswerV1>()
}
