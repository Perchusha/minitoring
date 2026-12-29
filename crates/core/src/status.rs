//! What the overlay has found out about this computer. It writes this down next to the settings, and the
//! settings window reads it to explain a dash on the screen.
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

pub const FILE: &str = "status.toml";

/// Why a reading is missing.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// The PawnIO driver is not installed.
    Driver,
    /// The overlay runs without the rights it takes: of an administrator, or of root.
    Rights,
    /// This computer doesn't tell.
    Hardware,
}

/// `None` everywhere means that nothing is known to be missing.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Status {
    pub cpu_temp: Option<Why>,
    pub cpu_power: Option<Why>,
    /// Everything the graphics card tells.
    pub gpu: Option<Why>,
    pub gpu_power: Option<Why>,
    /// FPS and frame times.
    pub frames: Option<Why>,
    /// Programs that turned out to be games by how they behave, since the overlay was started.
    pub learned: Vec<String>,
}

impl Status {
    pub fn load(dir: &Path) -> Self {
        fs::read_to_string(dir.join(FILE)).ok().and_then(|s| toml::from_str(&s).ok()).unwrap_or_default()
    }
    /// Written to a temporary file first, so the window never reads half of it.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("{FILE}.tmp"));
        fs::write(&tmp, toml::to_string(self).map_err(io::Error::other)?)?;
        fs::rename(&tmp, dir.join(FILE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn save_and_load() {
        let dir = std::env::temp_dir().join(format!("minitoring-status-{}", std::process::id()));
        assert_eq!(Status::load(&dir), Status::default(), "no file: nothing is missing");
        let s =
            Status {
                cpu_temp: Some(Why::Driver), frames: Some(Why::Rights), learned: vec![r"D:\Игры\a.exe".into()], ..Default::default()
            };
        s.save(&dir).unwrap();
        assert_eq!(Status::load(&dir), s);
        Status::default().save(&dir).unwrap();
        assert_eq!(Status::load(&dir), Status::default());
        fs::write(dir.join(FILE), "cpu_temp = \"moon\"").unwrap();
        assert_eq!(Status::load(&dir), Status::default(), "a damaged file says nothing");
        fs::remove_dir_all(dir).unwrap();
    }
}
