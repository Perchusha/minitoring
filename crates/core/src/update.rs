//! What the overlay and the settings window agree on about updates. The work itself is in the settings program.
use serde::{Deserialize, Serialize};
use std::{fmt, fs, path::Path};

/// The settings program started with this looks for an update and installs it, without a window.
pub const ARG: &str = "--update";
/// The downloaded installer, next to the programs: only administrators can write there.
pub const INSTALLER: &str = "minitoring-update.exe";
pub const STATE_FILE: &str = "update.toml";
pub const DAY_S: u64 = 24 * 60 * 60;
const HOUR_S: u64 = 60 * 60;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Version([u32; 3]);
impl Version {
    /// Exactly three numbers. It becomes a part of a web address, so nothing else is let through.
    pub fn parse(s: &str) -> Option<Self> {
        let mut out = [0; 3];
        let mut parts = s.split('.');
        for n in &mut out {
            let p = parts.next()?;
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            *n = p.parse().ok()?;
        }
        parts.next().is_none().then_some(Self(out))
    }
    /// All programs of the workspace have the same version.
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("three numbers in Cargo.toml")
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0[0], self.0[1], self.0[2])
    }
}

/// The files of a release as they are called on GitHub: both say which version and which system they are for.
/// Copies up to 0.5.0 look for `Minitoring-Setup-<version>.exe` and `Minitoring-SteamOS.tar.gz` instead,
/// so the releases of the first month with these names have them under the old ones too.
pub fn installer_name(v: Version) -> String {
    format!("Minitoring-{v}-Windows-Setup.exe")
}
pub fn archive_name(v: Version) -> String {
    format!("Minitoring-{v}-SteamOS.tar.gz")
}

pub fn from_hex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != 2 * N || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0; N];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// The newest release, as described by its `update.txt`: version, SHA-256 of the installer and a
/// signature of both, on one line. Nothing in it counts before the signature has been checked.
#[derive(Clone, PartialEq, Debug)]
pub struct Offer {
    pub version: Version,
    pub sha256: [u8; 32],
    pub signature: [u8; 64],
    /// What was signed. The version is in it, so an old installer can't be passed off as a new one.
    pub signed: String,
}
impl Offer {
    pub fn parse(text: &str) -> Option<Self> {
        Self::line(text.lines().next()?, "Minitoring")
    }
    /// The archive for SteamOS has a line of its own, which begins with its name.
    pub fn parse_steamos(text: &str) -> Option<Self> {
        Self::line(text.lines().find_map(|l| l.strip_prefix("SteamOS "))?, "Minitoring-SteamOS")
    }
    /// What is signed begins with `product`, so neither file can be passed off as the other.
    fn line(line: &str, product: &str) -> Option<Self> {
        let line: Vec<&str> = line.split(' ').collect();
        let [version, sha256, signature] = line[..] else { return None };
        Some(Self {
            version: Version::parse(version)?,
            sha256: from_hex(sha256)?,
            signature: from_hex(signature)?,
            signed: format!("{product} {version} {sha256}"),
        })
    }
}

/// Kept beside the settings.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct State {
    /// When the last look for updates was, in seconds since 1970.
    pub checked: u64,
    /// The version whose installer was started last. Still there after a start of an older one: it failed.
    pub tried: String,
    /// The person knows that it failed.
    pub told: bool,
}
pub enum Outcome {
    Nothing,
    Updated,
    Failed(Version),
}
impl State {
    pub fn load(dir: &Path) -> Self {
        fs::read_to_string(dir.join(STATE_FILE)).ok().and_then(|s| toml::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        fs::write(dir.join(STATE_FILE), toml::to_string(self).map_err(std::io::Error::other)?)
    }
    /// Once a day is enough. A clock that was set back doesn't put it off.
    pub fn is_due(&self, now: u64) -> bool {
        self.checked > now || now - self.checked >= DAY_S
    }
    pub fn checked(&mut self, now: u64, worked: bool) {
        // without a connection it tries again in an hour
        self.checked = if worked { now } else { now.saturating_sub(DAY_S - HOUR_S) };
    }
    /// An installer that failed once isn't started again by itself, only when the person asks for it.
    pub fn may_try(&self, v: Version) -> bool {
        Version::parse(&self.tried) != Some(v)
    }
    /// For the start of the program: did an update bring it here? Each answer is given only once.
    pub fn outcome(&mut self, current: Version) -> Outcome {
        match Version::parse(&self.tried) {
            Some(v) if v > current => {
                if std::mem::replace(&mut self.told, true) {
                    Outcome::Nothing
                } else {
                    Outcome::Failed(v)
                }
            }
            Some(v) => {
                (self.tried, self.told) = (String::new(), false);
                if v == current {
                    Outcome::Updated
                } else {
                    Outcome::Nothing
                }
            }
            None => Outcome::Nothing,
        }
    }
}

/// Was this copy put here by the installer? Others, such as one built from the source, are left alone.
pub fn is_installed(folder: &Path) -> bool {
    folder.join("unins000.exe").exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }
    #[test]
    fn versions() {
        assert!(v("0.10.0") > v("0.9.9") && v("1.0.0") > v("0.99.99") && v("0.3.0") == v("0.3.0"));
        assert_eq!(v("0.3.0").to_string(), "0.3.0");
        for bad in ["", "1", "1.2", "1.2.3.4", "1.2.x", "+1.2.3", "1.2.3-beta", "1..3", " 1.2.3", "1.2.99999999999", "../1.2.3"] {
            assert_eq!(Version::parse(bad), None, "{bad:?}");
        }
        Version::current();
        assert_eq!(installer_name(v("0.5.1")), "Minitoring-0.5.1-Windows-Setup.exe");
        assert_eq!(archive_name(v("0.5.1")), "Minitoring-0.5.1-SteamOS.tar.gz");
    }
    #[test]
    fn offers() {
        let (hash, sig) = ("0123456789abcdef".repeat(4), "ab".repeat(64));
        let o = Offer::parse(&format!("0.3.0 {hash} {sig}\r\nroom for more later\n")).unwrap();
        assert_eq!((o.version, o.sha256[1], o.signature[63]), (v("0.3.0"), 0x23, 0xab));
        assert_eq!(o.signed, format!("Minitoring 0.3.0 {hash}"));
        for bad in [
            "",
            "Not Found",
            &format!("0.3.0 {hash}"),
            &format!("0.3.0 {} {sig}", &hash[1..]),
            &format!("0.3 {hash} {sig}"),
            &format!("0.3.0 {hash} {}é{sig}", ""),
        ] {
            assert_eq!(Offer::parse(bad), None, "{bad:?}");
        }
        let both = format!("0.3.0 {hash} {sig}\nSteamOS 0.3.1 {hash} {sig}\n");
        assert_eq!(Offer::parse(&both), Some(o));
        let s = Offer::parse_steamos(&both).unwrap();
        assert_eq!((s.version, s.signed), (v("0.3.1"), format!("Minitoring-SteamOS 0.3.1 {hash}")));
        assert_eq!(Offer::parse_steamos(&format!("0.3.0 {hash} {sig}\n")), None);
    }
    #[test]
    fn once_a_day_and_sooner_after_a_failure() {
        let mut s = State::default();
        let now = 1_800_000_000;
        assert!(s.is_due(now));
        s.checked(now, true);
        assert!(!s.is_due(now) && !s.is_due(now + DAY_S - 1) && s.is_due(now + DAY_S));
        assert!(s.is_due(now - 1000), "the clock was set back");
        s.checked(now, false);
        assert!(!s.is_due(now + HOUR_S - 1) && s.is_due(now + HOUR_S));
    }
    #[test]
    fn outcome_is_told_once() {
        let dir = std::env::temp_dir().join(format!("minitoring-update-{}", std::process::id()));
        let mut s = State { tried: "0.4.0".into(), ..State::default() };
        assert!(!s.may_try(v("0.4.0")) && s.may_try(v("0.4.1")));
        assert!(matches!(s.outcome(v("0.3.0")), Outcome::Failed(f) if f == v("0.4.0")));
        s.save(&dir).unwrap();
        let mut s = State::load(&dir);
        assert!(matches!(s.outcome(v("0.3.0")), Outcome::Nothing));
        assert!(!s.may_try(v("0.4.0")), "still not by itself");
        assert!(matches!(s.outcome(v("0.4.0")), Outcome::Updated));
        assert!(matches!(s.outcome(v("0.4.0")), Outcome::Nothing));
        assert_eq!(s, State::default());
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(State::load(&dir), State::default());
    }
}
