pub mod dispatch;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
pub mod platform;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
pub mod platform;
use zephium_shell::Command;
pub fn command(name: &str) -> Option<Command> {
    Some(match name {
        "field" => Command::Field,
        "new" => Command::New,
        "close" => Command::Close,
        "sidebar" => Command::Sidebar,
        "downloads" => Command::Downloads,
        "recent" => Command::Recent,
        "previous" => Command::Previous,
        "reload" => Command::Reload,
        "back" => Command::Back,
        "forward" => Command::Forward,
        _ => return None,
    })
}
