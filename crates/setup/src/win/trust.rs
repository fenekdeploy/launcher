//! Whether a downloaded file is Microsoft's: an Authenticode signature Windows
//! trusts, made by «Microsoft Corporation» with a certificate that chains to one of
//! Microsoft's own roots. Whichever source the file came from, nothing else runs.

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows::Win32::Foundation::{HANDLE, HWND, INVALID_HANDLE_VALUE};
use windows::Win32::Security::Cryptography::{
    CERT_CHAIN_POLICY_FLAGS, CERT_CHAIN_POLICY_MICROSOFT_ROOT, CERT_CHAIN_POLICY_PARA,
    CERT_CHAIN_POLICY_STATUS, CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW,
    CertVerifyCertificateChainPolicy, MICROSOFT_ROOT_CERT_CHAIN_POLICY_CHECK_APPLICATION_ROOT_FLAG,
};
use windows::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0,
    WINTRUST_DATA_PROVIDER_FLAGS, WINTRUST_DATA_REVOCATION_CHECKS, WINTRUST_FILE_INFO,
    WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_REVOKE_WHOLECHAIN,
    WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvSignerFromChain,
    WTHelperProvDataFromStateData, WinVerifyTrust,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::core::{HSTRING, PCWSTR};

/// The signer's name on Microsoft's own files.
const MICROSOFT: &str = "Microsoft Corporation";
/// `CRYPT_E_REVOCATION_OFFLINE` and `CERT_E_REVOCATION_FAILURE`: the revocation lists
/// could not be reached (a proxy, a firewall). A revoked certificate is
/// `CRYPT_E_REVOKED` and is never taken.
const REVOCATION_OFFLINE: [u32; 2] = [0x8009_2013, 0x800B_010E];

/// `TRUST_E_BAD_DIGEST`: the file is not the one that was signed.
const BAD_DIGEST: u32 = 0x8009_6010;

/// What WinVerifyTrust said, with its state kept for the signer check.
struct Verified<'a> {
    // Boxed: WinTrust's state keeps a pointer to it until the state closes.
    data: Box<WINTRUST_DATA>,
    _file: Box<WINTRUST_FILE_INFO>,
    _path: &'a HSTRING,
    status: i32,
}

impl Drop for Verified<'_> {
    fn drop(&mut self) {
        self.data.dwStateAction = WTD_STATEACTION_CLOSE;
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        // SAFETY: closes the state the verify call opened, with the same data.
        unsafe {
            WinVerifyTrust(
                HWND(INVALID_HANDLE_VALUE.0),
                &mut action,
                (&mut *self.data as *mut WINTRUST_DATA).cast(),
            );
        }
    }
}

fn verify(
    path: &HSTRING,
    handle: HANDLE,
    revocation: WINTRUST_DATA_REVOCATION_CHECKS,
    flags: WINTRUST_DATA_PROVIDER_FLAGS,
) -> Verified<'_> {
    let mut file = Box::new(WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        hFile: handle,
        pgKnownSubject: std::ptr::null_mut(),
    });
    let mut data = Box::new(WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: revocation,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut *file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: flags,
        ..Default::default()
    });
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: the file info and path live in the returned value until its state closes.
    let status = unsafe {
        WinVerifyTrust(
            HWND(INVALID_HANDLE_VALUE.0),
            &mut action,
            (&mut *data as *mut WINTRUST_DATA).cast(),
        )
    };
    Verified {
        data,
        _file: file,
        _path: path,
        status,
    }
}

/// Whether the chain ends in one of Microsoft's roots (the product root, or the
/// application root its newer files use).
fn microsoft_root(
    chain: *const windows::Win32::Security::Cryptography::CERT_CHAIN_CONTEXT,
) -> bool {
    [
        CERT_CHAIN_POLICY_FLAGS(0),
        MICROSOFT_ROOT_CERT_CHAIN_POLICY_CHECK_APPLICATION_ROOT_FLAG,
    ]
    .into_iter()
    .any(|flags| {
        let para = CERT_CHAIN_POLICY_PARA {
            cbSize: size_of::<CERT_CHAIN_POLICY_PARA>() as u32,
            dwFlags: flags,
            pvExtraPolicyPara: std::ptr::null_mut(),
        };
        let mut status = CERT_CHAIN_POLICY_STATUS {
            cbSize: size_of::<CERT_CHAIN_POLICY_STATUS>() as u32,
            ..Default::default()
        };
        // SAFETY: a chain WinTrust built, read while its state is open.
        let ok = unsafe {
            CertVerifyCertificateChainPolicy(
                CERT_CHAIN_POLICY_MICROSOFT_ROOT,
                chain,
                &para,
                &mut status,
            )
        };
        ok.as_bool() && status.dwError == 0
    })
}

/// Whether the program at `path` was changed after it was signed. Not asked: whose the
/// signature is, or whether there is one (a build of our own has none). Nothing is
/// fetched from the network for it, and the file may still be removed meanwhile.
pub fn changed(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let wide = HSTRING::from(path.as_os_str());
    let handle = HANDLE(file.as_raw_handle());
    let verified = verify(&wide, handle, WTD_REVOKE_NONE, WTD_CACHE_ONLY_URL_RETRIEVAL);
    verified.status as u32 == BAD_DIGEST
}

/// The file opened so that nobody can change, replace or delete it while it is open:
/// what is checked through it is what runs.
pub fn open_locked(path: &Path) -> std::io::Result<File> {
    /// `FILE_SHARE_READ`: others may only read (and run) it.
    const SHARE_READ: u32 = 1;
    OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ)
        .open(path)
}

/// Whether the file at `path`, opened with [`open_locked`], is signed by Microsoft, as
/// above. Revocation lists that cannot be reached are let pass only for a file
/// `from_microsoft` (fetched from Microsoft's own address): a copy from anywhere else is
/// refused then, so a mirror broken into cannot pass on a file signed with a certificate
/// Microsoft has revoked while the lists are blocked (external audit NV-16).
pub fn signed_by_microsoft(path: &Path, file: &File, from_microsoft: bool) -> bool {
    let wide = HSTRING::from(path.as_os_str());
    let handle = HANDLE(file.as_raw_handle());
    let mut verified = verify(
        &wide,
        handle,
        WTD_REVOKE_WHOLECHAIN,
        WINTRUST_DATA_PROVIDER_FLAGS(0),
    );
    if from_microsoft && REVOCATION_OFFLINE.contains(&(verified.status as u32)) {
        drop(verified);
        verified = verify(
            &wide,
            handle,
            WTD_REVOKE_NONE,
            WINTRUST_DATA_PROVIDER_FLAGS(0),
        );
    }
    if verified.status != 0 {
        return false;
    }
    // SAFETY: the provider data and its signer live while `verified`'s state is open;
    // every pointer is checked before it is read.
    unsafe {
        let provider = WTHelperProvDataFromStateData(verified.data.hWVTStateData);
        if provider.is_null() {
            return false;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0);
        if signer.is_null() || (*signer).csCertChain == 0 || (*signer).pasCertChain.is_null() {
            return false;
        }
        let leaf = (*(*signer).pasCertChain).pCert;
        if leaf.is_null() || (*signer).pChainContext.is_null() {
            return false;
        }
        let mut name = [0u16; 256];
        let n = CertGetNameStringW(
            leaf,
            CERT_NAME_SIMPLE_DISPLAY_TYPE,
            0,
            None,
            Some(&mut name),
        );
        let n = (n as usize).saturating_sub(1).min(name.len());
        String::from_utf16_lossy(&name[..n]) == MICROSOFT && microsoft_root((*signer).pChainContext)
    }
}

/// The certificate that signed the file at `path`, when Windows trusts the signature.
/// Nothing is fetched from the network for it.
fn signer(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let wide = HSTRING::from(path.as_os_str());
    let handle = HANDLE(file.as_raw_handle());
    let verified = verify(&wide, handle, WTD_REVOKE_NONE, WTD_CACHE_ONLY_URL_RETRIEVAL);
    if verified.status != 0 {
        return None;
    }
    // SAFETY: the provider data and its signer live while `verified`'s state is open;
    // every pointer is checked before it is read.
    unsafe {
        let provider = WTHelperProvDataFromStateData(verified.data.hWVTStateData);
        if provider.is_null() {
            return None;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0);
        if signer.is_null() || (*signer).csCertChain == 0 || (*signer).pasCertChain.is_null() {
            return None;
        }
        let leaf = (*(*signer).pasCertChain).pCert;
        if leaf.is_null() || (*leaf).pbCertEncoded.is_null() {
            return None;
        }
        let len = (*leaf).cbCertEncoded as usize;
        Some(std::slice::from_raw_parts((*leaf).pbCertEncoded, len).to_vec())
    }
}

/// Whether the file at `path` is unchanged since it was signed with the certificate this
/// program was signed with: a release signs all of its programs at once. A build of our
/// own is not signed, and nothing is said of its files.
pub fn signed_as_we_are(path: &Path) -> bool {
    let ours = std::env::current_exe().ok().and_then(|p| signer(&p));
    ours.is_some() && ours == signer(path)
}

/// The file's own name in its version resource, which the signature covers: Microsoft
/// signs many programs, and only the one asked for runs.
pub fn original_name(path: &Path) -> Option<String> {
    version_text(path, "OriginalFilename")
}

/// A text of the file's version resource by its `name`.
pub fn version_text(path: &Path, name: &str) -> Option<String> {
    let wide = HSTRING::from(path.as_os_str());
    // SAFETY: the block is ours and as large as Windows asked; every value read from
    // it is checked to lie inside it.
    unsafe {
        let size = GetFileVersionInfoSizeW(&wide, None);
        if size == 0 || size > 1 << 20 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
        GetFileVersionInfoW(&wide, None, size, block.as_mut_ptr().cast()).ok()?;
        let range = block.as_ptr_range();
        let value = |query: &str, unit: usize| -> Option<(*const u8, usize)> {
            let query = HSTRING::from(query);
            let mut ptr = std::ptr::null_mut();
            let mut len = 0u32;
            if !VerQueryValueW(block.as_ptr().cast(), &query, &mut ptr, &mut len).as_bool() {
                return None;
            }
            let ptr = ptr.cast_const().cast::<u8>();
            let bytes = (len as usize).checked_mul(unit)?;
            let inside = range.start <= ptr
                && ptr.cast::<u8>() <= range.end
                && (range.end as usize - ptr as usize) >= bytes;
            inside.then_some((ptr, len as usize))
        };
        let mut languages = vec![(0x0409u16, 0x04B0u16), (0x0409, 0x04E4), (0x0000, 0x04B0)];
        if let Some((ptr, len)) = value(r"\VarFileInfo\Translation", 1) {
            let pairs = std::slice::from_raw_parts(ptr.cast::<u16>(), len / 2);
            let found = pairs.as_chunks::<2>().0.iter().map(|&[a, b]| (a, b));
            languages.splice(0..0, found.take(8).collect::<Vec<_>>());
        }
        languages.into_iter().find_map(|(language, page)| {
            let (ptr, len) = value(
                &format!(r"\StringFileInfo\{language:04x}{page:04x}\{name}"),
                2,
            )?;
            let text = std::slice::from_raw_parts(ptr.cast::<u16>(), len.min(260));
            let text = String::from_utf16(text).ok()?;
            Some(text.trim_end_matches('\0').to_owned())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_own_unsigned_build_is_not_microsoft() {
        let exe = std::env::current_exe().unwrap();
        let file = open_locked(&exe).unwrap();
        assert!(!signed_by_microsoft(&exe, &file, true));
        assert!(open_locked(Path::new(r"C:\no\such\file.exe")).is_err());
    }

    #[test]
    fn a_locked_file_cannot_be_changed_or_deleted() {
        let path =
            std::env::temp_dir().join(format!("launcher-setup-lock-{}.exe", std::process::id()));
        std::fs::write(&path, b"MZ").unwrap();
        let file = open_locked(&path).unwrap();
        assert!(OpenOptions::new().write(true).open(&path).is_err());
        assert!(std::fs::remove_file(&path).is_err());
        assert!(std::fs::rename(&path, path.with_extension("old")).is_err());
        // Others may still read it, as Windows does to start it.
        assert!(std::fs::read(&path).is_ok());
        drop(file);
        std::fs::remove_file(&path).unwrap();
    }

    /// Microsoft's files that carry their own signature, where a Windows with Edge or
    /// WebView2 has them.
    #[test]
    fn microsoft_files_are_microsoft() {
        let roots = [
            r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application",
            r"C:\Program Files (x86)\Microsoft\Edge\Application",
        ];
        let found = roots.iter().find_map(|root| {
            let direct = Path::new(root).join("msedge.exe");
            if direct.is_file() {
                return Some(direct);
            }
            std::fs::read_dir(root)
                .ok()?
                .filter_map(Result::ok)
                .find_map(|e| {
                    let p = e.path().join("msedgewebview2.exe");
                    p.is_file().then_some(p)
                })
        });
        match found {
            Some(path) => {
                let file = open_locked(&path).unwrap();
                assert!(
                    signed_by_microsoft(&path, &file, true),
                    "{}",
                    path.display()
                );
                let name = path.file_name().unwrap().to_str().unwrap();
                assert_eq!(
                    original_name(&path)
                        .map(|n| n.to_ascii_lowercase())
                        .as_deref(),
                    Some(name.to_ascii_lowercase().as_str())
                );
            }
            None => eprintln!("no Edge or WebView2 here: nothing to check"),
        }
    }
}
