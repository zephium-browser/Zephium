// Keep only the messages the native shell uses. The full catalogues
// contain thousands of strings from the previous interface.
fn messages() {
    let keys = [
        ("Name", "settings_skills_name"),
        ("Instructions", "settings_skills_instructions"),
        ("When to use it", "settings_skills_when"),
        ("New skill", "settings_skills_new"),
        ("Change plan", "account_plans_change"),
        ("Checking…", "account_usage_loading"),
        ("Delete account", "account_delete"),
        ("High", "model_effort_high"),
        ("Medium", "model_effort_medium"),
        ("Low", "model_effort_low"),
        ("Open", "page_request_open"),
        ("Plan", "account_plan_title"),
        ("Reconnect", "connections_reconnect"),
        ("Refresh", "native_refresh"),
        ("Signed in", "connections_signed_in"),
        ("Thinking", "agent_thinking"),
        ("This device", "account_device_this"),
        ("Turn off", "connections_turn_off"),
        ("Turn on", "connections_turn_on"),
        ("Usage", "account_panel_usage"),
        ("Zephium account", "settings_identity_account"),
        ("Cancel", "action_cancel"),
        ("Automatic", "pref_ai_model_option_0"),
        ("Reset to default", "ntp_reset"),
        ("Edit", "settings_memory_edit"),
        ("Forget", "settings_memory_forget"),
        ("Next", "work_next"),
        ("Previous", "work_previous"),
        ("Allow", "permission_allow"),
        ("Never", "settings_sites_never"),
        ("Show", "work_line_show"),
        ("Hide", "about_diagnostics_hide"),
        ("General", "section_general"),
        ("Account", "section_account"),
        ("Profiles", "section_profiles"),
        ("Look", "section_appearance"),
        ("Passwords", "menu_passwords"),
        ("Search", "section_search"),
        ("Privacy", "section_privacy"),
        ("Agent", "tasks_agent"),
        ("Connections", "section_mcp"),
        ("Extensions", "section_extensions"),
        ("Shortcuts", "settings_keyboard"),
        ("About", "section_about"),
        ("Languages", "section_languages"),
        ("Settings", "settings_title"),
        ("Find a setting", "settings_search"),
        ("System", "theme_system"),
        ("Interface language", "pref_languages_interface"),
        ("Preferred website languages", "pref_languages_preferred"),
        ("Check spelling", "pref_languages_spelling"),
        ("Skills", "section_skills"),
        ("Memory", "section_memory"),
        ("Today", "tool_today"),
        ("History", "menu_history"),
        ("Downloads", "menu_downloads"),
        ("Appearance", "settings_appearance"),
        ("Notes", "tool_notes"),
        ("Tasks", "tool_tasks"),
        ("Default search engine", "settings_search_engine"),
    ];
    println!("cargo:rerun-if-changed=../../locales");
    let mut code = String::from(
        "fn translate(lang:&str,label:&'static str)->&'static str{match (lang,label){\n",
    );
    for tag in [
        "de", "es", "fr", "it", "ja", "ko", "pt-BR", "ru", "tr", "uk", "zh-CN", "zh-TW",
    ] {
        let file = std::fs::read(format!("../../locales/{tag}.json")).expect("read language");
        let strings: serde_json::Value = serde_json::from_slice(&file).expect("parse language");
        for (label, key) in keys {
            if let Some(text) = strings[key].as_str().filter(|s| !s.trim().is_empty()) {
                code.push_str(&format!("({tag:?},{label:?})=>{text:?},\n"));
            }
        }
    }
    code.push_str("_=>label}}");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("build directory"));
    std::fs::write(out.join("messages.rs"), code).expect("write messages");
}

mod package_blocker;

fn main() {
    package_blocker::package();
    messages();
    // Resource compilation needs the Windows SDK on the packaging host.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=../../packaging/windows/browser.rc");
        println!("cargo:rerun-if-changed=../../packaging/icons/icon.ico");
        println!("cargo:rerun-if-changed=../../packaging/segment-heap.manifest");
        let v = env!("CARGO_PKG_VERSION");
        let resource = include_str!("../../packaging/windows/browser.rc")
            .replace(
                "@NUMBERS@",
                &format!(
                    "{},{},{}",
                    env!("CARGO_PKG_VERSION_MAJOR"),
                    env!("CARGO_PKG_VERSION_MINOR"),
                    env!("CARGO_PKG_VERSION_PATCH")
                ),
            )
            .replace("@VERSION@", v)
            .replace(
                "@ROOT@",
                &std::path::Path::new("../../packaging")
                    .canonicalize()
                    .unwrap()
                    .display()
                    .to_string()
                    .trim_start_matches(r"\\?\")
                    .replace('\\', "/"),
            );
        let path =
            std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("browser.rc");
        std::fs::write(&path, resource).unwrap();
        // Tests and examples need the manifest too: without its common controls
        // they cannot start.
        embed_resource::compile_for_everything(path, embed_resource::NONE)
            .manifest_required()
            .unwrap();
        println!("cargo:rustc-link-arg=/MANIFEST:NO");
    }
}
