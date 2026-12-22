//! What the registry says about the person's choice, apart from reading it,
//! so the decisions are tested on every platform.

/// Windows 11 keeps the choice it acts on under `UserChoiceLatest` and
/// leaves the older `UserChoice` behind with whatever it held before, so the
/// newer key decides wherever Windows wrote one.
pub(super) fn effective_choice<'a>(
    latest: Option<&'a str>,
    legacy: Option<&'a str>,
) -> Option<&'a str> {
    latest.filter(|prog_id| !prog_id.is_empty()).or(legacy)
}

/// The quoted absolute program of an open command this app writes. Earlier
/// releases passed the link without `--`.
pub(super) fn command_program(command: &str) -> Option<&str> {
    let (program, rest) = command.strip_prefix('"')?.split_once('"')?;
    let absolute = program.starts_with(r"\\")
        || matches!(program.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic());
    (matches!(rest, r#" -- "%1""# | r#" "%1""#) && absolute).then_some(program)
}

/// Whether `command` starts a program that exists.
pub(super) fn reaches_program(command: Option<&str>, exists: impl Fn(&str) -> bool) -> bool {
    command.and_then(command_program).is_some_and(exists)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newer_user_choice_decides_where_windows_wrote_one() {
        let latest = effective_choice(Some("ZephiumURL"), Some("MSEdgeHTM"));
        assert_eq!(latest, Some("ZephiumURL"));
        let elsewhere = effective_choice(Some("ChromeHTML"), Some("ZephiumURL"));
        assert_eq!(elsewhere, Some("ChromeHTML"));
        assert_eq!(
            effective_choice(None, Some("ZephiumURL")),
            Some("ZephiumURL")
        );
        assert_eq!(
            effective_choice(Some(""), Some("ZephiumURL")),
            Some("ZephiumURL")
        );
        assert_eq!(effective_choice(None, None), None);
    }

    #[test]
    fn only_a_command_that_starts_an_existing_program_reaches_it() {
        let program = r"C:\Zephium\zephium.exe";
        let present = |path: &str| path == program;
        for command in [
            r#""C:\Zephium\zephium.exe" -- "%1""#,
            r#""C:\Zephium\zephium.exe" "%1""#,
        ] {
            assert!(reaches_program(Some(command), present), "{command}");
            assert!(!reaches_program(Some(command), |_| false), "{command}");
        }
        for command in [
            "",
            r"C:\Zephium\zephium.exe %1",
            r#""C:\Zephium\zephium.exe""#,
            r#""C:\Zephium\zephium.exe" -- "%1" --extra"#,
            r#""zephium.exe" -- "%1""#,
        ] {
            assert!(!reaches_program(Some(command), |_| true), "{command}");
        }
        assert!(!reaches_program(None, |_| true));
    }
}
