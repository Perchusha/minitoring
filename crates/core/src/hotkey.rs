//! A key combination, stored in the settings file as text such as "Shift+F6".
use serde::{de::Error, Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

pub const ALT: u8 = 1;
pub const CTRL: u8 = 2;
pub const SHIFT: u8 = 4;
pub const WIN: u8 = 8;

/// `vk` is a Windows virtual-key code; 0 means "not assigned".
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Hotkey {
    pub mods: u8,
    pub vk: u16,
}

const NAMED: &[(u16, &str)] = &[
    (0x08, "Backspace"),
    (0x09, "Tab"),
    (0x0D, "Enter"),
    (0x13, "Pause"),
    (0x14, "CapsLock"),
    (0x20, "Space"),
    (0x21, "PageUp"),
    (0x22, "PageDown"),
    (0x23, "End"),
    (0x24, "Home"),
    (0x25, "Left"),
    (0x26, "Up"),
    (0x27, "Right"),
    (0x28, "Down"),
    (0x2C, "PrintScreen"),
    (0x2D, "Insert"),
    (0x2E, "Delete"),
    (0x6A, "Num*"),
    (0x6B, "NumPlus"),
    (0x6D, "Num-"),
    (0x6E, "Num."),
    (0x6F, "Num/"),
    (0x90, "NumLock"),
    (0x91, "ScrollLock"),
    (0xBA, ";"),
    (0xBB, "="),
    (0xBC, ","),
    (0xBD, "-"),
    (0xBE, "."),
    (0xBF, "/"),
    (0xC0, "`"),
    (0xDB, "["),
    (0xDC, "\\"),
    (0xDD, "]"),
    (0xDE, "'"),
];

pub fn key_name(vk: u16) -> Option<String> {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => Some((vk as u8 as char).to_string()),
        0x60..=0x69 => Some(format!("Num{}", vk - 0x60)),
        0x70..=0x87 => Some(format!("F{}", vk - 0x6F)),
        _ => NAMED.iter().find(|k| k.0 == vk).map(|k| k.1.to_string()),
    }
}

fn key_code(name: &str) -> Option<u16> {
    (1..=0xFEu16).find(|&vk| key_name(vk).is_some_and(|n| n.eq_ignore_ascii_case(name)))
}

impl Hotkey {
    pub const fn new(mods: u8, vk: u16) -> Self {
        Self { mods, vk }
    }
    pub fn is_set(&self) -> bool {
        self.vk != 0
    }
    /// A bare letter, digit or arrow would be taken away from every other program.
    pub fn steals_typing(&self) -> bool {
        let bare = self.mods & (ALT | CTRL | WIN) == 0;
        bare && !matches!(self.vk, 0 | 0x13 | 0x2D | 0x60..=0x6F | 0x70..=0x87 | 0x91)
    }
    pub fn parse(s: &str) -> Option<Self> {
        if s.trim().is_empty() {
            return Some(Self::default());
        }
        let mut hk = Self::default();
        for part in s.split('+').map(str::trim) {
            match part.to_ascii_lowercase().as_str() {
                "alt" => hk.mods |= ALT,
                "ctrl" => hk.mods |= CTRL,
                "shift" => hk.mods |= SHIFT,
                "win" => hk.mods |= WIN,
                _ => hk.vk = key_code(part)?,
            }
        }
        hk.is_set().then_some(hk)
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (bit, name) in [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift"), (WIN, "Win")] {
            if self.mods & bit != 0 {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(&key_name(self.vk).unwrap_or_default())
    }
}

impl Serialize for Hotkey {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for Hotkey {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Hotkey::parse(&s).ok_or_else(|| D::Error::custom(format!("unknown key {s:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trips_every_key() {
        for vk in 1..=0xFEu16 {
            if key_name(vk).is_some() {
                let hk = Hotkey::new(CTRL | SHIFT, vk);
                assert_eq!(Hotkey::parse(&hk.to_string()), Some(hk), "{hk}");
            }
        }
        assert_eq!(Hotkey::parse(""), Some(Hotkey::default()));
        assert_eq!(Hotkey::parse("Ctrl+Nope"), None);
        assert_eq!(Hotkey::parse("Ctrl"), None);
    }
    #[test]
    fn typing_keys_need_a_modifier() {
        assert!(Hotkey::parse("A").unwrap().steals_typing());
        assert!(Hotkey::parse("Shift+A").unwrap().steals_typing());
        assert!(!Hotkey::parse("Ctrl+A").unwrap().steals_typing());
        assert!(!Hotkey::parse("F6").unwrap().steals_typing());
    }
}
