#[path = "../src/profile_data.rs"]
mod profile_data;

use flate2::{write::GzEncoder, Compression};
use profile_data::{item_key, relic_refinement, Acquisition, BlueprintSource, Component, Drop, Listing, MarketKind, ProfileData, Reward};
use scraper::{ElementRef, Html, Selector};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashMap, env, error::Error, fs::File, io::BufReader, path::Path};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Source {
    unique_name: String,
    name: Option<String>,
    description: Option<Value>,
    wikia_url: Option<String>,
    build_price: Option<u64>,
    build_time: Option<u64>,
    #[serde(default)]
    drops: Vec<SourceDrop>,
    #[serde(default)]
    components: Vec<Source>,
    #[serde(default)]
    rewards: Vec<SourceReward>,
    item_count: Option<u64>,
}

#[derive(Deserialize)]
struct SourceDrop {
    location: String,
    #[serde(rename = "type", default)]
    name: String,
    chance: Option<f64>,
}

#[derive(Deserialize)]
struct SourceReward {
    chance: Option<f64>,
    item: NamedItem,
}

#[derive(Deserialize)]
struct NamedItem {
    name: String,
    #[serde(rename = "uniqueName")]
    unique_name: Option<String>,
}

#[derive(Deserialize)]
struct TableRow {
    item: String,
    place: String,
    chance: Value,
}

#[derive(Deserialize)]
struct Manifest {
    data: Vec<MarketItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MarketItem {
    slug: String,
    game_ref: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    i18n: HashMap<String, NamedItem>,
    max_rank: Option<u8>,
    #[serde(default)]
    subtypes: Vec<String>,
    max_charges: Option<u8>,
    max_amber_stars: Option<u8>,
    max_cyan_stars: Option<u8>,
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, Box<dyn Error>> {
    Ok(serde_json::from_reader(BufReader::new(File::open(path)?))?)
}

fn add_drop(drops: &mut Vec<Drop>, entry: Drop) {
    if !drops.contains(&entry) {
        drops.push(entry);
    }
}

fn table_drop(entry: &TableRow) -> Drop {
    Drop {
        location: entry.place.replace("<b>", "").replace("</b>", ""),
        reward: String::new(),
        chance: entry.chance.as_f64().or_else(|| entry.chance.as_str()?.parse().ok()),
    }
}

fn ingest(data: &mut ProfileData, row: Source, tables: &HashMap<String, Vec<TableRow>>) {
    let id = item_key(&row.unique_name);
    let guide = data.guides.entry(id.clone()).or_default();
    if let Some(name) = row.name.as_ref() {
        guide.localized_name.get_or_insert_with(|| name.clone());
    }
    if let Some(description) = row.description.as_ref().and_then(Value::as_str).filter(|text| !text.trim().is_empty()).map(str::to_owned) {
        guide.description.get_or_insert(description);
    }
    if let Some(url) = row.wikia_url.filter(|url| url.starts_with("https://wiki.warframe.com/")) {
        guide.wiki.get_or_insert(url);
    }
    guide.credits = guide.credits.max(row.build_price.unwrap_or_default());
    guide.seconds = guide.seconds.max(row.build_time.unwrap_or_default());
    guide.rewards.extend(row.rewards.into_iter().map(|entry| Reward {
        name: entry.item.name, id: entry.item.unique_name.map(|id| item_key(&id)), chance: entry.chance,
    }));
    if relic_refinement(&id).is_some() {
        if let Some(name) = row.name.as_deref() {
            let english = name.strip_prefix("Relíquia ").map(|name| format!("{name} Relic"));
            if let Some(entries) = tables.get(english.as_deref().unwrap_or(name)) {
                for entry in entries {
                    add_drop(&mut guide.drops, table_drop(entry));
                }
            }
        }
    } else {
        for entry in row.drops {
            add_drop(&mut guide.drops, Drop {
                location: entry.location, reward: entry.name, chance: entry.chance,
            });
        }
    }
    for item in &row.components {
        let id = item_key(&item.unique_name);
        if let (Some(name), Some(count)) = (&item.name, item.item_count) {
            if count > 0 && !guide.components.iter().any(|part| part.id == id) {
                guide.components.push(Component { id, name: name.clone(), count });
            }
        }
    }
    for item in row.components {
        ingest(data, item, tables);
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EnglishItem {
    unique_name: String,
    name: Option<String>,
    description: Option<Value>,
}

fn clean_text(cell: ElementRef<'_>) -> String {
    cell.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn blueprint_sources(html: &str) -> HashMap<String, BlueprintSource> {
    let page = Html::parse_document(html);
    let table = Selector::parse("table").unwrap();
    let row = Selector::parse("tr").unwrap();
    let head = Selector::parse("th").unwrap();
    let cell = Selector::parse("td").unwrap();
    let mut sources = HashMap::new();
    for table in page.select(&table) {
        let mut rows = table.select(&row);
        let Some(header) = rows.next() else { continue };
        let columns: Vec<_> = header.select(&head).map(clean_text).collect();
        if !columns.starts_with(&["Name".into(), "Price".into(), "Acquisition".into()]) {
            continue;
        }
        for row in rows {
            let mut cells = row.select(&cell).map(clean_text);
            let (Some(name), Some(price), Some(method)) = (cells.next(), cells.next(), cells.next()) else { continue };
            if method.is_empty() || method == "N/A" {
                continue;
            }
            let original = method.clone();
            let method = match method.as_str() {
                "Bought from Market" => "Compre o diagrama no Mercado do jogo.",
                "Replicated from Tenno Lab" => "Replique o diagrama no Laboratório Tenno do Dojo do clã.",
                "Replicated from Bio Lab" => "Replique o diagrama no Laboratório Biológico do Dojo do clã.",
                "Replicated from Energy Lab" => "Replique o diagrama no Laboratório de Energia do Dojo do clã.",
                "Replicated from Chem Lab" | "Replicated from Chemical Lab" => {
                    "Replique o diagrama no Laboratório Químico do Dojo do clã."
                }
                "Instantly Available" => "Diagrama disponível desde o início.",
                _ => &method,
            }.to_owned();
            // Several wiki prices contain the quantity twice for the icon and its label.
            let mut words: Vec<_> = price.split_whitespace().collect();
            if words.len() > 2 && words.first() == words.last() {
                words.pop();
            }
            let price = (!matches!(price.as_str(), "N/A" | "—" | "-") && !words.is_empty())
                .then(|| words.join(" ").replace(',', ".").replace("Credits", "créditos").replace("Standing", "de reputação"));
            sources.entry(name.to_lowercase()).or_insert(BlueprintSource { method, english_method: Some(original), price });
        }
    }
    sources
}

fn attach_blueprints(
    data: &mut ProfileData,
    items: Vec<EnglishItem>,
    sources: &HashMap<String, BlueprintSource>,
    tables: &HashMap<String, Vec<TableRow>>,
) -> usize {
    let mut linked = 0;
    for item in items {
        let id = item_key(&item.unique_name);
        let Some(name) = item.name.filter(|name| !name.trim().is_empty()) else { continue };
        if !id.starts_with("Lotus/") {
            continue;
        }
        let is_relic = relic_refinement(&id).is_some();
        let guide = data.guides.entry(id).or_default();
        guide.wiki_title = Some(name.clone());
        if let Some(text) = item.description.as_ref().and_then(Value::as_str) {
            guide.english_description = Some(text.to_owned());
        }
        let target = name.strip_suffix(" Blueprint").unwrap_or(&name);
        let blueprint = format!("{target} Blueprint");
        if let Some(entries) = tables.get(&blueprint) {
            for entry in entries {
                add_drop(&mut guide.blueprint_drops, table_drop(entry));
            }
        }
        if target == name && guide.drops.is_empty() && !is_relic {
            if let Some(entries) = tables.get(&name) {
                for entry in entries {
                    add_drop(&mut guide.drops, table_drop(entry));
                }
            }
        }
        if let Some(source) = sources.get(&target.to_lowercase()) {
            guide.blueprint = Some(source.clone());
            linked += 1;
        }
        guide.adversary = match name.as_str() {
            "Tenet Agendus" | "Tenet Exec" | "Tenet Ferrox" | "Tenet Grigori" | "Tenet Livia" => {
                Some(Acquisition::Glast)
            }
            name if name.starts_with("Coda ") => Some(Acquisition::Coda),
            _ => None,
        };
    }
    linked
}

fn add_market(data: &mut ProfileData, manifest: Manifest, kind: MarketKind) {
    for item in manifest.data {
        let Some(id) = item.game_ref else { continue };
        let id = item_key(&id);
        let name = item.i18n.get("pt").or_else(|| item.i18n.get("en"))
            .map(|entry| entry.name.clone()).unwrap_or_else(|| item.slug.replace('_', " "));
        if let Some(acquisition) = match kind {
            MarketKind::Lich => Some(Acquisition::Lich),
            MarketKind::Sister => Some(Acquisition::Sister),
            MarketKind::Order => None,
        } {
            data.guides.entry(id.clone()).or_default().adversary = Some(acquisition);
        }
        data.market.entry(id).or_default().push(Listing {
            kind, slug: item.slug, name, english_name: item.i18n.get("en").map(|item| item.name.clone()), set: item.tags.iter().any(|tag| tag == "set"),
            max_rank: item.max_rank, subtypes: item.subtypes, max_charges: item.max_charges,
            max_amber_stars: item.max_amber_stars, max_cyan_stars: item.max_cyan_stars,
        });
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [guides, market, tables, english, blueprints, lich, sister, output] = args.as_slice() else {
        return Err("Uso: pack_profile <items-wfcd.json> <items-wfm.json> <all.slim.json> <wfcd-en.json> <wiki-blueprints.html> <lich.json> <sister.json> <perfil.json.gz>".into());
    };
    let mut by_reward: HashMap<String, Vec<TableRow>> = HashMap::new();
    for row in read::<Vec<TableRow>>(Path::new(tables))? {
        by_reward.entry(row.item.clone()).or_default().push(row);
    }
    let mut data = ProfileData::default();
    // Decode each record separately so a malformed feed entry has a useful index.
    for (index, row) in read::<Vec<Value>>(Path::new(guides))?.into_iter().enumerate() {
        let row = serde_json::from_value(row).map_err(|err| format!("WFCD #{index}: {err}"))?;
        ingest(&mut data, row, &by_reward);
    }
    data.guides.retain(|_, guide| guide.description.is_some() || guide.localized_name.is_some() || guide.wiki.is_some()
        || guide.credits > 0 || guide.seconds > 0 || !guide.components.is_empty()
        || !guide.drops.is_empty() || !guide.rewards.is_empty());
    let wiki_sources = blueprint_sources(&std::fs::read_to_string(blueprints)?);
    if wiki_sources.is_empty() {
        return Err("A página da Wiki não contém as tabelas de obtenção esperadas.".into());
    }
    let linked = attach_blueprints(&mut data, read(Path::new(english))?, &wiki_sources, &by_reward);
    add_market(&mut data, read(Path::new(market))?, MarketKind::Order);
    add_market(&mut data, read(Path::new(lich))?, MarketKind::Lich);
    add_market(&mut data, read(Path::new(sister))?, MarketKind::Sister);
    println!("{} linhas da Wiki vinculadas a {} fichas ou diagramas", wiki_sources.len(), linked);
    let mut encoder = GzEncoder::new(File::create(output)?, Compression::default());
    serde_json::to_writer(&mut encoder, &data)?;
    encoder.finish()?;
    println!("{} guias, {} anúncios indexados", data.guides.len(), data.market.values().map(Vec::len).sum::<usize>());
    Ok(())
}
