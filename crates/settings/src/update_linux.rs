//! Updates on SteamOS: the archive of the release, installed by the installer inside it.
use super::*;
use minitoring_core::{config::Config, update};
use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};

const MAX_ARCHIVE: usize = 64 << 20;

pub fn offer(text: &str) -> Option<Offer> {
    Offer::parse_steamos(text)
}

/// With curl, which SteamOS has, and its proxy settings and certificates. Never without encryption.
pub fn download(url: &str, limit: usize) -> Result<Vec<u8>> {
    let out = Command::new("curl")
        .args(["--silent", "--location", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "10", "--max-time", "300"])
        .args(["--max-filesize", &limit.to_string(), "--write-out", "%{stderr}%{http_code}", "--", url])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Can't start curl: {e}"))?;
    let status = String::from_utf8_lossy(&out.stderr);
    match (out.status.code(), status.trim()) {
        (Some(0), "200") if out.stdout.len() <= limit => Ok(out.stdout),
        (Some(0), "200") | (Some(63), _) => Err("The file on GitHub is too big".into()),
        (Some(0), "404") => Err("The latest release has nothing to update from".into()),
        (Some(0), s) => Err(format!("GitHub answered with error {s}").into()),
        (code, _) => Err(Problem::Network(format!("Can't reach GitHub (curl {})", code.unwrap_or(-1)))),
    }
}

pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    Some(Sha256::digest(data).into())
}
pub fn is_signed(text: &str, signature: &[u8; 64], key: &str) -> bool {
    let Some(point) = update::from_hex::<64>(key.trim()) else { return false };
    let whole = [&[4][..], &point].concat(); // 4: both halves of the point follow
    let (Ok(key), Ok(signature)) = (VerifyingKey::from_sec1_bytes(&whole), Signature::from_slice(signature)) else { return false };
    key.verify(text.as_bytes(), &signature).is_ok()
}

pub fn try_install(asked: bool, dir: &Path, state: &mut State) -> Result<Done> {
    if !system::is_installed() {
        return Err("This copy was not put here by the installer, so it can't update itself".into());
    }
    let Some(offer) = check()?.filter(|o| asked || state.may_try(o.version)) else { return Ok(Done::NothingNew) };
    let v = offer.version;
    let file = download(&format!("{RELEASES}/download/v{v}/{}", update::archive_name(v)), MAX_ARCHIVE)?;
    if sha256(&file) != Some(offer.sha256) {
        return Err("The download is damaged, so it was not installed".into());
    }
    if !asked && minitoring_linux::games::any_running(&Config::load(&system::config_path()).apps) {
        return Ok(Done::Later);
    }
    let folder = system::cache_dir().join("update");
    unpack(&file, &folder).map_err(|e| format!("Can't unpack the update: {e}"))?;
    // Saved right before the start: the installer starts the new overlay, which looks at this.
    let before = state.clone();
    (state.tried, state.told) = (v.to_string(), false);
    state.checked(seconds(), true);
    state.save(dir).map_err(|e| format!("Can't save the settings: {e}"))?;
    let done = install(&folder.join("minitoring-steamos/install.sh"), &dir.join("update.log"));
    let _ = fs::remove_dir_all(&folder);
    if let Err(e) = done {
        *state = before;
        return Err(format!("The update did not finish: {e}").into());
    }
    if asked {
        // this window is still the old program
        let e = system::become_new(&["--general", RESTARTED]);
        return Err(format!("Minitoring was updated. Open this window again: {e}").into());
    }
    Ok(Done::Started)
}
/// Exactly the bytes whose signature was checked go to tar, not a file that could change in between.
fn unpack(archive: &[u8], folder: &Path) -> std::io::Result<()> {
    if folder.exists() {
        fs::remove_dir_all(folder)?;
    }
    fs::create_dir_all(folder)?;
    let mut tar = Command::new("tar").args(["-xz", "--no-same-owner", "-C"]).arg(folder).stdin(Stdio::piped()).spawn()?;
    tar.stdin.take().expect("was asked for").write_all(archive)?;
    ended(tar.wait()?)
}
fn install(script: &Path, log: &Path) -> std::io::Result<()> {
    let log = fs::File::create(log)?;
    ended(Command::new("bash").arg(script).stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log).status()?)
}
fn ended(s: std::process::ExitStatus) -> std::io::Result<()> {
    if s.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(s.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unpacks_only_a_whole_archive() {
        let dir = std::env::temp_dir().join(format!("minitoring-unpack-{}", std::process::id()));
        fs::create_dir_all(dir.join("minitoring-steamos")).unwrap();
        fs::write(dir.join("minitoring-steamos/install.sh"), "echo done").unwrap();
        let made = Command::new("tar").arg("-C").arg(&dir).args(["-cz", "minitoring-steamos"]).output().unwrap().stdout;
        let to = dir.join("to");
        fs::create_dir_all(to.join("old")).unwrap();
        unpack(&made, &to).unwrap();
        assert!(!to.join("old").exists(), "nothing is left from last time");
        let (script, log) = (to.join("minitoring-steamos/install.sh"), dir.join("log"));
        install(&script, &log).unwrap();
        assert_eq!(fs::read_to_string(&log).unwrap(), "done\n");
        fs::write(&script, "exit 3").unwrap();
        assert!(install(&script, &log).is_err());
        assert!(unpack(&made[..made.len() / 2], &to).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
