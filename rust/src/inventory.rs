use crate::{invalid, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

const REQUIRED: &str = "Created FusionPoints LastInventorySync LongGuns MiscItems Missions PlayerLevel
    PremiumCredits PremiumCreditsFree Recipes RegularCredits RewardSeed Suits TradesRemaining Upgrades XPInfo";
const STACKS: &str = "Consumables CrewShipAmmo CrewShipRawSalvage FusionTreasures LevelKeys MiscItems RawUpgrades Recipes Resources ShipDecorations";
const INDIVIDUAL: &str = "Boosters CrewMembers CrewShipHarnesses CrewShipSalvagedWeaponSkins
    CrewShipSalvagedWeapons CrewShipWeaponSkins CrewShipWeapons CrewShips DataKnives
    DrifterMelee Drones FlavourItems Horses Hoverboards KubrowPetPrints KubrowPets
    LongGuns MechSuits Melee MoaPets Motorcycles OperatorAmps OperatorSuits Scoops
    Pistols Sentinels SentinelWeapons Ships SpaceGuns SpaceMelee SpaceSuits Suits Upgrades WeaponSkins";
const CONTEXT: &str = "Affiliations ChallengeProgress DeathMarks EchoesHexConquestActiveFrameVariants
    EmailItems EquippedEmotes EquippedGear EvolutionProgress FocusUpgrades
    InfestedFoundry.InvigorationSuitOfferings InfestedFoundry.Resources InventoryChanges
    LibraryAvailableDailyTaskInfo.EnemyTypes LoginMilestoneRewards LoreFragmentScans
    LotusCustomization.Skins MissionRewards Missions NewItems NodeIntrosCompleted
    OneTimePurchases PendingRecipes PersonalTechProjects QuestKeys RecentVendorPurchases
    SpecialItems SpectreLoadouts XPInfo";
const ATTRIBUTES: &[&str] = &["XP", "Features", "Polarized", "UpgradeVer", "Sockets", "ExpiryDate"];

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Classification {
    Inventario,
    Contexto,
    AClassificar,
}

#[derive(Serialize, Deserialize)]
pub struct Entry {
    pub item: String,
    pub quantidade: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    instancia: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    atributos: BTreeMap<String, Value>,
}

#[derive(Serialize, Deserialize)]
pub struct Coverage {
    pub registros_na_origem: usize,
    registros_exportados: usize,
    pub classificacao: Classification,
}

#[derive(Serialize, Deserialize)]
struct Collection {
    elementos: usize,
    classificacao: Classification,
    tem_referencias_a_itens: bool,
}

#[derive(Serialize, Deserialize)]
struct Issue {
    #[serde(skip_serializing_if = "Option::is_none")]
    indice: Option<usize>,
    motivo: String,
}

#[derive(Serialize, Deserialize)]
pub struct Export {
    versao_do_formato: u8,
    origem: String,
    pub sincronizacao: String,
    estado_do_documento: String,
    estado_da_cobertura: String,
    pub categorias: BTreeMap<String, Vec<Entry>>,
    pub cobertura: BTreeMap<String, Coverage>,
    colecoes_no_documento: BTreeMap<String, Collection>,
    escopo_do_manifesto: String,
    pendencias: BTreeMap<String, Vec<Issue>>,
    /// Account balances (credits, platinum, Endo) under their inventory field names.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub moedas: BTreeMap<String, u64>,
    /// The Warframe of the active loadout (its ItemType), when the document has the loadouts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warframe_atual: Option<String>,
    /// Account progress shown beside the items (syndicates, daily standing, Nightwave, rank).
    #[serde(default)]
    pub progresso: Progress,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Progress {
    /// Mastery rank (`PlayerLevel`).
    #[serde(default)]
    pub maestria: u64,
    /// (syndicate tag, standing, rank title) for every syndicate the account has met.
    #[serde(default)]
    pub sindicatos: Vec<(String, i64, i64)>,
    /// Standing still allowed today, by inventory field (`DailyAffiliation`, `DailyAffiliationCetus`…).
    #[serde(default)]
    pub reputacao_diaria: BTreeMap<String, i64>,
    /// World-state ids of the Nightwave challenges already done (`SeasonChallengeHistory`).
    #[serde(default)]
    pub nightwave_feitas: Vec<String>,
}

impl Export {
    pub fn issue_count(&self) -> usize {
        self.pendencias.len()
    }
}

/// Balances shown by the game's top bar: credits, platinum (total and the untradeable part)
/// and Endo. Ducats are an item (`MiscItems/PrimeBucks`), already in `categorias`.
const CURRENCIES: &str = "RegularCredits PremiumCredits PremiumCreditsFree FusionPoints";

pub struct Snapshot {
    fields: Map<String, Value>,
    pub revision: String,
}

impl Snapshot {
    pub fn parse(body: &[u8]) -> Option<Self> {
        let Value::Object(mut fields) = serde_json::from_slice(body).ok()? else {
            return None;
        };
        if let Some(inner) = fields.remove("InventoryJson") {
            match inner {
                Value::Object(object) => fields = object,
                Value::String(json) => fields = serde_json::from_str(&json).ok()?,
                _ => (),
            }
        }
        if !REQUIRED.split_whitespace().all(|field| fields.contains_key(field))
            || !["Suits", "LongGuns", "MiscItems", "Recipes", "Upgrades"]
                .iter().all(|field| fields[*field].is_array())
        {
            return None;
        }
        let revision = oid(&fields["LastInventorySync"])?;
        Some(Self { fields, revision })
    }

    /// The Warframe in the active NORMAL loadout: CurrentLoadOutIds names the presets in use,
    /// the preset's `s` slot holds the suit's ItemId, and Suits gives its ItemType.
    fn active_suit(&self) -> Option<String> {
        let current: Vec<String> = self.fields.get("CurrentLoadOutIds")?.as_array()?.iter().filter_map(oid).collect();
        let preset = self.fields.get("LoadOutPresets")?.get("NORMAL")?.as_array()?.iter()
            .find(|preset| preset.get("ItemId").and_then(oid).is_some_and(|id| current.contains(&id)))?;
        let suit = oid(preset.get("s")?.get("ItemId")?)?;
        self.fields.get("Suits")?.as_array()?.iter()
            .find(|entry| entry.get("ItemId").and_then(oid).as_deref() == Some(suit.as_str()))?
            .get("ItemType")?.as_str().map(str::to_owned)
    }

    fn progress(&self) -> Progress {
        let list = |field: &str| self.fields.get(field).and_then(Value::as_array).into_iter().flatten();
        Progress {
            maestria: self.fields.get("PlayerLevel").and_then(Value::as_u64).unwrap_or(0),
            sindicatos: list("Affiliations").filter_map(|row| Some((
                row.get("Tag")?.as_str().filter(|tag| valid_field(tag))?.to_owned(),
                row.get("Standing").and_then(Value::as_i64).unwrap_or(0),
                row.get("Title").and_then(Value::as_i64).unwrap_or(0),
            ))).collect(),
            reputacao_diaria: self.fields.iter()
                .filter(|(field, _)| field.starts_with("DailyAffiliation") && valid_field(field))
                .filter_map(|(field, value)| Some((field.clone(), value.as_i64()?))).collect(),
            nightwave_feitas: list("SeasonChallengeHistory").filter_map(|row| oid(row.get("id")?)).collect(),
        }
    }

    pub fn account_reference(&self) -> Value {
        self.fields["Created"].clone()
    }

    pub fn export(&self, source: &str) -> Export {
        let mut export = Export {
            versao_do_formato: 1,
            origem: source.to_owned(),
            sincronizacao: self.revision.clone(),
            estado_do_documento: "snapshot_inteiro".into(),
            estado_da_cobertura: "todos_os_registros_detectados_convertidos".into(),
            categorias: BTreeMap::new(),
            cobertura: BTreeMap::new(),
            colecoes_no_documento: BTreeMap::new(),
            escopo_do_manifesto: "listas_raiz_e_colecoes_aninhadas_detectadas".into(),
            pendencias: BTreeMap::new(),
            moedas: CURRENCIES.split_whitespace()
                .filter_map(|field| Some((field.to_owned(), self.fields.get(field)?.as_u64()?)))
                .collect(),
            warframe_atual: self.active_suit(),
            progresso: self.progress(),
        };
        collect(&self.fields, "", &mut export);
        if !export.pendencias.is_empty() {
            export.estado_da_cobertura = "revisao_necessaria".into();
        }
        export
    }
}

fn listed(list: &str, category: &str) -> bool {
    list.split_whitespace().any(|entry| entry == category)
}

fn classify(category: &str) -> Classification {
    if listed(STACKS, category) || listed(INDIVIDUAL, category) {
        Classification::Inventario
    } else if listed(CONTEXT, category) {
        Classification::Contexto
    } else {
        Classification::AClassificar
    }
}

fn oid(value: &Value) -> Option<String> {
    let id = value.get("$oid").unwrap_or(value).as_str()?;
    (id.len() == 24 && id.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| id.to_ascii_lowercase())
}

fn valid_field(field: &str) -> bool {
    field.len() <= 64
        && field.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && field.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn valid_path(path: &str) -> bool {
    let Some((prefix, suffix)) = path.strip_prefix('/').unwrap_or(path).split_once('/') else { return false };
    matches!(prefix, "Lotus" | "Types" | "EE")
        && (1..=512).contains(&suffix.chars().count())
        && suffix.chars().all(|character| !character.is_whitespace() && !matches!(character, '<' | '>'))
}

fn item_path(entry: &Value) -> Option<&str> {
    entry.as_str().filter(|path| valid_path(path)).or_else(|| {
        ["ItemType", "PowersuitType", "Type"].into_iter()
            .filter_map(|key| entry.get(key)?.as_str())
            .find(|path| valid_path(path))
    })
}

fn is_integer(value: &Value) -> bool {
    value.is_i64() || value.is_u64()
}

fn normalize(category: &str, entry: &Value) -> Option<Entry> {
    let item = format!("/{}", item_path(entry)?.trim_start_matches('/'));
    let instance = entry.get("ItemId").and_then(oid);
    let quantity = match entry.get("ItemCount") {
        Some(count) => count.as_u64(),
        None if listed(INDIVIDUAL, category) || instance.is_some() => Some(1),
        None => None,
    };
    let mut attributes = BTreeMap::new();
    for key in ATTRIBUTES {
        if let Some(value) = entry.get(*key).filter(|value| is_integer(value)) {
            attributes.insert((*key).to_owned(), value.clone());
        }
    }
    if let Some(parts) = entry.get("ModularParts").and_then(Value::as_array) {
        let safe = parts.iter().filter(|part| part.as_str().is_some_and(valid_path)).cloned().collect();
        attributes.insert("ModularParts".into(), Value::Array(safe));
    }
    if let Some(fingerprint) = entry.get("UpgradeFingerprint") {
        let parsed = fingerprint.as_str().and_then(|text| serde_json::from_str::<Value>(text).ok());
        if let Some(rank) = parsed.as_ref().unwrap_or(fingerprint).get("lvl").filter(|value| is_integer(value)) {
            attributes.insert("Rank".into(), rank.clone());
        }
        // Rivens: the weapon they roll for and how many times they were rerolled.
        if let Some(weapon) = parsed.as_ref().unwrap_or(fingerprint).get("compat").and_then(Value::as_str).filter(|path| valid_path(path)) {
            attributes.insert("Arma".into(), Value::String(weapon.to_owned()));
        }
        if let Some(rerolls) = parsed.as_ref().unwrap_or(fingerprint).get("rerolls").filter(|value| is_integer(value)) {
            attributes.insert("Rerolagens".into(), rerolls.clone());
        }
    }
    // Foundry: when the build is ready, in Unix seconds.
    if let Some(ready) = entry.get("CompletionDate").and_then(|date| date["$date"]["$numberLong"].as_str()?.parse::<i64>().ok()) {
        attributes.insert("Pronto".into(), Value::from(ready / 1000));
    }
    Some(Entry { item, quantidade: quantity, instancia: instance, atributos: attributes })
}

fn collect(fields: &Map<String, Value>, prefix: &str, export: &mut Export) {
    for (field, group) in fields {
        if !valid_field(field) {
            continue;
        }
        let name = if prefix.is_empty() { field.clone() } else { format!("{prefix}.{field}") };
        if let Some(object) = group.as_object() {
            collect(object, &name, export);
            continue;
        }
        let Some(entries) = group.as_array() else { continue };
        let classification = classify(&name);
        let has_items = entries.iter().any(|entry| item_path(entry).is_some());
        if prefix.is_empty() || classification != Classification::AClassificar || has_items {
            export.colecoes_no_documento.insert(name.clone(), Collection {
                elementos: entries.len(),
                classificacao: classification,
                tem_referencias_a_itens: has_items,
            });
        }
        if classification != Classification::Inventario && !has_items {
            continue;
        }
        let mut rows = Vec::new();
        let mut issues = Vec::new();
        for (index, entry) in entries.iter().enumerate() {
            let row = normalize(&name, entry);
            if classification != Classification::Contexto {
                if let Some(reason) = match &row {
                    None => Some("tipo desconhecido"),
                    Some(row) if row.quantidade.is_none() => Some("quantidade ausente"),
                    _ => None,
                } {
                    issues.push(Issue { indice: Some(index), motivo: reason.into() });
                }
            }
            rows.extend(row);
        }
        if classification == Classification::AClassificar {
            issues.push(Issue { indice: None, motivo: "categoria descoberta".into() });
        }
        if !issues.is_empty() {
            export.pendencias.insert(name.clone(), issues);
        }
        export.cobertura.insert(name.clone(), Coverage {
            registros_na_origem: entries.len(),
            registros_exportados: rows.len(),
            classificacao: classification,
        });
        export.categorias.insert(name, rows);
    }
}

#[derive(Serialize)]
pub struct Change {
    categoria: String,
    item: String,
    anterior: u128,
    atual: u128,
    variacao: i128,
}

#[derive(Serialize)]
pub struct Changes {
    sincronizacao_anterior: String,
    categorias_comparadas: Vec<String>,
    pub itens: Vec<Change>,
}

fn quantities(export: &Export) -> BTreeMap<&str, BTreeMap<&str, u128>> {
    let mut groups = BTreeMap::new();
    for (category, coverage) in &export.cobertura {
        if coverage.classificacao != Classification::Inventario {
            continue;
        }
        let Some(rows) = export.categorias.get(category) else { continue };
        if coverage.registros_na_origem != rows.len() || rows.iter().any(|row| row.quantidade.is_none()) {
            continue;
        }
        let mut totals = BTreeMap::new();
        for row in rows {
            *totals.entry(row.item.as_str()).or_default() += u128::from(row.quantidade.unwrap_or_default());
        }
        groups.insert(category.as_str(), totals);
    }
    groups
}

pub fn changes(before: &Export, after: &Export) -> Result<Changes> {
    let old = quantities(before);
    let new = quantities(after);
    let mut result = Changes {
        sincronizacao_anterior: before.sincronizacao.clone(),
        categorias_comparadas: Vec::new(),
        itens: Vec::new(),
    };
    for (category, old_totals) in old {
        let Some(new_totals) = new.get(category) else { continue };
        result.categorias_comparadas.push(category.to_owned());
        let items: BTreeSet<_> = old_totals.keys().chain(new_totals.keys()).copied().collect();
        for item in items {
            let prior = old_totals.get(item).copied().unwrap_or_default();
            let latest = new_totals.get(item).copied().unwrap_or_default();
            if prior != latest {
                let signed_prior = i128::try_from(prior).map_err(|_| invalid("Total anterior fora do intervalo"))?;
                let signed_latest = i128::try_from(latest).map_err(|_| invalid("Total atual fora do intervalo"))?;
                result.itens.push(Change {
                    categoria: category.to_owned(), item: item.to_owned(),
                    anterior: prior, atual: latest, variacao: signed_latest - signed_prior,
                });
            }
        }
    }
    Ok(result)
}
