//! Temporary folders can inherit write access for other accounts. Storage that
//! only trusts private folders, such as the blocker cache, then refuses them.
use anyhow::{ensure, Result};
use std::{
    mem::size_of,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
};
use windows::{
    core::{HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{LocalFree, HANDLE, HLOCAL},
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
                SetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT,
            },
            GetSecurityDescriptorDacl, GetTokenInformation, TokenUser, DACL_SECURITY_INFORMATION,
            PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, TOKEN_QUERY, TOKEN_USER,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    },
};

struct Local(*mut std::ffi::c_void);
impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: the system allocated this block for us and it is freed once.
        let _ = unsafe { LocalFree(Some(HLOCAL(self.0))) };
    }
}

fn current_user() -> Result<String> {
    let mut token = HANDLE::default();
    // Large enough for TOKEN_USER and the longest account identifier.
    let mut user = [0usize; 32];
    let mut written = 0;
    let mut text = PWSTR::null();
    // SAFETY: every output is live, aligned and passed with its own size; the
    // identifier points into `user`, and its text is copied before it is freed.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let token = OwnedHandle::from_raw_handle(token.0);
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenUser,
            Some(user.as_mut_ptr().cast()),
            size_of_val(&user) as u32,
            &mut written,
        )?;
        ensure!(written as usize >= size_of::<TOKEN_USER>(), "account");
        let sid = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        ConvertSidToStringSidW(sid, &mut text)?;
        let _text = Local(text.0.cast());
        Ok(text.to_string()?)
    }
}

/// Replaces `path`'s access list with `sddl`, inheriting nothing.
fn protect(path: &Path, sddl: &str) -> Result<()> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let mut present = Default::default();
    let mut defaulted = Default::default();
    let mut acl = std::ptr::null_mut();
    let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: both strings end in NUL, and the access list stays inside the
    // descriptor, which lives until the call that copies it returns.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &HSTRING::from(sddl),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )?;
        let _descriptor = Local(descriptor.0);
        GetSecurityDescriptorDacl(descriptor, &mut present, &mut acl, &mut defaulted)?;
        ensure!(present.as_bool() && !acl.is_null(), "access list");
        SetNamedSecurityInfoW(
            PCWSTR(path.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(acl),
            None,
        )
        .ok()?;
    }
    Ok(())
}

/// Leaves a new, empty folder to this user, the system and administrators,
/// and so everything later made in it.
pub(crate) fn keep_private(path: &Path) -> Result<()> {
    let user = current_user()?;
    protect(
        path,
        &format!("D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"),
    )?;
    // Whatever another account put here before now would keep its own access.
    ensure!(
        std::fs::read_dir(path)?.next().is_none(),
        "temporary folder is not empty"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProfileDirectory;
    use zephium_blocker::{
        compile_into_cache, CompiledArtifactCacheConfig, PolicySource, SourceFormat, SourceId,
        StaticPolicyCatalog,
    };

    /// Whether the blocker would keep a compiled list in `root`.
    fn keeps_a_list(root: &Path) -> bool {
        let list = PolicySource::new(
            SourceId::new("test").unwrap(),
            SourceFormat::Standard,
            "||ads.example^".into(),
        );
        let catalog = StaticPolicyCatalog::new(vec![list]).unwrap().encode(None);
        let cache = root.join("cache");
        let config = CompiledArtifactCacheConfig::new(&cache).unwrap();
        assert!(compile_into_cache(&catalog, config).is_some());
        cache.join("current.bin").is_file()
    }

    #[test]
    fn a_temporary_profile_is_private_where_other_accounts_may_write() {
        let shared = tempfile::tempdir().unwrap();
        protect(shared.path(), "D:P(A;OICI;FA;;;WD)").unwrap();
        assert!(!keeps_a_list(shared.path()));
        let (dir, _temp) = ProfileDirectory::throwaway_in(shared.path()).unwrap();
        assert!(keeps_a_list(&dir.path));
    }

    #[test]
    fn a_folder_something_was_already_put_in_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("planted"), []).unwrap();
        assert!(keep_private(folder.path()).is_err());
    }
}
