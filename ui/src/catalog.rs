use crate::locale::Language;
use crate::profile_data::{item_key as canonical, relic_refinement};
use linuxframe_inventory::inventory::{Classification, Export};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::BufReader,
    path::Path,
};

const CATALOG: &[u8] = include_bytes!("../assets/catalog.raw.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    All, Frames, Primary, Secondary, Melee, Companions, Archwing, Vehicles, Amps,
    Relics, Mods, Arcanes, Blueprints, Resources, Gear, Cosmetics, Railjack, Other,
}

impl Section {
    pub const LIST: [Self; 18] = [
        Self::All, Self::Frames, Self::Primary, Self::Secondary, Self::Melee, Self::Companions,
        Self::Archwing, Self::Vehicles, Self::Amps, Self::Relics, Self::Mods, Self::Arcanes,
        Self::Blueprints, Self::Resources, Self::Gear, Self::Cosmetics, Self::Railjack, Self::Other,
    ];

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::All => lang.text("Coleção inteira", "Full collection"),
            Self::Frames => "Warframes",
            Self::Primary => lang.text("Armas primárias", "Primary weapons"),
            Self::Secondary => lang.text("Armas secundárias", "Secondary weapons"),
            Self::Melee => lang.text("Corpo a corpo", "Melee"),
            Self::Companions => lang.text("Companheiros", "Companions"),
            Self::Archwing => "Archwing",
            Self::Vehicles => lang.text("Veículos", "Vehicles"),
            Self::Amps => lang.text("Amplificadores", "Amps"),
            Self::Relics => lang.text("Relíquias", "Relics"),
            Self::Mods => "Mods",
            Self::Arcanes => lang.text("Arcanos", "Arcanes"),
            Self::Blueprints => lang.text("Diagramas", "Blueprints"),
            Self::Resources => lang.text("Recursos", "Resources"),
            Self::Gear => lang.text("Consumíveis", "Gear"),
            Self::Cosmetics => lang.text("Cosméticos", "Cosmetics"),
            Self::Railjack => "Railjack",
            Self::Other => lang.text("Outros itens", "Other items"),
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "frames" => Some(Self::Frames),
            "relíquias" | "reliquias" | "relics" => Some(Self::Relics),
            "all" => Some(Self::All),
            _ => Self::LIST.into_iter().find(|section| [Language::Pt, Language::En].into_iter().any(|lang| search_key(section.label(lang)) == search_key(key))),
        }
    }

    fn groups(self) -> &'static [&'static str] {
        match self {
            Self::Frames => &["Suits"],
            Self::Primary => &["LongGuns"],
            Self::Secondary => &["Pistols"],
            Self::Melee => &["Melee", "DrifterMelee"],
            Self::Companions => &["Sentinels", "SentinelWeapons", "KubrowPets", "MoaPets"],
            Self::Archwing => &["SpaceSuits", "SpaceGuns", "SpaceMelee"],
            Self::Vehicles => &["MechSuits", "Hoverboards", "Motorcycles", "Horses", "Ships"],
            Self::Amps => &["OperatorAmps"],
            Self::Relics | Self::Resources => &["MiscItems"],
            Self::Mods | Self::Arcanes => &["RawUpgrades", "Upgrades"],
            Self::Blueprints => &["Recipes"],
            Self::Gear => &["Consumables", "LevelKeys", "MiscItems"],
            Self::Cosmetics => &["FlavourItems", "WeaponSkins", "ShipDecorations"],
            Self::Railjack => &["CrewShips", "CrewShipWeapons", "CrewShipWeaponSkins", "CrewShipRawSalvage"],
            Self::All | Self::Other => &[],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Owned(u64),
    Missing,
    Unknown,
}

impl Presence {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Owned(_) => lang.text("Possuído", "Owned"),
            Self::Missing => lang.text("Faltante", "Missing"),
            Self::Unknown => lang.text("Posse não confirmada", "Ownership unknown"),
        }
    }
}

#[derive(Debug)]
pub struct Item {
    pub name: String,
    pub image: Option<String>,
    pub section: Section,
    pub ids: Vec<String>,
    pub status: Presence,
    pub tradable: Option<bool>,
    pub refinements: Vec<(usize, Presence)>,
    search: String,
    groups: &'static [&'static str],
}

impl Item {
    pub fn matches(&self, needle: &str) -> bool {
        needle.is_empty() || self.search.contains(needle)
    }

    /// For gear that gives mastery: (affinity per rank², max rank). Warframes, companions,
    /// Archwings and Necramechs take 1000·rank² and give 200 mastery per rank; weapons take
    /// 500·rank² and give 100.
    pub fn mastery(&self) -> Option<(u64, u64)> {
        let group = *self.groups.first()?;
        let unit = match group {
            "Suits" | "MechSuits" | "Sentinels" | "KubrowPets" | "MoaPets" | "SpaceSuits" => 1000,
            "LongGuns" | "Pistols" | "Melee" | "SentinelWeapons" | "SpaceGuns" | "SpaceMelee" => 500,
            _ => return None,
        };
        // shortcut: rank 40 told by name (Kuva, Tenet, Coda, Paracesis); upgrade when the
        // catalog carries maxLevelCap.
        let forty = group == "MechSuits" || ["Kuva", "Tenet", "Coda", "Paracesis"].iter().any(|word| self.name.contains(word));
        Some((unit, if forty { 40 } else { 30 }))
    }
}

/// Rank reached with this much affinity (the game keeps counting past the cap).
pub fn rank(xp: u64, unit: u64, cap: u64) -> u64 {
    ((xp as f64 / unit as f64).sqrt().floor() as u64).min(cap)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceItem {
    unique_name: String,
    name: Option<String>,
    category: String,
    #[serde(rename = "type")]
    kind: Option<String>,
    image_name: Option<String>,
    tradable: Option<bool>,
}

fn item_section(item: &SourceItem) -> Option<(Section, &'static [&'static str])> {
    let kind = item.kind.as_deref().unwrap_or_default();
    let category = item.category.as_str();
    if matches!(category, "Enemy" | "Node" | "Quests") || kind == "Nightwave Challenge" {
        return None;
    }
    if category == "Relics" && relic_template(&item.unique_name) {
        return None;
    }
    if kind == "Blueprint" || item.unique_name.contains("/Recipes/") && item.unique_name.ends_with("Blueprint") {
        return Some((Section::Blueprints, &["Recipes"]));
    }
    let (section, groups) = match category {
        "Warframes" if kind == "Necramech" => (Section::Vehicles, &["MechSuits"][..]),
        "Warframes" => (Section::Frames, &["Suits"][..]),
        "Primary" if kind == "Companion Weapon" => (Section::Companions, &["SentinelWeapons"][..]),
        "Primary" => (Section::Primary, &["LongGuns"][..]),
        "Secondary" => (Section::Secondary, &["Pistols"][..]),
        "Melee" => (Section::Melee, &["Melee"][..]),
        "Sentinels" if kind.contains("Weapon") => (Section::Companions, &["SentinelWeapons"][..]),
        "Sentinels" => (Section::Companions, &["Sentinels"][..]),
        "Pets" if matches!(kind, "Pet Resource" | "Pet Parts") => (Section::Companions, &["MiscItems"][..]),
        "Pets" => (Section::Companions, &["KubrowPets", "MoaPets"][..]),
        "Archwing" => (Section::Archwing, &["SpaceSuits"][..]),
        "Arch-Gun" => (Section::Archwing, &["SpaceGuns"][..]),
        "Arch-Melee" => (Section::Archwing, &["SpaceMelee"][..]),
        "Relics" => (Section::Relics, &["MiscItems"][..]),
        // Focus Ways are Focus tree nodes (FocusUpgrades), never in the Mods inventory.
        "Mods" if kind == "Focus Way" => (Section::Other, &[][..]),
        "Mods" => (Section::Mods, &["RawUpgrades", "Upgrades"][..]),
        "Arcanes" => (Section::Arcanes, &["RawUpgrades", "Upgrades"][..]),
        "Resources" | "Fish" => (Section::Resources, &["MiscItems"][..]),
        "Gear" => (Section::Gear, Section::Gear.groups()),
        "Railjack" => (Section::Railjack, &[][..]),
        "Misc" if kind == "Amp" => (Section::Amps, &["MiscItems"][..]),
        "Misc" if kind == "K-Drive Component" => (Section::Vehicles, &["MiscItems"][..]),
        "Misc" if matches!(kind, "Resource" | "Fish Part" | "Cut Gem") => (Section::Resources, &["MiscItems"][..]),
        "Misc" if kind == "Ayatan Sculpture" => (Section::Resources, &["FusionTreasures"][..]),
        "Skins" if kind == "Ship Decoration" => (Section::Cosmetics, &["ShipDecorations"][..]),
        "Skins" | "Glyphs" | "Sigils" | "Honoria" => (Section::Cosmetics, Section::Cosmetics.groups()),
        _ => (Section::Other, &[][..]),
    };
    Some((section, groups))
}

pub fn valid_image(name: &str) -> bool {
    !name.is_empty() && name.len() <= 180 && !name.contains("..")
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && [".png", ".jpg", ".jpeg", ".webp"].iter().any(|ext| name.to_ascii_lowercase().ends_with(ext))
}

pub fn search_key(query: &str) -> String {
    query.chars().flat_map(char::to_lowercase).map(|ch| match ch {
        'à' | 'á' | 'ã' | 'â' | 'ä' => 'a',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        _ => ch,
    }).collect()
}

fn sort_key(label: &str) -> String {
    let normalized = search_key(label);
    let mut chars = normalized.chars().peekable();
    let mut output = String::new();
    while let Some(ch) = chars.next() {
        if ch.is_ascii_digit() {
            let digits: String = std::iter::once(ch)
                .chain(std::iter::from_fn(|| {
                    if chars.peek().is_some_and(char::is_ascii_digit) { chars.next() } else { None }
                }))
                .collect();
            if let Ok(number) = digits.parse::<u32>() {
                output.push_str(&format!("{number:010}"));
            } else {
                output.push_str(&digits);
            }
        } else {
            output.push(ch);
        }
    }
    output
}

fn relic_template(id: &str) -> bool {
    id.rsplit('/').next().and_then(|name| name.strip_prefix('T'))
        .and_then(|name| name.strip_suffix("VoidProjection"))
        .is_some_and(|tier| tier.parse::<u8>().is_ok())
}

fn relic_tier(id: &str) -> u8 {
    id.rsplit('/').next().and_then(|name| name.strip_prefix('T'))
        .and_then(|name| name.split_once("VoidProjection"))
        .and_then(|(number, _)| number.parse().ok()).unwrap_or(u8::MAX)
}

#[derive(Default)]
pub struct Account {
    counts: HashMap<String, u64>,
    uncertain: HashSet<String>,
    /// Inventory groups that came complete: every row with its quantity.
    pub groups: HashSet<String>,
    /// Inventory group of each listed item, by canonical id.
    pub group_of: HashMap<String, String>,
    extra: Vec<(String, Section)>,
    /// Balances from the snapshot (`moedas`), by inventory field name.
    pub currencies: std::collections::BTreeMap<String, u64>,
    /// When the game produced this inventory (Unix seconds, from the sync's ObjectId).
    pub synced: Option<i64>,
    /// The sync's ObjectId, unique per inventory version.
    pub revision: String,
    /// Mastery affinity of every item ever ranked (`XPInfo`), by canonical id.
    pub xp: HashMap<String, u64>,
    /// Syndicates, daily standing and Nightwave history (empty from an older collector).
    pub progress: linuxframe_inventory::inventory::Progress,
    /// Foundry: item being built and when it is ready (Unix seconds).
    pub foundry: Vec<(String, i64)>,
    /// Rivens unveiled: weapon path and rerolls.
    pub rivens: Vec<(String, u64)>,
}

fn owned_section(group: &str, id: &str) -> Section {
    match group {
        "MiscItems" if id.contains("/Projections/") => Section::Relics,
        "MiscItems" => Section::Other,
        "RawUpgrades" | "Upgrades" if id.contains("/CosmeticEnhancers/") => Section::Arcanes,
        "RawUpgrades" | "Upgrades" => Section::Mods,
        "FusionTreasures" => Section::Resources,
        _ => Section::LIST.into_iter().find(|section| section.groups().contains(&group))
            .unwrap_or(Section::Other),
    }
}

impl Account {
    pub fn load(file: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let document: serde_json::Value = serde_json::from_reader(BufReader::new(File::open(file)?))?;
        if document["versao_do_formato"].as_u64() != Some(1) {
            return Err("Formato de inventário incompatível".into());
        }
        let xp = document["categorias"]["XPInfo"].as_array().map(|rows| rows.iter()
            .filter_map(|row| Some((canonical(row["item"].as_str()?), row["atributos"]["XP"].as_u64()?))).collect()).unwrap_or_default();
        let rows = |group: &str| document["categorias"][group].as_array().cloned().unwrap_or_default();
        let foundry = rows("PendingRecipes").iter()
            .filter_map(|row| Some((row["item"].as_str()?.to_owned(), row["atributos"]["Pronto"].as_i64()?))).collect();
        let rivens = rows("Upgrades").iter().filter_map(|row| Some((row["atributos"]["Arma"].as_str()?.to_owned(),
            row["atributos"]["Rerolagens"].as_u64().unwrap_or_default()))).collect();
        let snapshot: Export = serde_json::from_value(document)?;
        // An ObjectId starts with its creation time: 8 hex digits of Unix seconds.
        let synced = snapshot.sincronizacao.get(..8).and_then(|hex| i64::from_str_radix(hex, 16).ok());
        let mut result = Self { currencies: snapshot.moedas, synced, revision: snapshot.sincronizacao.clone(), xp,
            progress: snapshot.progresso.clone(), foundry, rivens, ..Self::default() };
        for (group, coverage) in snapshot.cobertura {
            if coverage.classificacao != Classification::Inventario {
                continue;
            }
            let Some(entries) = snapshot.categorias.get(&group) else { continue };
            if entries.len() == coverage.registros_na_origem && entries.iter().all(|row| row.quantidade.is_some()) {
                result.groups.insert(group.clone());
            }
            for row in entries {
                let key = canonical(&row.item);
                result.group_of.entry(key.clone()).or_insert_with(|| group.clone());
                if let Some(amount) = row.quantidade.filter(|amount| *amount > 0) {
                    let total = result.counts.entry(key).or_default();
                    if *total == 0 {
                        result.extra.push((row.item.clone(), owned_section(&group, &row.item)));
                    }
                    *total = total.saturating_add(amount);
                } else if row.quantidade.is_none() {
                    result.uncertain.insert(key);
                }
            }
        }
        Ok(result)
    }

    /// Quantity of every listed item, by canonical id.
    pub fn stock(&self) -> &HashMap<String, u64> {
        &self.counts
    }

    /// Quantity of one item in the account, if the snapshot lists it.
    pub fn amount(&self, id: &str) -> Option<u64> {
        self.counts.get(&canonical(id)).copied()
    }

    fn presence(&self, ids: &[String], groups: &[&str]) -> Presence {
        let mut amount = 0_u64;
        let mut uncertain = false;
        let mut seen = HashSet::new();
        for id in ids {
            let key = canonical(id);
            if seen.insert(key.clone()) {
                amount = amount.saturating_add(self.counts.get(&key).copied().unwrap_or_default());
                uncertain |= self.uncertain.contains(&key);
            }
        }
        if amount != 0 {
            Presence::Owned(amount)
        } else if !uncertain && !groups.is_empty() && groups.iter().all(|group| self.groups.contains(*group)) {
            Presence::Missing
        } else {
            Presence::Unknown
        }
    }
}

fn readable_id(id: &str) -> String {
    let bare = id.rsplit('/').next().unwrap_or(id);
    let mut label = String::new();
    let mut previous = false;
    for ch in bare.chars() {
        if previous && ch.is_ascii_uppercase() {
            label.push(' ');
        }
        label.push(ch);
        previous = ch.is_ascii_lowercase();
    }
    label
}

/// Rank variants of a mod kept in the game data: `Beginner` is the Flawed mod players own;
/// `Expert`/`Intermediate` copies that share the base mod's name are in no account inventory
/// and no Warframe.market listing (Primed mods, also under `Expert`, have their own names).
pub fn variant(id: &str) -> Option<&'static str> {
    let path = id.split_once("/Upgrades/Mods/")?.1;
    ["Beginner", "Expert", "Intermediate"].into_iter().find(|kind| path.contains(&format!("/{kind}/")))
}

/// The catalog built into the app, used until a newer one is downloaded.
pub const BUILT_IN: &[u8] = CATALOG;

/// Whether a downloaded catalog is usable: it parses and is not suspiciously small.
pub fn valid_source(body: &[u8]) -> bool {
    serde_json::from_slice::<Vec<SourceItem>>(body).is_ok_and(|rows| rows.len() > 10_000)
}

pub fn load(account: &Account, lang: Language, source: &[u8]) -> Result<Vec<Item>, serde_json::Error> {
    let source = serde_json::from_slice::<Vec<SourceItem>>(source)?;
    let base_mods: HashSet<&str> = source.iter()
        .filter(|row| row.category == "Mods" && variant(&row.unique_name).is_none())
        .filter_map(|row| row.name.as_deref()).collect();
    let hidden: HashSet<String> = source.iter().filter(|row| {
        matches!(variant(&row.unique_name), Some("Expert" | "Intermediate"))
            && row.name.as_deref().is_some_and(|name| base_mods.contains(name))
    }).map(|row| canonical(&row.unique_name)).collect();
    let profile = crate::profile::data().ok();
    let mut items: Vec<Item> = Vec::new();
    let mut by_relic: HashMap<String, usize> = HashMap::new();
    let mut ids = HashSet::new();
    for row in source {
        let Some((section, groups)) = item_section(&row) else { continue };
        if hidden.contains(&canonical(&row.unique_name)) {
            continue;
        }
        let Some(name) = row.name.filter(|name| !name.trim().is_empty()) else { continue };
        if !row.unique_name.starts_with("/Lotus/") || !ids.insert(canonical(&row.unique_name)) {
            continue;
        }
        if section == Section::Relics {
            if let Some(&index) = by_relic.get(&name) {
                items[index].ids.push(row.unique_name);
                continue;
            }
            by_relic.insert(name.clone(), items.len());
        }
        let localized = (section == Section::Mods).then(|| {
            crate::guides::sources().mods.get(&canonical(&row.unique_name))
                .and_then(|card| card.name_pt.as_deref()).unwrap_or(&name)
        }).unwrap_or(&name);
        let english = profile.and_then(|profile| profile.guides.get(&canonical(&row.unique_name)))
            .and_then(|guide| guide.wiki_title.as_deref()).unwrap_or(&name);
        let search = search_key(&format!("{localized} {name} {english} {}", row.unique_name));
        let flawed = variant(&row.unique_name) == Some("Beginner");
        let name = match (flawed, lang) {
            (false, _) => lang.text(localized, english).to_owned(),
            // The game prints FLAWED on the card; its data has no Portuguese word for it.
            (true, Language::Pt) => format!("{localized} (Flawed)"),
            (true, Language::En) => format!("Flawed {english}"),
        };
        let search = if flawed { format!("{search} flawed") } else { search };
        items.push(Item {
            search,
            image: row.image_name.filter(|name| valid_image(name)),
            section, ids: vec![row.unique_name], status: Presence::Unknown,
            tradable: row.tradable, refinements: Vec::new(), groups, name,
        });
    }
    for (id, section) in &account.extra {
        if ids.insert(canonical(id)) {
            let name = readable_id(id);
            items.push(Item {
                search: search_key(&format!("{name} {id}")), name, image: None, section: *section,
                ids: vec![id.clone()], status: Presence::Unknown, tradable: None, refinements: Vec::new(), groups: &[],
            });
        }
    }
    for item in &mut items {
        item.status = account.presence(&item.ids, item.groups);
        if item.section == Section::Relics {
            for id in &item.ids {
                if let Some((_, level)) = relic_refinement(id) {
                    let presence = account.presence(std::slice::from_ref(id), item.groups);
                    item.refinements.push((level, presence));
                }
            }
            item.refinements.sort_by_key(|(level, _)| *level);
        }
    }
    items.sort_by_cached_key(|item| {
        let label = sort_key(&item.name);
        let key = if item.section == Section::Relics {
            format!("reliquia {:03} {label}", relic_tier(&item.ids[0]))
        } else {
            label
        };
        (key, item.ids[0].clone())
    });
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloaded_catalog_must_look_complete() {
        assert!(valid_source(BUILT_IN));
        assert!(!valid_source(br#"[{"uniqueName":"/Lotus/X","category":"Misc"}]"#));
        assert!(!valid_source(b"<html>erro</html>"));
    }

    #[test]
    fn rank_comes_from_affinity_and_stops_at_the_cap() {
        assert_eq!(rank(899_999, 1000, 30), 29);
        assert_eq!(rank(900_000, 1000, 30), 30);
        assert_eq!(rank(118_082_366, 1000, 30), 30);
        assert_eq!(rank(450_000, 500, 30), 30);
        assert_eq!(rank(1_600_000, 1000, 40), 40);
    }

    #[test]
    fn absence_needs_coverage_and_relic_aliases_sum_once() {
        let mut account = Account::default();
        let id = "/Lotus/Types/Test";
        assert_eq!(account.presence(&[id.into()], &["MiscItems"]), Presence::Unknown);
        account.groups.insert("MiscItems".into());
        assert_eq!(account.presence(&[id.into()], &["MiscItems"]), Presence::Missing);
        account.counts.insert(canonical(id), 3);
        assert_eq!(
            account.presence(&[id.into(), "/Lotus/StoreItems/Types/Test".into()], &["MiscItems"]),
            Presence::Owned(3),
        );
    }

    #[test]
    fn keeps_relic_numbers_in_natural_order() {
        assert!(sort_key("Relíquia Meso A2") < sort_key("Relíquia Meso A10"));
    }

    #[test]
    fn embedded_catalog_keeps_relic_variants_together_and_separates_necramechs() {
        let items = load(&Account::default(), Language::Pt, BUILT_IN).expect("catálogo incluído");
        let relic = items.iter().find(|item| item.name == "Relíquia Meso A1").expect("relíquia");
        assert_eq!(relic.section, Section::Relics);
        assert!(relic.ids.len() > 1);
        assert_eq!(relic.status, Presence::Unknown);
        assert_eq!(items.iter().find(|item| item.name == "Bonewidow").unwrap().section, Section::Vehicles);
        // One Vital Sense and its Flawed version; the hidden rank-10 copy is gone.
        let vital: Vec<_> = items.iter().filter(|item| item.name.starts_with("Vital Sense")).map(|item| item.name.as_str()).collect();
        assert_eq!(vital.len(), 2, "{vital:?}");
        assert!(vital.contains(&"Vital Sense (Flawed)"));
        assert!(items.iter().any(|item| item.name == "Primed Ravage"));
        assert_eq!(items.iter().find(|item| item.name == "Amp Spike").unwrap().section, Section::Other);
        assert!(!items.iter().any(|item| item.ids.iter().any(|id| relic_template(id))));
        assert!(items.iter().find(|item| item.section == Section::Relics).unwrap().name.contains("Lith"));
    }

    #[test]
    fn display_language_does_not_change_item_ids_or_ownership() {
        let mut account = Account::default();
        let id = "Lotus/Weapons/Grineer/KuvaLich/Secondaries/Nukor/KuvaNukor";
        account.counts.insert(id.into(), 2);
        let portuguese = load(&account, Language::Pt, BUILT_IN).unwrap();
        let english = load(&account, Language::En, BUILT_IN).unwrap();
        let english_by_id: HashMap<_, _> = english.iter().map(|item| (&item.ids[0], item)).collect();
        assert_eq!(portuguese.len(), english.len());
        for item in &portuguese {
            let same = english_by_id[&item.ids[0]];
            assert_eq!(item.ids, same.ids);
            assert_eq!(item.status, same.status);
            assert_eq!(item.refinements, same.refinements);
        }
        let item = english.iter().find(|item| canonical(&item.ids[0]) == id).unwrap();
        assert_eq!(item.name, "Kuva Nukor");
        assert_eq!(item.status, Presence::Owned(2));
        assert!(item.matches(&search_key("Nukor Kuva")));
        let item = portuguese.iter().find(|item| canonical(&item.ids[0]) == id).unwrap();
        assert_eq!(item.name, "Nukor Kuva");
        assert!(item.matches(&search_key("Kuva Nukor")));
    }

}
