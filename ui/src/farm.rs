//! Farm routes: where every item comes from (the live drop tables of drops.warframestat.us),
//! what is active in the game now (official world state) and the expected time of each
//! route (models in `routes.rs`, study in ROTAS.md).

use crate::routes;
use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const DROPS: &str = "https://drops.warframestat.us/data/all.json";
const INFO: &str = "https://drops.warframestat.us/data/info.json";
const WORLD: &str = "https://api.warframe.com/cdn/worldState.php";
const AGENT: &str = "LinuxFrame/0.1 (desktop inventory)";
/// The drop tables change with game updates: check their version once a day.
const TABLES_FRESH: Duration = Duration::from_secs(24 * 3600);
/// Fissures last about an hour and rotate: refresh the world state every minute.
const WORLD_EVERY: Duration = Duration::from_secs(60);

pub const TIERS: [&str; 6] = ["Lith", "Meso", "Neo", "Axi", "Requiem", "Omnia"];
pub const REFINEMENTS: [&str; 4] = ["Intact", "Exceptional", "Flawless", "Radiant"];

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Mission { planet: String, node: String, mode: String, rotation: Option<char> },
    /// "Axi A21": opened in a Void Fissure of its tier.
    Relic { name: String },
    Enemy { name: String },
    Bounty { name: String, stage: String, rotation: Option<char> },
    /// Arbitrations, Sorties, Derelict keys and other rotating activities.
    Activity { name: String, rotation: Option<char> },
    Syndicate { name: String, standing: u64 },
}

/// One way to get an item: `amount` units with `chance` (0–1) per reward, kill or relic.
#[derive(Clone, Debug)]
pub struct Source {
    pub kind: Kind,
    pub chance: f64,
    pub amount: u64,
}

#[derive(Default)]
pub struct Tables {
    sources: HashMap<String, Vec<Source>>,
    /// Relic ("Axi A21") → its cards: (item key, chance 0–1 per refinement).
    relics: HashMap<String, Vec<(String, [f64; 4])>>,
    /// "Planet/Node" → every reward there: (rotation, item name, chance), for "drops here too".
    missions: HashMap<String, Vec<(Option<char>, String, f64)>>,
}

/// Lowercase name without the quantity prefix ("300X Plastids", "3X 1,500 Credits Cache"),
/// and that quantity.
pub fn normalize(name: &str) -> (String, u64) {
    let mut rest = name.trim().to_lowercase().replace('’', "'");
    let mut amount = 1_u64;
    loop {
        let digits = rest.find(|ch: char| !(ch.is_ascii_digit() || ch == ',')).unwrap_or(rest.len());
        let tail = &rest[digits..];
        let skip = if tail.starts_with("x ") { 2 } else if tail.starts_with(' ') { 1 } else { 0 };
        let number: String = rest[..digits].chars().filter(char::is_ascii_digit).collect();
        match number.parse::<u64>() {
            Ok(value) if skip > 0 && rest[..digits].starts_with(|ch: char| ch.is_ascii_digit()) => {
                amount = amount.saturating_mul(value);
                rest = rest[digits + skip..].trim_start().to_owned();
            }
            _ => return (rest, amount),
        }
    }
}

fn letter(text: &str) -> Option<char> {
    text.chars().next().filter(char::is_ascii_uppercase)
}

fn percent(value: &Value) -> f64 {
    value.as_f64().or_else(|| value.as_str()?.parse().ok()).unwrap_or(0.) / 100.
}

impl Tables {
    pub fn parse(all: &Value, version: String) -> Self {
        let _ = version;
        let mut tables = Self::default();
        let mut add = |name: &str, kind: Kind, chance: f64| {
            let (key, amount) = normalize(name);
            if !key.is_empty() && chance > 0. {
                tables.sources.entry(key).or_default().push(Source { kind, chance, amount });
            }
        };
        // Rewards given either as a list or by rotation letter.
        fn each<'a>(rewards: &'a Value, mut visit: impl FnMut(Option<char>, &'a Value)) {
            if let Some(rotations) = rewards.as_object() {
                for (rotation, list) in rotations {
                    for reward in list.as_array().into_iter().flatten() {
                        visit(letter(rotation), reward);
                    }
                }
            } else {
                for reward in rewards.as_array().into_iter().flatten() {
                    visit(reward["rotation"].as_str().and_then(letter), reward);
                }
            }
        }
        for (planet, nodes) in all["missionRewards"].as_object().into_iter().flatten() {
            for (node, mission) in nodes.as_object().into_iter().flatten() {
                let mode = mission["gameMode"].as_str().unwrap_or("").to_owned();
                let here = tables.missions.entry(format!("{planet}/{node}")).or_default();
                each(&mission["rewards"], |rotation, reward| here.push((rotation, reward["itemName"].as_str().unwrap_or("").to_owned(), percent(&reward["chance"]))));
                each(&mission["rewards"], |rotation, reward| add(reward["itemName"].as_str().unwrap_or(""),
                    Kind::Mission { planet: planet.clone(), node: node.clone(), mode: mode.clone(), rotation }, percent(&reward["chance"])));
            }
        }
        for relic in all["relics"].as_array().into_iter().flatten() {
            let name = format!("{} {}", relic["tier"].as_str().unwrap_or(""), relic["relicName"].as_str().unwrap_or(""));
            let Some(state) = REFINEMENTS.iter().position(|state| relic["state"] == *state) else { continue };
            for reward in relic["rewards"].as_array().into_iter().flatten() {
                let item = reward["itemName"].as_str().unwrap_or("");
                let chance = percent(&reward["chance"]);
                if state == 0 {
                    add(item, Kind::Relic { name: name.clone() }, chance);
                }
                let (key, _) = normalize(item);
                let cards = tables.relics.entry(name.clone()).or_default();
                match cards.iter_mut().find(|(card, _)| *card == key) {
                    Some((_, chances)) => chances[state] = chance,
                    None => {
                        let mut chances = [0.; 4];
                        chances[state] = chance;
                        cards.push((key, chances));
                    }
                }
            }
        }
        let mut add = |name: &str, kind: Kind, chance: f64| {
            let (key, amount) = normalize(name);
            if !key.is_empty() && chance > 0. {
                tables.sources.entry(key).or_default().push(Source { kind, chance, amount });
            }
        };
        for activity in all["transientRewards"].as_array().into_iter().flatten() {
            let name = activity["objectiveName"].as_str().unwrap_or("").to_owned();
            each(&activity["rewards"], |rotation, reward| add(reward["itemName"].as_str().unwrap_or(""),
                Kind::Activity { name: name.clone(), rotation }, percent(&reward["chance"])));
        }
        for key in all["keyRewards"].as_array().into_iter().flatten() {
            let name = key["keyName"].as_str().unwrap_or("").to_owned();
            each(&key["rewards"], |rotation, reward| add(reward["itemName"].as_str().unwrap_or(""),
                Kind::Activity { name: name.clone(), rotation }, percent(&reward["chance"])));
        }
        for reward in all["sortieRewards"].as_array().into_iter().flatten() {
            add(reward["itemName"].as_str().unwrap_or(""), Kind::Activity { name: "Sortie".into(), rotation: None }, percent(&reward["chance"]));
        }
        for table in ["cetusBountyRewards", "solarisBountyRewards", "deimosRewards", "zarimanRewards", "entratiLabRewards", "hexRewards"] {
            for bounty in all[table].as_array().into_iter().flatten() {
                let name = bounty["bountyLevel"].as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
                each(&bounty["rewards"], |rotation, reward| add(reward["itemName"].as_str().unwrap_or(""), Kind::Bounty {
                    name: name.clone(), stage: reward["stage"].as_str().unwrap_or("").to_owned(), rotation,
                }, percent(&reward["chance"])));
            }
        }
        for location in all["modLocations"].as_array().into_iter().flatten() {
            let item = location["modName"].as_str().unwrap_or("");
            for enemy in location["enemies"].as_array().into_iter().flatten() {
                add(item, Kind::Enemy { name: enemy["enemyName"].as_str().unwrap_or("").to_owned() },
                    percent(&enemy["enemyModDropChance"]) * percent(&enemy["chance"]));
            }
        }
        for location in all["blueprintLocations"].as_array().into_iter().flatten() {
            let item = location["itemName"].as_str().or_else(|| location["blueprintName"].as_str()).unwrap_or("");
            for enemy in location["enemies"].as_array().into_iter().flatten() {
                let base = if enemy["enemyItemDropChance"].is_null() { &enemy["enemyBlueprintDropChance"] } else { &enemy["enemyItemDropChance"] };
                add(item, Kind::Enemy { name: enemy["enemyName"].as_str().unwrap_or("").to_owned() }, percent(base) * percent(&enemy["chance"]));
            }
        }
        for table in ["resourceByAvatar", "sigilByAvatar", "additionalItemByAvatar"] {
            for source in all[table].as_array().into_iter().flatten() {
                let name = source["source"].as_str().unwrap_or("").to_owned();
                for item in source["items"].as_array().into_iter().flatten() {
                    add(item["item"].as_str().unwrap_or(""), Kind::Enemy { name: name.clone() }, percent(&item["chance"]));
                }
            }
        }
        for (syndicate, offers) in all["syndicates"].as_object().into_iter().flatten() {
            for offer in offers.as_array().into_iter().flatten() {
                add(offer["item"].as_str().unwrap_or(""), Kind::Syndicate {
                    name: syndicate.clone(), standing: offer["standing"].as_u64().unwrap_or(0),
                }, percent(&offer["chance"]));
            }
        }
        tables
    }

    /// Every source of an item, by any of its names.
    pub fn sources(&self, names: &[String]) -> Vec<&Source> {
        let mut seen = std::collections::HashSet::new();
        names.iter().filter(|name| seen.insert(normalize(name).0))
            .flat_map(|name| self.sources.get(&normalize(name).0).into_iter().flatten()).collect()
    }

    pub fn has(&self, name: &str) -> bool {
        self.sources.contains_key(&normalize(name).0)
    }

    /// Chance (0–1) of `item` in relic `name` at each refinement.
    pub fn relic_chances(&self, name: &str, item: &str) -> [f64; 4] {
        let key = normalize(item).0;
        self.relics.get(name).and_then(|cards| cards.iter().find(|(card, _)| *card == key)).map_or([0.; 4], |(_, chances)| *chances)
    }

    /// Fastest expected minutes to get one relic from missions; `None` when vaulted.
    pub fn relic_minutes(&self, name: &str) -> Option<f64> {
        self.relic_place(name).map(|(minutes, _)| minutes)
    }

    /// Best mission for a relic: expected minutes per relic and the source.
    pub fn relic_place(&self, name: &str) -> Option<(f64, &Source)> {
        self.sources.get(&normalize(&format!("{name} Relic")).0)?.iter().filter_map(|source| match &source.kind {
            Kind::Mission { mode, rotation, .. } => Some((1. / routes::mission_rate(mode, *rotation, source.chance, source.amount as f64)?, source)),
            _ => None,
        }).min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Every source of a relic (missions, bounties, activities); empty when vaulted.
    pub fn relic_sources(&self, name: &str) -> &[Source] {
        self.sources.get(&normalize(&format!("{name} Relic")).0).map_or(&[], Vec::as_slice)
    }

    /// Every relic and its cards.
    pub fn relics(&self) -> impl Iterator<Item = (&String, &Vec<(String, [f64; 4])>)> {
        self.relics.iter()
    }

    /// Every item key and its sources.
    pub fn items(&self) -> impl Iterator<Item = (&String, &Vec<Source>)> {
        self.sources.iter()
    }

    /// Everything a mission node gives: (rotation, item name, chance 0–1).
    pub fn mission_rewards(&self, planet: &str, node: &str) -> &[(Option<char>, String, f64)] {
        self.missions.get(&format!("{planet}/{node}")).map_or(&[], Vec::as_slice)
    }
}

pub struct Fissure {
    pub node: String,
    pub tier: usize,
    pub hard: bool,
    pub mission: String,
    pub expiry: i64,
}

#[derive(Default)]
pub struct World {
    pub time: i64,
    pub fissures: Vec<Fissure>,
    /// Baro Ki'Teer: (arrival, departure).
    pub baro: Option<(i64, i64)>,
    pub nightwave: Option<Nightwave>,
}

/// The running Nightwave season: its syndicate tag, end, and the challenges up now.
#[derive(Default)]
pub struct Nightwave {
    pub tag: String,
    pub expiry: i64,
    pub challenges: Vec<Challenge>,
}

pub struct Challenge {
    /// Matches the ids in the account's challenge history.
    pub id: String,
    /// Last path segment in lowercase ("seasondailybulletjump"), the key of nightwave.json.
    pub key: String,
    /// Standing it gives: 1000 daily, 4500 weekly, 7000 elite.
    pub standing: i64,
    pub expiry: i64,
}

fn date(value: &Value) -> i64 {
    value["$date"]["$numberLong"].as_str().and_then(|ms| ms.parse::<i64>().ok()).unwrap_or(0) / 1000
}

impl World {
    pub fn parse(state: &Value) -> Self {
        let tier = |modifier: &Value| modifier.as_str()?.strip_prefix("VoidT")?.parse::<usize>().ok()?.checked_sub(1);
        let mut fissures: Vec<Fissure> = state["ActiveMissions"].as_array().into_iter().flatten().filter_map(|mission| Some(Fissure {
            node: mission["Node"].as_str()?.to_owned(), tier: tier(&mission["Modifier"])?, hard: mission["Hard"].as_bool() == Some(true),
            mission: mission["MissionType"].as_str().unwrap_or("").to_owned(), expiry: date(&mission["Expiry"]),
        })).collect();
        fissures.extend(state["VoidStorms"].as_array().into_iter().flatten().filter_map(|storm| Some(Fissure {
            node: storm["Node"].as_str()?.to_owned(), tier: tier(&storm["ActiveMissionTier"])?, hard: false,
            mission: "MT_RAILJACK".into(), expiry: date(&storm["Expiry"]),
        })));
        let baro = state["VoidTraders"].get(0).map(|trader| (date(&trader["Activation"]), date(&trader["Expiry"])));
        let season = &state["SeasonInfo"];
        let nightwave = season["AffiliationTag"].as_str().map(|tag| Nightwave {
            tag: tag.to_owned(),
            expiry: date(&season["Expiry"]),
            challenges: season["ActiveChallenges"].as_array().into_iter().flatten().filter_map(|challenge| {
                let path = challenge["Challenge"].as_str()?;
                Some(Challenge {
                    id: challenge["_id"]["$oid"].as_str()?.to_owned(),
                    key: path.rsplit('/').next()?.to_lowercase(),
                    standing: if challenge["Daily"].as_bool() == Some(true) { 1000 } else if path.contains("/WeeklyHard/") { 7000 } else { 4500 },
                    expiry: date(&challenge["Expiry"]),
                })
            }).collect(),
        });
        Self { time: state["Time"].as_i64().unwrap_or(0), fissures, baro, nightwave }
    }

    /// Active fissures of a relic tier, soonest to expire first.
    pub fn fissures(&self, tier: usize, now: i64) -> Vec<&Fissure> {
        let mut found: Vec<&Fissure> = self.fissures.iter().filter(|fissure| fissure.tier == tier && fissure.expiry > now).collect();
        found.sort_by_key(|fissure| fissure.expiry);
        found
    }
}

/// Fissure mission type in the interface language.
pub fn mission_type(code: &str, pt: bool) -> String {
    let names: [(&str, &str, &str); 17] = [
        ("MT_EXTERMINATION", "Extermínio", "Exterminate"), ("MT_SURVIVAL", "Sobrevivência", "Survival"),
        ("MT_DEFENSE", "Defesa", "Defense"), ("MT_MOBILE_DEFENSE", "Defesa Móvel", "Mobile Defense"),
        ("MT_CAPTURE", "Captura", "Capture"), ("MT_RESCUE", "Resgate", "Rescue"), ("MT_SABOTAGE", "Sabotagem", "Sabotage"),
        ("MT_INTEL", "Espionagem", "Spy"), ("MT_EXCAVATE", "Escavação", "Excavation"), ("MT_TERRITORY", "Interceptação", "Interception"),
        ("MT_HIVE", "Colmeia", "Hive"), ("MT_ASSASSINATION", "Assassinato", "Assassination"), ("MT_ARTIFACT", "Disrupção", "Disruption"),
        ("MT_CORRUPTION", "Inundação do Void", "Void Flood"), ("MT_VOID_CASCADE", "Cascata do Void", "Void Cascade"),
        ("MT_ASSAULT", "Assalto", "Assault"), ("MT_RAILJACK", "Tempestade do Void", "Void Storm"),
    ];
    names.iter().find(|(key, _, _)| *key == code).map_or_else(
        || code.trim_start_matches("MT_").replace('_', " ").to_lowercase(),
        |(_, pt_name, en)| if pt { (*pt_name).to_owned() } else { (*en).to_owned() })
}

/// Node name and planet of a world-state node ("SolNode27").
pub fn node_name(node: &str) -> Option<(&'static str, &'static str)> {
    static NODES: std::sync::OnceLock<HashMap<String, [String; 2]>> = std::sync::OnceLock::new();
    let nodes = NODES.get_or_init(|| serde_json::from_str(include_str!("../assets/nodes.json")).unwrap_or_default());
    nodes.get(node).map(|[name, planet]| (name.as_str(), planet.as_str()))
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64)
}

/// Loads the drop tables (cache first, then the network) and keeps the world state fresh,
/// in background threads.
pub struct Farm {
    pub tables: Arc<Mutex<Option<Arc<Tables>>>>,
    pub world: Arc<Mutex<Option<Arc<World>>>>,
    pub status: Arc<Mutex<String>>,
}

impl Farm {
    pub fn new(ctx: &eframe::egui::Context, cache: PathBuf, online: bool) -> Self {
        let farm = Self { tables: Arc::default(), world: Arc::default(), status: Arc::default() };
        if !online {
            return farm;
        }
        let agent = || -> ureq::Agent {
            ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).user_agent(AGENT).build().into()
        };
        let (tables, status, repaint) = (farm.tables.clone(), farm.status.clone(), ctx.clone());
        let _ = std::thread::Builder::new().name("tabelas-de-drop".into()).spawn(move || {
            let agent = agent();
            loop {
                if let Err(error) = load_tables(&agent, &cache, &tables) {
                    if let Ok(mut status) = status.lock() {
                        crate::diag::event("tabelas-erro", serde_json::json!({ "msg": error }));
                        *status = error;
                    }
                }
                repaint.request_repaint();
                std::thread::sleep(TABLES_FRESH);
            }
        });
        let (world, repaint) = (farm.world.clone(), ctx.clone());
        let _ = std::thread::Builder::new().name("estado-do-mundo".into()).spawn(move || {
            let agent = agent();
            loop {
                if let Ok(state) = agent.get(WORLD).call().and_then(|mut response| response.body_mut().read_json::<Value>()) {
                    if let Ok(mut world) = world.lock() {
                        *world = Some(Arc::new(World::parse(&state)));
                    }
                    repaint.request_repaint();
                }
                std::thread::sleep(WORLD_EVERY);
            }
        });
        farm
    }

    pub fn tables(&self) -> Option<Arc<Tables>> {
        self.tables.lock().ok()?.clone()
    }

    pub fn world(&self) -> Option<Arc<World>> {
        self.world.lock().ok()?.clone()
    }
}

/// The tables saved by the last download, without going online.
pub fn cached(cache: &Path) -> Option<Tables> {
    let all: Value = serde_json::from_slice(&std::fs::read(cache.join("all.json")).ok()?).ok()?;
    Some(Tables::parse(&all, std::fs::read_to_string(cache.join("version")).unwrap_or_default()))
}

/// Uses the cached tables, downloading them again when their published version changed.
fn load_tables(agent: &ureq::Agent, cache: &Path, tables: &Mutex<Option<Arc<Tables>>>) -> Result<(), String> {
    let result = load_tables_once(agent, cache, tables);
    // Parsing the 7 MB JSON leaves tens of MB of freed heap behind; give it back to the system.
    crate::platform::trim_heap();
    result
}

fn load_tables_once(agent: &ureq::Agent, cache: &Path, tables: &Mutex<Option<Arc<Tables>>>) -> Result<(), String> {
    let (data, version) = (cache.join("all.json"), cache.join("version"));
    let cached = std::fs::read_to_string(&version).unwrap_or_default();
    let read = |path: &Path| -> Option<Value> { serde_json::from_slice(&std::fs::read(path).ok()?).ok() };
    let mut have = tables.lock().map(|tables| tables.is_some()).unwrap_or(false);
    if !have {
        if let Some(all) = read(&data) {
            if let Ok(mut tables) = tables.lock() {
                *tables = Some(Arc::new(Tables::parse(&all, cached.clone())));
                have = true;
            }
        }
    }
    let latest = agent.get(INFO).call().and_then(|mut response| response.body_mut().read_json::<Value>())
        .map_err(|error| format!("Tabelas de drop: {error}"))?["hash"].as_str().unwrap_or("").to_owned();
    // The cache counts only when it was read: a truncated file is downloaded again.
    if latest.is_empty() || (latest == cached && have) {
        return Ok(());
    }
    let bytes = agent.get(DROPS).call().and_then(|mut response| response.body_mut().with_config().limit(64 << 20).read_to_vec())
        .map_err(|error| format!("Tabelas de drop: {error}"))?;
    let all: Value = serde_json::from_slice(&bytes).map_err(|error| format!("Tabelas de drop: {error}"))?;
    // Written aside and renamed, so a crash never leaves half a file under the real name.
    let _ = std::fs::create_dir_all(cache);
    let partial = cache.join("all.json.partial");
    if std::fs::write(&partial, &bytes).is_ok() && std::fs::rename(&partial, &data).is_ok() {
        let _ = std::fs::write(&version, &latest);
    }
    if let Ok(mut tables) = tables.lock() {
        *tables = Some(Arc::new(Tables::parse(&all, latest)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantities_are_split_from_names() {
        assert_eq!(normalize("300X Plastids"), ("plastids".into(), 300));
        assert_eq!(normalize("3X 1,500 Credits Cache"), ("credits cache".into(), 4500));
        assert_eq!(normalize("2,000 Credits Cache"), ("credits cache".into(), 2000));
        assert_eq!(normalize("Axi A21 Relic"), ("axi a21 relic".into(), 1));
        assert_eq!(normalize("Mesa Prime Chassis Blueprint"), ("mesa prime chassis blueprint".into(), 1));
    }

    #[test]
    fn indexes_missions_relics_and_enemies() {
        let all = serde_json::json!({
            "missionRewards": {"Europa": {"Cholistan": {"gameMode": "Excavation", "rewards": {
                "C": [{"itemName": "Axi A21 Relic", "chance": 9.68}]}}}},
            "relics": [
                {"tier": "Axi", "relicName": "A21", "state": "Intact", "rewards": [{"itemName": "Alternox Prime Stock", "chance": 2}]},
                {"tier": "Axi", "relicName": "A21", "state": "Radiant", "rewards": [{"itemName": "Alternox Prime Stock", "chance": 10}]}],
            "modLocations": [{"modName": "Vitality", "enemies": [{"enemyName": "Lancer", "enemyModDropChance": 3, "chance": 10}]}],
        });
        let tables = Tables::parse(&all, String::new());
        let part = tables.sources(&["Alternox Prime Stock".into()]);
        assert_eq!(part.len(), 1);
        assert_eq!(part[0].kind, Kind::Relic { name: "Axi A21".into() });
        assert_eq!(tables.relic_chances("Axi A21", "Alternox Prime Stock"), [0.02, 0., 0., 0.1]);
        // Rotation C of Excavation: 9.68% every 4 excavators of 2 minutes.
        assert!((tables.relic_minutes("Axi A21").unwrap() - 8. / 0.0968).abs() < 1e-9);
        let vitality = tables.sources(&["Vitality".into()]);
        assert!((vitality[0].chance - 0.003).abs() < 1e-12);
    }
}
