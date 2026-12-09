//! Relic reward assistant: what each card on the fissure reward screen is worth to the player,
//! drawn as a strip of panels that sits under the game's cards.

use crate::{
    design::*,
    farm::{self, Tables},
    history::Price,
    locale::Language,
    market::Query,
    profile,
    profile_data::{item_key, MarketKind},
};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, Ui};
use std::{collections::HashMap, sync::OnceLock};

/// A reward part and the set it builds.
struct Part {
    id: String,
    count: u64,
    set: Option<SetInfo>,
}

#[derive(Clone)]
struct SetInfo {
    id: String,
    title: String,
    parts: Vec<(String, String, u64)>,
}

/// English reward name (normalized) to the part it is.
fn index() -> &'static HashMap<String, Part> {
    static INDEX: OnceLock<HashMap<String, Part>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut index = HashMap::new();
        let Ok(data) = profile::data() else { return index };
        for (id, guide) in &data.guides {
            let Some(title) = guide.wiki_title.as_deref().filter(|title| title.contains("Prime")) else { continue };
            if guide.components.is_empty() {
                continue;
            }
            let set = SetInfo {
                id: id.clone(),
                title: title.to_owned(),
                parts: guide.components.iter().filter(|component| component.id.contains("/Recipes/"))
                    .map(|component| (item_key(&component.id), component.name.clone(), component.count)).collect(),
            };
            for component in guide.components.iter().filter(|component| component.id.contains("/Recipes/")) {
                let name = format!("{title} {}", component.name);
                for key in [farm::normalize(&name).0, farm::normalize(&format!("{name} Blueprint")).0] {
                    index.entry(key).or_insert_with(|| Part {
                        id: item_key(&component.id), count: component.count, set: Some(set.clone()),
                    });
                }
            }
        }
        index.insert("forma blueprint".into(), Part { id: "Lotus/Types/Recipes/Components/FormaBlueprint".into(), count: 1, set: None });
        index
    })
}

/// Everything a card shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub english: String,
    pub name: String,
    /// Copies of this part in the account; `None` when the account is unknown.
    pub owned: Option<u64>,
    /// Copies the set needs.
    pub needed: u64,
    /// Whether the built item is in the account.
    pub built: Option<bool>,
    /// Short part name, owned (`None` when unknown) and needed for each part of the set.
    pub parts: Vec<(String, Option<u64>, u64)>,
    pub platinum: Option<f64>,
    pub set_platinum: Option<f64>,
    pub ducats: u32,
    pub vaulted: bool,
    /// Whether the name was recognized as a relic reward.
    pub known: bool,
}

/// What the strip needs from the app.
pub struct Context<'a> {
    pub stock: &'a HashMap<String, u64>,
    pub loaded: bool,
    /// Whether the snapshot covered this id, so its absence means none (not just unlisted).
    pub covered: &'a dyn Fn(&str) -> bool,
    pub prices: &'a HashMap<String, Price>,
    pub tables: Option<&'a Tables>,
    pub lang: Language,
}

fn price(slug: Option<&str>, prices: &HashMap<String, Price>) -> Option<f64> {
    prices.get(slug?)?.sell
}

fn listing(name: &str, set: bool) -> Option<&'static str> {
    static LISTINGS: OnceLock<HashMap<(String, bool), &'static str>> = OnceLock::new();
    let listings = LISTINGS.get_or_init(|| profile::data().ok().into_iter().flat_map(|data| data.market.values().flatten())
        .filter(|listing| listing.kind == MarketKind::Order)
        .map(|listing| ((farm::normalize(listing.english_name.as_deref().unwrap_or(&listing.name)).0, listing.set), listing.slug.as_str())).collect());
    let key = farm::normalize(name).0;
    listings.get(&(key.clone(), set)).or_else(|| listings.get(&(key.trim_end_matches(" blueprint").to_owned(), set))).copied()
}

/// The Portuguese name of a reward (normalized English key), as the market translates it from the game.
fn portuguese(key: &str) -> Option<&'static str> {
    static PORTUGUESE: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    let names = PORTUGUESE.get_or_init(|| profile::data().ok().into_iter().flat_map(|data| data.market.values().flatten())
        .filter_map(|listing| Some((farm::normalize(listing.english_name.as_deref()?).0, listing.name.as_str()))).collect());
    names.get(key).or_else(|| names.get(key.trim_end_matches(" blueprint"))).copied()
        .or_else(|| (key == "forma blueprint").then_some("Forma (Diagrama)"))
}

/// Every relic reward as the reward screen may write it: in English and in Portuguese (the
/// market's translation, which follows the game's).
pub fn screen_names(tables: &Tables) -> Vec<crate::reward_screen::Candidate> {
    use crate::reward_screen::Candidate;
    let mut rewards: Vec<&String> = tables.relics().flat_map(|(_, cards)| cards.iter().map(|(card, _)| card)).collect();
    rewards.sort();
    rewards.dedup();
    let mut names = Vec::new();
    // Very short names ("fass") would match any noise.
    for reward in rewards.into_iter().filter(|reward| reward.len() >= 8) {
        names.push(Candidate::new(reward, reward));
        if let Some(name) = portuguese(reward) {
            names.push(Candidate::new(name, reward));
        }
        if reward == "forma blueprint" {
            names.push(Candidate::new("Forma (Diagrama)", reward));
        }
    }
    names
}

/// Market listings for every relic reward and its set, so the strip has prices ready.
pub fn price_candidates(tables: &Tables) -> Vec<Query> {
    let mut names: Vec<(String, bool)> = Vec::new();
    for (_, cards) in tables.relics() {
        for (card, _) in cards {
            names.push((card.clone(), false));
            if let Some(set) = index().get(card).and_then(|part| part.set.as_ref()) {
                names.push((format!("{} Set", set.title), true));
            }
        }
    }
    names.sort();
    names.dedup();
    let data = profile::data().ok();
    names.iter().filter_map(|(name, set)| {
        let slug = listing(name, *set)?;
        data?.market.values().flatten().find(|listing| listing.slug == slug).map(Query::new)
    }).collect()
}

/// Ducats of a part from its rarity in the relics: 15 common, 45 uncommon, 100 rare, and 25 or
/// 65 for parts that changed rarity.
/// shortcut: derived from the drop tables, not the game's value list; upgrade if one turns up wrong.
fn ducats(key: &str, tables: &Tables) -> u32 {
    if key.starts_with("forma") {
        return 0;
    }
    let (mut common, mut uncommon, mut rare) = (false, false, false);
    for (_, cards) in tables.relics() {
        for (card, chances) in cards {
            if card == key {
                let intact = chances[0];
                if intact > 0.2 { common = true } else if intact > 0.05 { uncommon = true } else { rare = true }
            }
        }
    }
    match (common, uncommon, rare) {
        (_, _, true) if uncommon => 65,
        (_, _, true) => 100,
        (true, true, _) => 25,
        (true, _, _) => 15,
        (_, true, _) => 45,
        _ => 0,
    }
}

/// A Prime set the player can complete from parts they own, priced both ways.
#[derive(Clone, Debug, PartialEq)]
pub struct SetSale {
    pub title: String,
    /// Complete sets the owned parts make.
    pub copies: u64,
    pub set_price: f64,
    /// Sum of the parts' prices for one set.
    pub parts_price: f64,
}

/// Sets the owned parts complete, with the set price and the parts' total, from the cached
/// prices; sets missing any price are left out.
pub fn set_sales(stock: &HashMap<String, u64>, prices: &HashMap<String, Price>) -> Vec<SetSale> {
    let mut seen = std::collections::HashSet::new();
    let mut sales: Vec<SetSale> = index().values().filter_map(|part| part.set.as_ref()).filter(|set| seen.insert(set.id.clone())).filter_map(|set| {
        let copies = set.parts.iter().map(|(id, _, count)| stock.get(id).copied().unwrap_or_default() / (*count).max(1)).min()?;
        if copies == 0 {
            return None;
        }
        let set_price = price(listing(&format!("{} Set", set.title), true), prices)?;
        // Warframe parts are listed as blueprints ("Ash Prime Neuroptics Blueprint").
        let part = |component: &str| listing(&format!("{} {component}", set.title), false).or_else(|| listing(&format!("{} {component} Blueprint", set.title), false));
        let parts_price = set.parts.iter().map(|(_, component, count)| Some(price(part(component), prices)? * *count as f64))
            .sum::<Option<f64>>()?;
        Some(SetSale { title: set.title.clone(), copies, set_price, parts_price })
    }).collect();
    sales.sort_by(|a, b| (b.set_price - b.parts_price).abs().total_cmp(&(a.set_price - a.parts_price).abs()));
    sales
}

/// A reward's name in the interface language: the market's Portuguese, or the English title-cased.
pub fn display(english: &str, lang: Language) -> String {
    portuguese(&farm::normalize(english).0).filter(|_| lang == Language::Pt).map(str::to_owned)
        .unwrap_or_else(|| english.split(' ').map(|word| {
            let mut letters = word.chars();
            letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
        }).collect::<Vec<_>>().join(" "))
}

/// Platinum (cached sell price) and ducats of one relic reward, by its normalized English name.
pub fn reward_value(key: &str, prices: &HashMap<String, Price>, tables: &Tables) -> (Option<f64>, u32) {
    (if key.starts_with("forma") { Some(0.) } else { price(listing(key, false), prices) }, ducats(key, tables))
}

/// Prime parts the player can give to Baro: copies beyond what an unbuilt set still needs.
/// (name key, spare copies, platinum, ducats).
pub fn spare_parts(stock: &HashMap<String, u64>, prices: &HashMap<String, Price>, tables: &Tables) -> Vec<(String, u64, Option<f64>, u32)> {
    let mut seen = std::collections::HashSet::new();
    let mut keys: Vec<&String> = tables.relics().flat_map(|(_, cards)| cards.iter().map(|(card, _)| card)).collect();
    keys.sort();
    keys.into_iter().filter(|key| !key.starts_with("forma")).filter_map(|key| {
        let part = index().get(key)?;
        if !seen.insert(part.id.clone()) {
            return None;
        }
        let owned = stock.get(&part.id).copied().unwrap_or_default();
        let built = part.set.as_ref().is_some_and(|set| stock.get(&set.id).is_some_and(|amount| *amount > 0));
        let spare = if built { owned } else { owned.saturating_sub(part.count) };
        let (platinum, ducats) = reward_value(key, prices, tables);
        (spare > 0 && ducats > 0).then(|| (key.clone(), spare, platinum, ducats))
    }).collect()
}

/// Builds the card for one reward name read from the screen.
pub fn card(english: &str, context: &Context) -> Card {
    let key = farm::normalize(english).0;
    let part = index().get(&key);
    let lang = context.lang;
    let owned_of = |id: &str| context.stock.get(id).copied().or_else(|| (context.loaded && (context.covered)(id)).then_some(0));
    let name = display(english, lang);
    let known = context.tables.is_some_and(|tables| tables.relics().any(|(_, cards)| cards.iter().any(|(card, _)| *card == key)));
    let vaulted = context.tables.is_some_and(|tables| known && !tables.relics()
        .any(|(relic, cards)| cards.iter().any(|(card, _)| *card == key) && tables.relic_minutes(relic).is_some()));
    let set = part.and_then(|part| part.set.as_ref());
    Card {
        english: english.to_owned(),
        name,
        owned: part.and_then(|part| owned_of(&part.id)),
        needed: part.map_or(1, |part| part.count),
        built: set.and_then(|set| owned_of(&set.id).map(|amount| amount > 0)),
        parts: set.map(|set| set.parts.iter().map(|(id, component, count)| (short(component, lang), owned_of(id), *count)).collect()).unwrap_or_default(),
        platinum: if key.starts_with("forma") { Some(0.) } else { price(listing(english, false), context.prices) },
        set_platinum: set.and_then(|set| price(listing(&format!("{} Set", set.title), true), context.prices)),
        ducats: context.tables.map_or(0, |tables| ducats(&key, tables)),
        vaulted,
        known,
    }
}

fn short(component: &str, lang: Language) -> String {
    match (component, lang) {
        ("Blueprint", Language::Pt) => "Diag".into(),
        ("Blueprint", Language::En) => "BP".into(),
        ("Neuroptics", _) => "Neuro".into(),
        ("Systems", Language::Pt) => "Sist".into(),
        ("Systems", Language::En) => "Sys".into(),
        // Cut to 6 letters both would read "Braço".
        ("Upper Limb", Language::Pt) => "BrSup".into(),
        ("Lower Limb", Language::Pt) => "BrInf".into(),
        _ => profile::component_name(component, lang).chars().take(6).collect(),
    }
}

/// Whether the player still needs this part for a set they have not built.
fn missing(card: &Card) -> bool {
    card.built == Some(false) && card.owned.is_some_and(|owned| owned < card.needed)
}

pub const CARD_WIDTH: f32 = 168.;
pub const CARD_HEIGHT: f32 = 184.;
pub const GAP: f32 = 8.;

/// Draws one card under each game card: `centers` are the x of the game's cards in `ui`, in the
/// game's order. `k` scales the strip so each card matches the width of the game's card.
/// Scene index by rarity, from the part's ducats: Forma (none), common (15, or 25 when the
/// part is in relics at two rarities), uncommon (45 or 65) and rare (100).
fn rarity(ducats: u32) -> usize {
    match ducats {
        0 => 0,
        1..=25 => 1,
        26..=65 => 2,
        _ => 3,
    }
}

/// The four card scenes and then the platinum and ducat icons, loaded once into the shared context (the strip window uses it too).
fn scenes(ctx: &egui::Context) -> Vec<egui::TextureHandle> {
    let id = egui::Id::new("cenas-das-recompensas");
    if let Some(scenes) = ctx.data(|data| data.get_temp::<Vec<egui::TextureHandle>>(id)) {
        return scenes;
    }
    let files: [&[u8]; 4] = [
        include_bytes!("../assets/recompensas/forma.png"),
        include_bytes!("../assets/recompensas/comum.png"),
        include_bytes!("../assets/recompensas/incomum.png"),
        include_bytes!("../assets/recompensas/rara.png"),
    ];
    let mut scenes: Vec<_> = files.iter().enumerate().filter_map(|(index, png)| texture(ctx, &format!("cena-{index}"), png).ok()).collect();
    // The game's own coin icons (from the Warframe wiki), smoothed since they are drawn small.
    for (name, png) in [("platina", &include_bytes!("../assets/recompensas/platina.png")[..]), ("ducado", &include_bytes!("../assets/recompensas/ducado.png")[..])] {
        if let Ok(image) = image::load_from_memory(png) {
            let image = image.to_rgba8();
            let pixels = egui::ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], image.as_raw());
            scenes.push(ctx.load_texture(name, pixels, egui::TextureOptions::LINEAR));
        }
    }
    ctx.data_mut(|data| data.insert_temp(id, scenes.clone()));
    scenes
}

fn icon(p: &egui::Painter, texture: Option<&egui::TextureHandle>, center: egui::Pos2, radius: f32) {
    if let Some(texture) = texture {
        p.image(texture.id(), Rect::from_center_size(center, vec2(2. * radius, 2. * radius)), Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color32::WHITE);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// A part of a set the player has not built.
    Missing,
    Platinum,
    Ducats,
}

/// The card worth taking and why: a part the player still needs (the dearest one), else the best
/// of platinum or ducats (10 ducats count as 1 platinum, Baro's usual rate). None on a tie.
pub fn best(cards: &[Card]) -> Option<(usize, Why)> {
    let known: Vec<(usize, &Card)> = cards.iter().enumerate().filter(|(_, card)| card.known).collect();
    if known.len() < 2 {
        return None;
    }
    let platinum = |card: &Card| card.platinum.unwrap_or(0.);
    let needed: Vec<_> = known.iter().filter(|(_, card)| missing(card)).collect();
    if let [(index, _)] = needed.as_slice() {
        return Some((*index, Why::Missing));
    }
    let pool: Vec<(usize, &Card)> = if needed.is_empty() { known.clone() } else { needed.into_iter().copied().collect() };
    let score = |card: &Card| platinum(card).max(card.ducats as f64 / 10.);
    let mut ranked = pool.clone();
    ranked.sort_by(|a, b| score(b.1).total_cmp(&score(a.1)));
    let (index, top) = ranked[0];
    if score(top) <= 0. || score(top) - score(ranked[1].1) < 1. {
        return None;
    }
    let why = if pool.len() < known.len() { Why::Missing } else if platinum(top) >= top.ducats as f64 / 10. { Why::Platinum } else { Why::Ducats };
    Some((index, why))
}

pub fn strip(ui: &mut Ui, cards: &[Card], centers: &[f32], lang: Language, k: f32) {
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width(), (CARD_HEIGHT + 22.) * k), Sense::hover());
    let best = best(cards);
    for (index, (card, center)) in cards.iter().zip(centers).enumerate() {
        let rect = Rect::from_min_size(pos2(center - CARD_WIDTH * k / 2., outer.top() + 22. * k), vec2(CARD_WIDTH, CARD_HEIGHT) * k);
        let why = best.filter(|(chosen, _)| *chosen == index).map(|(_, why)| why);
        draw_card(ui, rect, card, lang, k, why);
    }
}

/// Text that shrinks to fit `width` instead of spilling out of its box.
fn fit(p: &egui::Painter, center: egui::Pos2, text: &str, size: f32, width: f32, color: Color32, monospace: bool) {
    let font = |size: f32| if monospace { FontId::monospace(size) } else { FontId::proportional(size) };
    let natural = p.layout_no_wrap(text.to_owned(), font(size), color).size().x;
    let size = if natural > width { size * width / natural } else { size };
    p.text(center, Align2::CENTER_CENTER, text, font(size), color);
}

const PLATE: Color32 = Color32::from_rgba_premultiplied(8, 5, 15, 225);

fn draw_card(ui: &Ui, rect: Rect, card: &Card, lang: Language, k: f32, why: Option<Why>) {
    let p = ui.painter();
    let font = |size: f32| FontId::proportional(size * k);
    let fill = Color32::from_rgb(17, 10, 33);
    panel(p, rect, fill, LINE, 8);
    // A game scene behind the card, richer with the part's rarity; the text sits on dark plates.
    let art = scenes(ui.ctx());
    if let Some(scene) = art.get(rarity(card.ducats)) {
        let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
        p.add(egui::epaint::RectShape::filled(rect.shrink(k), 7, Color32::WHITE).with_texture(scene.id(), uv));
        // Darkens the scene so the text keeps its contrast on the bright rarities.
        p.rect_filled(rect.shrink(k), 7, Color32::from_rgba_premultiplied(6, 3, 12, 120));
    }
    let edge = if why.is_some() { Stroke::new(2.5 * k, AMBER) } else { Stroke::new(1_f32, LINE) };
    p.rect_stroke(rect, 8, edge, egui::StrokeKind::Inside);
    if let Some(why) = why {
        let reason = match why {
            Why::Missing => lang.text("falta para você", "you need it"),
            Why::Platinum => lang.text("mais platina", "most platinum"),
            Why::Ducats => lang.text("mais ducados", "most ducats"),
        };
        let badge = Rect::from_min_size(pos2(rect.left(), rect.top() - 21. * k), vec2(rect.width(), 19. * k));
        p.rect_filled(badge, 5, AMBER);
        fit(p, badge.center(), &format!("{} · {reason}", lang.text("Melhor escolha", "Best pick")), 13. * k, badge.width() - 8. * k, Color32::from_rgb(28, 14, 6), false);
    }
    let x = rect.center().x;
    let inner = (CARD_WIDTH - 12.) * k;
    let mut y = rect.top() + 6. * k;
    // Name, up to two lines, on a plate.
    // Long names shrink until they fit two lines.
    let layout = |size: f32| {
        let mut job = egui::text::LayoutJob::simple(card.name.clone(), font(size), INK, inner - 8. * k);
        job.halign = egui::Align::Center;
        p.layout_job(job)
    };
    let mut size = 15.;
    let mut galley = layout(size);
    while galley.rows.len() > 2 && size > 11. {
        size -= 0.5;
        galley = layout(size);
    }
    let rows = galley.rows.len().min(2) as f32;
    let plate = Rect::from_min_size(pos2(rect.left() + 6. * k, y), vec2(inner, rows * galley.rows[0].height() + 6. * k));
    p.rect_filled(plate, 5, PLATE);
    p.galley(pos2(x, y + 3. * k), galley, INK);
    y = plate.bottom() + 4. * k;
    if !card.known {
        p.text(pos2(x, y + 12. * k), Align2::CENTER_CENTER, lang.text("Não reconhecido", "Not recognized"), font(14.), AMBER);
        return;
    }
    // Platinum and ducats, the two numbers that decide.
    let row = Rect::from_min_size(pos2(rect.left() + 6. * k, y), vec2(inner, 28. * k));
    p.rect_filled(row, 5, PLATE);
    let platinum = card.platinum.filter(|value| *value > 0.).map_or_else(|| "—".to_owned(), |value| value.round().to_string());
    icon(p, art.get(4), pos2(row.left() + 13. * k, row.center().y), 9. * k);
    p.text(pos2(row.left() + 26. * k, row.center().y), Align2::LEFT_CENTER, platinum, mono(22. * k), TEAL);
    let ducats = if card.ducats > 0 { card.ducats.to_string() } else { "—".to_owned() };
    icon(p, art.get(5), pos2(row.right() - 13. * k, row.center().y), 9. * k);
    p.text(pos2(row.right() - 26. * k, row.center().y), Align2::RIGHT_CENTER, ducats, mono(22. * k), AMBER);
    if card.vaulted {
        p.text(row.center(), Align2::CENTER_CENTER, lang.text("cofre", "vault"), font(12.), MUTED);
    }
    y = row.bottom() + 4. * k;
    // Account state.
    let line = match (card.built, missing(card), card.owned) {
        (_, _, None) => (lang.text("Posse desconhecida", "Ownership unknown").to_owned(), MUTED),
        (Some(true), _, Some(0)) => (lang.text("Já montado", "Built").to_owned(), MUTED),
        (Some(true), _, Some(owned)) => (format!("{} · {} {owned}", lang.text("Já montado", "Built"), lang.text("sobra", "spare")), MUTED),
        (_, true, Some(owned)) => (format!("{} · {owned}/{}", lang.text("Falta para você", "You need it"), card.needed), TEAL),
        (Some(false), false, Some(owned)) => (format!("{} · {owned}/{}", lang.text("Já tem a peça", "You have it"), card.needed), MUTED),
        (None, _, Some(owned)) => (format!("{} {owned}", lang.text("Você tem", "You have")), MUTED),
    };
    let chip = Rect::from_min_size(pos2(rect.left() + 6. * k, y), vec2(inner, 22. * k));
    p.rect_filled(chip, 5, Color32::from_rgba_premultiplied(40, 24, 62, 235));
    fit(p, chip.center(), &line.0, 13.5 * k, inner - 8. * k, line.1, false);
    y = chip.bottom() + 5. * k;
    // The set: each part with how many the player has.
    if !card.parts.is_empty() {
        let width = inner / card.parts.len() as f32;
        for (index, (part, owned, needed)) in card.parts.iter().enumerate() {
            let done = owned.is_some_and(|owned| owned >= *needed);
            let cell = Rect::from_min_size(pos2(rect.left() + 6. * k + width * index as f32, y), vec2(width, 36. * k)).shrink2(vec2(1.5 * k, 0.));
            p.rect_filled(cell, 4, PLATE);
            p.rect_stroke(cell, 4, Stroke::new(k, if done { TEAL } else { LINE }), egui::StrokeKind::Inside);
            fit(p, cell.center() - vec2(0., 8. * k), part, 12. * k, cell.width() - 4. * k, MUTED, false);
            let count = owned.map_or_else(|| "—".to_owned(), |owned| owned.to_string());
            p.text(cell.center() + vec2(0., 8. * k), Align2::CENTER_CENTER, count, mono(14. * k), if done { TEAL } else { INK });
        }
        y += 40. * k;
        if let Some(set) = card.set_platinum {
            let plate = Rect::from_center_size(pos2(x, y + 10. * k), vec2(CARD_WIDTH - 50., 20.) * k);
            p.rect_filled(plate, 4, PLATE);
            let text = p.text(plate.center() - vec2(7. * k, 0.), Align2::CENTER_CENTER, format!("{} {}", lang.text("Conjunto", "Set"), set.round()), font(13.5), INK);
            icon(p, art.get(4), pos2(text.right() + 10. * k, plate.center().y), 7. * k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(name: &str, platinum: f64, ducats: u32, owned: u64, built: bool) -> Card {
        Card { english: name.into(), name: name.into(), owned: Some(owned), needed: 1, built: Some(built), platinum: Some(platinum), ducats, known: true, ..Card::default() }
    }

    #[test]
    fn sets_are_priced_whole_and_by_parts() {
        let parts = ["AshPrimeBlueprint", "AshPrimeChassisComponent", "AshPrimeHelmetComponent", "AshPrimeSystemsComponent"];
        let stock: HashMap<String, u64> = parts.iter().map(|part| (format!("Lotus/Types/Recipes/WarframeRecipes/{part}"), 2)).collect();
        let price = |sell: f64| Price { sell: Some(sell), buy: None, fetched: 0 };
        let prices: HashMap<String, Price> = [("ash_prime_set", 50.), ("ash_prime_blueprint", 10.), ("ash_prime_chassis_blueprint", 10.),
            ("ash_prime_neuroptics_blueprint", 8.), ("ash_prime_systems_blueprint", 15.)].into_iter().map(|(slug, sell)| (slug.to_owned(), price(sell))).collect();
        let sales = set_sales(&stock, &prices);
        assert_eq!(sales, vec![SetSale { title: "Ash Prime".into(), copies: 2, set_price: 50., parts_price: 43. }]);
        assert!(set_sales(&HashMap::new(), &prices).is_empty());
    }

    #[test]
    fn best_pick_prefers_a_needed_part_then_value() {
        let mut cards = vec![card("Forma", 0., 0, 3, true), card("Cabo", 15., 15, 0, false), card("Neuro", 5., 45, 0, true)];
        assert_eq!(best(&cards), Some((1, Why::Missing)));
        cards[1].owned = Some(1);
        assert_eq!(best(&cards), Some((1, Why::Platinum)));
        cards[1].platinum = Some(2.);
        assert_eq!(best(&cards), Some((2, Why::Platinum)));
        cards[2].platinum = Some(1.);
        assert_eq!(best(&cards), Some((2, Why::Ducats)));
        cards[1].ducats = 45;
        assert_eq!(best(&cards), None, "a tie has no pick");
        assert_eq!(best(&cards[..1]), None);
    }

    #[test]
    fn parts_are_found_by_their_screen_name() {
        let chassis = index().get("hydroid prime chassis blueprint").expect("warframe part");
        assert!(chassis.id.ends_with("HydroidPrimeChassisComponent"));
        assert_eq!(chassis.set.as_ref().unwrap().parts.len(), 4);
        assert!(index().get("nagantaka prime receiver").expect("weapon part").id.ends_with("NagantakaPrimeReceiver"));
        assert!(index().contains_key("hydroid prime blueprint"));
    }
}
