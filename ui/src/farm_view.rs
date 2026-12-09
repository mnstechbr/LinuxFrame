//! Farm page: pick any item, resource or currency and see where to get it fastest now.

use crate::{
    catalog::{search_key, Item, Presence, Section},
    design::*,
    farm::{self, Kind, Tables, World, TIERS},
    guide_sources, guides,
    locale::Language,
    profile::{self, block},
    history::{Pace, Price},
    market::Query,
    profile_data::{item_key, Guide, Listing, MarketKind},
    routes,
};
use std::{collections::HashMap, sync::OnceLock};
use eframe::egui::{self, vec2, Color32, CursorIcon, RichText, ScrollArea, Sense, Ui};

#[derive(Clone, PartialEq, Eq)]
pub enum Target {
    /// Canonical id (`item_key`) of a farmable entry.
    Item(String),
    Currency(Currency),
}

#[derive(Default)]
pub struct FarmPage {
    pub search: String,
    pub selected: Option<Target>,
    /// What the history recorded for the selection: (total gained, syncs with a gain).
    pub gains: Option<(Target, Option<Pace>)>,
    pub prefs: Prefs,
    entries: Vec<Entry>,
    entries_key: (usize, Language, u64, usize),
    /// Best (units per minute, amount) of each listed entry, computed when first shown.
    best: HashMap<String, Option<(f64, u64)>>,
    /// Chosen option among the selection's routes (0 = the best one).
    choice: usize,
    choice_for: Option<Target>,
}

/// The player's own premises for the routes, saved between sessions.
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Prefs {
    /// Mission pace: 0 faster than the estimates, 1 as estimated, 2 slower.
    pub pace: u8,
    /// Open relics in a group of 4 sharing the same relic.
    pub group: bool,
    /// Value items at the best buy offer (sells now) instead of the median sell offer.
    pub buy: bool,
    /// Game phase to plan for; `None` detects it from the account.
    pub phase: Option<u8>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { pace: 1, group: false, buy: false, phase: None }
    }
}

impl FarmPage {
    pub fn with(prefs: Prefs) -> Self {
        Self { prefs, ..Default::default() }
    }
}

impl Prefs {
    fn pace_factor(self) -> f64 {
        [0.75, 1., 1.5][usize::from(self.pace.min(2))]
    }
}

/// Phase the account is in, from what it holds: Steel Essence means the Steel Path, Kuva the
/// late game, a stocked inventory the mid game.
fn account_phase(stock: &HashMap<String, u64>) -> u8 {
    let has = |id: &str| stock.get(id).is_some_and(|amount| *amount > 0);
    if has("Lotus/Types/Items/MiscItems/SteelEssence") {
        3
    } else if has("Lotus/Types/Items/MiscItems/Kuva") {
        2
    } else if stock.len() > 300 {
        1
    } else {
        0
    }
}

/// Anything the player can pick: a catalog item, a part of one (Prime parts are not catalog
/// items) or an item that only the drop guides know (Plastids).
pub struct Entry {
    /// Canonical ids, the first one identifies the entry.
    pub ids: Vec<String>,
    pub name: String,
    pub section: Option<Section>,
    pub status: Presence,
    /// A Warframe or weapon built from parts: its plan is the parts' plans.
    pub set: bool,
    search: String,
}

fn entries(items: &[Item], stock: &HashMap<String, u64>, loaded: bool, lang: Language, tables: Option<&Tables>) -> Vec<Entry> {
    let Ok(data) = profile::data() else { return Vec::new() };
    let guide = |ids: &[String]| ids.iter().find_map(|id| data.guides.get(id));
    // Only what has a route: a source in the drop tables, or parts that have one.
    let farmable = |guide: Option<&Guide>| tables.is_none_or(|tables| names(guide, Some(tables)).iter().any(|name| tables.has(name)));
    // Built from parts and not dropping itself (Orokin Cell drops and is also craftable).
    let is_set = |guide: Option<&Guide>| guide.is_some_and(|guide| guide.drops.is_empty() && guide.components.iter()
        .any(|component| component.name == "Blueprint") && guide.components.iter().any(|component| farmable(data.guides.get(&item_key(&component.id)))));
    let status = |id: &str| match stock.get(id) {
        Some(amount) if *amount > 0 => Presence::Owned(*amount),
        _ if loaded => Presence::Missing,
        _ => Presence::Unknown,
    };
    let mut seen = std::collections::HashSet::new();
    let mut names_seen = std::collections::HashSet::new();
    let mut list = Vec::new();
    let mut push = |list: &mut Vec<Entry>, entry: Entry| {
        if names_seen.insert(search_key(&entry.name)) {
            list.push(entry);
        }
    };
    for item in items {
        let ids: Vec<String> = item.ids.iter().map(|id| item_key(id)).collect();
        seen.extend(ids.iter().cloned());
        let found = guide(&ids);
        let set = is_set(found);
        if set || (found.is_some() && farmable(found)) {
            let english = found.and_then(|guide| guide.wiki_title.clone()).unwrap_or_default();
            push(&mut list, Entry { search: search_key(&format!("{} {english}", item.name)), ids, name: item.name.clone(), section: Some(item.section), status: item.status, set });
        }
    }
    for item in items {
        let Some(found) = item.ids.first().and_then(|id| data.guides.get(&item_key(id))) else { continue };
        for component in &found.components {
            let id = item_key(&component.id);
            if seen.insert(id.clone()) && farmable(data.guides.get(&id)) && data.guides.contains_key(&id) {
                let name = format!("{} {}", item.name, profile::component_name(&component.name, lang));
                let english = data.guides.get(&id).and_then(|part| part.drops.iter().find(|drop| !drop.reward.is_empty())).map(|drop| drop.reward.clone()).unwrap_or_default();
                push(&mut list, Entry { search: search_key(&format!("{name} {english}")), name, status: status(&id), ids: vec![id], section: None, set: false });
            }
        }
    }
    for (id, found) in &data.guides {
        if found.drops.is_empty() || id.contains("/ShipDecos/") || id.contains("/StoreItems/") || !seen.insert(id.clone()) || !farmable(Some(found)) {
            continue;
        }
        let Some(name) = found.wiki_title.clone().or_else(|| found.localized_name.clone()) else { continue };
        push(&mut list, Entry { search: search_key(&name), name, status: status(id), ids: vec![id.clone()], section: None, set: false });
    }
    list
}

/// What the page needs from the app.
pub struct View<'a> {
    pub items: &'a [Item],
    /// Account quantity by canonical id, and whether an inventory was loaded.
    pub stock: &'a HashMap<String, u64>,
    pub loaded: bool,
    pub tables: Option<&'a Tables>,
    pub world: Option<&'a World>,
    pub status: String,
    pub lang: Language,
    /// Most valuable tradeable holdings: (name, quantity, unit price).
    pub sell: &'a [(String, u64, f64)],
    /// Cached market prices by slug.
    pub prices: &'a HashMap<String, Price>,
    pub prefs: Prefs,
}

impl View<'_> {
    /// The phase to plan for: the player's choice or the account's.
    fn phase(&self) -> u8 {
        self.prefs.phase.unwrap_or_else(|| account_phase(self.stock))
    }
}

/// The route to show: the one the player clicked, or the best of their phase.
fn chosen_route(page: &FarmPage, view: &View, found: &[Route]) -> usize {
    if page.choice < found.len() {
        return page.choice;
    }
    // Routes that work now come first: a vaulted relic or a closed source is no plan.
    let phase = view.phase();
    let usable = |route: &Route| route.warning.is_none() && route.rate.is_some();
    found.iter().position(|route| route.phase == phase && usable(route))
        .or_else(|| found.iter().position(usable))
        .unwrap_or(0)
}

/// Warframe.market listing of a drop-table name ("Mesa Prime Chassis Blueprint").
fn listing_for(name: &str) -> Option<&'static Listing> {
    static LISTINGS: OnceLock<HashMap<String, &'static Listing>> = OnceLock::new();
    let listings = LISTINGS.get_or_init(|| profile::data().ok().into_iter().flat_map(|data| data.market.values().flatten())
        .filter(|listing| !listing.set && listing.kind == MarketKind::Order)
        .map(|listing| (farm::normalize(listing.english_name.as_deref().unwrap_or(&listing.name)).0, listing)).collect());
    let key = farm::normalize(name).0;
    listings.get(&key).or_else(|| listings.get(key.trim_end_matches(" blueprint"))).copied()
}

/// Median sell price of a drop-table item; Forma (not tradeable) is worth nothing.
fn price_of(name: &str, prices: &HashMap<String, Price>, buy: bool) -> Option<f64> {
    if farm::normalize(name).0.starts_with("forma") {
        return Some(0.);
    }
    let price = prices.get(&listing_for(name)?.slug)?;
    if buy { price.buy } else { price.sell }
}

/// Items to price for the platinum routes: cards of the relics that drop now, then items
/// that drop in missions.
pub fn price_candidates(tables: &Tables) -> Vec<Query> {
    let relic_cards = tables.relics().filter(|(name, _)| tables.relic_minutes(name).is_some())
        .flat_map(|(_, cards)| cards.iter().map(|(card, _)| card.clone()));
    let mission_items = tables.items().filter(|(_, sources)| sources.iter().any(|source| matches!(source.kind, Kind::Mission { .. })))
        .map(|(key, _)| key.clone());
    relic_cards.chain(mission_items).filter_map(|name| listing_for(&name)).map(Query::new).collect()
}

const CURRENCIES: [Currency; 4] = [Currency::Credits, Currency::Platinum, Currency::Endo, Currency::Ducats];

pub fn currency_label(currency: Currency, lang: Language) -> &'static str {
    match currency {
        Currency::Credits => lang.text("Créditos", "Credits"),
        Currency::Platinum => lang.text("Platina", "Platinum"),
        Currency::Endo => "Endo",
        Currency::Ducats => lang.text("Ducados", "Ducats"),
    }
}

/// History keys of a target: item ids, or the balance name of a currency.
pub fn history_keys(target: &Target, items: &[Item]) -> Vec<String> {
    match target {
        Target::Currency(Currency::Credits) => vec!["RegularCredits".into()],
        Target::Currency(Currency::Platinum) => vec!["PremiumCredits".into()],
        Target::Currency(Currency::Endo) => vec!["FusionPoints".into()],
        Target::Currency(Currency::Ducats) => vec!["Lotus/Types/Items/MiscItems/PrimeBucks".into()],
        Target::Item(id) => items.iter().find(|item| item_key(&item.ids[0]) == *id)
            .map_or_else(|| vec![id.clone()], |item| item.ids.iter().map(|id| item_key(id)).collect()),
    }
}

/// Draws the page; returns whether the premises changed (the app saves them).
pub fn show(ui: &mut Ui, page: &mut FarmPage, view: &View) -> bool {
    let lang = view.lang;
    let tables_id = view.tables.map_or(0, |tables| std::ptr::from_ref(tables) as usize);
    let key = (view.items.len(), lang, view.stock.values().sum::<u64>(), tables_id);
    if page.entries_key != key {
        page.entries = entries(view.items, view.stock, view.loaded, lang, view.tables);
        page.entries_key = key;
        page.best.clear();
    }
    if page.choice_for != page.selected {
        page.choice = usize::MAX;
        page.choice_for.clone_from(&page.selected);
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("Farm").font(pixel(37.)));
        ui.add_space(12.);
        let (text, color) = match (view.tables, view.world) {
            (None, _) if !view.status.is_empty() => (view.status.clone(), AMBER),
            (None, _) => (lang.text("Carregando as tabelas de drop…", "Loading the drop tables…").to_owned(), AMBER),
            (Some(_), None) => (lang.text("Tabelas de drop ao vivo", "Live drop tables").to_owned(), MUTED),
            (Some(_), Some(world)) => (format!("{} · {} {}", lang.text("Tabelas de drop ao vivo", "Live drop tables"),
                world.fissures.iter().filter(|fissure| fissure.expiry > farm::now()).count(),
                lang.text("fissuras abertas agora", "fissures open now")), TEAL),
        };
        ui.label(RichText::new(text).size(12.).color(color));
    });
    let changed = premises(ui, page, view);
    ui.add_space(6.);
    let height = ui.available_height();
    let mut action = None;
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(300., height), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(300.);
            picker(ui, page, view);
        });
        ui.add_space(14.);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), height), egui::Layout::top_down(egui::Align::Min), |ui| {
            ScrollArea::vertical().id_salt("farm-detail").auto_shrink(false).show(ui, |ui| {
                ui.set_width(ui.available_width().min(860.));
                action = match page.selected.clone() {
                    None => {
                        intro(ui, lang);
                        None
                    }
                    Some(Target::Currency(currency)) => currency_detail(ui, page, view, currency),
                    Some(Target::Item(id)) => match page.entries.iter().find(|entry| entry.ids[0] == id) {
                        Some(entry) => item_detail(ui, page, view, entry),
                        None => {
                            intro(ui, lang);
                            None
                        }
                    },
                };
            });
        });
    });
    match action {
        Some(Action::Select(target)) => page.selected = Some(target),
        Some(Action::Choose(index)) => page.choice = index,
        None => {}
    }
    changed
}

enum Action {
    Select(Target),
    Choose(usize),
}

fn picker(ui: &mut Ui, page: &mut FarmPage, view: &View) {
    let lang = view.lang;
    ui.add(egui::TextEdit::singleline(&mut page.search).desired_width(300.)
        .hint_text(lang.text("O que você quer farmar?", "What do you want to farm?")));
    ui.add_space(6.);
    let needle = search_key(page.search.trim());
    ScrollArea::vertical().id_salt("farm-picker").auto_shrink(false).show(ui, |ui| {
        ui.set_width(300.);
        for currency in CURRENCIES {
            let label = currency_label(currency, lang);
            let english = currency_label(currency, Language::En);
            if !needle.is_empty() && !search_key(label).contains(&needle) && !search_key(english).contains(&needle) {
                continue;
            }
            let target = Target::Currency(currency);
            if pick_row(ui, page.selected.as_ref() == Some(&target), label, lang.text("moeda", "currency"), |p, at| currency_glyph(p, at, 7., currency)) {
                page.selected = Some(target);
            }
        }
        if view.tables.is_none() {
            ui.label(RichText::new(lang.text("Carregando as tabelas de drop…", "Loading the drop tables…")).size(12.).color(AMBER));
            return;
        }
        if needle.is_empty() {
            return;
        }
        let matches: Vec<usize> = page.entries.iter().enumerate().filter(|(_, entry)| entry.search.contains(&needle))
            .map(|(index, _)| index).take(80).collect();
        let currency_hit = CURRENCIES.iter().any(|currency| search_key(currency_label(*currency, lang)).contains(&needle)
            || search_key(currency_label(*currency, Language::En)).contains(&needle));
        if matches.is_empty() && !currency_hit {
            ui.add_space(6.);
            ui.label(RichText::new(lang.text("Nada farmável com esse nome.", "Nothing farmable by that name.")).size(12.).color(MUTED));
        }
        // Each row's best route costs a full route search; spread them over frames so typing
        // never blocks the window.
        let started = std::time::Instant::now();
        for index in matches {
            let id = page.entries[index].ids[0].clone();
            let best = match page.best.get(&id) {
                Some(best) => Some(*best),
                None if started.elapsed() < std::time::Duration::from_millis(6) => {
                    let entry = &page.entries[index];
                    let guide = profile::data().ok().and_then(|data| entry.ids.iter().find_map(|id| data.guides.get(id)));
                    let best = routes_for(view, &names(guide, view.tables)).first().and_then(|route| route.rate.map(|rate| (rate, route.amount)));
                    page.best.insert(id.clone(), best);
                    Some(best)
                }
                None => {
                    ui.ctx().request_repaint();
                    None
                }
            };
            let entry = &page.entries[index];
            let hint = match best.flatten() {
                Some((rate, amount)) if amount > 1 || rate * 60. >= 2. => format!("≈ {}/h", compact((rate * 60.).round(), lang)),
                Some((rate, _)) => format!("≈ {}", minutes_text(1. / rate, lang)),
                None if best.is_none() => "…".to_owned(),
                None if entry.set => lang.text("conjunto", "set").to_owned(),
                None => String::new(),
            };
            let target = Target::Item(id);
            let section = entry.section.unwrap_or(Section::Resources);
            if pick_row(ui, page.selected.as_ref() == Some(&target), &entry.name, &hint, |p, at| glyph(p, at, 7., section, MUTED)) {
                page.selected = Some(target);
            }
        }
    });
}

fn compact(value: f64, lang: Language) -> String {
    if value >= 10_000. {
        format!("{}{}", lang.number((value / 1000.).round() as u64), lang.text(" mil", "K"))
    } else {
        lang.number(value as u64)
    }
}

fn pick_row(ui: &mut Ui, selected: bool, name: &str, hint: &str, icon: impl FnOnce(&egui::Painter, egui::Pos2)) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
    if selected || response.hovered() {
        panel(ui.painter(), rect, if selected { Color32::from_rgb(67, 37, 96) } else { RAIL }, if selected { TEAL } else { LINE }, 6);
    }
    icon(ui.painter(), egui::pos2(rect.left() + 14., rect.center().y));
    let font = egui::FontId::proportional(13.);
    let room = rect.width() - 40. - if hint.is_empty() { 0. } else { 80. };
    let text = fit(name, room, |text| ui.painter().layout_no_wrap(text.to_owned(), font.clone(), INK).size().x);
    ui.painter().text(egui::pos2(rect.left() + 28., rect.center().y), egui::Align2::LEFT_CENTER, text, font, INK);
    ui.painter().text(egui::pos2(rect.right() - 8., rect.center().y), egui::Align2::RIGHT_CENTER, hint, egui::FontId::proportional(11.), TEAL);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// `name` cut with "…" until `width` says it fits in `room`.
fn fit(name: &str, room: f32, width: impl Fn(&str) -> f32) -> String {
    let mut kept: Vec<char> = name.chars().collect();
    let mut text = name.to_owned();
    while kept.len() > 3 && width(&text) > room {
        kept.pop();
        text = format!("{}…", kept.iter().collect::<String>().trim_end());
    }
    text
}

fn intro(ui: &mut Ui, lang: Language) {
    block(ui, lang.text("Como usar", "How to use"), |ui| {
        for (number, line) in [
            lang.text("Busque à esquerda o que você quer: uma peça, um mod, um recurso, um Warframe inteiro ou uma moeda.", "Search on the left what you want: a part, a mod, a resource, a whole Warframe or a currency."),
            lang.text("Siga o plano: onde ir, o que fazer e o que esperar.", "Follow the plan: where to go, what to do and what to expect."),
            lang.text("Jogue normalmente: o gravador registra o que você coletou.", "Play as usual: the recorder keeps what you collected."),
        ].into_iter().enumerate() {
            step(ui, number + 1, line);
        }
    });
}

/// Names of an item in the drop tables: its English name (and blueprint), or the reward names
/// its embedded guide lists.
fn names(guide: Option<&Guide>, tables: Option<&Tables>) -> Vec<String> {
    let Some(guide) = guide else { return Vec::new() };
    let mut names: Vec<String> = guide.wiki_title.iter().flat_map(|title| [title.clone(), format!("{title} Blueprint")]).collect();
    let known = tables.is_some_and(|tables| names.iter().any(|name| tables.has(name)));
    if !known {
        names.extend(guide.drops.iter().map(|drop| drop.reward.clone()).filter(|reward| !reward.is_empty()));
        names.extend(guide.localized_name.clone());
    }
    names.sort();
    names.dedup();
    names
}

/// One way to farm, written as a plan.
struct Route {
    place: String,
    how: String,
    chance: f64,
    amount: u64,
    /// Expected units per minute, when the time can be estimated.
    rate: Option<f64>,
    /// What one try is: a mission, a relic, a kill.
    unit: &'static str,
    /// Enemy drops: boosters and loot abilities apply.
    loot: bool,
    steps: Vec<String>,
    warning: Option<String>,
    also: Option<String>,
    phase: u8,
    /// From community guides (research), not from the drop tables.
    guide: bool,
    link: Option<String>,
    /// For a relic route: the relic's name and every place it drops (empty when vaulted).
    relic: Option<(String, Vec<String>)>,
}

fn rotation_text(rotation: Option<char>, lang: Language) -> String {
    rotation.map(|letter| format!(" · {} {letter}", lang.text("rotação", "rotation"))).unwrap_or_default()
}

/// When an endless mission pays the reward of rotation `letter` (A, A, B, C every 4 rewards).
fn reward_moment(mode: &str, letter: char, lang: Language) -> Option<&'static str> {
    let pt = lang == Language::Pt;
    Some(match (mode, letter) {
        ("Survival", 'A') => if pt { "nos minutos 5 e 10" } else { "at minutes 5 and 10" },
        ("Survival", 'B') => if pt { "no minuto 15" } else { "at minute 15" },
        ("Survival", _) => if pt { "no minuto 20" } else { "at minute 20" },
        ("Defense", 'A') => if pt { "nas ondas 5 e 10" } else { "at waves 5 and 10" },
        ("Defense", 'B') => if pt { "na onda 15" } else { "at wave 15" },
        ("Defense", _) => if pt { "na onda 20" } else { "at wave 20" },
        ("Excavation", 'A') => if pt { "nas escavadoras 1 e 2" } else { "at excavators 1 and 2" },
        ("Excavation", 'B') => if pt { "na 3ª escavadora" } else { "at the 3rd excavator" },
        ("Excavation", _) => if pt { "na 4ª escavadora" } else { "at the 4th excavator" },
        ("Interception" | "Disruption", 'A') => if pt { "nas rodadas 1 e 2" } else { "at rounds 1 and 2" },
        ("Interception" | "Disruption", 'B') => if pt { "na rodada 3" } else { "at round 3" },
        ("Interception" | "Disruption", _) => if pt { "na rodada 4" } else { "at round 4" },
        ("Caches", 'A') => if pt { "no 1º esconderijo encontrado" } else { "at the 1st cache found" },
        ("Caches", 'B') => if pt { "no 2º esconderijo encontrado" } else { "at the 2nd cache found" },
        ("Caches", _) => if pt { "no 3º esconderijo encontrado" } else { "at the 3rd cache found" },
        _ => return None,
    })
}

fn mission_step(mode: &str, rotation: Option<char>, lang: Language) -> String {
    match rotation.and_then(|letter| Some((letter, reward_moment(mode, letter, lang)?))) {
        Some((letter, moment)) if mode == "Caches" => format!("{} {letter} {moment}.", lang.text("Procure os esconderijos: a recompensa", "Look for the caches: reward")),
        Some((letter, moment)) => format!("{} {letter} {moment}{}", lang.text("A recompensa", "Reward"),
            lang.text(" e repete a cada 4 recompensas. Fique pelo menos até lá.", " and repeats every 4 rewards. Stay at least that long.")),
        None => lang.text("Termine a missão: a recompensa sai no fim.", "Finish the mission: the reward comes at the end.").to_owned(),
    }
}

/// Relic copies the account owns, per refinement, matched by tier and code in the item name.
pub(crate) fn owned_relics(items: &[Item], relic: &str) -> [u64; 4] {
    let mut owned = [0; 4];
    let parts: Vec<String> = relic.split_whitespace().map(search_key).collect();
    for item in items.iter().filter(|item| item.section == Section::Relics) {
        let words: Vec<String> = item.name.split_whitespace().map(search_key).collect();
        if parts.iter().all(|part| words.contains(part)) {
            for (refinement, presence) in &item.refinements {
                if let (Some(slot), Presence::Owned(amount)) = (owned.get_mut(*refinement), presence) {
                    *slot += amount;
                }
            }
        }
    }
    owned
}

fn mission_place(planet: &str, node: &str, lang: Language) -> String {
    let mission = guides::sources().missions.get(&guide_sources::key(node)).filter(|mission| mission.planet.eq_ignore_ascii_case(planet));
    let (name, planet) = match (mission, lang) {
        (Some(mission), Language::Pt) => (mission.name_pt.clone(), mission.planet_pt.clone()),
        _ => (node.to_owned(), guides::entity_name(planet, lang).to_owned()),
    };
    format!("{} ({planet})", name.split(" (").next().unwrap_or(&name))
}

/// Game phase of a route: 0 early, 1 mid, 2 late, 3 endgame and beyond.
pub const PHASES: usize = 4;

fn phase_label(phase: u8, lang: Language) -> &'static str {
    match phase {
        0 => lang.text("Início", "Early game"),
        1 => lang.text("Meio", "Mid game"),
        2 => lang.text("Fim de jogo", "Late game"),
        _ => lang.text("Fim do fim", "Endgame+"),
    }
}

fn phase_hint(phase: u8, lang: Language) -> &'static str {
    match phase {
        0 => lang.text("Mercúrio a Marte", "Mercury to Mars"),
        1 => lang.text("Fobos a Netuno, Lua, Deimos", "Phobos to Neptune, Lua, Deimos"),
        2 => lang.text("Plutão em diante, Void, Kuva, Zariman, Railjack", "Pluto onwards, Void, Kuva, Zariman, Railjack"),
        _ => lang.text("Caminho de Aço, Arbitragem, Arquimédea, nível 100+", "Steel Path, Arbitrations, Archimedea, level 100+"),
    }
}

/// Phase of a star-chart planet, by its enemy levels (progression order of the star chart).
fn planet_phase(planet: &str) -> u8 {
    match planet {
        "Mercury" | "Venus" | "Earth" | "Mars" => 0,
        "Phobos" | "Ceres" | "Jupiter" | "Europa" | "Saturn" | "Uranus" | "Neptune" | "Lua" | "Deimos" => 1,
        _ => 2,
    }
}

/// Phase of a bounty by its lowest enemy level ("Level 95 - 100 …").
fn level_phase(name: &str) -> u8 {
    let level = name.split_whitespace().find_map(|word| word.parse::<u32>().ok()).unwrap_or(0);
    match level {
        0..=24 => 0,
        25..=49 => 1,
        50..=99 => 2,
        _ => 3,
    }
}

fn activity_phase(name: &str) -> u8 {
    let hard = ["Steel Path", "Arbitrations", "Archimedea", "Nightmare", "Descendia"];
    if hard.iter().any(|word| name.contains(word)) {
        3
    } else if let Some(planet) = name.strip_prefix("Void Storm (").and_then(|rest| rest.strip_suffix(')')) {
        planet_phase(planet).max(1)
    } else if name.contains("Granum") || name.contains("Hallowed") {
        1
    } else {
        2
    }
}

fn routes_for(view: &View, names: &[String]) -> Vec<Route> {
    let Some(tables) = view.tables else { return Vec::new() };
    let lang = view.lang;
    let now = view.world.map_or_else(farm::now, |world| world.time.max(farm::now()));
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    // Rewards of one mission at several rotations add up: (planet, node, mode) → [(rotation, chance, amount)].
    let mut missions: Vec<((String, String, String), Vec<(Option<char>, f64, u64)>, String)> = Vec::new();
    for name in names {
        for source in tables.sources(std::slice::from_ref(name)) {
            if !seen.insert(format!("{:?}{}", source.kind, source.amount)) {
                continue;
            }
            let (chance, amount) = (source.chance, source.amount);
            let route = match &source.kind {
                Kind::Mission { planet, node, mode, rotation } => {
                    let key = (planet.clone(), node.clone(), mode.clone());
                    match missions.iter_mut().find(|(other, _, _)| *other == key) {
                        Some((_, rewards, _)) => rewards.push((*rotation, chance, amount)),
                        None => missions.push((key, vec![(*rotation, chance, amount)], name.clone())),
                    }
                    continue;
                }
                Kind::Relic { name: relic } => relic_route(view, tables, relic, name, now),
                Kind::Enemy { name: enemy } => {
                    let known = guides::sources().enemies.get(&guide_sources::key(enemy));
                    let shown = guides::entity_name(enemy, lang).to_owned();
                    let mut steps = vec![format!("{} {shown}.", lang.text("Mate", "Kill"))];
                    let mut phase = 1;
                    if let Some(known) = known.filter(|known| !known.missions.is_empty() || !known.planets.is_empty()) {
                        phase = known.planets.iter().map(|planet| planet_phase(planet)).min().unwrap_or(1);
                        let places: Vec<&str> = if known.missions.is_empty() { known.planets.iter().map(|planet| guides::entity_name(planet, lang)).take(4).collect() }
                            else { known.missions.iter().map(String::as_str).take(3).collect() };
                        steps.push(format!("{} {}.", lang.text("Aparece em:", "Found in:"), places.join(", ")));
                    }
                    Route { place: shown, how: lang.text("drop de inimigo", "enemy drop").to_owned(), chance, amount, rate: None,
                        unit: lang.text("abate", "kill"), loot: true, steps, warning: None, also: None, phase, guide: false, link: None, relic: None }
                }
                Kind::Bounty { name: bounty, stage, rotation } => Route {
                    place: bounty_name(bounty, lang), how: format!("{}{}", stage_name(stage, lang), rotation_text(*rotation, lang)),
                    steps: vec![format!("{} {}.", lang.text("Pegue a", "Take the"), bounty_name(bounty, lang)),
                        format!("{} {}.", lang.text("A recompensa sai na", "The reward comes at"), stage_name(stage, lang))],
                    chance, amount, rate: Some(chance * amount as f64 / routes::BOUNTY_MINUTES), unit: lang.text("missão", "bounty"),
                    loot: false, warning: None, also: None, phase: level_phase(bounty), guide: false, link: None, relic: None,
                },
                Kind::Activity { name: activity, rotation } => {
                    let place = match activity.as_str() { "Arbitrations" => lang.text("Arbitragens", "Arbitrations").to_owned(), "Sortie" => lang.text("Surtida", "Sortie").to_owned(), _ => activity.clone() };
                    Route { steps: vec![format!("{} {place}{}.", lang.text("Faça", "Play"), rotation_text(*rotation, lang))], place,
                        how: lang.text("atividade", "activity").to_owned(), chance, amount, rate: None, unit: lang.text("recompensa", "reward"),
                        loot: false, warning: None, also: None, phase: activity_phase(activity), guide: false, link: None, relic: None }
                }
                Kind::Syndicate { name: syndicate, standing } => Route {
                    place: format!("{} {syndicate}", lang.text("Sindicato", "Syndicate")), how: lang.text("troca por reputação", "standing trade").to_owned(),
                    steps: vec![format!("{} {} {} {syndicate} {}.", lang.text("Junte", "Earn"), lang.number(*standing), lang.text("de reputação com", "standing with"),
                        lang.text("e troque no sindicato", "and trade at the syndicate"))],
                    chance, amount, rate: None, unit: lang.text("troca", "trade"), loot: false, warning: None, also: None, phase: 1, guide: false, link: None, relic: None,
                },
            };
            found.push(route);
        }
    }
    for ((planet, node, mode), mut rewards, name) in missions {
        rewards.sort_by_key(|(rotation, _, _)| *rotation);
        let rate: Option<f64> = rewards.iter().map(|(rotation, chance, amount)| routes::mission_rate(&mode, *rotation, *chance, *amount as f64)).sum();
        let (_, chance, amount) = *rewards.iter().max_by(|a, b| (a.1 * a.2 as f64).total_cmp(&(b.1 * b.2 as f64))).unwrap_or(&(None, 0., 1));
        let place = mission_place(&planet, &node, lang);
        let mut letters: Vec<String> = rewards.iter().filter_map(|(rotation, _, _)| rotation.map(String::from)).collect();
        letters.dedup();
        let how = match letters.len() {
            0 => mode_name(&mode, lang).to_owned(),
            1 => format!("{}{}", mode_name(&mode, lang), rotation_text(rewards[0].0, lang)),
            _ => format!("{} · {} {}", mode_name(&mode, lang), lang.text("rotações", "rotations"), letters.join(", ")),
        };
        let mut steps = vec![format!("{} {place}: {}.", lang.text("Vá para", "Go to"), mode_name(&mode, lang))];
        if letters.len() > 1 {
            let pays: Vec<String> = rewards.iter().map(|(rotation, chance, amount)| format!("{} ×{}{}", rotation.map(String::from).unwrap_or_default(),
                compact(*amount as f64, lang),
                if *chance < 0.999 { format!(" ({})", percent(*chance, lang)) } else { String::new() })).collect();
            steps.push(format!("{} {}. {}", lang.text("Toda rotação paga:", "Every rotation pays:"), pays.join(" · "),
                lang.text("O ciclo é A, A, B, C: quanto mais tempo, mais recompensas.", "The cycle is A, A, B, C: the longer you stay, the more rewards.")));
        } else {
            steps.push(mission_step(&mode, rewards[0].0, lang));
        }
        found.push(Route { steps, how, place, chance, amount, rate, unit: lang.text("recompensa", "reward"), loot: false, warning: None,
            also: also_here(tables, &planet, &node, &name, lang), phase: planet_phase(&planet), guide: false, link: None, relic: None });
    }
    // The player's pace stretches or shrinks the estimated mission times.
    for route in found.iter_mut().filter(|route| !route.guide) {
        route.rate = route.rate.map(|rate| rate / view.prefs.pace_factor());
    }
    sort_routes(&mut found);
    found
}

/// Timed routes first (fastest first), then by chance; vaulted relics last; one per place.
fn sort_routes(found: &mut Vec<Route>) {
    found.sort_by(|a, b| (a.rate.is_none(), a.warning.is_some(), !a.guide).cmp(&(b.rate.is_none(), b.warning.is_some(), !b.guide))
        .then_with(|| b.rate.unwrap_or(0.).total_cmp(&a.rate.unwrap_or(0.)))
        .then_with(|| (b.chance * b.amount as f64).total_cmp(&(a.chance * a.amount as f64))));
    let mut places = std::collections::HashSet::new();
    found.retain(|route| places.insert(route.place.clone()));
}

#[derive(serde::Deserialize)]
struct GuideRoute {
    phase: u8,
    place: [String; 2],
    how: [String; 2],
    per_run: Option<f64>,
    minutes: Option<f64>,
    per_hour: Option<f64>,
    steps: Vec<[String; 2]>,
    source: Option<String>,
}

/// Farms the drop tables do not cover, from community guides (`assets/farm-guides.json`), for a
/// currency ("credits") or an item's English name. `loot`: enemy drops, boosters apply.
fn guide_routes(key: &str, lang: Language, loot: bool) -> Vec<Route> {
    static GUIDES: OnceLock<HashMap<String, Vec<GuideRoute>>> = OnceLock::new();
    let guides = GUIDES.get_or_init(|| {
        let all: HashMap<String, serde_json::Value> = serde_json::from_str(include_str!("../assets/farm-guides.json")).unwrap_or_default();
        all.into_iter().filter_map(|(key, value)| Some((key, serde_json::from_value(value).ok()?))).collect()
    });
    let pick = |text: &[String; 2]| if lang == Language::Pt { text[0].clone() } else { text[1].clone() };
    guides.get(&key.to_lowercase()).into_iter().flatten().map(|guide| {
        let rate = guide.per_hour.map(|hour| hour / 60.)
            .or_else(|| Some(guide.per_run? / (guide.minutes? + routes::OVERHEAD)));
        Route {
            place: pick(&guide.place), how: pick(&guide.how), chance: 1., amount: guide.per_run.map_or(0, |amount| amount as u64), rate,
            unit: lang.text("partida", "run"), loot, steps: guide.steps.iter().map(pick).collect(), warning: None, also: None,
            phase: guide.phase.min(3), guide: true, link: guide.source.clone(), relic: None,
        }
    }).collect()
}

/// One card per game phase with its best route; the chosen route's plan below, then the other
/// routes of the same phase.
fn phased(ui: &mut Ui, view: &View, found: &[Route], chosen: usize, resource: bool, mod_item: bool) -> Option<Action> {
    let lang = view.lang;
    let mut action = None;
    let best: Vec<(u8, usize)> = (0..PHASES as u8).filter_map(|phase| Some((phase, found.iter().position(|route| route.phase == phase)?))).collect();
    let current = found[chosen].phase;
    ui.label(RichText::new(lang.text("Por fase do jogo", "By game phase")).font(pixel(18.)).color(INK));
    ui.columns(best.len().max(1), |columns| {
        for ((phase, index), ui) in best.iter().zip(columns.iter_mut()) {
            let route = &found[*index];
            let selected = *phase == current;
            let response = egui::Frame::new().fill(if selected { Color32::from_rgb(67, 37, 96) } else { RAIL })
                .stroke(egui::Stroke::new(1.0_f32, if selected { TEAL } else { LINE })).corner_radius(8).inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(phase_label(*phase, lang)).font(pixel(14.)).color(TEAL));
                    ui.label(RichText::new(phase_hint(*phase, lang)).size(10.).color(SOFT));
                    ui.add(egui::Label::new(RichText::new(&route.place).size(13.).strong().color(INK)).truncate());
                    ui.label(RichText::new(pace_text(route, lang)).size(12.).color(if route.warning.is_some() { AMBER } else { BLUE }));
                }).response.interact(Sense::click());
            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                action = Some(Action::Choose(*index));
            }
        }
    });
    ui.add_space(6.);
    let title = format!("{} · {}", if current == view.phase() { lang.text("Seu melhor plano", "Your best plan") } else { lang.text("Plano", "Plan") }, phase_label(current, lang));
    plan_card(ui, lang, &found[chosen], &title, resource && found[chosen].loot, mod_item);
    if let Some(other) = alternatives(ui, lang, found, chosen) {
        action = Some(other);
    }
    action
}

fn pace_text(route: &Route, lang: Language) -> String {
    match route.rate {
        Some(rate) if route.amount > 1 || rate * 60. >= 2. => format!("≈ {}/h", compact((rate * 60.).round(), lang)),
        Some(rate) => format!("≈ {} {}", minutes_text(1. / rate, lang), lang.text("cada", "each")),
        None if route.guide => lang.text("varia com o grupo", "varies with the squad").to_owned(),
        None => format!("{} {} {}", percent(route.chance, lang), lang.text("por", "per"), route.unit),
    }
}

/// What else the same mission gives, most likely first: you farm it along the way.
fn also_here(tables: &Tables, planet: &str, node: &str, item: &str, lang: Language) -> Option<String> {
    let key = farm::normalize(item).0;
    let mut rewards: Vec<&(Option<char>, String, f64)> = tables.mission_rewards(planet, node).iter()
        .filter(|(_, name, _)| farm::normalize(name).0 != key).collect();
    rewards.sort_by(|a, b| b.2.total_cmp(&a.2));
    let mut seen = std::collections::HashSet::new();
    let names: Vec<String> = rewards.into_iter().filter(|(_, name, _)| seen.insert(name.clone())).take(4)
        .map(|(_, name, chance)| format!("{name} {}", percent(*chance, lang))).collect();
    (!names.is_empty()).then(|| names.join(" · "))
}

/// The fissure to open a relic of `tier` in: a normal one with a known node, soonest to close.
fn fissure_step(view: &View, tier: usize, now: i64) -> (String, bool) {
    let lang = view.lang;
    let Some(world) = view.world else {
        return (format!("{} {}.", lang.text("Abra a relíquia numa fissura", "Open the relic in a"), TIERS[tier]), true);
    };
    let open = world.fissures(tier, now);
    let pick = open.iter().find(|fissure| !fissure.hard && farm::node_name(&fissure.node).is_some())
        .or_else(|| open.iter().find(|fissure| farm::node_name(&fissure.node).is_some())).or(open.first());
    match pick {
        Some(fissure) => {
            let place = farm::node_name(&fissure.node).map_or_else(|| "Railjack".to_owned(), |(name, planet)| format!("{name} ({planet})"));
            (format!("{} {}: {} {} {place}{} · {} {}{}.", lang.text("Abra numa fissura", "Open it in a"), TIERS[tier],
                farm::mission_type(&fissure.mission, lang == Language::Pt), lang.text("em", "at"),
                if fissure.hard { lang.text(" (Caminho de Aço)", " (Steel Path)") } else { "" },
                lang.text("fecha em", "closes in"), minutes_text((fissure.expiry - now) as f64 / 60., lang),
                if open.len() > 1 { format!(" ({} {} {})", lang.text("mais", "plus"), open.len() - 1, lang.text("abertas", "open")) } else { String::new() }), true)
        }
        None => (format!("{} {} {}", lang.text("Nenhuma fissura", "No"), TIERS[tier],
            lang.text("aberta agora: elas trocam a cada hora, volte em breve.", "fissure open now: they rotate every hour, check back soon.")), false),
    }
}

fn relic_route(view: &View, tables: &Tables, relic: &str, item: &str, now: i64) -> Route {
    let lang = view.lang;
    let chances = tables.relic_chances(relic, item);
    let owned = owned_relics(view.items, relic);
    let place = tables.relic_place(relic);
    let tier = TIERS.iter().position(|tier| relic.starts_with(tier)).unwrap_or(0);
    let shown = guides::location_text(&format!("{relic} Relic"), lang);
    // The owned refinement with the best chance for this item (refining lowers common parts).
    let best_owned = (0..4).rev().filter(|state| owned[*state] > 0 && chances[*state] > 0.)
        .max_by(|a, b| chances[*a].total_cmp(&chances[*b]));
    // In a group of 4 opening the same relic, everyone may take the best card.
    let share = |chance: f64| if view.prefs.group { routes::at_least_one(chance, 4) } else { chance };
    let rate = match (best_owned, place) {
        (Some(state), _) => Some(share(chances[state]) / routes::FISSURE_MINUTES),
        (None, Some((minutes, _))) => Some(share(chances[0]) / (minutes + routes::FISSURE_MINUTES)),
        (None, None) => None,
    };
    let mut steps = Vec::new();
    let mut warning = None;
    // Every place the relic drops, fastest missions first, so the player knows how to get more.
    let places = relic_places(tables, relic, lang);
    let others = |skip: usize| places.iter().skip(skip).take(3).cloned().collect::<Vec<_>>().join("; ");
    match (best_owned, place) {
        (Some(state), _) => {
            steps.push(format!("{} {shown} {} ({} {}).", lang.text("Use a", "Use the"), lang.text("que você já tem", "you already have"),
                owned[state], refinement(state, lang)));
            if places.is_empty() {
                steps.push(lang.text("Para ter mais: esta relíquia está no cofre e não cai em missões agora. Só pelo Ressurgimento Prime (Varzia, quando ela voltar) ou trocando com jogadores.",
                    "To get more: this relic is vaulted and does not drop now. Only via Prime Resurgence (Varzia, when it returns) or trading.").to_owned());
            } else {
                steps.push(format!("{} {}.", lang.text("Para ter mais desta relíquia:", "To get more of this relic:"), others(0)));
            }
        }
        (None, Some((minutes, source))) => if let Kind::Mission { planet, node, mode, rotation } = &source.kind {
            steps.push(format!("{} {shown} {} {}: {}, ≈ {} {}.", lang.text("Farme a", "Farm the"), lang.text("em", "at"), mission_place(planet, node, lang),
                mode_name(mode, lang), minutes_text(minutes, lang), lang.text("por relíquia", "per relic")));
            if let Some(letter) = rotation.and_then(|letter| reward_moment(mode, letter, lang).map(|moment| (letter, moment))) {
                steps.push(format!("{} {} {}.", lang.text("A relíquia é da rotação", "The relic is rotation"), letter.0, letter.1));
            }
            if places.len() > 1 {
                steps.push(format!("{} {}.", lang.text("Também cai em:", "Also drops at:"), others(1)));
            }
        },
        (None, None) if !places.is_empty() => steps.push(format!("{} {shown} {}: {}.", lang.text("Farme a", "Farm the"), lang.text("em", "at"), others(0))),
        (None, None) => warning = Some(lang.text(
            "Relíquia no cofre: não cai mais em missões. Só com o Ressurgimento Prime (Varzia) ou comprando a peça de outro jogador.",
            "Vaulted relic: it no longer drops. Only via Prime Resurgence (Varzia) or buying the part from another player.").to_owned()),
    }
    if warning.is_none() {
        let (text, open) = fissure_step(view, tier, now);
        steps.push(text);
        if !open {
            warning = Some(steps.pop().unwrap_or_default());
        }
        let refine = if chances[3] > chances[0] {
            format!("{} {} {} {}. {} {}.", lang.text("Dica: refinada para Radiante (100 Traços do Void) a chance sobe de", "Tip: refined to Radiant (100 Void Traces) the chance goes from"),
                percent(chances[0], lang), lang.text("para", "to"), percent(chances[3], lang),
                lang.text("Em grupo de 4 com radiantes:", "In a group of 4 with radiants:"), percent(routes::at_least_one(chances[3], 4), lang))
        } else {
            format!("{} {} {} {}.", lang.text("Não refine: para esta peça comum a chance cai de", "Do not refine: for this common part the chance drops from"),
                percent(chances[0], lang), lang.text("para", "to"), percent(chances[3], lang))
        };
        steps.push(refine);
    }
    // Lith fissures are early, Meso and Neo mid, Axi late, Requiem beyond; farming the relic
    // also needs its mission.
    let tier_phase = match tier { 0 => 0, 1 | 2 | 5 => 1, 3 => 2, _ => 3 };
    let place_phase = match place.map(|(_, source)| &source.kind) {
        Some(Kind::Mission { planet, .. }) if best_owned.is_none() => planet_phase(planet),
        _ => 0,
    };
    Route { place: shown.clone(), how: format!("{} {}", lang.text("relíquia", "relic"), TIERS[tier]), chance: share(best_owned.map_or(chances[0], |state| chances[state])),
        amount: 1, rate, unit: if view.prefs.group { lang.text("rodada em grupo", "group round") } else { lang.text("relíquia", "relic") },
        loot: false, steps, warning, also: None, phase: tier_phase.max(place_phase), guide: false, link: None, relic: Some((shown, places)) }
}

/// Where a relic drops, in words: missions by expected minutes per relic, then bounties and activities.
fn relic_places(tables: &Tables, relic: &str, lang: Language) -> Vec<String> {
    let mut places: Vec<(f64, String)> = tables.relic_sources(relic).iter().filter_map(|source| match &source.kind {
        Kind::Mission { planet, node, mode, rotation } => {
            let minutes = 1. / routes::mission_rate(mode, *rotation, source.chance, source.amount as f64)?;
            Some((minutes, format!("{}, {}{} (≈ {} {})", mission_place(planet, node, lang), mode_name(mode, lang), rotation_text(*rotation, lang),
                minutes_text(minutes, lang), lang.text("por relíquia", "per relic"))))
        }
        Kind::Bounty { name, stage, .. } => Some((f64::MAX / 2., format!("{}, {}", bounty_name(name, lang), stage_name(stage, lang)))),
        Kind::Activity { name, rotation } => Some((f64::MAX, format!("{}{}", name, rotation_text(*rotation, lang)))),
        _ => None,
    }).collect();
    places.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut seen = std::collections::HashSet::new();
    places.into_iter().map(|(_, text)| text).filter(|text| seen.insert(text.clone())).collect()
}

fn refinement(state: usize, lang: Language) -> &'static str {
    match state {
        0 => lang.text("intactas", "intact"),
        1 => lang.text("excepcionais", "exceptional"),
        2 => lang.text("impecáveis", "flawless"),
        _ => lang.text("radiantes", "radiant"),
    }
}

fn step(ui: &mut Ui, number: usize, text: &str) {
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(22., 22.), Sense::hover());
        ui.painter().circle_filled(rect.center(), 10., Color32::from_rgb(67, 37, 96));
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, number.to_string(), pixel(12.), TEAL);
        ui.add(egui::Label::new(RichText::new(text).size(14.).color(INK)).wrap());
    });
}

fn tile(ui: &mut Ui, caption: &str, value: &str, note: &str) {
    egui::Frame::new().fill(Color32::from_rgb(36, 22, 58)).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(caption).size(11.).color(SOFT));
        ui.label(RichText::new(value).font(mono(20.)).color(INK));
        ui.label(RichText::new(note).size(11.).color(MUTED));
    });
}

const METHOD_PT: &str = "Chances das tabelas de drop oficiais. Tempo estimado: Sobrevivência 5 min por recompensa, Defesa 4, Interceptação e Disrupção 3, Escavação 2 por escavadora, missões curtas 2 a 5 min + 1,5 min de carregamento, fissura 5 min, missão de recompensa 20 min. Recompensas das missões sem fim: A, A, B, C.";
const METHOD_EN: &str = "Chances from the official drop tables. Estimated time: Survival 5 min per reward, Defense 4, Interception and Disruption 3, Excavation 2 per excavator, short missions 2 to 5 min + 1.5 min loading, fissure 5 min, bounty 20 min. Endless mission rewards: A, A, B, C.";

fn plan_card(ui: &mut Ui, lang: Language, route: &Route, title: &str, resource: bool, mod_item: bool) {
    block(ui, title, |ui| {
        // A relic's name opens where to farm the relic itself.
        let open_id = egui::Id::new(("onde-farmar-reliquia", &route.place));
        let mut open = ui.data(|data| data.get_temp::<bool>(open_id).unwrap_or(false));
        ui.horizontal_wrapped(|ui| {
            let name = ui.add(egui::Label::new(RichText::new(&route.place).font(pixel(18.)).color(TEAL)).sense(egui::Sense::click()));
            if route.relic.is_some() {
                if name.on_hover_text(lang.text("Onde farmar esta relíquia", "Where to farm this relic")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    open = !open;
                }
            }
            ui.label(RichText::new(&route.how).size(12.).color(MUTED));
        });
        if let Some((relic, places)) = &route.relic {
            let toggle = ui.add(egui::Label::new(RichText::new(format!("{} {relic}", if open { lang.text("Ocultar onde farmar a", "Hide where to farm the") } else { lang.text("Ver onde farmar a", "See where to farm the") }))
                .size(12.).color(TEAL)).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
            if toggle.clicked() {
                open = !open;
            }
            if open {
                if places.is_empty() {
                    ui.label(RichText::new(lang.text("No cofre: não cai em nenhuma missão agora. Só pelo Ressurgimento Prime (Varzia) ou trocando com jogadores.",
                        "Vaulted: it drops in no mission now. Only via Prime Resurgence (Varzia) or trading.")).size(12.).color(AMBER));
                }
                for place in places {
                    ui.label(RichText::new(format!("• {place}")).size(12.).color(INK));
                }
            }
            ui.data_mut(|data| data.insert_temp(open_id, open));
        }
        ui.add_space(4.);
        for (index, text) in route.steps.iter().enumerate() {
            step(ui, index + 1, text);
        }
        if let Some(warning) = &route.warning {
            ui.label(RichText::new(warning).size(13.).color(AMBER));
        }
        ui.add_space(4.);
        ui.columns(3, |columns| {
            if route.guide {
                tile(&mut columns[0], lang.text("Fonte", "Source"), lang.text("guia", "guide"), lang.text("comunidade, fora das tabelas", "community, outside the tables"));
            } else {
                let chance = if route.amount > 1 { format!("{} ×{}", percent(route.chance, lang), compact(route.amount as f64, lang)) } else { percent(route.chance, lang) };
                tile(&mut columns[0], lang.text("Chance", "Chance"), &chance, &format!("{} {}", lang.text("por", "per"), route.unit));
            }
            match routes::tries_for(route.chance, 0.9).filter(|_| route.amount == 1) {
                Some(tries) => tile(&mut columns[1], lang.text("Para ter 90% de chance", "For 90% odds"), &lang.number(u64::from(tries)), &format!("{} {}", route.unit, lang.text("(tentativas)", "(tries)"))),
                None if route.amount == 0 => tile(&mut columns[1], lang.text("Quantidade", "Amount"), "—", lang.text("o guia não informa", "the guide does not say")),
                None => tile(&mut columns[1], lang.text("Quantidade", "Amount"), &format!("×{}", compact(route.amount as f64, lang)), lang.text("por vez que cai", "each time it drops")),
            }
            match route.rate {
                Some(rate) if route.amount > 1 || rate * 60. >= 2. => tile(&mut columns[2], lang.text("Ritmo esperado", "Expected pace"),
                    &compact((rate * 60.).round(), lang), lang.text("por hora", "per hour")),
                Some(rate) => tile(&mut columns[2], lang.text("Tempo esperado", "Expected time"), &minutes_text(1. / rate, lang), lang.text("por unidade", "per unit")),
                None => tile(&mut columns[2], lang.text("Tempo esperado", "Expected time"), "—", if route.guide { lang.text("varia com o grupo", "varies with the squad") }
                    else { lang.text("depende de quantos inimigos aparecem", "depends on how many enemies spawn") }),
            }
        });
        if let Some(also) = &route.also {
            ui.label(RichText::new(format!("{} {also}", lang.text("Cai junto:", "Also drops:"))).size(12.).color(SOFT));
        }
        if route.guide {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(lang.text("Valores de guias da comunidade, não das tabelas de drop; variam com o grupo e os boosters.",
                    "Values from community guides, not the drop tables; they vary with the squad and boosters.")).size(11.).color(SOFT));
                if let Some(link) = &route.link {
                    ui.hyperlink_to(RichText::new(lang.text("ver guia", "see guide")).size(11.).color(TEAL), link);
                }
            });
        }
        if route.loot || resource {
            boosters(ui, lang, resource, mod_item, false);
        }
        ui.label(RichText::new(lang.text("(?) como calculamos", "(?) how we calculate")).size(11.).color(SOFT))
            .on_hover_text(if lang == Language::Pt { METHOD_PT } else { METHOD_EN });
    });
}

/// Other routes, one line each; a click shows that plan.
fn alternatives(ui: &mut Ui, lang: Language, routes: &[Route], chosen: usize) -> Option<Action> {
    let mut action = None;
    let phase = routes[chosen].phase;
    let others: Vec<(usize, &Route)> = routes.iter().enumerate().filter(|(index, route)| *index != chosen && route.phase == phase).take(3).collect();
    if others.is_empty() {
        return None;
    }
    block(ui, &format!("{} · {}", lang.text("Outras opções", "Other options"), phase_label(phase, lang)), |ui| {
        for (index, route) in others {
            let pace = pace_text(route, lang);
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
            if response.hovered() {
                panel(ui.painter(), rect, RAIL, LINE, 6);
            }
            let p = ui.painter();
            p.text(egui::pos2(rect.left() + 8., rect.center().y), egui::Align2::LEFT_CENTER, &route.place, egui::FontId::proportional(13.), INK);
            p.text(egui::pos2(rect.left() + rect.width() * 0.48, rect.center().y), egui::Align2::LEFT_CENTER, &route.how, egui::FontId::proportional(12.), MUTED);
            p.text(egui::pos2(rect.right() - 8., rect.center().y), egui::Align2::RIGHT_CENTER, pace,
                egui::FontId::proportional(12.), if route.warning.is_some() { AMBER } else { BLUE });
            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                action = Some(Action::Choose(index));
            }
        }
    });
    action
}

/// Boosters and abilities that change enemy drops: resource ones for resources, the mod
/// booster for mods, loot abilities for both.
fn boosters(ui: &mut Ui, lang: Language, resource: bool, mod_item: bool, credits: bool) {
    let mut list = Vec::new();
    if credits {
        list.push(Booster::Credits);
    }
    if resource {
        list.extend([Booster::ResourceAmount, Booster::ResourceChance, Booster::Smeeta]);
    }
    if mod_item {
        list.push(Booster::ModChance);
    }
    if resource || mod_item {
        list.extend([Booster::Nekros, Booster::Khora, Booster::Hydroid, Booster::Atlas, Booster::Ivara]);
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        ui.label(RichText::new(lang.text("Aumentam o drop:", "Boost the drop:")).size(12.).color(MUTED));
        for booster in list {
            let (rect, response) = ui.allocate_exact_size(vec2(24., 24.), Sense::hover());
            panel(ui.painter(), rect, RAIL, LINE, 5);
            booster.icon(ui.painter(), rect.center());
            response.on_hover_ui(|ui| {
                ui.label(RichText::new(booster.label(lang)).font(pixel(13.)).color(INK));
                ui.label(RichText::new(booster.effect(lang)).size(12.).color(MUTED));
            });
        }
    });
}

fn gains_line(ui: &mut Ui, page: &FarmPage, lang: Language) {
    let Some((_, Some(pace))) = &page.gains else { return };
    if pace.syncs == 0 {
        return;
    }
    let real = pace.per_hour().map(|hour| format!(" · {} ≈ {}/h", lang.text("ritmo estimado pelo histórico", "pace estimated from history"), compact(hour.round(), lang)))
        .unwrap_or_else(|| lang.text(" · o ritmo estimado aparece a partir de 3 missões", " · the estimated pace shows after 3 missions").to_owned());
    ui.label(RichText::new(format!("{} +{} {} {} {}{real}", lang.text("Você já coletou", "You collected"), lang.number(pace.total.max(0) as u64),
        lang.text("em", "in"), pace.syncs, lang.text("missões registradas", "recorded missions"))).size(13.).color(TEAL));
}

/// The premises row: phase, pace, relic group and price reference. Returns whether one changed.
fn premises(ui: &mut Ui, page: &mut FarmPage, view: &View) -> bool {
    let lang = view.lang;
    let before = page.prefs;
    let prefs = &mut page.prefs;
    let chip = |ui: &mut Ui, on: bool, text: &str| ui.selectable_label(on, RichText::new(text).size(12.)).clicked();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(lang.text("Minha fase:", "My phase:")).size(12.).color(MUTED));
        let auto = format!("{} ({})", lang.text("Auto", "Auto"), phase_label(account_phase(view.stock), lang));
        if chip(ui, prefs.phase.is_none(), &auto) {
            prefs.phase = None;
        }
        for phase in 0..PHASES as u8 {
            if chip(ui, prefs.phase == Some(phase), phase_label(phase, lang)) {
                prefs.phase = Some(phase);
            }
        }
        ui.add_space(10.);
        ui.label(RichText::new(lang.text("Meu ritmo:", "My pace:")).size(12.).color(MUTED));
        for (pace, text) in [(0, lang.text("Rápido", "Fast")), (1, lang.text("Normal", "Normal")), (2, lang.text("Calmo", "Relaxed"))] {
            if chip(ui, prefs.pace == pace, text) {
                prefs.pace = pace;
            }
        }
        ui.add_space(10.);
        ui.label(RichText::new(lang.text("Relíquias:", "Relics:")).size(12.).color(MUTED));
        if chip(ui, !prefs.group, lang.text("Sozinho", "Solo")) {
            prefs.group = false;
        }
        if chip(ui, prefs.group, lang.text("Grupo de 4", "Group of 4")) {
            prefs.group = true;
        }
        ui.add_space(10.);
        ui.label(RichText::new(lang.text("Preço:", "Price:")).size(12.).color(MUTED));
        if chip(ui, !prefs.buy, lang.text("Venda", "Sell")) {
            prefs.buy = false;
        }
        if chip(ui, prefs.buy, lang.text("Compra", "Buy")) {
            prefs.buy = true;
        }
    }).response.on_hover_text(lang.text(
        "Ritmo rápido conta missões 25% mais curtas que a estimativa, calmo 50% mais longas. Grupo de 4: cada um abre a mesma relíquia e todos escolhem a melhor carta. Preço de compra é o que alguém paga agora; venda é a mediana das ofertas.",
        "Fast pace counts missions 25% shorter than the estimate, relaxed 50% longer. Group of 4: everyone opens the same relic and all pick the best card. Buy price is what someone pays now; sell is the median of the offers."));
    let changed = *prefs != before;
    if changed && prefs.phase != before.phase {
        page.choice = usize::MAX;
    }
    changed
}

fn item_detail(ui: &mut Ui, page: &FarmPage, view: &View, entry: &Entry) -> Option<Action> {
    let lang = view.lang;
    let data = profile::data().ok();
    let guide = data.and_then(|data| entry.ids.iter().find_map(|id| data.guides.get(id)));
    ui.label(RichText::new(&entry.name).font(pixel(30.)).color(INK));
    ui.label(RichText::new(format!("{} {}", lang.text("Você tem", "You have"), profile::quantity(entry.status, lang))).size(13.).color(MUTED));
    gains_line(ui, page, lang);
    ui.add_space(6.);
    let resource = entry.section == Some(Section::Resources) || entry.ids[0].contains("/MiscItems/") || entry.ids[0].contains("/Gems/");
    let mod_item = entry.section == Some(Section::Mods);
    if entry.set {
        return parts_block(ui, page, view, guide?);
    }
    let mut found = routes_for(view, &names(guide, view.tables));
    if let Some(title) = guide.and_then(|guide| guide.wiki_title.as_deref()) {
        found.extend(guide_routes(title, lang, resource));
        sort_routes(&mut found);
    }
    let mut action = None;
    match found.first() {
        Some(_) => {
            let chosen = chosen_route(page, view, &found);
            action = phased(ui, view, &found, chosen, resource, mod_item);
        }
        None if resource => {
            let planets = guide.and_then(|guide| guide.english_description.as_ref()).and_then(|text| text.lines()
                .find_map(|line| line.strip_prefix("Location: ")).map(|list| list.replace(" and ", ", ").split(", ")
                .map(|planet| guides::entity_name(planet.trim(), lang).to_owned()).collect::<Vec<_>>().join(", ")));
            block(ui, lang.text("Melhor plano agora", "Best plan now"), |ui| {
                if let Some(planets) = planets {
                    step(ui, 1, &format!("{} {planets}.", lang.text("Vá para um destes planetas:", "Go to one of these planets:")));
                }
                step(ui, 2, lang.text("Jogue missões com muitos inimigos (Sobrevivência, Defesa, Extermínio) e recolha o que cai de inimigos e caixas.",
                    "Play missions with many enemies (Survival, Defense, Exterminate) and pick up what enemies and containers drop."));
                boosters(ui, lang, true, false, false);
            });
        }
        None => {
            block(ui, "", |ui| {
                ui.label(RichText::new(lang.text("Sem rota de farm nas tabelas de drop.", "No farm route in the drop tables.")).size(13.).color(MUTED));
            });
        }
    }
    action
}

/// A set (Warframe, weapon): what is missing and the best way to each part.
fn parts_block(ui: &mut Ui, page: &FarmPage, view: &View, guide: &Guide) -> Option<Action> {
    let lang = view.lang;
    let data = profile::data().ok();
    let mut action = None;
    block(ui, lang.text("Para montar", "To build it"), |ui| {
        for component in &guide.components {
            let id = item_key(&component.id);
            let part = page.entries.iter().find(|candidate| candidate.ids.contains(&id));
            let have = part.map_or(Presence::Unknown, |part| part.status);
            let done = matches!(have, Presence::Owned(amount) if amount >= component.count);
            let best = (!done).then(|| routes_for(view, &names(data.and_then(|data| data.guides.get(&id)), view.tables)).into_iter().next()).flatten();
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), if best.is_some() { 42. } else { 26. }), Sense::click());
            if part.is_some() && response.hovered() {
                panel(ui.painter(), rect, RAIL, LINE, 6);
            }
            let p = ui.painter();
            let top = rect.top() + 13.;
            p.text(egui::pos2(rect.left() + 8., top), egui::Align2::LEFT_CENTER, if done { "✔" } else { "•" },
                egui::FontId::proportional(14.), if done { TEAL } else { AMBER });
            // Standard parts read short ("Chassi"); resources keep their catalog name.
            let short = profile::component_name(&component.name, lang);
            let label = if short != component.name || lang == Language::En { short.to_owned() } else { part.map_or_else(|| component.name.clone(), |part| part.name.clone()) };
            p.text(egui::pos2(rect.left() + 26., top), egui::Align2::LEFT_CENTER, label,
                egui::FontId::proportional(14.), INK);
            p.text(egui::pos2(rect.right() - 8., top), egui::Align2::RIGHT_CENTER,
                format!("{} / {}", profile::quantity(have, lang), lang.number(component.count)), mono(12.), MUTED);
            if let Some(best) = &best {
                let pace = best.rate.map(|rate| format!(" · ≈ {} {}", minutes_text(1. / rate, lang), lang.text("por unidade", "each"))).unwrap_or_default();
                let color = if best.warning.is_some() { AMBER } else { MUTED };
                let note = if best.warning.is_some() { lang.text(" · no cofre", " · vaulted") } else { "" };
                p.text(egui::pos2(rect.left() + 26., top + 17.), egui::Align2::LEFT_CENTER,
                    format!("{} {}{pace}{note}", lang.text("melhor:", "best:"), best.place), egui::FontId::proportional(12.), color);
            }
            if let Some(part) = part {
                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    action = Some(Action::Select(Target::Item(part.ids[0].clone())));
                }
            }
        }
        if guide.credits > 0 {
            ui.label(RichText::new(format!("{} {} {}", lang.text("Depois monte na Fundição por", "Then build it in the Foundry for"),
                lang.number(guide.credits), lang.text("créditos.", "credits."))).size(12.).color(SOFT));
        }
        ui.label(RichText::new(lang.text("Clique numa parte para ver o plano dela.", "Click a part to see its plan.")).size(11.).color(SOFT));
    });
    action
}

fn currency_detail(ui: &mut Ui, page: &FarmPage, view: &View, currency: Currency) -> Option<Action> {
    let lang = view.lang;
    ui.horizontal(|ui| {
        let (icon, _) = ui.allocate_exact_size(vec2(30., 30.), Sense::hover());
        currency_glyph(ui.painter(), icon.center(), 12., currency);
        ui.label(RichText::new(currency_label(currency, lang)).font(pixel(30.)).color(INK));
    });
    gains_line(ui, page, lang);
    ui.add_space(6.);
    match currency {
        Currency::Credits | Currency::Endo => {
            let names: Vec<String> = if currency == Currency::Credits { vec!["Credits Cache".into(), "Credits".into()] } else { vec!["Endo".into()] };
            let mut found = routes_for(view, &names);
            found.extend(guide_routes(if currency == Currency::Credits { "credits" } else { "endo" }, lang, false));
            sort_routes(&mut found);
            let chosen = chosen_route(page, view, &found);
            let action = (!found.is_empty()).then(|| phased(ui, view, &found, chosen, false, false)).flatten();
            let tip = if currency == Currency::Credits {
                lang.text("Booster de créditos dobra o que você coleta e o pagamento de fim de missão.", "A Credit Booster doubles what you pick up and the end-of-mission payout.")
            } else {
                lang.text("Também dá Endo: dissolver mods repetidos e vender Esculturas Ayatan completas a Maroo.", "Also gives Endo: dissolving duplicate mods and selling filled Ayatan Sculptures to Maroo.")
            };
            ui.label(RichText::new(tip).size(12.).color(SOFT));
            action
        }
        Currency::Platinum => {
            platinum_routes(ui, view);
            let mut found = guide_routes("platinum", lang, false);
            sort_routes(&mut found);
            ui.add_space(6.);
            let chosen = chosen_route(page, view, &found);
            (!found.is_empty()).then(|| phased(ui, view, &found, chosen, false, false)).flatten()
        }
        Currency::Ducats => {
            block(ui, lang.text("Melhor plano agora", "Best plan now"), |ui| {
                step(ui, 1, lang.text("Junte peças Prime repetidas (as raras valem até 100 ducados).", "Collect duplicate Prime parts (rare ones are worth up to 100 ducats)."));
                step(ui, 2, lang.text("Troque nos quiosques de ducados de um relé.", "Trade them at a relay's ducat kiosks."));
                let baro = view.world.and_then(|world| world.baro).map(|(arrive, leave)| {
                    let now = farm::now();
                    if now < arrive {
                        format!("{} {}.", lang.text("Gaste com o Baro Ki'Teer: ele chega em", "Spend them with Baro Ki'Teer: he arrives in"), minutes_text((arrive - now) as f64 / 60., lang))
                    } else {
                        format!("{} {}.", lang.text("Gaste com o Baro Ki'Teer: ele está nos relés e sai em", "Spend them with Baro Ki'Teer: he is in the relays and leaves in"), minutes_text((leave - now).max(0) as f64 / 60., lang))
                    }
                });
                step(ui, 3, &baro.unwrap_or_else(|| lang.text("Gaste com o Baro Ki'Teer quando ele visitar um relé.", "Spend them with Baro Ki'Teer when he visits a relay.").to_owned()));
            });
            None
        }
    }
}

/// Expected platinum of opening one relic at refinement `state`: alone, and in a group of 4
/// with the same relic where everyone takes the best card. `None` until every card is priced.
fn relic_platinum(cards: &[(String, [f64; 4])], state: usize, prices: &HashMap<String, Price>, buy: bool) -> Option<(f64, f64)> {
    let table: Vec<(f64, f64)> = cards.iter().map(|(card, chances)| Some((price_of(card, prices, buy)?, chances[state]))).collect::<Option<_>>()?;
    Some((routes::expected_best(&[&table]), routes::expected_best(&[&table[..]; 4])))
}

/// Tier and code of a relic catalog item ("Relíquia Axi A21" → "Axi A21").
fn relic_name(item: &Item) -> Option<String> {
    let words: Vec<&str> = item.name.split_whitespace().collect();
    let at = words.iter().position(|word| TIERS.iter().any(|tier| tier.eq_ignore_ascii_case(word)))?;
    Some(format!("{} {}", TIERS.iter().find(|tier| tier.eq_ignore_ascii_case(words[at]))?, words.get(at + 1)?))
}

/// A plain three-part line: what, detail, value.
fn line(ui: &mut Ui, left: &str, middle: &str, right: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
    let p = ui.painter();
    p.text(egui::pos2(rect.left() + 4., rect.center().y), egui::Align2::LEFT_CENTER, left, egui::FontId::proportional(13.), INK);
    p.text(egui::pos2(rect.left() + rect.width() * 0.45, rect.center().y), egui::Align2::LEFT_CENTER, middle, egui::FontId::proportional(12.), MUTED);
    p.text(egui::pos2(rect.right() - 4., rect.center().y), egui::Align2::RIGHT_CENTER, right, egui::FontId::proportional(12.), BLUE);
}

fn platinum_routes(ui: &mut Ui, view: &View) {
    let lang = view.lang;
    let Some(tables) = view.tables else {
        block(ui, "", |ui| {
            ui.label(RichText::new(lang.text("Carregando as tabelas de drop…", "Loading the drop tables…")).size(12.).color(AMBER));
        });
        return;
    };
    let now = farm::now();
    // Relics that drop now, by platinum per hour (farming the relic plus the fissure run).
    let mut farmable: Vec<(f64, &String, &Vec<(String, [f64; 4])>, f64, f64)> = Vec::new();
    let mut total = 0;
    for (relic, cards) in tables.relics() {
        let Some(minutes) = tables.relic_minutes(relic) else { continue };
        total += 1;
        if let (Some((solo, _)), Some((_, group))) = (relic_platinum(cards, 0, view.prices, view.prefs.buy), relic_platinum(cards, 3, view.prices, view.prefs.buy)) {
            let each = if view.prefs.group { group } else { solo };
            farmable.push((each * 60. / ((minutes + routes::FISSURE_MINUTES) * view.prefs.pace_factor()), relic, cards, solo, group));
        }
    }
    farmable.sort_by(|a, b| b.0.total_cmp(&a.0));
    let direct = direct_items(view, tables);
    let direct_first = direct.first().is_some_and(|best| farmable.first().is_none_or(|relic| best.0 > relic.0));
    if let Some(best) = direct.first().filter(|_| direct_first) {
        direct_plan(ui, view, lang.text("Melhor plano agora", "Best plan now"), best);
    }
    let relic_title = if direct_first { lang.text("Farmar relíquias e vender as peças", "Farm relics and sell the parts") } else { lang.text("Melhor plano agora", "Best plan now") };
    block(ui, relic_title, |ui| {
        let Some((hourly, relic, cards, solo, group)) = farmable.first() else {
            ui.label(RichText::new(format!("{} ({} {total})", lang.text("Cotando as peças das relíquias no Warframe.market…", "Pricing the relic parts on Warframe.market…"),
                lang.text("relíquias a cotar:", "relics to price:"))).size(13.).color(AMBER));
            ui.label(RichText::new(lang.text("Enquanto isso, veja abaixo o que você já pode vender.", "Meanwhile, see below what you can already sell.")).size(12.).color(MUTED));
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(guides::location_text(&format!("{relic} Relic"), lang)).font(pixel(18.)).color(TEAL));
            ui.label(RichText::new(lang.text("farmar a relíquia, abrir e vender as peças", "farm the relic, open it and sell the parts")).size(12.).color(MUTED));
        });
        let mut number = 1;
        if let Some((minutes, source)) = tables.relic_place(relic) {
            if let Kind::Mission { planet, node, mode, rotation } = &source.kind {
                step(ui, number, &format!("{} {}: {}{}, ≈ {} {}.", lang.text("Farme a relíquia em", "Farm the relic at"), mission_place(planet, node, lang),
                    mode_name(mode, lang), rotation_text(*rotation, lang), minutes_text(minutes, lang), lang.text("por relíquia", "per relic")));
                number += 1;
            }
        }
        let tier = TIERS.iter().position(|tier| relic.starts_with(tier)).unwrap_or(0);
        step(ui, number, &fissure_step(view, tier, now).0);
        let mut valuable: Vec<(f64, &String)> = cards.iter().filter_map(|(card, _)| Some((price_of(card, view.prices, view.prefs.buy)?, card))).collect();
        valuable.sort_by(|a, b| b.0.total_cmp(&a.0));
        let names: Vec<String> = valuable.iter().take(2).map(|(price, card)| format!("{} ({} p)", title_case(card), lang.number(price.round() as u64))).collect();
        step(ui, number + 1, &format!("{} {}.", lang.text("Venda as peças no Warframe.market; as que valem mais:", "Sell the parts on Warframe.market; the most valuable:"), names.join(", ")));
        ui.add_space(4.);
        ui.columns(3, |columns| {
            tile(&mut columns[0], lang.text("Por relíquia, sozinho", "Per relic, alone"), &plat(*solo, lang), lang.text("intacta, valor esperado", "intact, expected value"));
            tile(&mut columns[1], lang.text("Em grupo de 4", "In a group of 4"), &plat(*group, lang), lang.text("radiantes, melhor carta", "radiant, best card"));
            tile(&mut columns[2], lang.text("Ritmo esperado", "Expected pace"), &format!("{} p", lang.number(hourly.round() as u64)), if view.prefs.group { lang.text("por hora, em grupo", "per hour, in a group") } else { lang.text("por hora, sozinho", "per hour, alone") });
        });
        if farmable.len() < total {
            ui.label(RichText::new(format!("{} {}/{total}", lang.text("Cotações em andamento:", "Pricing in progress:"), farmable.len())).size(11.).color(AMBER));
        }
        ui.label(RichText::new(lang.text("(?) como calculamos", "(?) how we calculate")).size(11.).color(SOFT)).on_hover_text(lang.text(
            "Valor esperado = soma de preço × chance de cada carta (mediana das 5 ofertas de venda mais baratas). Por hora inclui farmar a relíquia na melhor missão e a fissura de 5 min.",
            "Expected value = sum of price × chance of each card (median of the 5 cheapest sell offers). Per hour includes farming the relic in the best mission and a 5 min fissure."));
    });
    if farmable.len() > 1 {
        block(ui, lang.text("Outras relíquias que rendem", "Other relics that pay"), |ui| {
            for (hourly, relic, _, solo, _) in farmable.iter().skip(1).take(3) {
                line(ui, &guides::location_text(&format!("{relic} Relic"), lang), &format!("{} {}", plat(*solo, lang), lang.text("por relíquia", "per relic")),
                    &format!("≈ {} p/h", lang.number(hourly.round() as u64)));
            }
        });
    }
    let skip = usize::from(direct_first);
    if direct.len() > skip {
        block(ui, lang.text("Itens que caem direto e valem platina", "Items that drop directly and are worth platinum"), |ui| {
            for (hourly, name, price, source) in direct.iter().skip(skip).take(3) {
                let place = match &source.kind { Kind::Mission { planet, node, .. } => mission_place(planet, node, lang), _ => String::new() };
                line(ui, name, &format!("{place} · {}", plat(*price, lang)), &format!("≈ {} p/h", lang.number(hourly.round() as u64)));
            }
        });
    }
    let mut owned: Vec<(f64, String, usize, u64)> = view.items.iter().filter(|item| item.section == Section::Relics).filter_map(|item| {
        let relic = relic_name(item)?;
        let cards = tables.relics().find(|(name, _)| **name == relic)?.1;
        let (state, amount) = item.refinements.iter().rev().find_map(|(state, presence)| match presence {
            Presence::Owned(amount) => Some((*state, *amount)),
            _ => None,
        })?;
        Some((relic_platinum(cards, state.min(3), view.prices, view.prefs.buy)?.0, relic, state.min(3), amount))
    }).collect();
    owned.sort_by(|a, b| b.0.total_cmp(&a.0));
    if !owned.is_empty() {
        block(ui, lang.text("Abra as relíquias que você já tem", "Open the relics you already have"), |ui| {
            for (value, relic, state, amount) in owned.iter().take(3) {
                line(ui, &guides::location_text(&format!("{relic} Relic"), lang), &format!("{amount} {}", refinement(*state, lang)),
                    &format!("≈ {} {}", plat(*value, lang), lang.text("cada", "each")));
            }
        });
    }
    if !view.sell.is_empty() {
        block(ui, lang.text("Venda o que você já tem", "Sell what you already have"), |ui| {
            for (name, quantity, unit) in view.sell.iter().take(5) {
                line(ui, name, &format!("×{}", lang.number(*quantity)), &format!("{} p {}", lang.number(unit.round() as u64), lang.text("cada", "each")));
            }
        });
    }
}

fn plat(value: f64, lang: Language) -> String {
    let text = format!("{value:.1} p");
    if lang == Language::Pt { text.replace('.', ",") } else { text }
}

/// Valuable items that drop straight from missions, by platinum per hour:
/// (p/h, name, price, source).
fn direct_items<'a>(view: &View, tables: &'a Tables) -> Vec<(f64, String, f64, &'a farm::Source)> {
    let mut found: Vec<(f64, String, f64, &farm::Source)> = tables.items().filter_map(|(key, sources)| {
        let price = price_of(key, view.prices, view.prefs.buy).filter(|price| *price > 0.)?;
        let (rate, source) = sources.iter().filter_map(|source| match &source.kind {
            Kind::Mission { mode, rotation, .. } => Some((routes::mission_rate(mode, *rotation, source.chance, source.amount as f64)?, source)),
            _ => None,
        }).max_by(|a, b| a.0.total_cmp(&b.0))?;
        let name = listing_for(key).map_or_else(|| title_case(key), |listing| listing.name.clone());
        Some((price * rate * 60. / view.prefs.pace_factor(), name, price, source))
    }).collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found
}

fn direct_plan(ui: &mut Ui, view: &View, title: &str, (hourly, name, price, source): &(f64, String, f64, &farm::Source)) {
    let lang = view.lang;
    let Kind::Mission { planet, node, mode, rotation } = &source.kind else { return };
    block(ui, title, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(name).font(pixel(18.)).color(TEAL));
            ui.label(RichText::new(lang.text("farmar numa missão e vender", "farm it in a mission and sell it")).size(12.).color(MUTED));
        });
        step(ui, 1, &format!("{} {}: {}.", lang.text("Vá para", "Go to"), mission_place(planet, node, lang), mode_name(mode, lang)));
        step(ui, 2, &mission_step(mode, *rotation, lang));
        step(ui, 3, &format!("{} {name} {} {}.", lang.text("Venda", "Sell"), lang.text("no Warframe.market por cerca de", "on Warframe.market for about"), plat(*price, lang)));
        ui.columns(3, |columns| {
            tile(&mut columns[0], lang.text("Chance", "Chance"), &percent(source.chance, lang), lang.text("por recompensa", "per reward"));
            tile(&mut columns[1], lang.text("Preço", "Price"), &plat(*price, lang), if view.prefs.buy { lang.text("melhor oferta de compra", "best buy offer") } else { lang.text("mediana das ofertas", "median of the offers") });
            tile(&mut columns[2], lang.text("Ritmo esperado", "Expected pace"), &format!("{} p", lang.number(hourly.round() as u64)), lang.text("por hora", "per hour"));
        });
    });
}

fn title_case(text: &str) -> String {
    text.split_whitespace().map(|word| {
        let mut chars = word.chars();
        chars.next().map(|first| first.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
    }).collect::<Vec<_>>().join(" ")
}

fn percent(value: f64, lang: Language) -> String {
    let text = if value >= 0.1 { format!("{:.1}", value * 100.) } else { format!("{:.2}", value * 100.) };
    let text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
    format!("{}%", if lang == Language::Pt { text.replace('.', ",") } else { text })
}

fn minutes_text(minutes: f64, lang: Language) -> String {
    if minutes >= 120. {
        format!("{:.1} h", minutes / 60.).replace('.', if lang == Language::Pt { "," } else { "." })
    } else {
        format!("{} min", minutes.round().max(1.))
    }
}

fn mode_name(mode: &str, lang: Language) -> &str {
    if lang == Language::En {
        return mode;
    }
    match mode {
        "Survival" => "Sobrevivência", "Defense" => "Defesa", "Interception" => "Interceptação", "Excavation" => "Escavação",
        "Disruption" => "Disrupção", "Capture" => "Captura", "Exterminate" => "Extermínio", "Rescue" => "Resgate",
        "Sabotage" => "Sabotagem", "Spy" => "Espionagem", "Mobile Defense" => "Defesa Móvel", "Assassination" => "Assassinato",
        "Caches" => "Sabotagem (esconderijos)", "Defection" => "Deserção", "Hijack" => "Sequestro", "Infested Salvage" => "Recuperação Infestada",
        "Void Flood" => "Inundação do Void", "Void Cascade" => "Cascata do Void", "Void Armageddon" => "Armagedom do Void",
        "Conclave" => "Conclave", "Arena" => "Arena", "Pursuit" => "Perseguição", "Rush" => "Corrida",
        _ => mode,
    }
}

#[derive(Clone, Copy)]
enum Booster {
    ResourceAmount,
    ResourceChance,
    ModChance,
    Credits,
    Smeeta,
    Nekros,
    Khora,
    Hydroid,
    Atlas,
    Ivara,
}

impl Booster {
    fn label(self, lang: Language) -> &'static str {
        match self {
            Self::ResourceAmount => lang.text("Booster de recurso", "Resource Booster"),
            Self::ResourceChance => lang.text("Booster de chance de recurso", "Resource Drop Chance Booster"),
            Self::ModChance => lang.text("Booster de chance de mod", "Mod Drop Chance Booster"),
            Self::Credits => lang.text("Booster de créditos", "Credit Booster"),
            Self::Smeeta => "Smeeta Kavat",
            Self::Nekros => "Nekros",
            Self::Khora => "Khora",
            Self::Hydroid => "Hydroid",
            Self::Atlas => "Atlas",
            Self::Ivara => "Ivara",
        }
    }

    fn effect(self, lang: Language) -> &'static str {
        match self {
            Self::ResourceAmount => lang.text("×2 na quantidade de cada recurso coletado.", "×2 the amount of every resource picked up."),
            Self::ResourceChance => lang.text("×2 na chance de inimigos e caixas soltarem recursos.", "×2 the chance of enemies and containers dropping resources."),
            Self::ModChance => lang.text("×2 na chance de inimigos soltarem mods.", "×2 the chance of enemies dropping mods."),
            Self::Credits => lang.text("×2 nos créditos coletados e no pagamento de fim de missão.", "×2 credits picked up and the end-of-mission payout."),
            Self::Smeeta => lang.text("Charm: às vezes dobra os recursos coletados por um tempo (efeito variável).", "Charm: sometimes doubles picked-up resources for a while (variable)."),
            Self::Nekros => lang.text("Desecrate: rolagem extra de loot nos corpos (≈ ×1,5 com força base).", "Desecrate: extra loot roll on corpses (≈ ×1.5 at base strength)."),
            Self::Khora => lang.text("Pilfering Strangledome (aumento): inimigos presos soltam loot extra (≈ ×2).", "Pilfering Strangledome (augment): trapped enemies drop extra loot (≈ ×2)."),
            Self::Hydroid => lang.text("Pilfering Swarm (aumento): tentáculos aumentam a chance de loot (≈ ×2).", "Pilfering Swarm (augment): tentacles raise the loot chance (≈ ×2)."),
            Self::Atlas => lang.text("Ore Gaze (aumento): inimigos petrificados podem soltar loot extra (≈ ×1,4).", "Ore Gaze (augment): petrified enemies may drop extra loot (≈ ×1.4)."),
            Self::Ivara => lang.text("Prowl: roubar dá uma rolagem de loot extra por inimigo (≈ ×2).", "Prowl: stealing gives an extra loot roll per enemy (≈ ×2)."),
        }
    }

    fn icon(self, p: &egui::Painter, at: egui::Pos2) {
        let arrow = [(0., -0.9), (0.8, -0.05), (0.3, -0.05), (0.3, 0.85), (-0.3, 0.85), (-0.3, -0.05), (-0.8, -0.05)];
        let ability = |color: Color32, letter: &str| {
            pixel_fill(p, at, 8., color, &[(0., -1.), (1., 0.), (0., 1.), (-1., 0.)]);
            p.text(at, egui::Align2::CENTER_CENTER, letter, pixel(10.), BG);
        };
        match self {
            Self::ResourceAmount => pixel_fill(p, at, 7., Color32::from_rgb(132, 214, 160), &arrow),
            Self::ResourceChance => pixel_fill(p, at, 7., Color32::from_rgb(120, 180, 240), &arrow),
            Self::ModChance => pixel_fill(p, at, 7., Color32::from_rgb(200, 150, 255), &arrow),
            Self::Credits => pixel_fill(p, at, 7., Color32::from_rgb(150, 196, 230), &arrow),
            Self::Smeeta => pixel_fill(p, at, 7., Color32::from_rgb(236, 196, 120),
                &[(-0.85, -0.95), (-0.3, -0.35), (0.3, -0.35), (0.85, -0.95), (0.85, 0.35), (0., 0.9), (-0.85, 0.35)]),
            Self::Nekros => ability(Color32::from_rgb(214, 200, 170), "N"),
            Self::Khora => ability(Color32::from_rgb(222, 150, 110), "K"),
            Self::Hydroid => ability(Color32::from_rgb(110, 200, 200), "H"),
            Self::Atlas => ability(Color32::from_rgb(196, 170, 120), "A"),
            Self::Ivara => ability(Color32::from_rgb(160, 210, 120), "I"),
        }
    }
}

/// "Level 95 - 100 WF1999 Bounty" → "Missão de recompensa de Höllvania · nível 95-100".
fn bounty_name(name: &str, lang: Language) -> String {
    // "95 - 100 WF1999": the level range is the first three words.
    let words: Vec<&str> = name.trim_start_matches("Level").trim_end_matches(" Bounty").split_whitespace().collect();
    let (levels, place) = if words.len() > 3 && words[1] == "-" { (words[..3].join(" "), words[3..].join(" ")) } else { (String::new(), words.join(" ")) };
    let place = match place.as_str() {
        "Cetus" => lang.text("Cetus (Planícies de Eidolon)", "Cetus (Plains of Eidolon)"),
        "Orb Vallis" => "Orb Vallis",
        "Cambion Drift" => lang.text("Deriva Cambion", "Cambion Drift"),
        "Zariman" => "Zariman",
        "Entrati Lab" => lang.text("Laboratório Entrati", "Entrati Lab"),
        "WF1999" => lang.text("Höllvania (1999)", "Höllvania (1999)"),
        _ => place.as_str(),
    };
    format!("{} {place} · {} {}", lang.text("Missão de recompensa:", "Bounty:"), lang.text("nível", "level"), levels.trim().replace(" - ", "-"))
}

fn stage_name(stage: &str, lang: Language) -> String {
    if lang == Language::En {
        return stage.to_owned();
    }
    if stage.eq_ignore_ascii_case("Final stage") {
        return "etapa final".to_owned();
    }
    stage.replace("Stage", "etapa")
}


#[cfg(test)]
mod tests {
    #[test]
    fn long_names_are_cut_and_end() {
        let width = |text: &str| text.chars().count() as f32;
        assert_eq!(super::fit("ADAPTADOR DE ARCANO", 10., width), "ADAPTADOR…");
        assert_eq!(super::fit("Curto", 10., width), "Curto");
        assert_eq!(super::fit("Muito longo mesmo", 0., width), "Mui…", "stops even when nothing fits");
    }

    #[test]
    fn account_phase_follows_what_the_account_holds() {
        let mut stock = std::collections::HashMap::new();
        assert_eq!(super::account_phase(&stock), 0);
        stock.insert("Lotus/Types/Items/MiscItems/Kuva".to_owned(), 10);
        assert_eq!(super::account_phase(&stock), 2);
        stock.insert("Lotus/Types/Items/MiscItems/SteelEssence".to_owned(), 1);
        assert_eq!(super::account_phase(&stock), 3);
        let prefs: super::Prefs = serde_json::from_str(r#"{"pace":2,"group":true,"buy":false,"phase":1}"#).unwrap();
        assert_eq!(prefs.pace_factor(), 1.5);
    }

    use super::*;

    #[test]
    fn every_guide_route_loads() {
        let raw: HashMap<String, serde_json::Value> = serde_json::from_str(include_str!("../assets/farm-guides.json")).unwrap();
        for (key, value) in raw.iter().filter(|(key, _)| !key.starts_with('_')) {
            let expected = value.as_array().map_or(0, Vec::len);
            assert_eq!(guide_routes(key, Language::Pt, false).len(), expected, "{key}");
        }
        let credits = guide_routes("credits", Language::En, false);
        assert_eq!(credits.iter().map(|route| route.phase).collect::<Vec<_>>(), [0, 1, 2, 2, 3, 3]);
        // 22,500 credits per 4 min run plus loading.
        assert!((credits[0].rate.unwrap() - 22_500. / (4. + routes::OVERHEAD)).abs() < 1e-9);
    }

    #[test]
    fn bounty_names_keep_the_place() {
        assert_eq!(bounty_name("Level 95 - 100 WF1999 Bounty", Language::Pt), "Missão de recompensa: Höllvania (1999) · nível 95-100");
        assert_eq!(bounty_name("Level 50 - 55 Zariman Bounty", Language::En), "Bounty: Zariman · level 50-55");
    }
}
