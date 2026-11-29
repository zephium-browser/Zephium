use std::{io, path::Path};

use ::windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, LPARAM, WPARAM},
        Globalization::{CompareStringOrdinal, CSTR_EQUAL},
        System::Registry::{
            RegCloseKey, RegCreateKeyExW, RegGetValueW, RegOpenKeyExW, RegSetValueExW, HKEY,
            HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_EXPAND_SZ,
            REG_OPTION_NON_VOLATILE, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
        },
        UI::WindowsAndMessaging::{
            SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
        },
    },
};

use super::{CliPathStatus, Operation};

const PATH_LIMIT: usize = 32_767;

pub(super) fn apply(operation: Operation, source: &Path, name: &str) -> io::Result<CliPathStatus> {
    let dir = source.with_file_name("bin");
    let exe = dir.join(format!("{name}.exe"));
    let entry = dir
        .to_str()
        .filter(|value| !value.contains([';', '%']))
        .ok_or(io::ErrorKind::InvalidInput)?;

    if matches!(operation, Operation::Install) && (!source.is_file() || !exe.is_file()) {
        return Err(io::ErrorKind::NotFound.into());
    }
    let key = Key::open(operation)?;
    let current = key.as_ref().map(Key::path).transpose()?.unwrap_or_default();
    let updated = match operation {
        Operation::Status => None,
        Operation::Install => change(&current, entry, true),
        Operation::Remove => change(&current, entry, false),
    };
    if let (Some(updated), Some(key)) = (&updated, key) {
        key.set_path(updated)?;
        broadcast();
    }

    let on_path = exe.is_file() && has_path(updated.as_deref().unwrap_or(&current), entry);
    Ok(CliPathStatus {
        installed: on_path,
        on_path,
        version: None,
        path: on_path.then(|| exe.to_string_lossy().into_owned()),
        shell_setup: None,
    })
}

fn has_path(current: &str, entry: &str) -> bool {
    current.split(';').any(|path| same_path(path, entry))
}

fn same_path(left: &str, right: &str) -> bool {
    if left.is_ascii() && right.is_ascii() {
        return left.eq_ignore_ascii_case(right);
    }
    let left: Vec<_> = left.encode_utf16().collect();
    let right: Vec<_> = right.encode_utf16().collect();
    unsafe { CompareStringOrdinal(&left, &right, true) == CSTR_EQUAL }
}

fn change(current: &str, entry: &str, install: bool) -> Option<String> {
    match (install, has_path(current, entry)) {
        (true, false) if current.is_empty() => Some(entry.into()),
        (true, false) => Some(format!("{current};{entry}")),
        (false, true) => Some(
            current
                .split(';')
                .filter(|path| !same_path(path, entry))
                .collect::<Vec<_>>()
                .join(";"),
        ),
        _ => None,
    }
}

struct Key(HKEY);

impl Key {
    fn open(operation: Operation) -> io::Result<Option<Self>> {
        let mut key = HKEY::default();
        let access = if matches!(operation, Operation::Status) {
            KEY_QUERY_VALUE
        } else {
            KEY_QUERY_VALUE | KEY_SET_VALUE
        };
        let status = unsafe {
            if matches!(operation, Operation::Install) {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    w!("Environment"),
                    None,
                    PCWSTR::null(),
                    REG_OPTION_NON_VOLATILE,
                    access,
                    None,
                    &mut key,
                    None,
                )
            } else {
                RegOpenKeyExW(HKEY_CURRENT_USER, w!("Environment"), None, access, &mut key)
            }
        };
        if status == ERROR_FILE_NOT_FOUND && !matches!(operation, Operation::Install) {
            return Ok(None);
        }
        status.ok().map_err(io::Error::other)?;
        Ok(Some(Self(key)))
    }

    fn path(&self) -> io::Result<String> {
        let flags = RRF_NOEXPAND | RRF_RT_REG_EXPAND_SZ | RRF_RT_REG_SZ;
        let mut bytes = 0;
        let status = unsafe {
            RegGetValueW(
                self.0,
                PCWSTR::null(),
                w!("Path"),
                flags,
                None,
                None,
                Some(&mut bytes),
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(String::new());
        }
        status.ok().map_err(io::Error::other)?;
        if bytes as usize > PATH_LIMIT * 2 || bytes % 2 != 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }

        let mut value = vec![0u16; bytes as usize / 2];
        unsafe {
            RegGetValueW(
                self.0,
                PCWSTR::null(),
                w!("Path"),
                flags,
                None,
                Some(value.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        }
        .ok()
        .map_err(io::Error::other)?;
        let value = &value[..bytes as usize / 2];
        let value = value.strip_suffix(&[0]).ok_or(io::ErrorKind::InvalidData)?;
        if value.contains(&0) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        String::from_utf16(value).map_err(io::Error::other)
    }

    fn set_path(&self, value: &str) -> io::Result<()> {
        let bytes: Vec<_> = value
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        if bytes.len() > PATH_LIMIT * 2 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        unsafe { RegSetValueExW(self.0, w!("Path"), None, REG_EXPAND_SZ, Some(&bytes)) }
            .ok()
            .map_err(io::Error::other)
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

fn broadcast() {
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("Environment").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_other_entries_and_removes_all_case_variants() {
        let bin = r"C:\Users\Ada\Zephium\bin";
        let original = r"%USERPROFILE%\bin;C:\Other;";
        let installed = change(original, bin, true).unwrap();
        assert_eq!(installed, format!("{original};{bin}"));
        assert!(change(&installed, &bin.to_ascii_uppercase(), true).is_none());
        assert_eq!(
            change(
                &format!("{installed};{}", bin.to_ascii_uppercase()),
                bin,
                false
            )
            .as_deref(),
            Some(original)
        );
        assert!(change(original, bin, false).is_none());
        assert_eq!(change("", bin, true).as_deref(), Some(bin));
    }
}
