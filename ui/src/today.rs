//! Today page: what the account has going on now. Foundry timers, standing left to earn today,
//! Nightwave challenges, which relics are worth opening, parts worth more to Baro than on the
//! market, and an asking price for each riven. Everything here runs only while the app is open.

use crate::{
    catalog::Item,
    design::*,
    farm::{Tables, World},
    farm_view::owned_relics,
    history::Price,
    locale::Language,
    platform,
    profile::block,
    rewards,
};
use eframe::egui::{self, vec2, Color32, RichText, ScrollArea, Sense, Ui};
use linuxframe_inventory::inventory::Progress;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

/// What the snapshot says about the account beyond its items.
#[derive(Default)]
pub struct Data {
    pub progress: Progress,
    /// (item path, ready at).
    pub foundry: Vec<(String, i64)>,
    /// (weapon path, rerolls).
    pub rivens: Vec<(String, u64)>,
}

/// One owned relic and what opening it is worth, per refinement (intact … radiant).
pub struct RelicPlan {
    pub name: String,
    pub owned: [u64; 4],
    pub platinum: [f64; 4],
    pub ducats: [f64; 4],
}

/// (lowest, typical) buyout in platinum, or `None` while unknown or when nobody sells one.
type Asking = Option<(u64, u64)>;

#[derive(Default)]
pub struct Page {
    /// Notices already sent this run, so each fires once.
    told: HashSet<String>,
    relics: Option<((usize, usize, i64), Vec<RelicPlan>)>,
    spare: Option<((usize, usize, i64), Vec<(String, u64, Option<f64>, u32)>)>,
    /// Riven weapon path → (weapon name, asking price); filled by a background thread.
    rivens: Arc<Mutex<HashMap<String, (String, Asking)>>>,
    riven_query: Vec<String>,
}

pub struct View<'a> {
    pub data: &'a Data,
    pub world: Option<&'a World>,
    pub tables: Option<&'a Tables>,
    pub items: &'a [Item],
    pub stock: &'a HashMap<String, u64>,
    pub prices: &'a HashMap<String, Price>,
    pub synced: Option<i64>,
    pub lang: Language,
    pub now: i64,
}

/// Nightwave challenge names: lowercase key → [English title, English text, Portuguese text].
fn challenge_names() -> &'static HashMap<String, [String; 3]> {
    static NAMES: OnceLock<HashMap<String, [String; 3]>> = OnceLock::new();
    NAMES.get_or_init(|| serde_json::from_str(include_str!("../assets/nightwave.json")).unwrap_or_default())
}

/// "2 d 4 h", "3 h 20 min", "12 min".
pub fn span(seconds: i64, _lang: Language) -> String {
    let minutes = (seconds.max(0) + 59) / 60;
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    if days > 0 {
        format!("{days} d {hours} h")
    } else if hours > 0 {
        format!("{hours} h {minutes:02} min")
    } else {
        format!("{minutes} min")
    }
}

fn clock(seconds: i64) -> String {
    platform::local_time(seconds).map_or_else(String::new, |(day, month, hour, minute)| format!("{day:02}/{month:02} {hour:02}:{minute:02}"))
}

/// Name of what a recipe builds (or of an item): the catalog's, else its last segment split into words.
fn item_name(path: &str, items: &[Item], _lang: Language) -> String {
    let key = crate::profile_data::item_key(path);
    let base = key.trim_end_matches("Blueprint");
    if let Some(item) = items.iter().find(|item| item.ids.iter().any(|id| {
        let id = crate::profile_data::item_key(id);
        id == key || id == base
    })) {
        return item.name.clone();
    }
    let last = base.rsplit('/').next().unwrap_or(base);
    let mut words = String::new();
    for (index, letter) in last.chars().enumerate() {
        if index > 0 && letter.is_uppercase() {
            words.push(' ');
        }
        words.push(letter);
    }
    words
}

/// Syndicate display names and the daily-standing field each one draws from.
const SYNDICATES: [(&str, &str, &str, &str); 19] = [
    ("SteelMeridianSyndicate", "Steel Meridian", "Steel Meridian", "DailyAffiliation"),
    ("ArbitersSyndicate", "Árbitros de Hexis", "Arbiters of Hexis", "DailyAffiliation"),
    ("CephalonSudaSyndicate", "Cephalon Suda", "Cephalon Suda", "DailyAffiliation"),
    ("PerrinSyndicate", "Sequência Perrin", "The Perrin Sequence", "DailyAffiliation"),
    ("RedVeilSyndicate", "Véu Vermelho", "Red Veil", "DailyAffiliation"),
    ("NewLokaSyndicate", "Nova Loka", "New Loka", "DailyAffiliation"),
    ("CetusSyndicate", "Ostron", "Ostron", "DailyAffiliationCetus"),
    ("QuillsSyndicate", "Os Quills", "The Quills", "DailyAffiliationQuills"),
    ("SolarisSyndicate", "Solaris United", "Solaris United", "DailyAffiliationSolaris"),
    ("VoxSyndicate", "Vox Solaris", "Vox Solaris", "DailyAffiliationVox"),
    ("VentKidsSyndicate", "Ventkids", "Ventkids", "DailyAffiliationVentkids"),
    ("EntratiSyndicate", "Entrati", "Entrati", "DailyAffiliationEntrati"),
    ("NecraloidSyndicate", "Necraloid", "Necraloid", "DailyAffiliationNecraloid"),
    ("ZarimanSyndicate", "O Holdfasts", "The Holdfasts", "DailyAffiliationZariman"),
    ("KahlSyndicate", "Kahl", "Kahl's Garrison", "DailyAffiliationKahl"),
    ("EntratiLabSyndicate", "Cavia", "Cavia", "DailyAffiliationCavia"),
    ("HexSyndicate", "Hex", "The Hex", "DailyAffiliationHex"),
    ("LibrarySyndicate", "Cephalon Simaris", "Cephalon Simaris", "DailyAffiliationLibrary"),
    ("ConclaveSyndicate", "Conclave", "Conclave", "DailyAffiliationPvp"),
];

/// Sends the foundry and Baro notices that are due and returns when the next one is, so the app
/// wakes up for it even with nothing else going on.
pub fn alerts(page: &mut Page, data: &Data, world: Option<&World>, items: &[Item], lang: Language, now: i64) -> Option<i64> {
    let mut next: Option<i64> = None;
    for (path, ready) in &data.foundry {
        if *ready > now {
            next = Some(next.map_or(*ready, |next| next.min(*ready)));
        } else if page.told.insert(format!("{path}@{ready}")) {
            platform::notify(lang.text("Fundição: pronto", "Foundry: ready"), &item_name(path, items, lang));
        }
    }
    if let Some((arrival, departure)) = world.and_then(|world| world.baro) {
        if arrival > now {
            next = Some(next.map_or(arrival, |next| next.min(arrival)));
        } else if now < departure && page.told.insert(format!("baro@{arrival}")) {
            platform::notify(lang.text("Baro Ki'Teer chegou", "Baro Ki'Teer is here"),
                &format!("{} {}", lang.text("Fica até", "Stays until"), clock(departure)));
        }
    }
    next
}

pub fn show(ui: &mut Ui, page: &mut Page, view: &View) {
    let lang = view.lang;
    ui.label(RichText::new(lang.text("Hoje", "Today")).font(pixel(37.)));
    let subtitle = match view.synced {
        Some(time) => format!("{} {}", lang.text("Conta lida em", "Account read at"), clock(time)),
        None => lang.text("Abra o Warframe e termine uma missão para a conta aparecer aqui.", "Open Warframe and finish a mission for the account to show here.").to_owned(),
    };
    ui.label(RichText::new(subtitle).size(13.).color(MUTED));
    ui.add_space(6.);
    let key = (view.items.len(), view.prices.len(), view.synced.unwrap_or_default());
    if let Some(tables) = view.tables {
        if page.relics.as_ref().is_none_or(|(cached, _)| *cached != key) {
            page.relics = Some((key, relic_plans(view.items, view.prices, tables)));
        }
        if page.spare.as_ref().is_none_or(|(cached, _)| *cached != key) {
            page.spare = Some((key, rewards::spare_parts(view.stock, view.prices, tables)));
        }
    }
    start_rivens(page, &view.data.rivens);
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.columns(2, |columns| {
            foundry(&mut columns[0], view);
            standing(&mut columns[0], view);
            nightwave(&mut columns[0], view);
            relics(&mut columns[1], page.relics.as_ref().map(|(_, plans)| plans.as_slice()), lang);
            baro(&mut columns[1], page.spare.as_ref().map(|(_, parts)| parts.as_slice()), view);
            rivens(&mut columns[1], page, view);
        });
    });
}

fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.).color(SOFT));
}

fn row(ui: &mut Ui, name: &str, value: &str, color: Color32) {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 150.).max(80.);
        ui.allocate_ui_with_layout(vec2(width, 18.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(width);
            ui.add(egui::Label::new(RichText::new(name).size(13.).color(INK)).truncate());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value).font(mono(12.)).color(color));
        });
    });
}

fn bar(ui: &mut Ui, share: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.), Sense::hover());
    ui.painter().rect_filled(rect, 3, Color32::from_rgb(36, 22, 58));
    let mut fill = rect;
    fill.set_width(rect.width() * share.clamp(0., 1.));
    ui.painter().rect_filled(fill, 3, color);
}

fn foundry(ui: &mut Ui, view: &View) {
    let lang = view.lang;
    block(ui, lang.text("Fundição", "Foundry"), |ui| {
        if view.data.foundry.is_empty() {
            hint(ui, lang.text("Nada sendo construído agora.", "Nothing is being built right now."));
            return;
        }
        let mut builds: Vec<&(String, i64)> = view.data.foundry.iter().collect();
        builds.sort_by_key(|(_, ready)| *ready);
        for (path, ready) in builds {
            let name = item_name(path, view.items, lang);
            if *ready <= view.now {
                row(ui, &name, lang.text("PRONTO", "READY"), TEAL);
            } else {
                row(ui, &name, &format!("{} · {}", span(ready - view.now, lang), clock(*ready)), MUTED);
            }
        }
        hint(ui, lang.text("Você recebe um aviso quando algo fica pronto, enquanto o app estiver aberto.",
            "You get a notice when something is ready, while the app is open."));
    });
}

fn standing(ui: &mut Ui, view: &View) {
    let lang = view.lang;
    let progress = &view.data.progress;
    block(ui, lang.text("Reputação que falta hoje", "Standing left today"), |ui| {
        if progress.reputacao_diaria.is_empty() {
            hint(ui, lang.text("Jogue uma missão com o app aberto para ler a reputação da conta.",
                "Play a mission with the app open to read the account's standing."));
            return;
        }
        let cap = 16_000 + 500 * progress.maestria as i64;
        let joined: HashSet<&str> = progress.sindicatos.iter().map(|(tag, _, _)| tag.as_str()).collect();
        let mut shown = HashSet::new();
        for (tag, pt, en, field) in SYNDICATES {
            let Some(left) = progress.reputacao_diaria.get(field) else { continue };
            if !joined.contains(tag) || !shown.insert(field) {
                continue;
            }
            let name = if field == "DailyAffiliation" { lang.text("Sindicatos de facção", "Faction syndicates") } else { lang.text(pt, en) };
            let color = if *left > 0 { AMBER } else { SOFT };
            row(ui, name, &format!("{} / {}", lang.number(*left as u64), lang.number(cap as u64)), color);
            bar(ui, *left as f32 / cap as f32, color);
        }
        let reset = (view.now / 86_400 + 1) * 86_400;
        hint(ui, &format!("{} {}", lang.text("O limite diário renova em", "The daily cap resets in"), span(reset - view.now, lang)));
    });
}

fn nightwave(ui: &mut Ui, view: &View) {
    let lang = view.lang;
    block(ui, "Nightwave", |ui| {
        let Some(season) = view.world.and_then(|world| world.nightwave.as_ref()) else {
            hint(ui, lang.text("Lendo a temporada atual…", "Reading the current season…"));
            return;
        };
        let progress = &view.data.progress;
        if let Some((_, standing, rank)) = progress.sindicatos.iter().find(|(tag, _, _)| *tag == season.tag) {
            let into_rank = standing.rem_euclid(10_000);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} {rank}", lang.text("Nível", "Rank"))).font(mono(22.)).color(INK));
                ui.label(RichText::new(format!("{} / 10.000", lang.number(into_rank as u64))).font(mono(12.)).color(MUTED));
            });
            bar(ui, into_rank as f32 / 10_000., TEAL);
        }
        let done: HashSet<&str> = progress.nightwave_feitas.iter().map(String::as_str).collect();
        let mut challenges: Vec<_> = season.challenges.iter().filter(|challenge| challenge.expiry > view.now).collect();
        challenges.sort_by_key(|challenge| (done.contains(challenge.id.as_str()), challenge.standing, challenge.expiry));
        let left: i64 = challenges.iter().filter(|challenge| !done.contains(challenge.id.as_str())).map(|challenge| challenge.standing).sum();
        for challenge in challenges {
            let finished = done.contains(challenge.id.as_str());
            let names = challenge_names().get(&challenge.key);
            // The game ships some challenges with a placeholder text ("[PH]").
            let text = names.map_or_else(|| lang.text("Desafio sem descrição no jogo", "Challenge with no description in the game").to_owned(),
                |[title, english, portuguese]| if lang == Language::Pt { portuguese.clone() } else { format!("{title}: {english}") });
            ui.horizontal(|ui| {
                let mark = if finished { "✔" } else { "○" };
                ui.label(RichText::new(mark).size(13.).color(if finished { TEAL } else { SOFT }));
                let width = (ui.available_width() - 120.).max(80.);
                ui.allocate_ui_with_layout(vec2(width, 18.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(width);
                    ui.add(egui::Label::new(RichText::new(text).size(13.).color(if finished { SOFT } else { INK })).truncate());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(span(challenge.expiry - view.now, lang)).font(mono(11.)).color(SOFT));
                    ui.label(RichText::new(lang.number(challenge.standing as u64)).font(mono(12.)).color(if finished { SOFT } else { AMBER }));
                });
            });
        }
        if progress.sindicatos.is_empty() {
            hint(ui, lang.text("O que você já fez aparece depois de jogar uma missão com o app aberto.",
                "What you already did shows after a mission played with the app open."));
        }
        hint(ui, &format!("{} {} · {} {}", lang.number(left as u64), lang.text("de reputação disponível", "standing up for grabs"),
            lang.text("temporada acaba em", "season ends in"), span(season.expiry - view.now, lang)));
    });
}

/// Every owned relic with its expected value per refinement.
fn relic_plans(items: &[Item], prices: &HashMap<String, Price>, tables: &Tables) -> Vec<RelicPlan> {
    let mut plans: Vec<RelicPlan> = tables.relics().filter_map(|(name, cards)| {
        let owned = owned_relics(items, name);
        if owned.iter().sum::<u64>() == 0 {
            return None;
        }
        let (mut platinum, mut ducats) = ([0.; 4], [0.; 4]);
        for (card, chances) in cards {
            let (price, value) = rewards::reward_value(card, prices, tables);
            for refinement in 0..4 {
                platinum[refinement] += chances[refinement] * price.unwrap_or_default();
                ducats[refinement] += chances[refinement] * f64::from(value);
            }
        }
        Some(RelicPlan { name: name.clone(), owned, platinum, ducats })
    }).collect();
    plans.sort_by(|a, b| b.platinum[3].total_cmp(&a.platinum[3]).then_with(|| a.name.cmp(&b.name)));
    plans
}

/// Radiant is worth the Void Traces when it adds this much platinum per opening.
const REFINE_GAIN: f64 = 5.;

fn relics(ui: &mut Ui, plans: Option<&[RelicPlan]>, lang: Language) {
    block(ui, lang.text("Relíquias: o que abrir", "Relics: what to open"), |ui| {
        let Some(plans) = plans else {
            hint(ui, lang.text("Carregando as tabelas de drop…", "Loading the drop tables…"));
            return;
        };
        if plans.is_empty() {
            hint(ui, lang.text("Nenhuma relíquia na conta.", "No relics in the account."));
            return;
        }
        egui::Grid::new("relic-plan").num_columns(4).spacing(vec2(10., 4.)).show(ui, |ui| {
            for title in [lang.text("Relíquia", "Relic"), lang.text("Tem", "Owned"), lang.text("Intacta", "Intact"), lang.text("Radiante", "Radiant")] {
                ui.label(RichText::new(title).size(11.).color(SOFT));
            }
            ui.end_row();
            for plan in plans.iter().take(12) {
                let refine = plan.platinum[3] - plan.platinum[0] >= REFINE_GAIN;
                ui.label(RichText::new(&plan.name).size(13.).color(INK));
                ui.label(RichText::new(format!("×{}", plan.owned.iter().sum::<u64>())).font(mono(12.)).color(MUTED));
                ui.label(RichText::new(format!("{:.0} p · {:.0} d", plan.platinum[0], plan.ducats[0])).font(mono(12.)).color(if refine { MUTED } else { TEAL }));
                ui.label(RichText::new(format!("{:.0} p{}", plan.platinum[3], if refine { lang.text("  refinar", "  refine") } else { "" }))
                    .font(mono(12.)).color(if refine { AMBER } else { MUTED }));
                ui.end_row();
            }
        });
        hint(ui, lang.text(
            "Valor esperado de uma abertura: a chance de cada recompensa vezes o preço dela no Warframe.market (p) e em ducados (d). \"Refinar\" quando a Radiante rende 5 p a mais por abertura.",
            "Expected value of one opening: each reward's chance times its Warframe.market price (p) and ducats (d). \"Refine\" when Radiant yields 5 p more per opening."));
    });
}

/// Parts worth giving to Baro: at least 10 ducats per platinum they would sell for.
const DUCATS_PER_PLATINUM: f64 = 10.;

fn baro(ui: &mut Ui, spare: Option<&[(String, u64, Option<f64>, u32)]>, view: &View) {
    let lang = view.lang;
    block(ui, lang.text("Ducados para o Baro", "Ducats for Baro"), |ui| {
        match view.world.and_then(|world| world.baro) {
            Some((arrival, _)) if arrival > view.now => {
                row(ui, lang.text("Baro chega em", "Baro arrives in"), &format!("{} · {}", span(arrival - view.now, lang), clock(arrival)), MUTED);
            }
            Some((_, departure)) if departure > view.now => {
                row(ui, lang.text("Baro está aqui! Sai em", "Baro is here! Leaves in"), &span(departure - view.now, lang), AMBER);
            }
            _ => {}
        }
        let Some(spare) = spare else {
            hint(ui, lang.text("Carregando as tabelas de drop…", "Loading the drop tables…"));
            return;
        };
        let mut worth: Vec<_> = spare.iter().filter(|(_, _, platinum, ducats)| platinum.is_none_or(|platinum| f64::from(*ducats) >= platinum * DUCATS_PER_PLATINUM)).collect();
        worth.sort_by_key(|(_, copies, _, ducats)| std::cmp::Reverse(u64::from(*ducats) * copies));
        let total: u64 = worth.iter().map(|(_, copies, _, ducats)| u64::from(*ducats) * copies).sum();
        if worth.is_empty() {
            hint(ui, lang.text("Nenhuma peça Prime sobrando vale mais em ducados do que em platina.", "No spare Prime part is worth more in ducats than in platinum."));
            return;
        }
        ui.horizontal(|ui| {
            let (icon, _) = ui.allocate_exact_size(vec2(22., 22.), Sense::hover());
            currency_glyph(ui.painter(), icon.center(), 9., Currency::Ducats);
            ui.label(RichText::new(lang.number(total)).font(mono(22.)).color(INK));
            ui.label(RichText::new(lang.text("ducados em peças que sobram", "ducats in spare parts")).size(12.).color(MUTED));
        });
        for (key, copies, platinum, ducats) in worth.iter().take(12) {
            let price = platinum.map_or_else(|| "—".to_owned(), |platinum| format!("{platinum:.0} p"));
            row(ui, &format!("{} ×{copies}", rewards::display(key, lang)), &format!("{ducats} d · {price}"), AMBER);
        }
        hint(ui, lang.text(
            "Peças além das que um conjunto ainda não montado precisa, que valem pelo menos 10 ducados por platina. Você recebe um aviso quando o Baro chega, com o app aberto.",
            "Parts beyond what an unbuilt set still needs, worth at least 10 ducats per platinum. You get a notice when Baro arrives, with the app open."));
    });
}

/// Looks up each riven weapon's asking price once, in the background (warframe.market allows a
/// few requests a second).
fn start_rivens(page: &mut Page, rivens: &[(String, u64)]) {
    let mut weapons: Vec<String> = rivens.iter().map(|(weapon, _)| weapon.clone()).collect();
    weapons.sort();
    weapons.dedup();
    if weapons.is_empty() || weapons == page.riven_query {
        return;
    }
    page.riven_query.clone_from(&weapons);
    let results = Arc::clone(&page.rivens);
    let _ = std::thread::Builder::new().name("rivens".into()).spawn(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).build().into();
        let get = |url: &str| agent.get(url).header("User-Agent", "LinuxFrame/0.1 (desktop inventory profile)")
            .header("Platform", "pc").header("Crossplay", "true").call().ok()?
            .body_mut().with_config().limit(4 * 1024 * 1024).read_json::<Value>().ok();
        let Some(list) = get("https://api.warframe.market/v2/riven/weapons") else { return };
        let by_path: HashMap<String, (String, String)> = list["data"].as_array().into_iter().flatten().filter_map(|weapon| Some((
            weapon["gameRef"].as_str()?.to_lowercase(),
            (weapon["slug"].as_str()?.to_owned(), weapon["i18n"]["en"]["name"].as_str()?.to_owned()),
        ))).collect();
        for path in weapons {
            let Some((slug, name)) = by_path.get(&path.to_lowercase()) else { continue };
            if !slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-') {
                continue;
            }
            std::thread::sleep(Duration::from_millis(400));
            let url = format!("https://api.warframe.market/v1/auctions/search?type=riven&weapon_url_name={slug}&buyout_policy=direct&sort_by=price_asc");
            let asking = get(&url).and_then(|body| asking(&body["payload"]["auctions"]));
            if let Ok(mut results) = results.lock() {
                results.insert(path, (name.clone(), asking));
            }
        }
    });
}

/// Lowest and median of the 10 cheapest open buyouts.
fn asking(auctions: &Value) -> Asking {
    let mut prices: Vec<u64> = auctions.as_array()?.iter()
        .filter(|auction| auction["visible"].as_bool() != Some(false) && auction["closed"].as_bool() != Some(true))
        .filter_map(|auction| auction["buyout_price"].as_u64()).collect();
    prices.sort_unstable();
    prices.truncate(10);
    Some((*prices.first()?, prices[prices.len() / 2]))
}

fn rivens(ui: &mut Ui, page: &Page, view: &View) {
    let lang = view.lang;
    if view.data.rivens.is_empty() {
        return;
    }
    block(ui, lang.text("Rivens: quanto pedir", "Rivens: what to ask"), |ui| {
        let results = page.rivens.lock().map(|results| results.clone()).unwrap_or_default();
        for (weapon, rerolls) in &view.data.rivens {
            let (name, value, color) = match results.get(weapon) {
                Some((name, Some((low, typical)))) => (name.clone(), format!("{low}–{typical} p"), TEAL),
                Some((name, None)) => (name.clone(), lang.text("sem ofertas", "no offers").to_owned(), SOFT),
                None => (item_name(weapon, view.items, lang), lang.text("buscando…", "looking up…").to_owned(), SOFT),
            };
            let rolled = if *rerolls > 0 { format!(" · {rerolls} {}", lang.text("roladas", "rolls")) } else { String::new() };
            row(ui, &format!("{name}{rolled}"), &value, color);
        }
        hint(ui, lang.text(
            "Faixa das 10 Rivens mais baratas da arma à venda no Warframe.market. Atributos bons valem bem mais; use como piso.",
            "Range of the 10 cheapest rivens for that weapon on Warframe.market. Good stats are worth far more; use it as a floor."));
    });
    if page.rivens.lock().is_ok_and(|results| results.len() < page.riven_query.len()) {
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_and_asking_prices() {
        assert_eq!(span(3 * 3600 + 20 * 60, Language::Pt), "3 h 20 min");
        assert_eq!(span(2 * 86_400 + 4 * 3600, Language::Pt), "2 d 4 h");
        assert_eq!(span(30, Language::Pt), "1 min");
        let auctions = serde_json::json!([{"buyout_price": 30}, {"buyout_price": 10, "closed": true}, {"buyout_price": 15}, {"buyout_price": 20}]);
        assert_eq!(asking(&auctions), Some((15, 20)));
        assert_eq!(asking(&serde_json::json!([])), None);
    }

    #[test]
    fn every_daily_field_is_named() {
        assert!(SYNDICATES.iter().all(|(_, _, _, field)| field.starts_with("DailyAffiliation")));
        assert_eq!(item_name("/Lotus/Types/Recipes/WarframeRecipes/RhinoPrimeBlueprint", &[], Language::Pt), "Rhino Prime");
    }
}
