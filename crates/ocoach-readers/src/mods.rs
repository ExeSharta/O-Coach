//! osu!stable legacy mod bit flags (also used in lazer's legacy replay header).

use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Mods(pub u32);

impl Mods {
    pub const NF: u32 = 1;
    pub const EZ: u32 = 1 << 1;
    pub const TD: u32 = 1 << 2;
    pub const HD: u32 = 1 << 3;
    pub const HR: u32 = 1 << 4;
    pub const SD: u32 = 1 << 5;
    pub const DT: u32 = 1 << 6;
    pub const RX: u32 = 1 << 7;
    pub const HT: u32 = 1 << 8;
    pub const NC: u32 = 1 << 9;
    pub const FL: u32 = 1 << 10;
    pub const AT: u32 = 1 << 11;
    pub const SO: u32 = 1 << 12;
    pub const AP: u32 = 1 << 13;
    pub const PF: u32 = 1 << 14;
    pub const TARGET: u32 = 1 << 23;
    pub const V2: u32 = 1 << 29;
    pub const MR: u32 = 1 << 30;

    pub fn has(self, bit: u32) -> bool {
        self.0 & bit != 0
    }

    /// Clock rate the map runs at.
    pub fn clock_rate(self) -> f64 {
        if self.has(Self::DT) || self.has(Self::NC) {
            1.5
        } else if self.has(Self::HT) {
            0.75
        } else {
            1.0
        }
    }

    pub fn hard_rock(self) -> bool {
        self.has(Self::HR)
    }
    pub fn easy(self) -> bool {
        self.has(Self::EZ)
    }

    /// Plays that the coach should not treat as the player's own input.
    pub fn is_unranked_automation(self) -> bool {
        self.has(Self::AT) || self.has(Self::RX) || self.has(Self::AP)
    }

    /// Short acronym list such as `"HDDT"`, `"NM"` when no mods.
    pub fn acronyms(self) -> String {
        const TABLE: &[(u32, &str)] = &[
            (Mods::EZ, "EZ"),
            (Mods::NF, "NF"),
            (Mods::HT, "HT"),
            (Mods::HR, "HR"),
            (Mods::SD, "SD"),
            (Mods::PF, "PF"),
            (Mods::NC, "NC"),
            (Mods::DT, "DT"),
            (Mods::HD, "HD"),
            (Mods::FL, "FL"),
            (Mods::RX, "RX"),
            (Mods::AP, "AP"),
            (Mods::SO, "SO"),
            (Mods::TD, "TD"),
            (Mods::MR, "MR"),
            (Mods::V2, "V2"),
        ];
        let mut out = String::new();
        for &(bit, name) in TABLE {
            if !self.has(bit) {
                continue;
            }
            // NC implies DT and PF implies SD; show only the stronger one.
            if (bit == Mods::DT && self.has(Mods::NC)) || (bit == Mods::SD && self.has(Mods::PF)) {
                continue;
            }
            out.push_str(name);
        }
        if out.is_empty() {
            "NM".into()
        } else {
            out
        }
    }

    /// Parses acronyms like `"HDDT"` or `"hd,dt"`. Unknown pairs are ignored.
    pub fn from_acronyms(s: &str) -> Self {
        let clean: String = s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_uppercase();
        let mut bits = 0;
        let b = clean.as_bytes();
        for chunk in b.chunks(2) {
            bits |= match chunk {
                b"NF" => Self::NF,
                b"EZ" => Self::EZ,
                b"TD" => Self::TD,
                b"HD" => Self::HD,
                b"HR" => Self::HR,
                b"SD" => Self::SD,
                b"DT" => Self::DT,
                b"RX" => Self::RX,
                b"HT" => Self::HT,
                b"NC" => Self::NC | Self::DT,
                b"FL" => Self::FL,
                b"SO" => Self::SO,
                b"AP" => Self::AP,
                b"PF" => Self::PF | Self::SD,
                b"MR" => Self::MR,
                b"V2" => Self::V2,
                _ => 0,
            };
        }
        Mods(bits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn acronyms_round_trip() {
        let m = Mods::from_acronyms("HDNC");
        assert!(m.has(Mods::DT) && m.has(Mods::NC) && m.has(Mods::HD));
        assert_eq!(m.acronyms(), "NCHD");
        assert_eq!(m.clock_rate(), 1.5);
        assert_eq!(Mods(0).acronyms(), "NM");
        assert_eq!(Mods::from_acronyms("hd, hr").0, Mods::HD | Mods::HR);
    }
}
