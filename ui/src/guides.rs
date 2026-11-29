use crate::{guide_sources::{self, Enemy, Mission, Sources}, locale::Language};
use std::sync::OnceLock;

pub fn sources() -> &'static Sources {
    static STORE: OnceLock<Sources> = OnceLock::new();
    STORE.get_or_init(|| serde_json::from_slice(include_bytes!("../assets/guide-sources.json")).unwrap_or_default())
}

pub fn mission_name(mission: &Mission, lang: Language) -> &str {
    lang.text(&mission.name_pt, &mission.name)
}

pub fn entity_name<'a>(name: &'a str, lang: Language) -> &'a str {
    if lang == Language::En {
        return name;
    }
    match name {
        "Mercury" => "Mercúrio",
        "Venus" => "Vênus",
        "Earth" => "Terra",
        "Mars" => "Marte",
        "Jupiter" => "Júpiter",
        "Saturn" => "Saturno",
        "Uranus" => "Urano",
        "Neptune" => "Netuno",
        "Pluto" => "Plutão",
        "Alchemy" => "Alquimia",
        "Assassination" => "Assassinato",
        "Capture" => "Captura",
        "Defense" => "Defesa",
        "Disruption" => "Ruptura",
        "Excavation" => "Escavação",
        "Exterminate" => "Extermínio",
        "Interception" => "Interceptação",
        "Mobile Defense" => "Defesa Móvel",
        "Mirror Defense" => "Defesa Espelhada",
        "Rescue" => "Resgate",
        "Sabotage" => "Sabotagem",
        "Spy" => "Espionagem",
        "Survival" => "Sobrevivência",
        "Sanctum Anatomica" => "Sanctum Anatomica",
        "Albrecht's Laboratories" => "Laboratórios de Albrecht",
        "Rush" => "Corrida",
        "Skirmish" => "Escaramuça",
        "Hijack" => "Sequestro",
        "Assault" => "Ataque",
        "Arena" => "Arena",
        "Caches" => "Depósitos",
        "Defection" => "Deserção",
        "Pursuit" => "Perseguição",
        "Infested Salvage" => "Recuperação Infestada",
        "Void Flood" => "Inundação do Void",
        "Void Cascade" => "Cascata do Void",
        "Void Armageddon" => "Armagedom do Void",
        "Free Roam" => "Mundo aberto",
        "Lua" => "Lua",
        "Void" => "Void",
        "Kuva Fortress" => "Fortaleza Kuva",
        "Earth Proxima" => "Proxima da Terra",
        "Venus Proxima" => "Proxima de Vênus",
        "Saturn Proxima" => "Proxima de Saturno",
        "Neptune Proxima" => "Proxima de Netuno",
        "Pluto Proxima" => "Proxima de Plutão",
        "Uranus Proxima" => "Proxima de Urano",
        "Veil Proxima" => "Proxima do Véu",
        "Sedna" => "Sedna",
        "Grineer Galleon" => "Galeão Grineer",
        "Grineer Asteroid" => "Asteroide Grineer",
        "Grineer Asteroid Fortress" => "Fortaleza Asteroide Grineer",
        "Grineer Settlement" => "Assentamento Grineer",
        "Grineer Forest" => "Floresta Grineer",
        "Grineer Shipyard" => "Estaleiro Grineer",
        "Grineer Sealab" => "Laboratório Submarino Grineer",
        "Grineer Ocean" => "Oceano Grineer",
        "Corpus Ship" => "Nave Corpus",
        "Corpus Outpost" => "Posto Avançado Corpus",
        "Corpus Ice Planet" => "Planeta Gelado Corpus",
        "Corpus Gas City" => "Cidade de Gás Corpus",
        "Corpus Railjack" => "Railjack Corpus",
        "Orokin Tower" => "Torre Orokin",
        "Orokin Derelict" => "Derelito Orokin",
        "Orokin Moon" => "Lua Orokin",
        "Infested Ship" => "Nave Infestada",
        "Infested Corpus Ship" => "Nave Corpus Infestada",
        "Kuva Fortress Tileset" => "Fortaleza Kuva",
        "Plains of Eidolon" => "Planícies de Eidolon",
        "Orb Vallis" => "Vales Orb",
        "Cambion Drift" => "Deriva Cambion",
        "Cetus Bounties" => "Missões de recompensa de Cetus",
        "Fortuna Bounties" => "Missões de recompensa de Fortuna",
        "Necralisk Bounties" => "Missões de recompensa do Necralisk",
        _ => name,
    }
}

pub fn named_mission(location: &str) -> Option<(&Mission, &str)> {
    let (planet, detail) = location.split_once('/')?;
    let end = detail.find(['(', ',']).unwrap_or(detail.len());
    let name = detail[..end].trim();
    let mission = sources().missions.get(&guide_sources::key(name))?;
    if planet.eq_ignore_ascii_case(&mission.planet) {
        Some((mission, detail[end..].trim_start()))
    } else {
        None
    }
}

/// How the missions suggested for an enemy were chosen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Basis {
    /// The Wiki lists these missions for the enemy.
    Listed,
    /// Same planet and tileset as the enemy.
    Tileset,
    /// The Wiki has no place for the enemy: missions against its faction.
    Faction,
}

/// Faction name used by the mission index for an enemy faction.
fn mission_faction(faction: &str) -> Option<&'static str> {
    Some(match faction {
        "Grineer" | "Kuva Grineer" => "Grineer",
        "Corpus" | "Corpus Amalgam" => "Corpus",
        "Infested" | "Infested Deimos" => "Infested",
        "Orokin" => "Corrupted",
        "The Murmur" => "The Murmur",
        "Scaldra" => "Scaldra",
        "Techrot" => "Techrot",
        "Anarchs" => "Anarchs",
        _ => return None,
    })
}

const FARM_MODES: [&str; 11] = ["Survival", "Defense", "Exterminate", "Interception", "Mobile Defense",
    "Excavation", "Disruption", "Capture", "Sabotage", "Spy", "Rescue"];

pub fn missions_for<'a>(data: &'a Sources, enemy: &Enemy) -> (Basis, Vec<&'a Mission>) {
    if enemy.planets.is_empty() && enemy.tiles.is_empty() && enemy.missions.is_empty() {
        let Some(faction) = mission_faction(&enemy.faction) else { return (Basis::Faction, Vec::new()) };
        let mut matches: Vec<_> = data.missions.values().filter(|mission| {
            !mission.hidden && mission.faction == faction && !mission.planet.contains("Proxima")
                && FARM_MODES.contains(&mission.mode.as_str())
        }).collect();
        matches.sort_by_key(|mission| (FARM_MODES.iter().position(|mode| *mode == mission.mode), mission.name.as_str()));
        return (Basis::Faction, matches);
    }
    let mut matches: Vec<_> = data.missions.values().filter(|mission| {
        if enemy.missions.iter().any(|name| name.eq_ignore_ascii_case(&mission.name)) {
            return enemy.planets.is_empty() || enemy.planets.contains(&mission.planet);
        }
        if mission.hidden || enemy.tiles.is_empty() || enemy.planets.is_empty()
            || !enemy.tiles.contains(&mission.tile) || !enemy.planets.contains(&mission.planet) {
            return false;
        }
        if !enemy.missions.is_empty() {
            return enemy.missions.contains(&mission.mode);
        }
        !enemy.faction.is_empty() && mission.faction == enemy.faction
            && !matches!(mission.mode.as_str(), "Hub" | "Assassination" | "Junction" | "Free Roam")
    }).collect();
    matches.sort_by_key(|mission| (mission.mode != "Survival", mission.name.as_str()));
    let basis = if !enemy.missions.is_empty() && !matches.is_empty() { Basis::Listed } else { Basis::Tileset };
    (basis, matches)
}

pub fn faction_name(faction: &str, lang: Language) -> &str {
    if lang == Language::En {
        return faction;
    }
    match faction {
        "Infested" | "Infested Deimos" => "Infestados",
        "Corrupted" | "Orokin" => "Corrompidos",
        "Corpus Amalgam" => "Amálgama Corpus",
        "Kuva Grineer" => "Grineer Kuva",
        "The Murmur" => "O Murmúrio",
        "Anarchs" => "Anarquistas",
        "Neutral" => "Neutro",
        _ => faction,
    }
}

/// A drop location written as `Planet/Node (Mode), Rotation X`.
pub struct Place<'a> {
    pub planet: &'a str,
    pub node: &'a str,
    pub detail: Option<&'a str>,
    pub rotation: Option<&'a str>,
}

pub fn place(location: &str) -> Option<Place<'_>> {
    let (rest, rotation) = match location.rsplit_once(", Rotation ") {
        Some((rest, rotation)) => (rest, Some(rotation)),
        None => (location, None),
    };
    let (planet, detail) = rest.split_once('/')?;
    if planet.is_empty() || planet.contains(',') || planet.len() > 24 {
        return None;
    }
    let (node, mode) = match detail.split_once(" (") {
        Some((node, mode)) => (node, mode.strip_suffix(')')),
        None => (detail, None),
    };
    Some(Place { planet, node: node.trim(), detail: mode, rotation })
}

const SYNDICATES: [&str; 22] = ["Steel Meridian", "Arbiters of Hexis", "Red Veil", "Cephalon Suda",
    "New Loka", "The Perrin Sequence", "Ostron", "The Quills", "Solaris United", "Vox Solaris",
    "Entrati", "Necraloid", "The Holdfasts", "Cavia", "Kahl's Garrison", "Conclave", "Nightwave",
    "Cephalon Simaris", "Ventkids", "The Hex", "Operational Supply", "Loid"];

/// Translates the English wording of drop-table locations that have no index entry.
pub fn location_text(text: &str, lang: Language) -> String {
    if lang == Language::En {
        return text.to_owned();
    }
    if let Some((name, rest)) = text.split_once(" Relic") {
        let refinement = match rest.trim() {
            "(Exceptional)" => " (Excepcional)",
            "(Flawless)" => " (Impecável)",
            "(Radiant)" => " (Radiante)",
            _ => "",
        };
        return format!("Relíquia {name}{refinement}");
    }
    if let Some((group, rank)) = text.split_once(", ").filter(|(group, _)| !group.contains('/')) {
        if SYNDICATES.iter().any(|name| group.starts_with(name)) {
            return format!("Sindicato {group} · posto {rank}");
        }
    }
    let mut out = text.to_owned();
    if let (Some(start), Some(end)) = (out.find("(Level "), out.find(" Bounty)")) {
        if start < end {
            // "(Level 90 - 95 Zariman Bounty)" → "(missão de recompensa Zariman, nível 90 - 95)"
            let inner = &out[start + 7..end];
            let split = inner.char_indices().filter(|(_, ch)| ch.is_ascii_digit()).last().map_or(0, |(at, _)| at + 1);
            let (levels, source) = inner.split_at(split);
            let replacement = format!("(missão de recompensa {}, nível {})", source.trim(), levels.trim());
            out.replace_range(start..end + 8, &replacement);
        }
    }
    if let Some(name) = out.strip_suffix(" Crewship").map(str::to_owned)
        .or_else(|| out.split_once(" Crewship (").map(|(name, rest)| format!("{name} ({rest}"))) {
        out = format!("Nave tripulada {name}");
    }
    for (english, portuguese) in [
        ("Endless: Tier", "Circuito: nível"), ("(Hard)", "(Difícil)"), ("Rotation ", "Rotação "),
        ("(Caches)", "(Depósitos)"), ("(Skirmish)", "(Escaramuça)"), ("(Steel Path)", "(Caminho de Aço)"),
        ("(Level ", "(Nível "), ("Gold Rewards", "recompensas de ouro"), ("Complete The New War", "concluir A Nova Guerra"),
        ("Temporal Archimedea", "Arquimedeia Temporal"), ("Deep Archimedea", "Arquimedeia Profunda"),
    ] {
        out = out.replace(english, portuguese);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile_data::item_key;

    #[test]
    fn isotope_art_and_culverin_locations_are_indexed() {
        let data = sources();
        let isotope = &data.mods[&item_key("/Lotus/Upgrades/Mods/Pistol/DualStat/RadiationFireratePistolMod")];
        assert_eq!(isotope.art.as_deref(), Some("AcceleratedIsotopeMod.png"));
        assert!(isotope.stats_pt.iter().any(|text| text.contains("Cadência de Tiro")));
        let (basis, places) = missions_for(data, &data.enemies["elementa culverin"]);
        assert_eq!(basis, Basis::Listed);
        assert_eq!(places.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Cambire"]);
        let (basis, places) = missions_for(data, &data.enemies["rogue culverin"]);
        assert_eq!(basis, Basis::Tileset);
        assert_eq!(places.first().map(|m| m.name.as_str()), Some("Persto"));
        // No place on the Wiki: fall back to the enemy's faction, survival first.
        let (basis, places) = missions_for(data, &data.enemies["terra anti moa"]);
        assert_eq!(basis, Basis::Faction);
        assert!(places.iter().all(|m| m.faction == "Corpus"));
        assert_eq!(places[0].mode, "Survival");
    }

    #[test]
    fn unindexed_locations_are_read_and_translated() {
        let arcadia = place("Mars/Arcadia (Survival), Rotation B").unwrap();
        assert_eq!((arcadia.planet, arcadia.node, arcadia.detail, arcadia.rotation), ("Mars", "Arcadia", Some("Survival"), Some("B")));
        assert!(place("Steel Meridian, General").is_none());
        // Nodes named only by the drop tables are indexed too.
        let (hapke, _) = named_mission("Ceres/Hapke (Spy), Rotation B").unwrap();
        assert_eq!((hapke.planet_pt.as_str(), hapke.mode.as_str()), ("Ceres", "Spy"));
        let pt = |text| location_text(text, Language::Pt);
        assert_eq!(pt("Axi A12 Relic (Radiant)"), "Relíquia Axi A12 (Radiante)");
        assert_eq!(pt("Steel Meridian, General"), "Sindicato Steel Meridian · posto General");
        assert_eq!(pt("Zariman Ten Zero (Level  90 - 95 Zariman Bounty), Rotation C"),
            "Zariman Ten Zero (missão de recompensa Zariman, nível 90 - 95), Rotação C");
        assert_eq!(pt("Exo Gokstad Crewship (Level 51 - 100)"), "Nave tripulada Exo Gokstad (Nível 51 - 100)");
        assert_eq!(pt("Duviri/Endless: Tier 1 (Hard)"), "Duviri/Circuito: nível 1 (Difícil)");
    }
}
