//! Telling games from other programs, by what /proc says about them.
use minitoring_core::games::{self, Kind, Rule};
use std::fs;

/// The program behind a process. Under Proton the process is Wine itself, and the game is its first argument.
fn program(exe: &str, cmdline: &[u8]) -> String {
    if games::file_name(exe).starts_with("wine") {
        let first = String::from_utf8_lossy(cmdline.split(|b| *b == 0).next().unwrap_or_default()).into_owned();
        if let Some(end) = first.to_ascii_lowercase().find(".exe") {
            return first[..end + 4].to_string();
        }
    }
    exe.to_string()
}
fn steam_app(environ: &[u8]) -> Option<u32> {
    let id = environ.split(|b| *b == 0).find_map(|v| v.strip_prefix(b"SteamAppId="))?;
    std::str::from_utf8(id).ok()?.parse().ok().filter(|id| *id != 0)
}

fn classify(path: &str, app: Option<u32>, rules: &[Rule]) -> Kind {
    // the shared list of folders and names is written the way Windows writes paths
    let win = |p: &str| p.replace('/', "\\");
    let rules: Vec<Rule> = rules.iter().map(|r| Rule { path: win(&r.path), game: r.game }).collect();
    let path = win(path);
    let kind = games::by_path(&path, &rules);
    if rules.iter().any(|r| games::same_path(&r.path, &path)) {
        return kind;
    }
    // Steam keeps its own tools next to the games
    let lower = path.to_lowercase();
    if lower.contains("\\common\\steamlinuxruntime") || lower.contains("\\common\\proton") {
        return Kind::App;
    }
    if kind == Kind::Unknown && app.is_some() {
        return Kind::Game;
    }
    kind
}

pub fn of_process(pid: u32, rules: &[Rule]) -> (String, Kind) {
    let exe = fs::read_link(format!("/proc/{pid}/exe")).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let path = program(&exe, &fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default());
    let kind = classify(&path, steam_app(&fs::read(format!("/proc/{pid}/environ")).unwrap_or_default()), rules);
    (path, kind)
}

/// Is any game open, on the desktop or in game mode?
pub fn any_running(rules: &[Rule]) -> bool {
    let mut pids = fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse().ok());
    pids.any(|pid| of_process(pid, rules).1 == Kind::Game)
}

#[cfg(test)]
mod tests {
    use super::*;
    const WINE: &str = "/home/deck/.local/share/Steam/steamapps/common/Proton 10.0/files/bin/wine64-preloader";

    #[test]
    fn proton() {
        let game = r"Z:\home\deck\.local\share\Steam\steamapps\common\Hades II\Ship\Hades2.exe";
        let path = program(WINE, format!("{game}\0-windowed\0").as_bytes());
        assert_eq!(path, game);
        assert_eq!(classify(&path, Some(1145350), &[]), Kind::Game);
        assert_eq!(classify(&program(WINE, b"C:\\windows\\system32\\explorer.exe\0/desktop\0"), Some(1), &[]), Kind::App);
        assert_eq!(classify(&program(WINE, b"\0"), Some(1), &[]), Kind::App);
    }
    #[test]
    fn native() {
        let k = |p: &str, app| classify(p, app, &[]);
        assert_eq!(k("/home/deck/.local/share/Steam/steamapps/common/Factorio/bin/x64/factorio", None), Kind::Game);
        assert_eq!(k("/home/deck/Games/thing/thing.x86_64", Some(4_000_000_000)), Kind::Game);
        assert_eq!(k("/home/deck/Games/thing/thing.x86_64", None), Kind::Unknown);
        assert_eq!(k("/app/extra/chrome", Some(4_000_000_000)), Kind::App);
        assert_eq!(k("/home/deck/.local/share/Steam/ubuntu12_32/steam", None), Kind::App);
    }
    #[test]
    fn own_choice_wins() {
        let rules = [Rule { path: "/usr/bin/vkcube".into(), game: true }, Rule { path: "/g/steamapps/common/a/a".into(), game: false }];
        assert_eq!(classify("/usr/bin/vkcube", None, &rules), Kind::Game);
        assert_eq!(classify("/g/steamapps/common/a/a", Some(5), &rules), Kind::App);
    }
    #[test]
    fn app_id() {
        assert_eq!(steam_app(b"A=1\0SteamAppId=570\0B=2\0"), Some(570));
        assert_eq!(steam_app(b"SteamAppId=0\0"), None);
    }
}
