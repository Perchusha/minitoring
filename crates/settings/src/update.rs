//! Looks for a new release on GitHub and installs it. Nothing that was downloaded is used before a
//! signature made with the project's key has been checked.
use crate::system;
use minitoring_core::{
    update::{Offer, State, Version},
    words::Words,
};
use platform::*;
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg_attr(windows, path = "update_windows.rs")]
#[cfg_attr(not(windows), path = "update_linux.rs")]
mod platform;

pub const RELEASES: &str = "https://github.com/Perchusha/minitoring/releases";
/// The public half of the key that releases are signed with: X and Y of a point on the P-256 curve.
const KEY: &str = include_str!("../../../assets/update.pub");
/// The window comes back with this after an update that replaced its program.
pub const RESTARTED: &str = "--updated";
const MAX_OFFER: usize = 4 << 10;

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

/// The problems a person is most likely to meet, in Russian. They are written in English where they
/// happen, and the log keeps them that way; whatever comes after these words stays as it is.
const IN_RUSSIAN: [(&str, &str); 4] = [
    ("Can't reach GitHub", "Нет связи с GitHub"),
    (
        "This copy was not put here by the installer, so it can't update itself",
        "Эта копия поставлена не установщиком, поэтому сама не обновляется",
    ),
    ("The latest release has nothing to update from", "В последнем выпуске нет обновления для этой системы"),
    (
        "No rights to update. Open the settings from the icon next to the clock",
        "Нет прав на обновление. Открой настройки через значок рядом с часами",
    ),
];
/// A problem in the language of the window.
pub fn local(problem: &str, w: &Words) -> String {
    let known = IN_RUSSIAN.iter().filter(|_| w.code == "ru").find_map(|(en, ru)| Some(format!("{ru}{}", problem.strip_prefix(en)?)));
    known.unwrap_or_else(|| problem.to_string())
}

/// The newest release if it is newer than this program.
pub fn check() -> Result<Option<Offer>> {
    let text = download(&format!("{RELEASES}/latest/download/update.txt"), MAX_OFFER)?;
    let text = std::str::from_utf8(&text).unwrap_or_default();
    let Some(offer) = offer(text) else {
        // releases from before there was a version for this system don't mention it
        return match Offer::parse(text) {
            Some(o) if o.version <= Version::current() => Ok(None),
            Some(_) => Err("The latest release has nothing to update from".into()),
            None => Err("GitHub sent something unexpected".into()),
        };
    };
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
fn seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use minitoring_core::update;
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
        let file = download(&old, 64 << 20).ok().unwrap();
        assert_eq!(update::from_hex("53bd95bed43417d49c8d4762bf409795626b5275d9c03af64cb123b495d013d0"), sha256(&file));
        assert!(download(&old, 1 << 20).err().unwrap().text().contains("too big"));
        assert!(
            matches!(download(&format!("{RELEASES}/download/v0.2.0/nothing.txt"), 100), Err(Problem::Other(e)) if e.contains("nothing to update"))
        );
        assert!(matches!(download("https://nothing.invalid/", 100), Err(Problem::Network(_))));
    }
    /// CI makes a key and signs two files with it, the way a release does: see ci.yml.
    #[test]
    #[ignore = "needs what installer/sign.ps1 has written"]
    fn signed_by_the_script() {
        let dir = std::path::PathBuf::from(std::env::var_os("MINITORING_SIGNED").unwrap());
        let text = std::fs::read_to_string(dir.join("update.txt")).unwrap();
        let version = Version::parse("9.9.9").unwrap();
        let files = [(Offer::parse(&text), update::installer_name(version)), (Offer::parse_steamos(&text), update::archive_name(version))];
        for (o, file) in files {
            let o = o.unwrap();
            assert_eq!(o.version, version);
            assert_eq!(sha256(&std::fs::read(dir.join(&file)).unwrap()), Some(o.sha256), "{file}");
            assert!(is_signed(&o.signed, &o.signature, KEY), "{file}");
        }
    }
    #[test]
    fn a_copy_without_an_installer_stays_as_it_is() {
        let dir = std::env::temp_dir().join(format!("minitoring-noupdate-{}", std::process::id()));
        let e = try_install(true, &dir, &mut State::default()).err().unwrap().text();
        assert!(e.contains("not put here by the installer"), "{e}");
        assert!(!dir.exists());
        use minitoring_core::words::{EN, RU};
        assert_eq!(local(&e, &EN), e);
        assert!(local(&e, &RU).starts_with("Эта копия"), "{}", local(&e, &RU));
        assert_eq!(local("Can't reach GitHub (curl 6)", &RU), "Нет связи с GitHub (curl 6)");
        assert_eq!(local("Something new", &RU), "Something new", "what has no translation stays readable");
    }
}
