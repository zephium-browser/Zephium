//! A page an agent made, shown straight from the folder it works in. The page
//! reaches what lies beside it there and nothing else, and without its address
//! nobody else on this computer finds it.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    task::JoinHandle,
};
use zephium_core::product::ResourceId;
use zephium_product::outside::MADE;

const HEAD: usize = 8 * 1024;
const LARGEST: u64 = 64 << 20;
const AT_ONCE: usize = 24;
const PATIENCE: Duration = Duration::from_secs(5);

/// It may run what it brings. Everything it asks for lies beside it.
const RULES: &str = "default-src 'none'; script-src 'self' 'unsafe-inline' 'unsafe-eval' blob:; \
     style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; \
     media-src 'self' data: blob:; connect-src 'self' data: blob:; worker-src 'self' blob:; \
     frame-src 'self' data: blob:; manifest-src 'self'; base-uri 'self'; form-action 'self'; \
     frame-ancestors 'self'";

pub(super) struct Made {
    root: PathBuf,
    base: zephium_engine::Local,
    task: JoinHandle<()>,
}

impl Drop for Made {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Made {
    pub async fn start(root: PathBuf) -> std::io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let at = listener.local_addr()?;
        let token = [(); 2]
            .map(|()| ResourceId::generate().to_string())
            .concat();
        let token = format!("{}{token}", MADE.trim_start_matches('/'));
        let base = format!("http://{at}/{token}/");
        let folder = Arc::new((root.clone(), at, token));
        let task = tokio::spawn(async move {
            let busy = Arc::new(Semaphore::new(AT_ONCE));
            while let Ok((stream, _)) = listener.accept().await {
                let Ok(turn) = busy.clone().try_acquire_owned() else {
                    continue;
                };
                let folder = folder.clone();
                tokio::spawn(async move {
                    let (root, at, token) = &*folder;
                    let _ =
                        tokio::time::timeout(PATIENCE * 6, serve(stream, root, *at, token)).await;
                    drop(turn);
                });
            }
        });
        Ok(Self {
            root,
            base: zephium_engine::Local::new(base),
            task,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where a file of the folder is found.
    pub fn address(&self, file: &Path) -> Option<String> {
        let mut address = url::Url::parse(self.base.as_str()).ok()?;
        let inner = file.strip_prefix(&self.root).ok()?;
        address
            .path_segments_mut()
            .ok()?
            .pop_if_empty()
            .extend(inner.components().filter_map(|c| c.as_os_str().to_str()));
        Some(address.into())
    }
}

/// A page that can be looked at as it lies there: whole, and not the raw
/// piece of something that has to be built first.
pub(super) fn whole(root: &Path, file: &Path) -> Option<PathBuf> {
    let file = file.canonicalize().ok()?;
    let inner = file.strip_prefix(root).ok()?;
    kind(&file).filter(|kind| kind.starts_with("text/html"))?;
    shown(inner)?;
    let mut dir = file.parent();
    while let Some(d) = dir.filter(|d| d.starts_with(root)) {
        if d.join("package.json").exists() {
            return None;
        }
        dir = d.parent();
    }
    let mut start = vec![];
    let mut open = File::open(&file).ok()?.take(64 * 1024);
    open.read_to_end(&mut start).ok()?;
    let start = String::from_utf8_lossy(&start);
    let head = start.trim_start().get(..9)?.to_ascii_lowercase();
    let begins = head == "<!doctype" || head.starts_with("<html");
    (begins && !start.contains("{{") && !start.contains("{%")).then_some(file)
}

/// No part of the way there is hidden.
fn shown(inner: &Path) -> Option<()> {
    inner
        .components()
        .all(|c| match c {
            std::path::Component::Normal(name) => {
                name.to_str().is_some_and(|n| !n.starts_with('.'))
            }
            _ => false,
        })
        .then_some(())
}

fn kind(file: &Path) -> Option<&'static str> {
    let kind = match file.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" | "gltf" => "application/json",
        "webmanifest" => "application/manifest+json",
        "txt" | "csv" => "text/plain; charset=utf-8",
        "wasm" => "application/wasm",
        "glb" => "model/gltf-binary",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        _ => return None,
    };
    Some(kind)
}

/// Which file of its folder a page shown from there is.
pub fn made_file(url: &str) -> Option<PathBuf> {
    decoded(zephium_product::outside::made_file(url)?).map(PathBuf::from)
}

fn decoded(path: &str) -> Option<String> {
    let (mut out, mut rest) = (vec![], path.as_bytes());
    while let Some((&first, after)) = rest.split_first() {
        let (byte, after) = match first {
            b'%' => {
                let two = std::str::from_utf8(after.get(..2)?).ok()?;
                (u8::from_str_radix(two, 16).ok()?, &after[2..])
            }
            _ => (first, after),
        };
        out.push(byte);
        rest = after;
    }
    String::from_utf8(out).ok()
}

/// The file an address means, if it lies in the folder and may be seen.
fn found(root: &Path, token: &str, target: &str) -> Option<PathBuf> {
    let path = target.split(['?', '#']).next()?;
    let inner = path.strip_prefix('/')?.strip_prefix(token)?;
    let inner = decoded(inner.strip_prefix('/')?)?;
    if inner.contains(['\\', '\0', ':']) {
        return None;
    }
    let mut file = PathBuf::from(&inner);
    if inner.is_empty() || inner.ends_with('/') {
        file.push("index.html");
    }
    shown(&file)?;
    let file = root.join(file).canonicalize().ok()?;
    shown(file.strip_prefix(root).ok()?)?;
    file.is_file().then_some(file)
}

/// The bytes of one request's file, and which of how many they are.
type Part = (Vec<u8>, Option<(u64, u64)>, u64, &'static str);

fn read(file: &Path, range: Option<&str>) -> Option<Part> {
    let kind = kind(file)?;
    let mut open = File::open(file).ok()?;
    let len = open.metadata().ok().filter(|m| m.is_file())?.len();
    if len > LARGEST {
        return None;
    }
    let part = range.and_then(|range| {
        let (from, to) = range.trim().strip_prefix("bytes=")?.split_once('-')?;
        let last = len.checked_sub(1)?;
        let (from, to) = match (from.parse::<u64>(), to.parse::<u64>()) {
            (Ok(from), Ok(to)) => (from, to.min(last)),
            (Ok(from), Err(_)) if to.is_empty() => (from, last),
            (Err(_), Ok(tail)) if from.is_empty() => (len.saturating_sub(tail), last),
            _ => return None,
        };
        (from <= to).then_some((from, to))
    });
    let (from, to) = part.unwrap_or((0, len.saturating_sub(1)));
    open.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = vec![];
    let wanted = if len == 0 { 0 } else { to - from + 1 };
    open.take(wanted).read_to_end(&mut bytes).ok()?;
    Some((bytes, part, len, kind))
}

async fn serve(
    mut stream: TcpStream,
    root: &Path,
    at: SocketAddr,
    token: &str,
) -> std::io::Result<()> {
    let mut head = vec![];
    let whole = async {
        let mut some = [0; 1024];
        while !head.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = stream.read(&mut some).await?;
            if n == 0 || head.len() + n > HEAD {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            head.extend_from_slice(&some[..n]);
        }
        Ok::<_, std::io::Error>(())
    };
    tokio::time::timeout(PATIENCE, whole).await??;
    let head = String::from_utf8_lossy(&head).into_owned();
    let mut lines = head.split("\r\n");
    let mut asked = lines.next().unwrap_or_default().split(' ');
    let (method, target) = (asked.next().unwrap_or(""), asked.next().unwrap_or(""));
    let named = |name: &str| {
        lines.clone().find_map(|line| {
            let (is, value) = line.split_once(':')?;
            is.eq_ignore_ascii_case(name)
                .then(|| value.trim().to_owned())
        })
    };
    // Another site that was given this computer's address has another name.
    let ours = named("host").is_some_and(|host| host == at.to_string());
    let part = if ours && matches!(method, "GET" | "HEAD") {
        let (root, token) = (root.to_owned(), token.to_owned());
        let (target, range) = (target.to_owned(), named("range"));
        tokio::task::spawn_blocking(move || read(&found(&root, &token, &target)?, range.as_deref()))
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    let always = "Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\n\
         X-DNS-Prefetch-Control: off\r\nConnection: close";
    let Some((bytes, part, len, kind)) = part else {
        let gone = format!("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n{always}\r\n\r\n");
        return stream.write_all(gone.as_bytes()).await;
    };
    let status = match part {
        Some((from, to)) => {
            format!("206 Partial Content\r\nContent-Range: bytes {from}-{to}/{len}")
        }
        None => "200 OK".into(),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Accept-Ranges: bytes\r\nContent-Security-Policy: {RULES}\r\n{always}\r\n\r\n",
        bytes.len()
    );
    stream.write_all(head.as_bytes()).await?;
    if method == "GET" {
        stream.write_all(&bytes).await?;
    }
    stream.shutdown().await
}

/// What a new folder is called, by what goes into it: the name it is given,
/// else what it is about before what it is, "tea-page".
pub(super) fn called(words: &str) -> String {
    const LITTLE: &[&str] = &[
        "a",
        "an",
        "the",
        "and",
        "or",
        "is",
        "it",
        "its",
        "my",
        "me",
        "our",
        "your",
        "i",
        "we",
        "you",
        "please",
        "can",
        "could",
        "make",
        "build",
        "create",
        "write",
        "start",
        "begin",
        "do",
        "want",
        "need",
        "new",
        "small",
        "little",
        "simple",
        "short",
        "quick",
        "tiny",
        "basic",
        "nice",
        "beautiful",
        "one",
        "some",
        "just",
    ];
    const NAMED: &[&str] = &["called", "named", "titled"];
    const ABOUT: &[&str] = &["about", "for", "of", "on"];
    /// More about it than its name needs.
    const FURTHER: &[&str] = &[
        "that", "which", "who", "with", "in", "to", "from", "where", "when", "so", "using", "at",
        "by", "as",
    ];
    let words = words.lines().map(str::trim).find(|l| !l.is_empty());
    let words = words.unwrap_or_default().to_lowercase();
    // One sentence says it.
    let mut first = words.split(['.', ',', ';', ':', '!', '?', '(']);
    let says = |part: &&str| part.contains(|c: char| c.is_ascii_alphanumeric());
    let first = first.find(says);
    let said = |words: &str| -> Vec<String> {
        let each = words.split(|c: char| !c.is_ascii_alphanumeric());
        let each = each.filter(|w| w.len() > 1 && w.len() <= 24);
        each.map(str::to_owned).collect()
    };
    let words = said(first.unwrap_or_default());
    // Up to where it only says more, without the words that say nothing.
    let told = |words: &[String], most: usize| -> Vec<String> {
        let more = |w: &String| [NAMED, ABOUT, FURTHER].iter().any(|of| of.contains(&&**w));
        let each = words
            .iter()
            .skip_while(|w| more(w))
            .take_while(|w| !more(w));
        let each = each.filter(|w| !LITTLE.contains(&&***w));
        each.take(most).cloned().collect()
    };
    let named = words.iter().position(|w| NAMED.contains(&&**w));
    let named = named.map(|n| told(&words[n..], 3));
    let mut abouts = words.iter().enumerate();
    let about = abouts.find_map(|(n, w)| {
        let mut name = told(&words[n..], 2);
        if !ABOUT.contains(&&**w) || name.is_empty() {
            return None;
        }
        let says = |w: &&String| ![LITTLE, ABOUT].iter().any(|of| of.contains(&&***w));
        let what = words[..n].iter().rev().find(says);
        name.extend(what.filter(|what| !name.contains(what)).cloned());
        Some(name)
    });
    let name = named.filter(|name| !name.is_empty()).or(about);
    let name = name.unwrap_or_else(|| match told(&words, 4) {
        // One word alone is too little to find it by.
        one if one.len() == 1 => {
            let more = words.iter().filter(|w| !LITTLE.contains(&&***w));
            more.filter(|w| !FURTHER.contains(&&***w))
                .take(3)
                .cloned()
                .collect()
        }
        name => name,
    });
    match name.is_empty() {
        true => "new-work".into(),
        false => name.join("-"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let put = |name: &str, words: &str| {
            let at = root.join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, words).unwrap();
        };
        put("index.html", "<!doctype html><title>Low tide</title>");
        put("art/sun.svg", "<svg/>");
        put(".env", "SECRET=1");
        put(".git/config", "x");
        put("notes.rs", "fn main() {}");
        put("part.html", "<!doctype html>{{ title }}");
        put("app/package.json", "{}");
        put("app/index.html", "<!doctype html>");
        (dir, root)
    }

    async fn ask(made: &Made, target: &str, more: &str) -> String {
        let base = url::Url::parse(made.base.as_str()).unwrap();
        let at = format!("127.0.0.1:{}", base.port().unwrap());
        let mut stream = TcpStream::connect(&at).await.unwrap();
        let host = if more.contains("Host:") {
            String::new()
        } else {
            format!("Host: {at}\r\n")
        };
        let words = format!("GET {target} HTTP/1.1\r\n{host}{more}\r\n");
        stream.write_all(words.as_bytes()).await.unwrap();
        let mut told = vec![];
        stream.read_to_end(&mut told).await.unwrap();
        String::from_utf8_lossy(&told).into_owned()
    }

    #[tokio::test]
    async fn a_page_is_shown_with_what_lies_beside_it_and_nothing_else() {
        let (_dir, root) = folder();
        let made = Made::start(root.clone()).await.unwrap();
        let base = url::Url::parse(made.base.as_str())
            .unwrap()
            .path()
            .to_owned();
        let page = ask(&made, &base, "").await;
        assert!(page.starts_with("HTTP/1.1 200 OK") && page.contains("Low tide"));
        assert!(page.contains("default-src 'none'") && page.contains("no-store"));
        let art = ask(&made, &format!("{base}art/sun.svg"), "").await;
        assert!(art.contains("image/svg+xml"));
        let part = ask(&made, &format!("{base}art/sun.svg"), "Range: bytes=1-3\r\n").await;
        assert!(part.contains("206 Partial Content") && part.ends_with("svg"));
        for target in [
            "/".into(),
            "/index.html".into(),
            format!("{base}.env"),
            format!("{base}%2eenv"),
            format!("{base}.git/config"),
            format!("{base}notes.rs"),
            format!("{base}../{}", root.file_name().unwrap().to_str().unwrap()),
            format!("{base}art/%2e%2e/.env"),
            format!("{base}art%5c..%5c.env"),
            format!("{base}none.html"),
        ] {
            let told = ask(&made, &target, "").await;
            assert!(told.starts_with("HTTP/1.1 404"), "{target}: {told}");
        }
        let other = ask(&made, &base, "Host: example.com\r\n").await;
        assert!(other.starts_with("HTTP/1.1 404"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_link_out_of_the_folder_leads_nowhere() {
        let (_dir, root) = folder();
        let away = tempfile::tempdir().unwrap();
        std::fs::write(away.path().join("own.txt"), "private").unwrap();
        std::os::unix::fs::symlink(away.path().join("own.txt"), root.join("own.txt")).unwrap();
        std::os::unix::fs::symlink(root.join(".env"), root.join("env.txt")).unwrap();
        let made = Made::start(root).await.unwrap();
        let base = url::Url::parse(made.base.as_str())
            .unwrap()
            .path()
            .to_owned();
        for name in ["own.txt", "env.txt"] {
            let told = ask(&made, &format!("{base}{name}"), "").await;
            assert!(told.starts_with("HTTP/1.1 404"), "{told}");
        }
    }

    #[test]
    fn a_folder_is_called_by_what_goes_into_it() {
        for (asked, name) in [
            ("Make a small web page about tea", "tea-page"),
            (
                "Build me a landing page for a bakery in Berlin",
                "bakery-page",
            ),
            (
                "A website for my sister's wedding",
                "sister-wedding-website",
            ),
            (
                "A six second opening for a film called Low tide. The sun sinks.",
                "low-tide",
            ),
            ("Todo app with a dark look", "todo-app"),
            (
                "Create a script that renames photos",
                "script-renames-photos",
            ),
            ("Make a page for me about cats", "cats-page"),
            ("Fix the login bug in the shop", "fix-login-bug"),
            ("\n../../etc", "etc"),
            ("about", "new-work"),
        ] {
            assert_eq!(called(asked), name, "{asked}");
        }
        assert_eq!(called("Żółć"), "new-work");
    }

    #[test]
    fn only_a_whole_page_shows_by_itself() {
        let (_dir, root) = folder();
        assert!(whole(&root, &root.join("index.html")).is_some());
        for not in ["part.html", "app/index.html", "notes.rs", "none.html"] {
            assert!(whole(&root, &root.join(not)).is_none(), "{not}");
        }
        assert!(whole(&root.join("art"), &root.join("index.html")).is_none());
    }
}
