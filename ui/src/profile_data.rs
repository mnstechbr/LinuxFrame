use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Serialize, Deserialize)]
pub struct ProfileData {
    pub guides: BTreeMap<String, Guide>,
    pub market: BTreeMap<String, Vec<Listing>>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Guide {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub english_description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub localized_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wiki: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wiki_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blueprint: Option<BlueprintSource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blueprint_drops: Vec<Drop>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adversary: Option<Acquisition>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub credits: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub seconds: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drops: Vec<Drop>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<Component>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rewards: Vec<Reward>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

#[derive(Clone, Serialize, Deserialize)]
pub struct BlueprintSource {
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub english_method: Option<String>,
    pub price: Option<String>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Acquisition {
    Lich,
    Sister,
    Glast,
    Coda,
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, Serialize, Deserialize)]
pub enum MarketKind {
    #[default]
    Order,
    Lich,
    Sister,
}

#[derive(Serialize, Deserialize, PartialEq)]
pub struct Drop {
    pub location: String,
    #[serde(default)]
    pub reward: String,
    pub chance: Option<f64>,
}

#[derive(Serialize, Deserialize)]
pub struct Component {
    pub id: String,
    pub name: String,
    pub count: u64,
}

#[derive(Serialize, Deserialize)]
pub struct Reward {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub chance: Option<f64>,
}

#[derive(Serialize, Deserialize)]
pub struct Listing {
    #[serde(default)]
    pub kind: MarketKind,
    pub slug: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub english_name: Option<String>,
    #[serde(default)]
    pub set: bool,
    #[serde(default)]
    pub max_rank: Option<u8>,
    #[serde(default)]
    pub subtypes: Vec<String>,
    #[serde(default)]
    pub max_charges: Option<u8>,
    #[serde(default)]
    pub max_amber_stars: Option<u8>,
    #[serde(default)]
    pub max_cyan_stars: Option<u8>,
}

pub fn item_key(id: &str) -> String {
    let path = id.trim_start_matches('/');
    match path.strip_prefix("Lotus/StoreItems/") {
        Some(path) => format!("Lotus/{path}"),
        None => path.to_owned(),
    }
}

pub const REFINEMENTS: [(&str, &str); 4] = [
    ("Bronze", "Intacta"),
    ("Silver", "Excepcional"),
    ("Gold", "Impecável"),
    ("Platinum", "Radiante"),
];

pub fn relic_refinement(id: &str) -> Option<(&str, usize)> {
    if !id.contains("/Projections/") {
        return None;
    }
    REFINEMENTS.iter().enumerate().find_map(|(index, (suffix, _))| {
        id.strip_suffix(suffix).map(|base| (base, index))
    })
}
