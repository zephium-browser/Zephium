//! Files from the index of Windows Search, asked over OLE DB. Nothing is
//! walked and nothing is indexed here; without the index there is nothing.

use std::mem::offset_of;
use std::path::Path;
use std::time::SystemTime;

use windows::core::{w, IUnknown, Interface, GUID, HSTRING};
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Search::{
    IAccessor, ICommandText, IDBCreateCommand, IDBCreateSession, IDBInitialize, IDataInitialize,
    IRowset, DBACCESSOR_ROWDATA, DBBINDING, DBPART_LENGTH, DBPART_STATUS, DBPART_VALUE,
    DBSTATUS_S_OK, DBTYPE_WSTR, HACCESSOR, MSDAINITIALIZE,
};
use windows::Win32::UI::Shell::{FOLDERID_Profile, FOLDERID_Recent};

use super::{item, known, text, Com};
use crate::File;

/// The dialect a command is written in: the provider's own.
const DIALECT: GUID = GUID::from_u128(0xc8b521fb_5cf3_11ce_ade5_00aa0044773d);

/// One column of a row, as the provider writes it.
#[repr(C)]
struct Cell {
    length: usize,
    status: u32,
    value: [u16; 2048],
}

#[repr(C)]
struct Row {
    url: Cell,
    kind: Cell,
}

pub fn find(words: &[String], within: Option<&str>, many: usize) -> Vec<File> {
    let folder = match within {
        Some(folder) => Some(folder.to_owned()),
        None => known(&FOLDERID_Profile).and_then(|home| home.to_str().map(str::to_owned)),
    };
    let Some(question) = folder.and_then(|folder| question(words, &folder, many)) else {
        return Vec::new();
    };
    let _com = Com::enter();
    let rows = ask(&question, many).unwrap_or_default();
    let recent = known(&FOLDERID_Recent);
    rows.into_iter()
        .filter_map(|(url, kind)| {
            let path = url.strip_prefix("file:")?.replace('/', "\\");
            let name = path
                .rsplit('\\')
                .next()
                .filter(|n| !n.is_empty())?
                .to_owned();
            Some(File {
                used: recent.as_deref().and_then(|r| used(r, &name, &path)),
                folder: kind == "Directory",
                name,
                path,
            })
        })
        .collect()
}

/// The question in the SQL of Windows Search. A word only ever stands inside
/// quotes: a quote of its own is doubled or dropped.
fn question(words: &[String], folder: &str, many: usize) -> Option<String> {
    let quoted = |s: &str| s.replace('\'', "''");
    let names: Vec<String> = words
        .iter()
        .map(|word| word.replace('"', ""))
        // The index knows no words without a letter or a digit.
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .map(|word| format!("CONTAINS(System.FileName, '\"{}*\"')", quoted(&word)))
        .collect();
    if names.is_empty() || many == 0 {
        return None;
    }
    Some(format!(
        "SELECT TOP {} System.ItemUrl, System.ItemType FROM SystemIndex \
         WHERE SCOPE='file:{}' AND System.ItemType <> '.lnk' AND {} \
         ORDER BY System.DateAccessed DESC",
        many.min(1000),
        quoted(&folder.replace('\\', "/")),
        names.join(" AND "),
    ))
}

/// The address and the kind of each file found.
fn ask(question: &str, many: usize) -> windows::core::Result<Vec<(String, String)>> {
    // SAFETY: each object is made by the system and used on this thread only;
    // the strings live through the calls, and each call is given the id of the
    // interface that is then taken from what it returns.
    let rows: IRowset = unsafe {
        let maker: IDataInitialize = CoCreateInstance(&MSDAINITIALIZE, None, CLSCTX_INPROC_SERVER)?;
        let mut source: Option<IUnknown> = None;
        maker.GetDataSource(
            None,
            CLSCTX_INPROC_SERVER.0,
            w!("Provider=Search.CollatorDSO;Extended Properties='Application=Windows';"),
            &IDBInitialize::IID,
            &mut source,
        )?;
        let source: IDBInitialize = source.ok_or_else(windows::core::Error::empty)?.cast()?;
        source.Initialize()?;
        let session: IDBCreateCommand = source
            .cast::<IDBCreateSession>()?
            .CreateSession(None, &IDBCreateCommand::IID)?
            .cast()?;
        let command: ICommandText = session.CreateCommand(None, &ICommandText::IID)?.cast()?;
        command.SetCommandText(&DIALECT, &HSTRING::from(question))?;
        let mut rows: Option<IUnknown> = None;
        command.Execute(None, &IRowset::IID, None, None, Some(&mut rows))?;
        rows.ok_or_else(windows::core::Error::empty)?.cast()?
    };
    let accessor: IAccessor = rows.cast()?;
    let bind = |ordinal: usize, at: usize| DBBINDING {
        iOrdinal: ordinal,
        obValue: at + offset_of!(Cell, value),
        obLength: at + offset_of!(Cell, length),
        obStatus: at + offset_of!(Cell, status),
        dwPart: (DBPART_VALUE.0 | DBPART_LENGTH.0 | DBPART_STATUS.0) as u32,
        cbMaxLen: size_of::<[u16; 2048]>(),
        wType: DBTYPE_WSTR.0 as u16,
        ..Default::default()
    };
    let columns = [
        bind(1, offset_of!(Row, url)),
        bind(2, offset_of!(Row, kind)),
    ];
    let mut shape = HACCESSOR::default();
    // SAFETY: the bindings describe `Row`, and every offset lies inside it.
    unsafe {
        accessor.CreateAccessor(
            DBACCESSOR_ROWDATA.0 as u32,
            columns.len(),
            columns.as_ptr(),
            size_of::<Row>(),
            &mut shape,
            None,
        )?;
    }
    // SAFETY: a row of zeros is a row with nothing in it.
    let mut row: Box<Row> = unsafe { Box::new(std::mem::zeroed()) };
    let read = |cell: &Cell| {
        if cell.status != DBSTATUS_S_OK.0 as u32 {
            return None;
        }
        // A value too long for its place is not taken at all.
        String::from_utf16(cell.value.get(..cell.length / 2)?).ok()
    };
    let mut found = Vec::new();
    while found.len() < many {
        let mut handle = 0usize;
        let mut got = 0;
        let mut into = [&raw mut handle];
        // SAFETY: room for the one handle that is asked for.
        if unsafe { rows.GetNextRows(0, 0, &mut got, &mut into) }.is_err() || got == 0 {
            break;
        }
        // SAFETY: the row is as large as the accessor says; the handle is one
        // just given, and is released once.
        let filled = unsafe {
            let filled = rows.GetData(handle, shape, (&raw mut *row).cast());
            let _ = rows.ReleaseRows(
                1,
                &handle,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            filled
        };
        if filled.is_ok()
            && let Some(url) = read(&row.url)
        {
            found.push((url, read(&row.kind).unwrap_or_default()));
        }
    }
    // SAFETY: made above, released once.
    let _ = unsafe { accessor.ReleaseAccessor(shape, None) };
    Ok(found)
}

/// Days since it was opened last: Windows keeps a shortcut for that, named
/// like the file. One that leads to another file of that name says nothing.
fn used(recent: &Path, name: &str, path: &str) -> Option<u32> {
    let link = recent.join(format!("{name}.lnk"));
    let opened = std::fs::metadata(&link).ok()?.modified().ok()?;
    let target = text(&item(link.to_str()?)?, &PKEY_Link_TargetParsingPath)?;
    if target.to_lowercase() != path.to_lowercase() {
        return None;
    }
    let ago = SystemTime::now().duration_since(opened).unwrap_or_default();
    u32::try_from(ago.as_secs() / 86400).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_stays_inside_its_quotes() {
        let words = ["x')OR(1=1".to_owned(), "a\"b".to_owned(), "--".to_owned()];
        let asked = question(&words, "C:\\Users\\O'Hara", 8).unwrap();
        assert!(asked.contains("SCOPE='file:C:/Users/O''Hara'"));
        assert!(asked.contains("CONTAINS(System.FileName, '\"x'')OR(1=1*\"')"));
        assert!(asked.contains("'\"ab*\"'"));
        assert_eq!(asked.matches("CONTAINS").count(), 2);
        assert!(question(&["--".to_owned()], "C:\\", 8).is_none());
    }
}
