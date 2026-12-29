//! What can be told about a program from its path alone.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Game,
    App,
    /// Decided by behaviour: full screen with a steady stream of frames is a game.
    Unknown,
}

/// The person's own answer for one program; it beats everything else.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Rule {
    pub path: String,
    pub game: bool,
}

pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}
pub fn same_path(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}
pub fn is_system(path: &str) -> bool {
    let p = path.to_lowercase();
    let own = matches!(file_name(&p), "minitoring.exe" | "minitoring-settings.exe");
    own || p.get(1..).is_some_and(|p| p.starts_with(":\\windows\\"))
}

/// Programs that draw a lot or go full screen without being games, and game launchers.
const APPS: &[&str] = &[
    "chrome",
    "msedge",
    "firefox",
    "opera",
    "opera_gx",
    "brave",
    "vivaldi",
    "browser",
    "arc",
    "code",
    "cursor",
    "devenv",
    "rider64",
    "idea64",
    "windowsterminal",
    "discord",
    "telegram",
    "slack",
    "teams",
    "ms-teams",
    "zoom",
    "skype",
    "whatsapp",
    "signal",
    "spotify",
    "vlc",
    "mpc-hc64",
    "mpc-hc",
    "mpc-be64",
    "mpv",
    "mpvnet",
    "potplayermini64",
    "potplayermini",
    "kmplayer64",
    "plex",
    "kodi",
    "obs64",
    "photoshop",
    "illustrator",
    "afterfx",
    "adobe premiere pro",
    "resolve",
    "blender",
    "unity",
    "unity hub",
    "unrealeditor",
    "godot",
    "figma",
    "notion",
    "obsidian",
    "steam",
    "steamwebhelper",
    "epicgameslauncher",
    "eadesktop",
    "ealauncher",
    "galaxyclient",
    "battle.net",
    "ubisoftconnect",
    "upc",
    "riotclientux",
    "riotclientservices",
    "leagueclientux",
    "leagueclient",
    "wallpaper32",
    "wallpaper64",
    "ui32",
    "launcher",
    "msiafterburner",
    "rtss",
    "anydesk",
    "teamviewer",
    "parsecd",
    "moonlight",
    "vmware",
    "virtualboxvm",
    "claude",
    "soundpad",
    "vrserver",
    "vrmonitor",
];
const FOLDERS: &[&str] = &[
    "\\steamapps\\common\\",
    "\\xboxgames\\",
    "\\epic games\\",
    "\\epicgames\\",
    "\\gog games\\",
    "\\gog galaxy\\games\\",
    "\\riot games\\",
    "\\ubisoft game launcher\\games\\",
    "\\ea games\\",
    "\\origin games\\",
    "\\rockstar games\\",
];

pub fn by_path(path: &str, rules: &[Rule]) -> Kind {
    if let Some(r) = rules.iter().find(|r| same_path(&r.path, path)) {
        return if r.game { Kind::Game } else { Kind::App };
    }
    let p = path.to_lowercase();
    let name = file_name(&p).trim_end_matches(".exe");
    if p.is_empty() || is_system(&p) || APPS.contains(&name) || name.ends_with("launcher") || name.contains("crashreport") {
        return Kind::App;
    }
    let engine = name.ends_with("-shipping"); // Unreal Engine's release builds
    if engine || FOLDERS.iter().any(|f| p.contains(f)) {
        Kind::Game
    } else {
        Kind::Unknown
    }
}

/// Has the person decided about this program themselves?
pub fn has_rule(rules: &[Rule], path: &str) -> bool {
    rules.iter().any(|r| same_path(&r.path, path))
}
/// Remembers the person's answer, replacing an earlier one for the same program.
pub fn set_rule(rules: &mut Vec<Rule>, path: &str, game: bool) {
    remove_rule(rules, path);
    rules.push(Rule { path: path.to_string(), game });
}
/// Forgets the person's answer: the program is told apart automatically again.
pub fn remove_rule(rules: &mut Vec<Rule>, path: &str) {
    rules.retain(|r| !same_path(&r.path, path));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_from_a_real_computer() {
        let k = |p| by_path(p, &[]);
        for p in [
            r"D:\SteamLibrary\steamapps\common\The Witcher 3\bin\x64_dx12\witcher3.exe",
            r"D:\SteamLibrary\steamapps\common\Path of Exile 2\PathOfExileSteam.exe",
            r"D:\Games\Riot Games\League of Legends\Game\League of Legends.exe",
            r"E:\Any\Game-Win64-Shipping.exe",
        ] {
            assert_eq!(k(p), Kind::Game, "{p}");
        }
        for p in [
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Users\x\AppData\Local\Programs\Microsoft VS Code\Code.exe",
            r"C:\Windows\explorer.exe",
            r"D:\Games\Riot Games\League of Legends\LeagueClientUx.exe",
            r"D:\SteamLibrary\steamapps\common\Devil May Cry HD Collection\dmcLauncher.exe",
            r"C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe",
            "",
        ] {
            assert_eq!(k(p), Kind::App, "{p}");
        }
        assert_eq!(k(r"D:\Games\World of Warcraft\_retail_\Wow.exe"), Kind::Unknown);
    }
    #[test]
    fn own_choice_wins() {
        let (chrome, game) = (r"C:\Chrome\chrome.exe", r"D:\steamapps\common\X\x.exe");
        let mut rules = vec![];
        set_rule(&mut rules, chrome, true);
        set_rule(&mut rules, &game.to_uppercase(), true);
        set_rule(&mut rules, game, false);
        assert_eq!(rules.len(), 2);
        assert_eq!((by_path(chrome, &rules), by_path(game, &rules)), (Kind::Game, Kind::App));
        assert!(has_rule(&rules, &chrome.to_lowercase()) && !has_rule(&rules, r"C:\Chrome\other.exe"));
        remove_rule(&mut rules, &game.to_uppercase());
        remove_rule(&mut rules, chrome);
        assert!(rules.is_empty());
        assert_eq!((by_path(chrome, &rules), by_path(game, &rules)), (Kind::App, Kind::Game), "decided automatically again");
    }
}
