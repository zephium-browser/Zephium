use std::io::{self, IsTerminal};

pub fn color(disabled: bool) -> bool {
    let force =
        std::env::var_os("CLICOLOR_FORCE").is_some_and(|value| value != "0" && !value.is_empty());
    if disabled || !io::stdout().is_terminal() || (!force && std::env::var_os("NO_COLOR").is_some())
    {
        return false;
    }
    enable_color()
}

pub fn width() -> usize {
    columns().unwrap_or(80).max(1)
}

#[cfg(target_os = "macos")]
fn columns() -> Option<usize> {
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    let status = unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut size) };
    (status == 0 && size.ws_col != 0).then_some(usize::from(size.ws_col))
}

#[cfg(windows)]
fn columns() -> Option<usize> {
    use windows::Win32::System::Console::{
        GetConsoleScreenBufferInfo, GetStdHandle, CONSOLE_SCREEN_BUFFER_INFO, STD_OUTPUT_HANDLE,
    };

    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    unsafe { GetConsoleScreenBufferInfo(GetStdHandle(STD_OUTPUT_HANDLE).ok()?, &mut info).ok()? };
    usize::try_from(i32::from(info.srWindow.Right) - i32::from(info.srWindow.Left) + 1)
        .ok()
        .filter(|&width| width != 0)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn columns() -> Option<usize> {
    None
}

#[cfg(windows)]
fn enable_color() -> bool {
    use windows::Win32::System::Console::{
        GetConsoleMode, GetStdHandle, SetConsoleMode, CONSOLE_MODE,
        ENABLE_VIRTUAL_TERMINAL_PROCESSING, STD_OUTPUT_HANDLE,
    };

    unsafe {
        let Ok(out) = GetStdHandle(STD_OUTPUT_HANDLE) else {
            return false;
        };
        let mut mode = CONSOLE_MODE::default();
        GetConsoleMode(out, &mut mode).is_ok()
            && SetConsoleMode(out, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING).is_ok()
    }
}

#[cfg(not(windows))]
fn enable_color() -> bool {
    true
}
