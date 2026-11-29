//! Study of the farm routes on real data: what the drop tables and the world state allow us
//! to compute, and worked examples that check the formulas of `src/routes.rs`.
//!
//! cargo run --release --example route_study -- <all.json> <worldState.json> <regions-pt.json> \
//!     <prices.sqlite> [part name]
#[path = "../src/routes.rs"]
#[allow(dead_code)]
mod routes;
#[path = "../src/profile_data.rs"]
#[allow(dead_code)]
mod profile_data;

use serde_json::Value;
use std::{collections::{BTreeMap, HashMap, HashSet}, env, error::Error, fs, io::Read};

use routes::{ENDLESS, MINUTES, OVERHEAD};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [drops, world, regions, prices, ..] = args.as_slice() else {
        return Err("uso: route_study <all.json> <worldState.json> <regions-pt.json> <prices.sqlite> [peça]".into());
    };
    let part = args.get(4).map_or("Akstiletto Prime Barrel", String::as_str);
    let drops: Value = serde_json::from_slice(&fs::read(drops)?)?;
    let world: Value = serde_json::from_slice(&fs::read(world)?)?;
    let regions: Value = serde_json::from_slice(&fs::read(regions)?)?;

    // 1. Coverage of the drop tables.
    let missions = drops["missionRewards"].as_object().ok_or("missionRewards")?;
    let mut modes: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    // Where each reward comes from: (planet/node, mode, rotation, chance 0–1).
    let mut sources: HashMap<String, Vec<(String, String, char, f64)>> = HashMap::new();
    for (planet, nodes) in missions {
        for (node, mission) in nodes.as_object().into_iter().flatten() {
            let mode = mission["gameMode"].as_str().unwrap_or("").to_owned();
            let rewards = &mission["rewards"];
            let entry = modes.entry(mode.clone()).or_default();
            entry.0 += 1;
            let mut add = |rotation: char, list: &Value| {
                for reward in list.as_array().into_iter().flatten() {
                    let name = reward["itemName"].as_str().unwrap_or("").to_owned();
                    let chance = reward["chance"].as_f64().unwrap_or(0.) / 100.;
                    sources.entry(name).or_default().push((format!("{planet}/{node}"), mode.clone(), rotation, chance));
                }
            };
            if let Some(rotations) = rewards.as_object() {
                entry.1 += 1;
                for (letter, list) in rotations {
                    add(letter.chars().next().unwrap_or('A'), list);
                }
            } else {
                add('-', rewards);
            }
        }
    }
    println!("== Cobertura das tabelas de drop ==");
    println!("{} nós; {} com rotações A/B/C", modes.values().map(|m| m.0).sum::<usize>(), modes.values().map(|m| m.1).sum::<usize>());
    let relics = drops["relics"].as_array().ok_or("relics")?;
    let names: HashSet<String> = relics.iter().filter_map(|relic| Some(format!("{} {} Relic",
        relic["tier"].as_str()?, relic["relicName"].as_str()?))).collect();
    let farmable: HashSet<&String> = names.iter().filter(|name| sources.contains_key(*name)).collect();
    println!("{} relíquias nas tabelas; {} caem em missões hoje; {} no cofre ou só em outras fontes",
        names.len(), farmable.len(), names.len() - farmable.len());

    // 2. What changes with time: the world state now.
    println!("\n== Estado do mundo agora ==");
    let node_names: HashMap<&str, (&str, &str)> = regions["ExportRegions"].as_array().into_iter().flatten()
        .filter_map(|region| Some((region["uniqueName"].as_str()?, (region["name"].as_str()?, region["systemName"].as_str()?)))).collect();
    let now = world["Time"].as_i64().unwrap_or(0);
    let tiers = [("VoidT1", "Lith"), ("VoidT2", "Meso"), ("VoidT3", "Neo"), ("VoidT4", "Axi"), ("VoidT5", "Requiem"), ("VoidT6", "Omnia")];
    let fissures = world["ActiveMissions"].as_array().map_or(0, Vec::len);
    println!("{fissures} fissuras ativas (trocam ao expirar, em até ~1 h):");
    for mission in world["ActiveMissions"].as_array().into_iter().flatten().take(8) {
        let node = mission["Node"].as_str().unwrap_or("");
        let (name, system) = node_names.get(node).copied().unwrap_or((node, "?"));
        let tier = tiers.iter().find(|(key, _)| Some(*key) == mission["Modifier"].as_str()).map_or("?", |(_, tier)| tier);
        let expiry = mission["Expiry"]["$date"]["$numberLong"].as_str().and_then(|ms| ms.parse::<i64>().ok()).unwrap_or(0) / 1000;
        println!("  {tier:8} {:16} {name} ({system}){} · expira em {} min", mission["MissionType"].as_str().unwrap_or(""),
            if mission["Hard"].as_bool() == Some(true) { " · Caminho de Aço" } else { "" }, (expiry - now).max(0) / 60);
    }
    if let Some(trader) = world["VoidTraders"].get(0) {
        let arrives = trader["Activation"]["$date"]["$numberLong"].as_str().and_then(|ms| ms.parse::<i64>().ok()).unwrap_or(0) / 1000;
        println!("Baro Ki'Teer: chega em {:.1} dias", (arrives - now) as f64 / 86_400.);
    }
    println!("Tempestades do Void: {}; Invasões: {}; Alertas: {}", world["VoidStorms"].as_array().map_or(0, Vec::len),
        world["Invasions"].as_array().map_or(0, Vec::len), world["Alerts"].as_array().map_or(0, Vec::len));

    // 3. Getting one part: which relics, how many, where.
    println!("\n== Exemplo: obter {part} ==");
    for relic in relics.iter().filter(|relic| relic["state"] == "Intact") {
        let Some(card) = relic["rewards"].as_array().into_iter().flatten().find(|reward| reward["itemName"] == part) else { continue };
        let name = format!("{} {} Relic", relic["tier"].as_str().unwrap_or(""), relic["relicName"].as_str().unwrap_or(""));
        let chance_for = |state: &str| relics.iter().find(|other| other["tier"] == relic["tier"] && other["relicName"] == relic["relicName"] && other["state"] == state)
            .and_then(|other| other["rewards"].as_array()?.iter().find(|reward| reward["itemName"] == part)?["chance"].as_f64())
            .unwrap_or(0.) / 100.;
        let (intact, radiant) = (chance_for("Intact"), chance_for("Radiant"));
        let team = routes::at_least_one(radiant, 4);
        println!("{name} ({}{}):", card["rarity"].as_str().unwrap_or(""), if farmable.contains(&name) { "" } else { ", no cofre" });
        println!("  intacta sozinho {:.1}% → {} relíquias p/ 90%", intact * 100., routes::tries_for(intact, 0.9).map_or("—".into(), |n| n.to_string()));
        println!("  radiante sozinho {:.1}% → {} relíquias ({} traços cada)", radiant * 100.,
            routes::tries_for(radiant, 0.9).map_or("—".into(), |n| n.to_string()), routes::REFINE_COST[3]);
        println!("  radiante em 4 (radshare) {:.1}% → {} rodadas p/ 90%", team * 100., routes::tries_for(team, 0.9).map_or("—".into(), |n| n.to_string()));
        // Where the relic drops, fastest expected minutes per relic first.
        let mut places: Vec<(f64, String)> = sources.get(&name).into_iter().flatten().filter_map(|(node, mode, rotation, chance)| {
            let minutes = MINUTES.iter().find(|(name, _)| name == mode)?.1;
            let endless = ENDLESS.contains(&mode.as_str());
            // Endless: rewards per cycle of 4 (A, A, B, C) at `minutes` each. Single: one reward per run.
            let per_minute = if endless {
                let hits = (0..4).filter(|reward| routes::rotation(*reward) == *rotation).count() as f64;
                chance * hits / (4. * minutes)
            } else {
                chance / (minutes + OVERHEAD)
            };
            Some((1. / per_minute, format!("{node} ({mode}, rotação {rotation}, {:.2}%)", chance * 100.)))
        }).collect();
        places.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (minutes, place) in places.iter().take(3) {
            println!("  · {place}: ~{minutes:.0} min por relíquia");
        }
    }

    // 4. Platinum per relic: map reward names to Warframe.market prices.
    println!("\n== Exemplo: platina esperada por relíquia (preços em cache) ==");
    let mut data = Vec::new();
    flate2::read::GzDecoder::new(fs::File::open("assets/profile.json.gz")?).read_to_end(&mut data)?;
    let profile: profile_data::ProfileData = serde_json::from_slice(&data)?;
    let slugs: HashMap<String, String> = profile.market.values().flatten()
        .filter_map(|listing| Some((listing.english_name.clone().unwrap_or_else(|| listing.name.clone()).to_lowercase(), listing.slug.clone()))).collect();
    let db = rusqlite::Connection::open_with_flags(prices, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let price: HashMap<String, f64> = db.prepare("SELECT slug, sell FROM prices WHERE sell IS NOT NULL")?
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?)))?.collect::<Result<_, _>>()?;
    let mut mapped = (0, 0, 0);
    let mut ranked = Vec::new();
    for relic in relics.iter().filter(|relic| relic["state"] == "Intact" || relic["state"] == "Radiant") {
        let name = format!("{} {} Relic", relic["tier"].as_str().unwrap_or(""), relic["relicName"].as_str().unwrap_or(""));
        if !farmable.contains(&name) {
            continue;
        }
        let mut table = Vec::new();
        let mut complete = true;
        for reward in relic["rewards"].as_array().into_iter().flatten() {
            let item = reward["itemName"].as_str().unwrap_or("").to_lowercase();
            mapped.0 += 1;
            let slug = slugs.get(&item).or_else(|| slugs.get(item.trim_end_matches(" blueprint")));
            mapped.1 += usize::from(slug.is_some());
            let value = slug.and_then(|slug| price.get(slug)).copied();
            mapped.2 += usize::from(value.is_some());
            // Forma (and other untradeable rewards) is worth nothing on the market.
            complete &= value.is_some() || item.contains("forma");
            table.push((value.unwrap_or(0.), reward["chance"].as_f64().unwrap_or(0.) / 100.));
        }
        if complete {
            let state = relic["state"].as_str().unwrap_or("");
            ranked.push((routes::expected_best(&[&table]), routes::expected_best(&[&table[..]; 4]), format!("{name} {state}")));
        }
    }
    println!("{} cartas; {} com slug do mercado; {} com preço em cache", mapped.0, mapped.1, mapped.2);
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (solo, team, name) in ranked.iter().take(6) {
        println!("  {name}: {solo:.1} p sozinho · {team:.1} p em 4 escolhendo a melhor carta");
    }
    if ranked.is_empty() {
        println!("  (sem relíquias com todas as cartas cotadas ainda: o cache de preços está enchendo)");
    }
    Ok(())
}
