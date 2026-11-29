use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Serialize, Deserialize)]
pub struct Sources {
    pub mods: BTreeMap<String, ModCard>,
    pub enemies: BTreeMap<String, Enemy>,
    pub missions: BTreeMap<String, Mission>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct ModCard {
    pub art: Option<String>,
    pub rarity: String,
    pub drain: Option<i16>,
    pub rank: Option<u8>,
    pub name_pt: Option<String>,
    pub equipment_pt: Option<String>,
    pub stats_pt: Vec<String>,
    /// Effects at every rank, from 0 to the maximum (Public Export `levelStats`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranks_pt: Vec<Vec<String>>,
    /// Clean art in the Public Export (`textureLocation` of ExportManifest).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
    /// Where that art sits inside the Wiki card: left, top, size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<[f32; 3]>,
    /// WFCD mod type ("Warframe Mod", "Primary Mod"…), or "Aura".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polarity: Option<String>,
    /// Fits the Exilus slot.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exilus: bool,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Enemy {
    pub name: String,
    pub page: String,
    pub image: Option<String>,
    pub planets: Vec<String>,
    pub tiles: Vec<String>,
    pub missions: Vec<String>,
    pub faction: String,
}

#[derive(Serialize, Deserialize)]
pub struct Mission {
    pub name: String,
    pub name_pt: String,
    pub planet: String,
    pub planet_pt: String,
    pub mode: String,
    pub tile: String,
    pub faction: String,
    pub image: Option<String>,
    pub hidden: bool,
}

pub fn key(value: &str) -> String {
    value.trim().replace('’', "'").to_lowercase()
}
