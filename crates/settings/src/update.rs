//! Looks for a new release on GitHub and installs it. The overlay runs with administrator rights, so
//! nothing that was downloaded is started before a signature made with the project's key has been checked.
use crate::system;
use minitoring_core::update::{self, Offer, State, Version};
use std::{
    ffi::c_void,
    path::Path,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::*;

const RELEASES: &str = "https://github.com/Perchusha/minitoring/releases";
/// The public half of the key that releases are signed with: X and Y of a point on the P-256 curve.
const KEY: &str = include_str!("../../../assets/update.pub");
const MAX_OFFER: usize = 4 << 10;
const MAX_INSTALLER: usize = 64 << 20;

pub enum Done {
    NothingNew,
    /// The installer is running and will end this program.
    Started,
    /// Not now: a game was opened in the meantime.
    Later,
}
pub enum Problem {
    /// Worth another try soon.
    Network(String),
    Other(String),
}
impl Problem {
    pub fn text(self) -> String {
        match self {
            Self::Network(s) | Self::Other(s) => s,
        }
    }
}
impl From<String> for Problem {
    fn from(s: String) -> Self {
        Self::Other(s)
    }
}
impl From<&str> for Problem {
    fn from(s: &str) -> Self {
        Self::Other(s.into())
    }
}
type Result<T> = std::result::Result<T, Problem>;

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
fn download(url: &str, limit: usize) -> Result<Vec<u8>> {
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

fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    let mut out = [0; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.is_ok().then_some(out)
}
fn is_signed(text: &str, signature: &[u8; 64], key: &str) -> bool {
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

/// The newest release if it is newer than this program.
pub fn check() -> Result<Option<Offer>> {
    let text = download(&format!("{RELEASES}/latest/download/update.txt"), MAX_OFFER)?;
    let offer = std::str::from_utf8(&text).ok().and_then(Offer::parse).ok_or("GitHub sent something unexpected")?;
    if !is_signed(&offer.signed, &offer.signature, KEY) {
        return Err("The update is not signed by Minitoring, so it was not installed".into());
    }
    Ok((offer.version > Version::current()).then_some(offer))
}

/// Installs the newest release if there is one. `asked`: the person pressed the button, so nothing is
/// in the way and a version that failed before is tried again.
pub fn install_newest(asked: bool) -> std::result::Result<Done, String> {
    let dir = system::data_dir();
    let mut state = State::load(&dir);
    let result = try_install(asked, &dir, &mut state);
    match &result {
        Ok(Done::Started | Done::Later) => {} // saved already, or to be done again as soon as possible
        Ok(Done::NothingNew) | Err(_) => {
            state.checked(seconds(), !matches!(result, Err(Problem::Network(_))));
            let _ = state.save(&dir);
        }
    }
    result.map_err(|e| {
        let text = e.text();
        system::log(&format!("update: {text}"));
        text
    })
}
fn try_install(asked: bool, dir: &Path, state: &mut State) -> Result<Done> {
    let folder = system::program_dir();
    if !update::is_installed(&folder) {
        return Err("This copy was not put here by the installer, so it can't update itself".into());
    }
    let Some(offer) = check()?.filter(|o| asked || state.may_try(o.version)) else { return Ok(Done::NothingNew) };
    let v = offer.version;
    let file = download(&format!("{RELEASES}/download/v{v}/Minitoring-Setup-{v}.exe"), MAX_INSTALLER)?;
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
fn seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    // made by tools/update-key.ps1 and installer/sign.ps1 with a key that is used nowhere else
    const TEST_KEY: &str = "5cb65d1fb5cdbb54e12dc26527482711a84d1e66edc79aae36cc2eb72671d7a8e62729548d4b089eefbffc833de7ad29998268e4bca2766b5293466272571332\n";
    const TEST_OFFER: &str = "1.2.3 9c0d294c05fc1d88d698034609bb81c0c69196327594e4c69d2915c80fd9850c 7d38a04e39ea2440170efc5f1f7dc51bd8472c4b899f8d8474e0808ca0a80ea7fb70b0cb3006ce1df7442f99b6f5232fce0cb0140a207773beedc7c58f72ef5e\n";
    #[test]
    fn only_the_right_signature_counts() {
        let o = Offer::parse(TEST_OFFER).unwrap();
        assert_eq!(sha256(b"installer"), Some(o.sha256));
        assert!(is_signed(&o.signed, &o.signature, TEST_KEY));
        assert!(!is_signed(&o.signed, &o.signature, KEY), "someone else's key");
        assert!(!is_signed(&o.signed.replace("1.2.3", "1.2.4"), &o.signature, TEST_KEY), "an old installer as a new version");
        assert!(!is_signed(&o.signed.replace("9c0d", "9c0e"), &o.signature, TEST_KEY), "another file");
        for i in [0, 31, 32, 63] {
            let mut s = o.signature;
            s[i] ^= 1;
            assert!(!is_signed(&o.signed, &s, TEST_KEY));
        }
        assert!(!is_signed(&o.signed, &[0; 64], TEST_KEY) && !is_signed(&o.signed, &o.signature, ""));
    }
    #[test]
    fn the_real_key_is_a_key() {
        let point = update::from_hex::<64>(KEY.trim()).expect("64 bytes in hex");
        assert!(point.iter().any(|b| *b != 0));
    }
    /// cargo test -p minitoring-settings github -- --ignored
    #[test]
    #[ignore = "needs the internet"]
    fn github_answers() {
        let old = format!("{RELEASES}/download/v0.2.0/Minitoring-Setup-0.2.0.exe");
        let file = download(&old, MAX_INSTALLER).ok().unwrap();
        assert_eq!(update::from_hex("53bd95bed43417d49c8d4762bf409795626b5275d9c03af64cb123b495d013d0"), sha256(&file));
        assert!(download(&old, 1 << 20).err().unwrap().text().contains("too big"));
        assert!(
            matches!(download(&format!("{RELEASES}/download/v0.2.0/nothing.txt"), 100), Err(Problem::Other(e)) if e.contains("nothing to update"))
        );
        assert!(matches!(download("https://nothing.invalid/", 100), Err(Problem::Network(_))));
    }
    #[test]
    fn a_copy_without_an_installer_stays_as_it_is() {
        let dir = std::env::temp_dir().join(format!("minitoring-noupdate-{}", std::process::id()));
        let e = try_install(true, &dir, &mut State::default()).err().unwrap().text();
        assert!(e.contains("not put here by the installer"), "{e}");
        assert!(!dir.exists());
    }
}
