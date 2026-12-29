//! Updates on Windows. The overlay runs with administrator rights, so nothing that was downloaded is
//! started before its signature has been checked.
use super::*;
use minitoring_core::update;
use std::{ffi::c_void, process::Command};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::*;

const MAX_INSTALLER: usize = 64 << 20;

pub fn offer(text: &str) -> Option<Offer> {
    Offer::parse(text)
}

// ---- network: what Windows itself has, with its proxy settings and certificates ----

struct Handle(*mut c_void);
impl Handle {
    fn new(h: *mut c_void) -> windows::core::Result<Self> {
        if h.is_null() {
            Err(windows::core::Error::from_thread())
        } else {
            Ok(Self(h))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Redirects are followed, but never from https to http.
pub fn download(url: &str, limit: usize) -> Result<Vec<u8>> {
    match unsafe { request(url, limit) } {
        Ok((200, body)) if body.len() <= limit => Ok(body),
        Ok((200, _)) => Err("The file on GitHub is too big".into()),
        Ok((404, _)) => Err("The latest release has nothing to update from".into()),
        Ok((status, _)) => Err(format!("GitHub answered with error {status}").into()),
        Err(e) => Err(Problem::Network(format!("Can't reach GitHub ({:#010x})", e.code().0))),
    }
}
unsafe fn request(url: &str, limit: usize) -> windows::core::Result<(u32, Vec<u8>)> {
    let url = system::wide(url);
    let (mut host, mut path) = ([0u16; 256], [0u16; 1024]);
    let mut parts = URL_COMPONENTS {
        dwStructSize: size_of::<URL_COMPONENTS>() as u32,
        lpszHostName: PWSTR(host.as_mut_ptr()),
        dwHostNameLength: host.len() as u32,
        lpszUrlPath: PWSTR(path.as_mut_ptr()),
        dwUrlPathLength: path.len() as u32,
        ..Default::default()
    };
    WinHttpCrackUrl(&url[..url.len() - 1], 0, &mut parts)?;
    let secure = if parts.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
    let session = Handle::new(WinHttpOpen(w!("Minitoring"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
    WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 30_000)?;
    let server = Handle::new(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), parts.nPort, 0))?;
    let r = Handle::new(WinHttpOpenRequest(server.0, w!("GET"), PCWSTR(path.as_ptr()), None, None, std::ptr::null(), secure))?;
    WinHttpSendRequest(r.0, None, None, 0, 0, 0)?;
    WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
    let (mut status, mut size) = (0u32, 4u32);
    WinHttpQueryHeaders(
        r.0,
        WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
        None,
        Some(&mut status as *mut _ as *mut _),
        &mut size,
        std::ptr::null_mut(),
    )?;
    let mut body = Vec::new();
    let mut part = vec![0u8; 64 << 10];
    while status == 200 && body.len() <= limit {
        let mut n = 0;
        WinHttpReadData(r.0, part.as_mut_ptr() as *mut _, part.len() as u32, &mut n)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&part[..n as usize]);
    }
    Ok((status, body))
}

// ---- checks ----

pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    let mut out = [0; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.is_ok().then_some(out)
}
pub fn is_signed(text: &str, signature: &[u8; 64], key: &str) -> bool {
    let (Some(point), Some(hash)) = (update::from_hex::<64>(key.trim()), sha256(text.as_bytes())) else { return false };
    let mut blob = [0u8; 72];
    blob[..4].copy_from_slice(&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    blob[4..8].copy_from_slice(&32u32.to_le_bytes());
    blob[8..].copy_from_slice(&point);
    unsafe {
        let mut k = BCRYPT_KEY_HANDLE::default();
        if BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, BCRYPT_ECCPUBLIC_BLOB, &mut k, &blob, 0).is_err() {
            return false;
        }
        let ok = BCryptVerifySignature(k, None, &hash, signature, BCRYPT_FLAGS(0)).is_ok();
        let _ = BCryptDestroyKey(k);
        ok
    }
}

pub fn try_install(asked: bool, dir: &Path, state: &mut State) -> Result<Done> {
    let folder = system::program_dir();
    if !update::is_installed(&folder) {
        return Err("This copy was not put here by the installer, so it can't update itself".into());
    }
    let Some(offer) = check()?.filter(|o| asked || state.may_try(o.version)) else { return Ok(Done::NothingNew) };
    let v = offer.version;
    let file = download(&format!("{RELEASES}/download/v{v}/{}", update::installer_name(v)), MAX_INSTALLER)?;
    if sha256(&file) != Some(offer.sha256) {
        return Err("The download is damaged, so it was not installed".into());
    }
    // only administrators can write to this folder, so nobody can swap the file before it starts
    let path = folder.join(update::INSTALLER);
    std::fs::write(&path, file).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => "No rights to update. Open the settings from the icon next to the clock".to_string(),
        _ => format!("Can't save the update: {e}"),
    })?;
    if !asked && system::overlay_is_busy() {
        return Ok(Done::Later);
    }
    // Saved right before the start, because the installer ends this program. It closes the overlay too,
    // and starts the new one.
    let before = state.clone();
    (state.tried, state.told) = (v.to_string(), false);
    state.checked(seconds(), true);
    state.save(dir).map_err(|e| format!("Can't save the settings: {e}"))?;
    let mut log = std::ffi::OsString::from("/LOG=");
    log.push(folder.join("update.log"));
    let started = Command::new(&path)
        // never the driver: an update doesn't bring in what the person may have refused
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/MERGETASKS=!pawnio"])
        .arg(log)
        .spawn();
    if let Err(e) = started {
        *state = before;
        return Err(format!("Can't start the update: {e}").into());
    }
    Ok(Done::Started)
}
