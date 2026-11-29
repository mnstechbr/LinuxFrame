#[path = "../src/guide_sources.rs"]
mod guide_sources;
#[path = "../src/card_layout.rs"]
#[allow(dead_code)]
mod card_layout;
#[path = "../src/profile_data.rs"]
#[allow(dead_code)]
mod profile_data;

use guide_sources::{key, Enemy, Mission, ModCard, Sources};
use serde::Deserialize;
use std::{collections::HashMap, env, error::Error, fs, path::Path};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mod {
    unique_name: String,
    wikia_thumbnail: Option<String>,
    #[serde(default)]
    rarity: String,
    base_drain: Option<i16>,
    fusion_limit: Option<u8>,
    #[serde(rename = "type")]
    kind: Option<String>,
    polarity: Option<String>,
    compat_name: Option<String>,
    #[serde(default)]
    is_utility: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Upgrade {
    unique_name: String,
    name: String,
    compat_name: Option<String>,
    #[serde(default)]
    level_stats: Vec<Stat>,
}
#[derive(Deserialize)]
struct Stat {
    stats: Vec<String>,
}
#[derive(Deserialize)]
struct Upgrades {
    #[serde(rename = "ExportUpgrades")]
    mods: Vec<Upgrade>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Region {
    unique_name: String,
    name: String,
    system_name: String,
}
#[derive(Deserialize)]
struct Regions {
    #[serde(rename = "ExportRegions")]
    regions: Vec<Region>,
}

fn read<T: serde::de::DeserializeOwned>(path: impl AsRef<Path>) -> Result<T, Box<dyn Error>> {
    let raw = fs::read_to_string(path)?;
    Ok(serde_json::from_str(raw.trim_start_matches('\u{feff}'))?)
}

// Read the quoted fields of the public data modules without executing Lua.
fn field<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let value = line.split_once(&format!("{name} = \""))?.1;
    Some(value.split_once('"')?.0)
}

fn array(line: &str, name: &str) -> Option<Vec<String>> {
    let value = line.strip_prefix(&format!("{name} = {{"))?.split_once('}')?.0;
    Some(value.split('"').skip(1).step_by(2).filter(|item| !item.is_empty()).map(str::to_owned).collect())
}

fn enemies(data: &mut Sources, source: &str) {
    let mut current = None;
    for line in source.lines().map(str::trim) {
        if line == "General = {" {
            current = Some(Enemy::default());
        } else if let Some(enemy) = &mut current {
            if line == "}," {
                let mut enemy = current.take().unwrap();
                if !enemy.name.is_empty() {
                    if enemy.page.is_empty() {
                        enemy.page.clone_from(&enemy.name);
                    }
                    data.enemies.insert(key(&enemy.name), enemy);
                }
            } else if let Some(name) = field(line, "Name").filter(|_| line.starts_with("Name = ")) {
                enemy.name = name.to_owned();
            } else if let Some(value) = field(line, "Link") {
                enemy.page = value.to_owned();
            } else if let Some(value) = field(line, "Image") {
                enemy.image = Some(value.to_owned());
            } else if let Some(value) = field(line, "Faction") {
                enemy.faction = value.to_owned();
            } else if let Some(values) = array(line, "Planets") {
                enemy.planets = values;
            } else if let Some(values) = array(line, "TileSets") {
                enemy.tiles = values;
            } else if let Some(values) = array(line, "Missions") {
                enemy.missions = values;
            }
        }
    }
}

fn missions(data: &mut Sources, source: &str, regions: &[Region]) {
    let translated: HashMap<_, _> = regions.iter().map(|r| (r.unique_name.as_str(), r)).collect();
    for line in source.lines().map(str::trim) {
        let Some(name) = line.strip_prefix("{ ").and_then(|line| field(line, "Name")) else { continue };
        let Some(planet) = field(line, "Planet") else { continue };
        let Some(mode) = field(line, "Type") else { continue };
        let region = field(line, "InternalName").and_then(|id| translated.get(id));
        let mission = Mission {
            name: name.to_owned(),
            name_pt: region.map_or(name, |region| region.name.as_str()).to_owned(),
            planet: planet.to_owned(),
            planet_pt: region.map_or(planet, |region| region.system_name.as_str()).to_owned(),
            mode: mode.to_owned(),
            tile: field(line, "Tileset").unwrap_or_default().to_owned(),
            faction: field(line, "Enemy").unwrap_or_default().to_owned(),
            image: field(line, "Image").map(str::to_owned),
            hidden: line.contains("IsHidden = true"),
        };
        data.missions.entry(key(name)).or_insert(mission);
    }
}

/// Adds the nodes that only the drop tables name, as `Planet/Node (Mode)`.
fn drop_nodes(data: &mut Sources, profile: &profile_data::ProfileData) -> usize {
    let planets: HashMap<String, String> = data.missions.values()
        .map(|mission| (mission.planet.clone(), mission.planet_pt.clone())).collect();
    let mut added = 0;
    let drops = profile.guides.values().flat_map(|guide| guide.drops.iter().chain(&guide.blueprint_drops));
    for drop in drops {
        let location = drop.location.rsplit_once(", Rotation ").map_or(drop.location.as_str(), |(rest, _)| rest);
        let Some((planet, detail)) = location.split_once('/') else { continue };
        let Some((node, mode)) = detail.split_once(" (").and_then(|(node, mode)| Some((node.trim(), mode.strip_suffix(')')?))) else { continue };
        // Only star-chart nodes: a mission mode, not a reward pool or a difficulty.
        let mode = match mode {
            "Caches" => "Sabotage",
            "Survival" | "Defense" | "Exterminate" | "Interception" | "Mobile Defense" | "Excavation"
            | "Disruption" | "Capture" | "Sabotage" | "Spy" | "Rescue" | "Rush" | "Arena" | "Assassination" => mode,
            _ => continue,
        };
        let Some(planet_pt) = planets.get(planet) else { continue };
        if node.contains(':') || data.missions.contains_key(&key(node)) {
            continue;
        }
        data.missions.insert(key(node), Mission {
            name: node.to_owned(), name_pt: node.to_owned(), planet: planet.to_owned(), planet_pt: planet_pt.clone(),
            mode: mode.to_owned(), tile: String::new(), faction: String::new(), image: None, hidden: false,
        });
        added += 1;
    }
    added
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Texture {
    unique_name: String,
    texture_location: String,
}
#[derive(Deserialize)]
struct Manifest {
    #[serde(rename = "Manifest")]
    textures: Vec<Texture>,
}

/// File name used for a downloaded Public Export texture.
pub fn texture_file(location: &str) -> String {
    location.split('!').next().unwrap_or(location).trim_matches('/').replace('/', "__")
}

/// Highest mean difference (0–255) accepted for an art placement; above it the card keeps
/// the text-detection fallback. Checked with examples/audit_cards.rs: placements up to ~70 are
/// right (the Wiki adds overlays such as syndicate emblems); the two above 150 used another crop.
const MAX_MISMATCH: f32 = 75.;

/// Links each mod to its clean art and, when both images were downloaded, finds where the art
/// sits in the Wiki card. Writes `file,mismatch` lines to `fits` for the audit.
fn clean_art(data: &mut Sources, manifest: &Manifest, wiki: &Path, export: &Path, fits: &mut String) -> (usize, usize) {
    let textures: HashMap<_, _> = manifest.textures.iter()
        .map(|texture| (texture.unique_name.trim_start_matches('/'), texture.texture_location.as_str())).collect();
    let mut cache: HashMap<(String, String), Option<([f32; 3], f32)>> = HashMap::new();
    let (mut linked, mut placed) = (0, 0);
    for (id, card) in &mut data.mods {
        let Some(&location) = textures.get(id.as_str()) else { continue };
        card.texture = Some(location.to_owned());
        linked += 1;
        let Some(art) = card.art.clone() else { continue };
        let key = (art.clone(), location.to_owned());
        let fit = cache.entry(key).or_insert_with(|| {
            let wiki_card = image::open(wiki.join(&art)).ok()?.thumbnail(512, 512).to_rgba8();
            let clean = image::open(export.join(texture_file(location))).ok()?.to_rgba8();
            let (found, error) = card_layout::fit::align(&wiki_card, &clean)?;
            fits.push_str(&format!("{art},{error:.2}\n"));
            Some(([found.left, found.top, found.size], error))
        });
        if let Some((placement, error)) = *fit {
            if error <= MAX_MISMATCH {
                card.placement = Some(placement);
                placed += 1;
            }
        }
    }
    (linked, placed)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [inputs, output, profile] = args.as_slice() else {
        return Err("Uso: pack_guides <diretório das fontes> <guide-sources.json> <profile.json.gz>".into());
    };
    let inputs = Path::new(inputs);
    let mut data = Sources::default();
    for row in read::<Vec<Mod>>(inputs.join("pt-wfcd-mods.json"))? {
        let art = row.wikia_thumbnail.as_deref().and_then(|url| {
            let uri = url.strip_prefix("https://wiki.warframe.com/images/")?;
            Some(uri.split('?').next()?.rsplit('/').next()?.to_owned())
        });
        data.mods.insert(row.unique_name.trim_start_matches('/').to_owned(), ModCard {
            art, rarity: row.rarity, drain: row.base_drain, rank: row.fusion_limit,
            // Auras are Warframe mods for the aura slot; the game lists them apart.
            kind: if row.compat_name.as_deref() == Some("AURA") { Some("Aura".to_owned()) } else { row.kind },
            polarity: row.polarity, exilus: row.is_utility, ..ModCard::default()
        });
    }
    for upgrade in read::<Upgrades>(inputs.join("upgrades-pt.json"))?.mods {
        if let Some(card) = data.mods.get_mut(upgrade.unique_name.trim_start_matches('/')) {
            card.name_pt = Some(upgrade.name);
            card.equipment_pt = upgrade.compat_name;
            card.ranks_pt = upgrade.level_stats.into_iter().map(|level| level.stats).collect();
            if let Some(last) = card.ranks_pt.last() {
                card.stats_pt.clone_from(last);
            }
        }
    }
    for faction in ["grineer", "corpus", "infestation", "orokin", "sentient", "stalker",
        "narmer", "themurmur", "techrot", "scaldra", "anarchs", "unaffiliated"] {
        enemies(&mut data, &fs::read_to_string(inputs.join(format!("enemy-{faction}.lua")))?);
    }
    let regions = read::<Regions>(inputs.join("regions-pt.json"))?.regions;
    missions(&mut data, &fs::read_to_string(inputs.join("missions.lua"))?, &regions);
    let profile: profile_data::ProfileData = serde_json::from_reader(flate2::read::GzDecoder::new(fs::File::open(profile)?))?;
    println!("{} nós vindos só das tabelas de drops", drop_nodes(&mut data, &profile));
    // Optional: clean art from the Public Export, with the Wiki cards and textures downloaded
    // into `wiki-cards/` and `export-art/` (see README).
    let manifest = inputs.join("ExportManifest.json");
    if manifest.is_file() {
        let mut fits = String::from("file,mismatch\n");
        let (linked, placed) = clean_art(&mut data, &read(manifest)?, &inputs.join("wiki-cards"), &inputs.join("export-art"), &mut fits);
        println!("{linked} mods com arte limpa no Public Export, {placed} encaixados na carta da Wiki");
        fs::write(inputs.join("art-fits.csv"), fits)?;
    }
    let images = data.mods.values().filter(|card| card.art.is_some()).count();
    println!("{} cartas com imagem, {} inimigos, {} nós", images, data.enemies.len(), data.missions.len());
    serde_json::to_writer(fs::File::create(output)?, &data)?;
    Ok(())
}
