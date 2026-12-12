//! Native paths and `file:` URLs, read the same way on every platform.
//!
//! A file URL names the platform of the path it carries: `file:///C:/dir` is a
//! Windows drive path even when a macOS or Linux process reads it, and
//! `file:///home/x` is a POSIX path even on Windows. `Url::to_file_path`
//! follows the running host instead, so shared records and their tests use
//! these conversions.

use url::Url;

/// The native path a `file:` URL names, or `None` when it is not a plain local
/// file address.
///
/// `file:///C:/dir` is `C:\dir`, `file:///home/x` is `/home/x`, and
/// `file://server/share/x` is the UNC path `\\server\share\x`. A trailing
/// slash stays. Percent-encoded bytes are decoded as UTF-8. An empty
/// authority means the local machine, as `localhost` does. A query, fragment,
/// credentials, an embedded NUL or an invalid escape is refused.
pub fn to_path(url: &Url) -> Option<String> {
    if url.scheme() != "file"
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let decoded = decode(url.path())?;
    let named_host = url
        .host_str()
        .filter(|host| !host.is_empty() && !host.eq_ignore_ascii_case("localhost"));
    if let Some(host) = named_host {
        // A named host is a Windows network share: \\server\share\...
        let tail = decoded.strip_prefix('/')?;
        if tail.is_empty() {
            return None;
        }
        return Some(format!(r"\\{}\{}", host, tail.replace('/', r"\")));
    }
    if let Some(drive) = drive_path(&decoded) {
        return Some(drive);
    }
    decoded.starts_with('/').then_some(decoded)
}

/// The `file:` URL for a native path, or `None` when it is not an absolute
/// local path this browser records.
///
/// `C:\dir` is `file:///C:/dir`, `/home/x` is `file:///home/x`, and
/// `\\server\share\x` is `file://server/share/x`. Spaces and other bytes that
/// are not URL path characters are percent-encoded, so [`to_path`] reads the
/// same path back.
pub fn from_path(path: &str) -> Option<Url> {
    if path.is_empty() || path.contains('\0') {
        return None;
    }
    if let Some(share) = path.strip_prefix(r"\\") {
        let (server, tail) = share.split_once(['\\', '/'])?;
        if server.is_empty() || tail.is_empty() {
            return None;
        }
        let tail = tail.replace('\\', "/");
        return Url::parse(&format!("file://{server}/{}", encode_path(&tail))).ok();
    }
    let bytes = path.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\')
    {
        let drive = &path[..2];
        let tail = path[2..].replace('\\', "/");
        return Url::parse(&format!("file:///{drive}{}", encode_path(&tail))).ok();
    }
    if !path.starts_with('/') {
        return None;
    }
    Url::parse(&format!("file://{}", encode_path(path))).ok()
}

/// The origin text Zephium records for a local path: its file URL. A value
/// that is not an absolute local path is kept as given, never invented into
/// an address.
pub fn origin(path: &str) -> String {
    from_path(path).map_or_else(|| path.to_owned(), Into::into)
}

/// A Windows drive path: a leading slash, then `C:` and a separator.
fn drive_path(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    if bytes.len() < 4
        || bytes[0] != b'/'
        || !bytes[1].is_ascii_alphabetic()
        || bytes[2] != b':'
        || !matches!(bytes[3], b'/' | b'\\')
    {
        return None;
    }
    Some(path[1..].replace('/', r"\"))
}

fn decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = hex(*bytes.get(index + 1)?)?;
            let low = hex(*bytes.get(index + 2)?)?;
            out.push((high << 4) | low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    let text = String::from_utf8(out).ok()?;
    (!text.contains('\0')).then_some(text)
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn encode_path(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'.'
            | b'_'
            | b'~'
            | b'/'
            | b':'
            | b'@'
            | b'!'
            | b'$'
            | b'&'
            | b'\''
            | b'('
            | b')'
            | b'*'
            | b'+'
            | b','
            | b';'
            | b'=' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(value: &str) -> Option<String> {
        to_path(&Url::parse(value).unwrap())
    }

    #[test]
    fn a_windows_drive_file_url_is_a_drive_path() {
        assert_eq!(read("file:///C:/dir"), Some(r"C:\dir".into()));
        assert_eq!(
            read("file:///C:/dir/notes.md"),
            Some(r"C:\dir\notes.md".into())
        );
        assert_eq!(read("file:///c:/"), Some(r"c:\".into()));
        assert_eq!(read("file://localhost/C:/dir"), Some(r"C:\dir".into()));
    }

    #[test]
    fn a_posix_file_url_keeps_its_root() {
        assert_eq!(read("file:///home/x"), Some("/home/x".into()));
        assert_eq!(read("file:///"), Some("/".into()));
        assert_eq!(read("file://localhost/home/x"), Some("/home/x".into()));
    }

    #[test]
    fn percent_encoded_spaces_and_reserved_bytes_decode_once() {
        assert_eq!(
            read("file:///C:/My%20Docs/a%23b.md"),
            Some(r"C:\My Docs\a#b.md".into())
        );
        assert_eq!(read("file:///home/a%20b"), Some("/home/a b".into()));
        assert_eq!(read("file:///home/100%25"), Some("/home/100%".into()));
        assert_eq!(read("file:///home/%C3%BC"), Some("/home/ü".into()));
        assert_eq!(read("file:///home/%zz"), None);
        assert_eq!(read("file:///home/%00"), None);
    }

    #[test]
    fn a_named_host_is_a_unc_share() {
        assert_eq!(read("file://server/share"), Some(r"\\server\share".into()));
        assert_eq!(
            read("file://server/share/My%20Docs"),
            Some(r"\\server\share\My Docs".into())
        );
        assert_eq!(read("file://server/"), None);
    }

    #[test]
    fn a_trailing_slash_stays() {
        assert_eq!(read("file:///C:/dir/"), Some(r"C:\dir\".into()));
        assert_eq!(read("file:///home/x/"), Some("/home/x/".into()));
        assert_eq!(
            read("file://server/share/"),
            Some(r"\\server\share\".into())
        );
    }

    #[test]
    fn a_path_becomes_the_file_url_that_reads_back_as_itself() {
        for path in [
            r"C:\dir",
            r"C:\My Docs\a#b?.md",
            r"C:\dir\",
            "/home/x",
            "/home/a b/100%",
            "/home/ü",
            r"\\server\share\My Docs",
            r"\\server\share\",
        ] {
            let url = from_path(path).unwrap_or_else(|| panic!("{path}"));
            assert_eq!(to_path(&url).as_deref(), Some(path), "{url}");
        }
    }

    #[test]
    fn only_a_plain_absolute_local_path_is_a_file_url() {
        assert!(from_path("relative/file").is_none());
        assert!(from_path("C:relative").is_none());
        assert!(from_path("").is_none());
        assert!(from_path(r"\\server").is_none());
        assert!(read("https://example.com/x").is_none());
        assert_eq!(read("file:///home/x?q"), None);
        assert_eq!(read("file:///home/x#top"), None);
        assert!(Url::parse("file://user@host/share").map_or(true, |url| to_path(&url).is_none()));
    }

    #[test]
    fn a_recorded_origin_is_the_file_url_of_its_path() {
        assert_eq!(
            origin(r"C:\Users\ana\project"),
            "file:///C:/Users/ana/project"
        );
        assert_eq!(origin("/Users/ana/project"), "file:///Users/ana/project");
        assert_eq!(origin(r"\\server\share\a b"), "file://server/share/a%20b");
        assert_eq!(origin(""), "");
    }

    #[test]
    fn a_posix_backslash_is_a_name_not_a_separator() {
        let url = from_path("/tmp/a\\b").unwrap();
        assert_eq!(url.as_str(), "file:///tmp/a%5Cb");
        assert_eq!(to_path(&url), Some(r"/tmp/a\b".into()));
    }
}
