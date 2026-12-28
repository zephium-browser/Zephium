//! The picker supplies one path. Review holds the exact rows until a decision
//! and never publishes them through the profile feed.
use super::*;
use same_file::Handle;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::{self, BufReader, Read, Write},
    path::PathBuf,
};
use url::Url;

const LIMIT: u64 = 64 * 1024 * 1024;
const FIELD: usize = 16 * 1024;
const INVALID: &str = "Choose a password CSV file in UTF-8 with complete, quoted fields.";
const LARGE: &str = "That file is too large. Bring up to 10,000 passwords at a time.";
const SAVE: &str = "Couldn’t save the file. Choose a new name in a folder you can write to.";
const READ: &str = "Couldn’t open that password file.";
const BIN: &str = "Couldn’t move the original file to the bin. Check it in its folder.";

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub new: usize,
    pub same: usize,
    pub different: usize,
    pub unreadable: usize,
    pub newer: usize,
    pub older: usize,
}
pub struct Review {
    pub counts: Counts,
    entries: Vec<Entry>,
    generation: Arc<()>,
    source: Source,
}
pub struct Source {
    path: PathBuf,
    file: Handle,
    modified: std::time::SystemTime,
    length: u64,
}
struct Entry {
    sign: SignIn,
    changed: i64,
    action: Action,
}
enum Action {
    Add,
    Replace(u64),
    Skip,
    Duplicate,
}

fn regular(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 {
                return false;
            }
        }
        m.is_file()
    })
}
impl Source {
    fn open(path: PathBuf) -> Result<Self> {
        if !regular(&path) {
            return Err(READ);
        }
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.custom_flags(0x00200000);
        }
        let file = options
            .open(&path)
            .and_then(Handle::from_file)
            .map_err(|_| READ)?;
        let meta = file.as_file().metadata().map_err(|_| READ)?;
        if !meta.is_file() {
            return Err(READ);
        }
        if meta.len() > LIMIT {
            return Err(LARGE);
        }
        Ok(Self {
            path,
            file,
            modified: meta.modified().map_err(|_| READ)?,
            length: meta.len(),
        })
    }
    pub(super) fn bin(self) -> Result<()> {
        let current = Self::open(self.path.clone()).map_err(|_| BIN)?;
        if self.file != current.file
            || self.length != current.length
            || self.modified != current.modified
        {
            return Err("The file changed. It was left in its folder.");
        }
        recycle(&self.path).then_some(()).ok_or(BIN)
    }
}

#[cfg(target_os = "macos")]
fn recycle(path: &Path) -> bool {
    use objc2_foundation::{NSFileManager, NSURL};
    NSURL::from_file_path(path).is_some_and(|url| {
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, None)
            .is_ok()
    })
}
#[cfg(windows)]
fn recycle(path: &Path) -> bool {
    use windows::{
        core::HSTRING,
        Win32::{System::Com::*, UI::Shell::*},
    };
    // SAFETY: this worker owns the apartment and drops all shell objects
    // before uninitializing it. Refuse cancellation and permanent deletion.
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return false;
        }
        let result = (|| -> windows::core::Result<bool> {
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            op.SetOperationFlags(
                FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE | FOF_NO_UI | FOF_NOCONFIRMMKDIR,
            )?;
            op.DeleteItem(&item, None)?;
            op.PerformOperations()?;
            Ok(!op.GetAnyOperationsAborted()?.as_bool())
        })();
        CoUninitialize();
        result.unwrap_or(false) && !path.try_exists().unwrap_or(true)
    }
}

// CSV readers that recover a missing quote by consuming the next record
// can pair one person's password with another site. Reject ambiguous input.
fn row(
    bytes: &mut std::iter::Peekable<impl Iterator<Item = io::Result<u8>>>,
) -> Result<Vec<Secret>> {
    let mut fields = Vec::new();
    if bytes.peek().is_none() {
        return Ok(fields);
    }
    loop {
        if fields.len() == 64 {
            return Err(LARGE);
        }
        let mut quoted = matches!(bytes.peek(), Some(Ok(b'"')));
        if quoted {
            bytes.next();
        }
        let mut data = Zeroizing::new(Vec::new());
        let end = loop {
            let next = bytes.next().transpose().map_err(|_| READ)?;
            match next {
                Some(b'"') if quoted => {
                    if matches!(bytes.peek(), Some(Ok(b'"'))) {
                        bytes.next();
                        data.push(b'"')
                    } else {
                        quoted = false;
                        if !matches!(bytes.peek(), None | Some(Ok(b',' | b'\n' | b'\r'))) {
                            return Err(INVALID);
                        }
                    }
                }
                None if quoted => return Err(INVALID),
                Some(b'"' | 0) => return Err(INVALID),
                None => break true,
                Some(b',') if !quoted => break false,
                Some(b'\n' | b'\r') if !quoted => {
                    if next == Some(b'\r') && matches!(bytes.peek(), Some(Ok(b'\n'))) {
                        bytes.next();
                    }
                    break true;
                }
                Some(b) => data.push(b),
            }
            if data.len() > FIELD {
                return Err(LARGE);
            }
        };
        let text = std::str::from_utf8(&data).map_err(|_| INVALID)?;
        fields.push(Zeroizing::new(text.to_owned()));
        if end {
            return Ok(fields);
        }
    }
}

fn read(source: &Source) -> Result<(Vec<Entry>, usize)> {
    let mut reader = BufReader::new(source.file.as_file().take(LIMIT + 1));
    use std::io::BufRead;
    if reader
        .fill_buf()
        .map_err(|_| READ)?
        .starts_with(&[239, 187, 191])
    {
        reader.consume(3);
    }
    let mut bytes = reader.by_ref().bytes().peekable();
    let header = row(&mut bytes)?;
    let index = |key: &str| {
        let mut found = header
            .iter()
            .enumerate()
            .filter(|(_, s)| s.eq_ignore_ascii_case(key));
        let (n, _) = found.next()?;
        found.next().is_none().then_some(n)
    };
    let (Some(site), Some(name), Some(password)) =
        (index("url"), index("username"), index("password"))
    else {
        return Err(INVALID);
    };
    let date = index("timePasswordChanged");
    let escape = index("zephiumEscaped");
    let mut entries = Vec::new();
    let mut bad = 0;
    for n in 0..=MAX_KEPT {
        let mut fields = row(&mut bytes)?;
        if fields.is_empty() {
            break;
        }
        if n == MAX_KEPT {
            return Err(LARGE);
        }
        if fields.len() == 1 && fields[0].is_empty() {
            continue;
        }
        let entry = (|| {
            if fields.len() != header.len() {
                return None;
            }
            let raw = fields[site].as_str();
            let (_, rest) = raw.split_once("://")?;
            if rest.starts_with('/')
                || raw.contains(['\\', '\r', '\n', '\t'])
                || raw.trim() != raw
                || rest.split(['/', '?', '#']).next()?.contains('@')
            {
                return None;
            }
            let url = Url::parse(raw).ok()?;
            let site = SignInSite::of(&url)?;
            if site.as_str().len() > 2048 || url.host_str()?.len() > 253 {
                return None;
            }
            let flags = escape.map_or(0, |i| fields[i].parse::<u8>().unwrap_or(0));
            let mut field = |i: usize, flag: u8| {
                let mut value = std::mem::take(&mut *fields[i]);
                if flags & flag != 0 && value.starts_with('\'') {
                    value.remove(0);
                }
                value
            };
            let name = field(name, 1);
            if name.trim() != name
                || name
                    .chars()
                    .any(|c| matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
            {
                return None;
            }
            let sign = SignIn::new(site, name, field(password, 2))?;
            if !sign.name.is_empty() && sign.name == *sign.password {
                return None;
            }
            let changed = date
                .and_then(|i| fields[i].parse::<i64>().ok())
                .filter(|v| *v > 0 && *v <= now() * 1000)
                .unwrap_or_default();
            Some(Entry {
                sign,
                changed,
                action: Action::Add,
            })
        })();
        if let Some(entry) = entry {
            entries.push(entry)
        } else {
            bad += 1
        }
    }
    if reader.into_inner().limit() == 0 {
        return Err(LARGE);
    }
    Ok((entries, bad))
}

impl Service {
    pub(super) fn review(&mut self, path: PathBuf) -> Result<Review> {
        let source = Source::open(path)?;
        let (mut entries, unreadable) = read(&source)?;
        let mut counts = Counts {
            unreadable,
            ..Default::default()
        };
        let generation = self.generation.clone();
        let kept = self.open()?;
        let mut existing = HashMap::new();
        let mut seen = HashSet::new();
        for one in &kept.logins {
            let key = (&one.site, one.name.as_str());
            existing.entry(key).or_insert_with(Vec::new).push(one);
            seen.insert((key, one.password.as_str()));
        }
        let mut incoming = HashMap::new();
        for e in &entries {
            *incoming
                .entry((e.sign.site.clone(), e.sign.name.clone()))
                .or_insert(0usize) += 1;
        }
        let mut fresh = HashSet::new();
        for e in &mut entries {
            let s = &e.sign;
            let key = (&s.site, s.name.as_str());
            if !seen.insert((key, s.password.as_str())) {
                counts.same += 1;
                e.action = Action::Duplicate;
            } else if !existing.contains_key(&key) && fresh.insert(key) {
                counts.new += 1;
            } else {
                counts.different += 1;
                if let Some([one]) = existing.get(&key).map(Vec::as_slice)
                    && incoming[&(s.site.clone(), s.name.clone())] == 1
                    && e.changed > 0
                    && one.changed > 0
                {
                    if e.changed > one.changed {
                        counts.newer += 1;
                        e.action = Action::Replace(one.id);
                    }
                    if e.changed < one.changed {
                        counts.older += 1;
                        e.action = Action::Skip;
                    }
                }
            }
        }
        // Exact duplicates are skipped even when the person keeps both.
        entries.retain(|e| !matches!(e.action, Action::Duplicate));
        Ok(Review {
            counts,
            entries,
            generation,
            source,
        })
    }
    pub(super) fn import(&mut self, review: Review, newer: bool) -> Result<Source> {
        if !Arc::ptr_eq(&review.generation, &self.generation) {
            return Err(STALE);
        }
        if !review.entries.is_empty() {
            self.change(|kept| {
                let used = kept.next_use();
                let mut positions = HashMap::new();
                for (i, l) in kept.logins.iter().enumerate() {
                    positions.insert(l.id, i);
                }
                for e in review.entries {
                    if newer {
                        match e.action {
                            Action::Skip | Action::Duplicate => continue,
                            Action::Replace(id) => {
                                let one = &mut kept.logins[*positions.get(&id).ok_or(STALE)?];
                                kept.next = kept.next.checked_add(1).ok_or(STALE)?;
                                one.id = kept.next;
                                one.password = e.sign.password;
                                one.changed = e.changed;
                                one.used = used;
                                continue;
                            }
                            Action::Add => {}
                        }
                    }
                    if kept.logins.len() >= MAX_KEPT {
                        return Err(
                            "There is no room for all these passwords. Nothing was changed.",
                        );
                    }
                    kept.next = kept.next.checked_add(1).ok_or(STALE)?;
                    kept.logins.push(One {
                        id: kept.next,
                        site: e.sign.site,
                        name: e.sign.name,
                        password: e.sign.password,
                        used,
                        changed: e.changed,
                    });
                }
                Ok(())
            })?;
        }
        Ok(review.source)
    }
}

fn cell(out: &mut impl Write, text: &str) -> io::Result<bool> {
    let escape = text
        .trim_start()
        .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
        || text.starts_with(['\t', '\n', '\r']);
    out.write_all(if escape { b"\"'" } else { b"\"" })?;
    for (i, part) in text.split('"').enumerate() {
        if i != 0 {
            out.write_all(b"\"\"")?
        }
        out.write_all(part.as_bytes())?;
    }
    out.write_all(b"\"")?;
    Ok(escape)
}
fn write(kept: &Kept, out: &mut impl Write) -> io::Result<bool> {
    let mut escaped = false;
    out.write_all(b"name,url,username,password,timePasswordChanged,zephiumEscaped\r\n")?;
    for one in &kept.logins {
        cell(out, one.site.name())?;
        out.write_all(b",")?;
        cell(out, one.site.as_str())?;
        out.write_all(b",")?;
        let name = cell(out, &one.name)?;
        out.write_all(b",")?;
        let password = cell(out, &one.password)?;
        escaped |= name || password;
        writeln!(
            out,
            ",{},{}\r",
            one.changed,
            u8::from(name) + 2 * u8::from(password)
        )?;
    }
    out.flush()?;
    Ok(escaped)
}

pub(super) fn export(kept: &Kept, path: PathBuf) -> Result<bool> {
    write_new(&path, |file| write(kept, &mut io::BufWriter::new(file)))
}

fn write_new(path: &Path, write: impl FnOnce(&fs::File) -> io::Result<bool>) -> Result<bool> {
    if path
        .extension()
        .is_none_or(|s| !s.eq_ignore_ascii_case("csv"))
    {
        return Err("Use a new file name ending in .csv.");
    }
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts.open(path).map_err(|_| SAVE)?;
    if let Ok(escaped) = write(&file).and_then(|escaped| file.sync_all().map(|()| escaped)) {
        return Ok(escaped);
    }
    let _ = file.set_len(0);
    if Handle::from_file(file).is_ok_and(|f| Handle::from_path(path).is_ok_and(|p| f == p))
        && fs::remove_file(path).is_ok()
    {
        return Err(SAVE);
    }
    Err("Saving failed. Check the chosen folder for an incomplete file.")
}

#[test]
fn a_failed_export_leaves_no_partial_file_and_never_clobbers_a_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chosen.csv");
    for replace in [false, true] {
        assert!(write_new(&path, |mut out| {
            out.write_all(b"fixture")?;
            if replace {
                fs::rename(&path, dir.path().join("moved.csv")).unwrap();
                fs::write(&path, b"unrelated").unwrap();
            }
            Err(io::ErrorKind::StorageFull.into())
        })
        .is_err());
        if replace {
            assert_eq!(fs::read(&path).unwrap(), b"unrelated");
            assert_eq!(fs::metadata(dir.path().join("moved.csv")).unwrap().len(), 0);
        } else {
            assert!(!path.exists());
        }
    }
}
