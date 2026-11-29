use crate::{
    art::Art,
    guide_sources::{self, Mission},
    guides,
    catalog::{Item, Presence},
    design::{font, mono, pixel, AMBER, BLUE, INK, LINE, MUTED, TEAL},
    locale::Language,
    market::{Contract, Market, Order, Orders, Prices, Query},
    profile_data::{item_key, relic_refinement, Acquisition, Drop, Guide, Listing, MarketKind, ProfileData, REFINEMENTS},
    wiki::{self, Lookup, Wiki},
};
use clap::ValueEnum;
use eframe::egui::{self, Align, Color32, Frame, Layout, Margin, RichText, Stroke, Ui};
use flate2::read::GzDecoder;
use std::{collections::HashSet, sync::OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum Tab {
    #[default]
    Summary,
    Obtain,
    Market,
}

impl Tab {
    pub const ALL: [Self; 3] = [Self::Summary, Self::Obtain, Self::Market];

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Summary => lang.text("Resumo", "Summary"),
            Self::Obtain => lang.text("Como obter", "How to obtain"),
            Self::Market => lang.text("Mercado", "Market"),
        }
    }
}

static DATA: OnceLock<Result<ProfileData, serde_json::Error>> = OnceLock::new();

pub fn data() -> Result<&'static ProfileData, &'static serde_json::Error> {
    DATA.get_or_init(|| {
        serde_json::from_reader(std::io::BufReader::new(GzDecoder::new(
            &include_bytes!("../assets/profile.json.gz")[..],
        )))
    }).as_ref()
}

impl ProfileData {
    pub fn listing(&self, item: &Item) -> Vec<&Listing> {
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        for id in &item.ids {
            let key = item_key(id);
            let base = relic_refinement(&key).map(|(base, _)| base).unwrap_or(&key);
            let matching = self.market.get(&key).or_else(|| self.market.get(base));
            for listing in matching.into_iter().flatten() {
                if seen.insert(listing.slug.as_str()) {
                    found.push(listing);
                }
            }
        }
        found.sort_by(|left, right| (left.set, &left.slug).cmp(&(right.set, &right.slug)));
        found
    }

    pub(crate) fn guides<'a>(&'a self, item: &Item) -> Vec<(Option<usize>, &'a Guide)> {
        let mut guides: Vec<_> = item.ids.iter().filter_map(|id| {
            let guide = self.guides.get(&item_key(id))?;
            Some((relic_refinement(id).map(|(_, rank)| rank), guide))
        }).collect();
        guides.sort_by_key(|(rank, _)| *rank);
        guides
    }
}

pub fn quantity(status: Presence, lang: Language) -> String {
    match status {
        Presence::Owned(amount) => lang.number(amount),
        Presence::Missing => "0".to_owned(),
        Presence::Unknown => "—".to_owned(),
    }
}

const SURFACE: Color32 = Color32::from_rgba_premultiplied(26, 16, 43, 239);

pub(crate) fn block<R>(ui: &mut Ui, title: &str, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let result = Frame::new().fill(SURFACE).stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(8).inner_margin(Margin::same(11)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.;
            if !title.is_empty() {
                ui.label(RichText::new(title).font(pixel(18.)).color(INK));
                ui.add_space(2.);
            }
            contents(ui)
        }).inner;
    ui.add_space(3.);
    result
}

fn link(ui: &mut Ui, text: &str, url: impl ToString) {
    ui.hyperlink_to(RichText::new(text).color(TEAL), url);
}

fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.).color(MUTED));
}

fn row(ui: &mut Ui, label: &str, value: &str, color: Color32) {
    ui.horizontal_top(|ui| {
        let width = ui.available_width();
        ui.allocate_ui_with_layout(egui::vec2(width * 0.50, 17.), Layout::top_down(Align::Min), |ui| {
            ui.set_max_width(width * 0.50);
            ui.label(RichText::new(label).size(12.).color(MUTED));
        });
        let remaining = ui.available_width();
        ui.allocate_ui_with_layout(egui::vec2(remaining, 17.), Layout::top_down(Align::Max), |ui| {
            ui.set_max_width(remaining);
            ui.label(RichText::new(value).font(mono(13.)).color(color));
        });
    });
}

/// `rank` is the mod rank picked in the panel (`None`: maximum).
pub fn summary(ui: &mut Ui, item: &Item, data: Option<&ProfileData>, rank: Option<u8>) {
    let lang = Language::of(ui);
    block(ui, lang.text("Na coleção", "In your collection"), |ui| {
        let tint = if matches!(item.status, Presence::Owned(_)) { TEAL } else { MUTED };
        row(ui, lang.text("Quantidade na conta", "Account quantity"), &quantity(item.status, lang), tint);
        let listing = data.and_then(|data| data.listing(item).into_iter().next());
        if let Some(listing) = listing.filter(|listing| listing.kind.contract_type().is_some() || listing.set) {
            let text = if listing.set { lang.text("Conjunto de peças", "Parts set") }
                else { lang.text("Contrato de adversário", "Adversary contract") };
            row(ui, lang.text("Oferta no Mercado", "Market listing"), text, BLUE);
        } else if let Some(tradable) = item.tradable {
            let value = if tradable { lang.text("Sim", "Yes") } else { lang.text("Não", "No") };
            row(ui, lang.text("Negociável", "Tradable"), value, INK);
        }
    });
    if !item.refinements.is_empty() {
        block(ui, lang.text("Por refinamento", "By refinement"), |ui| {
            for &(index, status) in &item.refinements {
                row(ui, refinement(index, lang), &quantity(status, lang), INK);
            }
        });
    }
    if let Some(guide) = data.and_then(|data| data.guides(item).into_iter().map(|(_, guide)| guide)
        .find(|guide| guide.description.is_some() || guide.english_description.is_some())) {
        let description = match lang {
            Language::Pt => guide.description.as_deref(),
            Language::En => guide.english_description.as_deref(),
        };
        if let Some(description) = description {
            block(ui, lang.text("Descrição", "Description"), |ui| {
                if lang == Language::Pt && guide.english_description.as_deref() == Some(description) {
                    note(ui, "Fonte em inglês");
                }
                ui.label(RichText::new(description).font(font(13.)));
            });
        }
    }
    if item.section == crate::catalog::Section::Mods && lang == Language::Pt {
        if let Some(card) = guides::sources().mods.get(&item_key(&item.ids[0])) {
            let picked = rank.and_then(|rank| Some((rank, card.ranks_pt.get(usize::from(rank))?)));
            let (title, stats) = match picked {
                Some((rank, stats)) => (format!("Efeitos no nível {rank}"), stats),
                None => ("Efeitos no nível máximo".to_owned(), &card.stats_pt),
            };
            if !stats.is_empty() {
                block(ui, &title, |ui| {
                    for stat in stats {
                        ui.label(plain_game_text(stat));
                    }
                });
            }
        }
    }
    block(ui, lang.text("Dados técnicos", "Technical details"), |ui| {
        ui.collapsing(lang.text("Identificadores do jogo", "Game identifiers"), |ui| {
            for id in &item.ids {
                ui.add(egui::Label::new(RichText::new(id).color(MUTED).font(mono(11.))).wrap());
            }
        });
    });
}

pub fn obtain(ui: &mut Ui, item: &Item, data: &ProfileData, wiki: &mut Wiki, art: &mut Art) {
    let lang = Language::of(ui);
    let guides = data.guides(item);
    let mut shown = false;
    if let Some((_, first)) = guides.first() {
        if let Some(adversary) = first.adversary {
            let (text, source) = match adversary {
                Acquisition::Lich => (
                    lang.text("Gere um Lich Kuva com esta arma ou receba um Lich convertido de outro jogador. Derrote-o no confronto final em Saturno Próxima e resgate a arma na Forja.", "Spawn a Kuva Lich with this weapon or receive a converted Lich from another player. Vanquish it at the showdown in Saturn Proxima and claim the weapon from the Foundry."),
                    "https://wiki.warframe.com/w/Adversary_System#Kuva",
                ),
                Acquisition::Sister => (
                    lang.text("Gere uma Irmã de Parvos com esta arma ou receba uma Irmã convertida de outro jogador. Derrote-a no confronto final em Netuno Próxima e resgate a arma na Forja.", "Spawn a Sister of Parvos with this weapon or receive a converted Sister from another player. Vanquish her at the showdown in Neptune Proxima and claim the weapon from the Foundry."),
                    "https://wiki.warframe.com/w/Adversary_System#Tenet",
                ),
                Acquisition::Glast => (
                    lang.text("Compre a arma diretamente de Ergo Glast, da Sequência Perrin, em um Relay. Custa 40 Holokeys Corrompidas, obtidas em Tempestades do Void no Railjack.", "Buy this weapon from Ergo Glast of the Perrin Sequence in a Relay. It costs 40 Corrupted Holokeys from Railjack Void Storms."),
                    "https://wiki.warframe.com/w/Tenet_Weapons",
                ),
                Acquisition::Coda => (
                    lang.text("Derrote Technocyte Coda para obter Live Heartcells. Use a moeda com Eleanor no shopping de Höllvania para comprar a arma.", "Vanquish Technocyte Coda for Live Heartcells. Spend them at Eleanor’s shop in Höllvania Central Mall."),
                    "https://www.warframe.com/en/patch-notes/pc/38-5-0",
                ),
            };
            block(ui, lang.text("Como conseguir a arma", "How to get the weapon"), |ui| {
                ui.label(text);
                link(ui, lang.text("Fonte do método", "Acquisition source"), source);
            });
            shown = true;
        }
        let blueprint = first.components.iter().find(|part| part.name == "Blueprint")
            .and_then(|part| data.guides.get(&part.id));
        let mut blueprint_drops: Vec<_> = if first.blueprint_drops.is_empty() {
            blueprint.into_iter().flat_map(|guide| &guide.drops).collect()
        } else {
            first.blueprint_drops.iter().collect()
        };
        let blueprint_known = first.blueprint.is_some() || !blueprint_drops.is_empty();
        if blueprint_known {
            block(ui, lang.text("Obter o diagrama", "Get the blueprint"), |ui| {
                if let Some(source) = &first.blueprint {
                    let english = source.english_method.as_deref().unwrap_or(&source.method);
                    if lang == Language::Pt && english == source.method {
                        ui.label(RichText::new("Fonte · EN").size(10.).color(MUTED));
                    }
                    ui.label(lang.text(&source.method, english));
                    if let Some(price) = &source.price {
                        let cost = match lang {
                            Language::Pt => price.clone(),
                            Language::En => price.replace('.', ",").replace("créditos", "Credits")
                                .replace("de reputação", "Standing"),
                        };
                        row(ui, lang.text("Custo do diagrama", "Blueprint cost"), &cost, AMBER);
                    }
                    link(ui, lang.text("Tabela de diagramas", "Blueprint table"), "https://wiki.warframe.com/w/Blueprints");
                }
                drop_rows(ui, &mut blueprint_drops, art, item);
            });
            shown = true;
        }
        let mut origins: Vec<_> = guides.iter().flat_map(|(_, guide)| &guide.drops).collect();
        let mut seen = HashSet::new();
        origins.retain(|drop| seen.insert((&drop.location, &drop.reward, drop.chance.map(f64::to_bits))));
        if !origins.is_empty() {
            block(ui, lang.text("Onde obter", "Where to obtain"), |ui| drop_rows(ui, &mut origins, art, item));
            shown = true;
        }
        let wiki_title = (item.refinements.is_empty() && first.adversary.is_none())
            .then(|| wiki::title(first.wiki.as_deref(), first.wiki_title.as_deref())).flatten();
        let show_sources = blueprint_known
            || (item.section == crate::catalog::Section::Mods && !origins.is_empty());
        if !show_sources {
            if let Some(title) = wiki_title.as_deref() {
                block(ui, lang.text("Origem na Wiki", "Acquisition on the Wiki"), |ui| {
                    if !wiki_section(ui, wiki, title) && !shown {
                        note(ui, lang.text("Sem dados de obtenção na base local.", "No acquisition information in the local catalog."));
                    }
                });
                shown = true;
            }
        }
        // Adversary weapons come from the vanquished Lich or Sister, not from a blueprint.
        if first.adversary.is_none() && (!first.components.is_empty() || first.credits > 0 || first.seconds > 0) {
            block(ui, lang.text("Fabricação na Forja", "Foundry crafting"), |ui| {
                if first.credits > 0 {
                    row(ui, lang.text("Créditos de fabricação", "Crafting credits"), &lang.number(first.credits), AMBER);
                }
                if first.seconds > 0 {
                    let hours = first.seconds / 3600;
                    let minutes = (first.seconds / 60) % 60;
                    let seconds = first.seconds % 60;
                    let elapsed = [(hours, "h"), (minutes, "min"), (seconds, "s")].into_iter()
                        .filter(|&(amount, _)| amount > 0).map(|(amount, unit)| format!("{amount} {unit}"))
                        .collect::<Vec<_>>().join(" ");
                    row(ui, lang.text("Tempo", "Time"), &elapsed, INK);
                }
                let has_materials = first.components.iter().any(|part| part.name != "Blueprint" || !blueprint_known);
                if has_materials {
                    ui.separator();
                    ui.label(RichText::new(lang.text("Materiais e componentes", "Materials and components"))
                        .font(pixel(15.)).color(TEAL));
                }
                for part in &first.components {
                    if part.name == "Blueprint" && blueprint_known {
                        continue;
                    }
                    let label = data.guides.get(&part.id).and_then(|guide| match lang {
                        Language::Pt => guide.localized_name.as_deref().filter(|name| *name != part.name),
                        Language::En => guide.wiki_title.as_deref(),
                    }).unwrap_or_else(|| component_name(&part.name, lang));
                    let caption = format!("{} × {label}", lang.number(part.count));
                    match data.guides.get(&part.id) {
                        Some(guide) if !guide.drops.is_empty() || guide.wiki.is_some() => {
                            ui.push_id(&part.id, |ui| {
                                ui.collapsing(caption, |ui| {
                                    drop_rows(ui, &mut guide.drops.iter().collect::<Vec<_>>(), art, item);
                                    if let Some(wiki) = &guide.wiki {
                                        link(ui, lang.text("Ver componente na Wiki", "View component on the Wiki"), wiki);
                                    }
                                });
                            });
                        }
                        _ => { ui.label(caption); }
                    }
                }
            });
        }
        if guides.iter().any(|(_, guide)| !guide.rewards.is_empty()) {
            block(ui, lang.text("Recompensas ao abrir", "Rewards on opening"), |ui| {
                for (index, guide) in guides.iter().filter_map(|(rank, guide)| (!guide.rewards.is_empty()).then_some(((*rank)?, *guide))) {
                    ui.collapsing(refinement(index, lang), |ui| {
                        for reward in &guide.rewards {
                            let localized = reward.id.as_ref().and_then(|id| data.guides.get(id))
                                .and_then(|guide| match lang {
                                    Language::Pt => guide.localized_name.as_deref(),
                                    Language::En => guide.wiki_title.as_deref(),
                                });
                            let source = if lang == Language::Pt && localized.is_none() { " [EN]" } else { "" };
                            row(ui, &format!("{}{source}", localized.unwrap_or(&reward.name)), &chance_text(reward.chance, lang), TEAL);
                        }
                    });
                }
            });
            shown = true;
        }
        if show_sources {
            if let Some(title) = wiki_title.as_deref() {
                block(ui, lang.text("Fontes", "Sources"), |ui| {
                    ui.collapsing(lang.text("Guia complementar da Wiki", "Additional Wiki guide"), |ui| {
                        wiki_section(ui, wiki, title);
                    });
                });
            }
        }
    }
    if !shown {
        block(ui, lang.text("Origem", "Source"), |ui| {
            note(ui, lang.text("O catálogo não registra uma fonte de obtenção para este item.",
                "The catalog has no acquisition source for this item."));
        });
    } else if !item.refinements.is_empty() && guides.iter().all(|(_, guide)| guide.drops.is_empty()) {
        note(ui, lang.text("A tabela pública não indica onde encontrar esta relíquia.",
            "The public drop table has no source for this relic."));
    }
}

fn wiki_section(ui: &mut Ui, wiki: &mut Wiki, title: &str) -> bool {
    let lang = Language::of(ui);
    let result = wiki.get(title, false);
    let found = matches!(result, Some(Lookup::Found(_)) | None);
    match result {
        Some(Lookup::Found(excerpt)) => {
            if lang == Language::Pt {
                ui.collapsing("Trecho original em inglês", |ui| {
                    for paragraph in &excerpt.paragraphs {
                        ui.label(RichText::new(paragraph).size(13.));
                    }
                });
            } else {
                for paragraph in &excerpt.paragraphs {
                    ui.label(RichText::new(paragraph).size(13.));
                }
            }
            link(ui, lang.text("Seção completa na Wiki (EN)", "Full Wiki section (EN)"), &excerpt.url);
            ui.hyperlink_to(RichText::new("CC BY-NC-SA 3.0").size(10.).color(MUTED),
                "https://creativecommons.org/licenses/by-nc-sa/3.0/");
        }
        Some(Lookup::NoSection(url)) => {
            ui.add_space(5.);
            link(ui, lang.text("Abrir a Wiki", "Open the Wiki"), url);
        }
        Some(Lookup::Failed) => {
            ui.add_space(5.);
            ui.horizontal_wrapped(|ui| {
                link(ui, lang.text("Abrir a Wiki", "Open the Wiki"), wiki::link(title, None));
                if ui.small_button(lang.text("Tentar carregar", "Retry")).clicked() {
                    wiki.get(title, true);
                }
            });
        }
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(lang.text("Buscando a origem na WARFRAME Wiki…", "Looking up acquisition on the WARFRAME Wiki…")).color(MUTED));
            });
        }
    }
    found
}

pub fn plain_game_text(text: &str) -> String {
    let mut inside = false;
    text.chars().filter(|ch| match *ch {
        '<' => { inside = true; false }
        '>' if inside => { inside = false; false }
        _ => !inside,
    }).collect()
}

fn drop_rows(ui: &mut Ui, rows: &mut [&Drop], art: &mut Art, item: &Item) {
    let lang = Language::of(ui);
    rows.sort_by(|left, right| right.chance.unwrap_or(-1.).total_cmp(&left.chance.unwrap_or(-1.))
        .then_with(|| left.location.cmp(&right.location)));
    let (first, remaining) = rows.split_at(rows.len().min(6));
    for drop in first {
        drop_row(ui, drop, art, item);
    }
    for (index, page) in remaining.chunks(30).enumerate() {
        let start = 7 + index * 30;
        ui.collapsing(format!("{} {}–{}", lang.text("Fontes", "Sources"), start, start + page.len() - 1), |ui| {
            for drop in page {
                drop_row(ui, drop, art, item);
            }
        });
    }
}

fn entity_link(ui: &mut Ui, art: &mut Art, name: &str, page: &str, image: Option<&str>, caption: &str) {
    let (title, anchor) = page.split_once('#').map_or((page, None), |(title, anchor)| (title, Some(anchor)));
    ui.hyperlink_to(RichText::new(name).color(TEAL), wiki::link(title, anchor)).on_hover_ui(|ui| {
        ui.set_width(225.);
        ui.label(RichText::new(name).font(pixel(16.)));
        let (rect, _) = ui.allocate_exact_size(egui::vec2(225., 138.), egui::Sense::hover());
        let painter = ui.painter();
        let loaded = match image {
            Some(file) => art.draw_wiki_file(painter, file, rect, false),
            None => art.draw_wiki_page(painter, title, rect),
        };
        if !loaded {
            let lang = Language::of(ui);
            let label = if art.wiki_unavailable(title, image) {
                lang.text("Imagem indisponível", "Image unavailable")
            } else {
                lang.text("Carregando imagem…", "Loading image…")
            };
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, label, font(12.), MUTED);
        }
        if !caption.is_empty() {
            note(ui, caption);
        }
    });
}

fn mission_links(ui: &mut Ui, art: &mut Art, mission: &Mission, lang: Language, show_planet: bool) {
    ui.horizontal_wrapped(|ui| {
        let caption = guides::entity_name(&mission.tile, lang);
        let image = mission.image.as_deref().or(match mission.tile.as_str() {
            "Albrecht's Laboratories" => Some("Albrecht's_Labs_promo.jpg"),
            _ => None,
        });
        entity_link(ui, art, guides::mission_name(mission, lang), &mission.name, image, caption);
        if show_planet {
            ui.label("·");
            let planet = lang.text(&mission.planet_pt, &mission.planet);
            entity_link(ui, art, planet, &mission.planet, None, lang.text("Planeta", "Planet"));
        }
        note(ui, guides::entity_name(&mission.mode, lang));
    });
}

fn drop_row(ui: &mut Ui, drop: &Drop, art: &mut Art, item: &Item) {
    let lang = Language::of(ui);
    let data = guides::sources();
    let enemy = data.enemies.get(&guide_sources::key(&drop.location));
    let mission = guides::named_mission(&drop.location);
    ui.horizontal_top(|ui| {
        let caption = if drop.location.starts_with("Cephalon Simaris") {
            lang.text("Compra", "Purchase").to_owned()
        } else {
            chance_text(drop.chance, lang)
        };
        ui.add_sized([56., 18.], egui::Label::new(RichText::new(caption).font(mono(12.)).color(TEAL)));
        ui.vertical(|ui| {
            if let Some(enemy) = enemy {
                entity_link(ui, art, &enemy.name, &enemy.page, enemy.image.as_deref(), lang.text("Inimigo", "Enemy"));
                if drop.chance.is_some() {
                    note(ui, lang.text("Chance por abate", "Chance per kill"));
                }
                ui.horizontal_wrapped(|ui| {
                    if !enemy.faction.is_empty() {
                        note(ui, &format!("{} {}", lang.text("Facção:", "Faction:"), guides::faction_name(&enemy.faction, lang)));
                    }
                    for planet in &enemy.planets {
                        entity_link(ui, art, guides::entity_name(planet, lang), planet, None, lang.text("Planeta", "Planet"));
                    }
                    for tile in &enemy.tiles {
                        note(ui, guides::entity_name(tile, lang));
                    }
                });
                let (basis, missions) = guides::missions_for(data, enemy);
                if enemy.faction == "Stalker" {
                    note(ui, lang.text(
                        "Aparece sozinho para caçar quem derrotou chefes com a marca dele: mate chefes de planeta (Assassinato) até ele invadir a missão.",
                        "Hunts players who killed bosses while marked: run planet bosses (Assassination) until he invades."));
                }
                if missions.is_empty() {
                    if enemy.faction != "Stalker" {
                        note(ui, lang.text("A Wiki não indica onde este inimigo aparece. Abra a página dele para detalhes.",
                            "The Wiki lists no location for this enemy. Open its page for details."));
                    }
                } else {
                    let title = match basis {
                        guides::Basis::Listed => lang.text("Onde ele aparece", "Where it appears"),
                        guides::Basis::Tileset => lang.text("Sugestões pelo cenário e facção", "Suggestions by tileset and faction"),
                        guides::Basis::Faction => lang.text("Sugestões: missões contra a facção dele", "Suggestions: missions against its faction"),
                    };
                    ui.label(RichText::new(title).font(pixel(12.)).color(INK));
                    for mission in missions.iter().take(2) {
                        mission_links(ui, art, mission, lang, enemy.planets.len() != 1);
                    }
                    if basis != guides::Basis::Listed {
                        note(ui, lang.text("Sobrevivência e Defesa geram mais inimigos por minuto. A Wiki não publica frequência de aparição.",
                            "Survival and Defense spawn the most enemies per minute. The Wiki has no spawn-frequency data."));
                    }
                    if missions.len() > 2 {
                        ui.collapsing(lang.text("Mais missões", "More missions"), |ui| {
                            for mission in missions.iter().skip(2) {
                                mission_links(ui, art, mission, lang, enemy.planets.len() != 1);
                            }
                        });
                    }
                }
            } else if let Some((mission, suffix)) = mission {
                mission_links(ui, art, mission, lang, true);
                let mut context = suffix.to_owned();
                if lang == Language::Pt {
                    context = context.replace("Rotation", "Rotação").replace("Caches", "Depósitos");
                }
                if let Some((_, after)) = context.split_once(',') {
                    context = after.trim().to_owned();
                }
                if context.starts_with('(') && context.ends_with(')')
                    && context[1..context.len() - 1] == mission.mode {
                    context.clear();
                }
                if !context.is_empty() {
                    note(ui, &context);
                }
            } else if let Some(place) = guides::place(&drop.location) {
                ui.horizontal_wrapped(|ui| {
                    let planet = guides::entity_name(place.planet, lang);
                    entity_link(ui, art, &guides::location_text(place.node, lang), place.node, None, planet);
                    ui.label("·");
                    entity_link(ui, art, planet, place.planet, None, lang.text("Planeta", "Planet"));
                    if let Some(detail) = place.detail {
                        let detail = guides::entity_name(detail, lang);
                        let detail = guides::location_text(&format!("({detail})"), lang);
                        note(ui, detail.trim_start_matches('(').trim_end_matches(')'));
                    }
                });
                if let Some(rotation) = place.rotation {
                    note(ui, &format!("{} {rotation}", lang.text("Rotação", "Rotation")));
                }
            } else {
                ui.label(guides::location_text(guides::entity_name(&drop.location, lang), lang));
            }
            let english_name = sources_english_name(item);
            if !drop.reward.is_empty() && !drop.reward.eq_ignore_ascii_case(&item.name)
                && !english_name.is_some_and(|name| drop.reward.to_lowercase().starts_with(&name.to_lowercase())) {
                note(ui, &drop.reward);
            }
        });
    });
    ui.separator();
}

fn sources_english_name(item: &Item) -> Option<&'static str> {
    data().ok()?.guides.get(&item_key(item.ids.first()?))?.wiki_title.as_deref()
}

fn decimal(value: f64, lang: Language) -> String {
    let formatted = format!("{value:.2}");
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    match lang { Language::Pt => trimmed.replace('.', ","), Language::En => trimmed.to_owned() }
}

fn chance_text(chance: Option<f64>, lang: Language) -> String {
    chance.map(|value| format!("{}%", decimal(value, lang))).unwrap_or_else(|| "—".into())
}

pub(crate) fn component_name(name: &str, lang: Language) -> &str {
    if lang == Language::En {
        return name;
    }
    match name {
        "Blueprint" => "Diagrama",
        "Chassis" => "Chassi",
        "Neuroptics" => "Neurópticos",
        "Systems" => "Sistemas",
        "Orokin Cell" => "Célula Orokin",
        "Barrel" => "Cano",
        "Receiver" => "Receptor",
        "Stock" => "Coronha",
        "Blade" => "Lâmina",
        "Handle" => "Cabo",
        "Grip" => "Empunhadura",
        "String" => "Corda",
        "Link" => "Elo",
        "Upper Limb" => "Braço Superior",
        "Lower Limb" => "Braço Inferior",
        "Head" => "Cabeça",
        "Guard" => "Guarda",
        "Hilt" => "Punho",
        "Disc" => "Disco",
        "Ornament" => "Ornamento",
        "Gauntlet" => "Manopla",
        "Pouch" => "Bolsa",
        "Stars" => "Estrelas",
        "Carapace" => "Carapaça",
        "Cerebrum" => "Cérebro",
        _ => name,
    }
}

#[derive(Default)]
pub struct MarketOptions {
    entry: usize,
    query: Option<Query>,
}

pub fn market(
    ui: &mut Ui,
    item: &Item,
    data: &ProfileData,
    options: &mut MarketOptions,
    market: &mut Market,
) {
    let lang = Language::of(ui);
    let matches = data.listing(item);
    if matches.is_empty() {
        let source = data.guides(item).into_iter().find_map(|(_, guide)| guide.adversary);
        let message = match source {
            Some(Acquisition::Glast) => lang.text("Esta arma é vendida por Ergo Glast por Holokeys Corrompidas. Veja Como obter.", "Ergo Glast sells this weapon for Corrupted Holokeys. See How to obtain."),
            Some(Acquisition::Coda) => lang.text("Esta arma é vendida por Eleanor por Live Heartcells. Veja Como obter.", "Eleanor sells this weapon for Live Heartcells. See How to obtain."),
            _ => lang.text("Sem anúncio vinculado a este item no catálogo do Warframe.market.", "No Warframe.market listing is linked to this item."),
        };
        block(ui, lang.text("Disponibilidade", "Availability"), |ui| note(ui, message));
        return;
    }
    options.entry = options.entry.min(matches.len() - 1);
    let before = options.entry;
    if matches.len() > 1 {
        egui::ComboBox::from_id_salt("market_listing").selected_text(listing_name(matches[before], lang))
            .show_ui(ui, |ui| {
                for (index, item) in matches.iter().enumerate() {
                    ui.selectable_value(&mut options.entry, index, listing_name(item, lang));
                }
            });
    }
    let listing = matches[options.entry];
    if options.entry != before {
        options.query = None;
    }
    let query = options.query.get_or_insert_with(|| Query::new(listing));
    if let Some(kind) = listing.kind.contract_type() {
        block(ui, lang.text("Contratos", "Contracts"), |ui| {
            contract_options(ui, listing.kind, query);
            link(ui, lang.text("Abrir no Warframe.market", "Open on Warframe.market"),
                format!("https://warframe.market/auctions/search?type={kind}&weapon_url_name={}", listing.slug));
        });
        render_quote(ui, market, query);
        return;
    }
    block(ui, lang.text("Cotação", "Quote"), |ui| {
        if listing.set {
            note(ui, lang.text("Preço do conjunto de peças.", "Price for the set of parts."));
        }
        ui.horizontal_wrapped(|ui| {
            link(ui, lang.text("Abrir no Warframe.market", "Open on Warframe.market"),
                format!("https://warframe.market/items/{}", listing.slug));
            note(ui, "PC · Crossplay");
        });
        if !listing.subtypes.is_empty() {
            ui.horizontal(|ui| {
                ui.label(lang.text("Variante", "Variant"));
                let selected = query.subtype.as_deref().map(|value| subtype_label(value, lang)).unwrap_or("—");
                egui::ComboBox::from_id_salt("market_subtype").selected_text(selected).show_ui(ui, |ui| {
                    for subtype in &listing.subtypes {
                        ui.selectable_value(&mut query.subtype, Some(subtype.clone()), subtype_label(subtype, lang));
                    }
                });
            });
        }
        for (label, value, max) in [
            (lang.text("Nível", "Rank"), &mut query.rank, listing.max_rank),
            (lang.text("Cargas", "Charges"), &mut query.charges, listing.max_charges),
            (lang.text("Estrelas âmbar", "Amber stars"), &mut query.amber, listing.max_amber_stars),
            (lang.text("Estrelas ciano", "Cyan stars"), &mut query.cyan, listing.max_cyan_stars),
        ] {
            if let (Some(value), Some(max)) = (value, max) {
                ui.horizontal(|ui| {
                    ui.label(label);
                    egui::ComboBox::from_id_salt(label).selected_text(value.to_string()).show_ui(ui, |ui| {
                        for level in 0..=max {
                            ui.selectable_value(value, level, level.to_string());
                        }
                    });
                });
            }
        }
    });
    render_quote(ui, market, query);
}

fn render_quote(ui: &mut Ui, market: &mut Market, query: &Query) {
    let lang = Language::of(ui);
    let prices = block(ui, "", |ui| {
        ui.horizontal_wrapped(|ui| {
            let retry = ui.add_enabled(!market.pending(), egui::Button::new(lang.text("Atualizar", "Refresh"))).clicked();
            if let Some(quote) = market.quote(query, retry) {
                if let Some((time, prices)) = &quote.prices {
                    let seconds = time.elapsed().as_secs();
                    let age = if seconds < 60 { format!("{seconds} s") } else { format!("{} min", seconds / 60) };
                    let source = match prices {
                        Prices::Orders(_) => lang.text("Ofertas online", "Online offers"),
                        Prices::Contracts(_) => lang.text("Contratos publicados", "Published contracts"),
                    };
                    let checked = format!("{}{age}{}", lang.text("Consultado há ", "Checked "), lang.text("", " ago"));
                    ui.vertical(|ui| {
                        note(ui, &checked);
                        note(ui, source);
                    });
                }
                if let Some(error) = quote.error {
                    note(ui, &error.message(lang));
                }
                quote.prices.as_ref().map(|(_, prices)| prices)
            } else {
                ui.spinner();
                note(ui, lang.text("Consultando ofertas…", "Loading offers…"));
                None
            }
        }).inner
    });
    if let Some(prices) = prices {
        match prices {
            Prices::Orders(orders) => order_rows(ui, orders),
            Prices::Contracts(contracts) => contract_rows(ui, contracts),
        }
    }
}

const ELEMENTS: [(&str, &str); 7] = [
    ("impact", "Impacto"), ("heat", "Calor"), ("cold", "Frio"),
    ("electricity", "Eletricidade"), ("toxin", "Toxina"),
    ("magnetic", "Magnético"), ("radiation", "Radiação"),
];

fn element_label(key: &str, lang: Language) -> &str {
    match lang {
        Language::Pt => ELEMENTS.iter().find(|(element, _)| *element == key).map(|(_, label)| *label).unwrap_or(key),
        Language::En => match key {
            "impact" => "Impact", "heat" => "Heat", "cold" => "Cold",
            "electricity" => "Electricity", "toxin" => "Toxin",
            "magnetic" => "Magnetic", "radiation" => "Radiation",
            _ => key,
        },
    }
}

fn contract_options(ui: &mut Ui, kind: MarketKind, query: &mut Query) {
    let lang = Language::of(ui);
    let label = match kind {
        MarketKind::Lich => lang.text("Contratos de Liches Kuva convertidos", "Converted Kuva Lich contracts"),
        MarketKind::Sister => lang.text("Contratos de Irmãs de Parvos convertidas", "Converted Sister of Parvos contracts"),
        MarketKind::Order => return,
    };
    ui.label(RichText::new(label).color(INK));
    ui.label(RichText::new(lang.text("PC · Crossplay · compra direta", "PC · Crossplay · buy now")).size(11.).color(MUTED));
    ui.horizontal_wrapped(|ui| {
        let selected = query.element.as_deref().map(|value| element_label(value, lang)).unwrap_or(lang.text("Qualquer elemento", "Any element"));
        egui::ComboBox::from_id_salt("contract_element").selected_text(selected).show_ui(ui, |ui| {
            ui.selectable_value(&mut query.element, None, lang.text("Qualquer elemento", "Any element"));
            for (key, _) in ELEMENTS {
                ui.selectable_value(&mut query.element, Some(key.to_owned()), element_label(key, lang));
            }
        });
        egui::ComboBox::from_id_salt("contract_bonus").selected_text(format!("≥ {}%", query.min_bonus)).show_ui(ui, |ui| {
            for value in (25..=60).step_by(5) {
                ui.selectable_value(&mut query.min_bonus, value, format!("≥ {value}%"));
            }
        });
    });
    ui.checkbox(&mut query.ephemera, lang.text("Só com efêmera", "Ephemera only"));
}

fn contract_rows(ui: &mut Ui, contracts: &[Contract]) {
    let lang = Language::of(ui);
    block(ui, lang.text("Contratos à venda", "Contracts for sale"), |ui| {
        if contracts.is_empty() {
            ui.label(RichText::new(lang.text("Nenhum contrato encontrado para esses filtros.", "No contracts found for these filters.")).color(MUTED));
        }
        for offer in contracts {
            let element = element_label(&offer.item.element, lang);
            let ephemera = if offer.item.having_ephemera { lang.text(" · efêmera", " · ephemera") } else { "" };
            let status = match offer.owner.status.as_str() {
                "ingame" => lang.text("no jogo", "in game"), "online" => "online", _ => "offline",
            };
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    if offer.id.len() == 24 && offer.id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                        link(ui, &format!("{}% {element}{ephemera}", decimal(offer.item.damage, lang)),
                            format!("https://warframe.market/auction/{}", offer.id));
                    } else {
                        ui.label(format!("{}% {element}{ephemera}", decimal(offer.item.damage, lang)));
                    }
                    ui.label(RichText::new(status).size(10.).color(MUTED));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(price) = offer.buyout_price {
                        ui.label(RichText::new(format!("{} pl", lang.number(u64::from(price)))).font(mono(14.)).color(AMBER));
                    }
                });
            });
            ui.separator();
        }
    });
}

fn listing_name(listing: &Listing, lang: Language) -> &str {
    lang.text(&listing.name, listing.english_name.as_deref().unwrap_or(&listing.name))
}

/// warframe.market's relic subtypes, by refinement level.
pub const RELIC_SUBTYPES: [&str; 4] = ["intact", "exceptional", "flawless", "radiant"];

fn refinement(index: usize, lang: Language) -> &'static str {
    lang.text(REFINEMENTS[index].1, ["Intact", "Exceptional", "Flawless", "Radiant"][index])
}

pub fn subtype_label(subtype: &str, lang: Language) -> &str {
    match subtype {
        "intact" => refinement(0, lang),
        "exceptional" => refinement(1, lang),
        "flawless" => refinement(2, lang),
        "radiant" => refinement(3, lang),
        "regular" => lang.text("Normal", "Regular"),
        "blueprint" => lang.text("Diagrama", "Blueprint"),
        "crafted" => lang.text("Fabricado", "Crafted"),
        _ => subtype,
    }
}

fn order_rows(ui: &mut Ui, orders: &Orders) {
    let lang = Language::of(ui);
    for (label, rows, buying) in [
        (lang.text("Para comprar", "To buy"), &orders.sell, false),
        (lang.text("Para vender", "To sell"), &orders.buy, true),
    ] {
        block(ui, label, |ui| {
            if rows.is_empty() {
                ui.label(RichText::new(lang.text("Sem ofertas online para este filtro.", "No online offers for this filter.")).color(MUTED).size(12.));
            }
            let mut rows: Vec<&Order> = rows.iter().collect();
            rows.sort_by(|a, b| {
                let ordered = a.unit_price().total_cmp(&b.unit_price());
                if buying { ordered.reverse() } else { ordered }
            });
            for order in rows {
                let price = format!("{} {}", decimal(order.unit_price(), lang), lang.text("pl / un.", "pl / unit"));
                let label = if order.lot() > 1 {
                    format!("{} {} {} {} pl · {} {}", lang.text("Lote", "Lot of"), order.lot(), lang.text("por", "for"),
                        lang.number(u64::from(order.platinum)), order.quantity, lang.text("un.", "units"))
                } else {
                    format!("{} {}", order.quantity, lang.text("un.", "units"))
                };
                row(ui, &label, &price, AMBER);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{self, Account};

    #[test]
    fn packaged_guides_and_market_match_by_game_id() {
        let data = data().unwrap();
        let items = catalog::load(&Account::default(), Language::Pt, catalog::BUILT_IN).unwrap();
        let ash = items.iter().find(|item| item.name == "Ash Prime").unwrap();
        let guide = data.guides(ash)[0].1;
        assert!(guide.components.iter().any(|part| {
            part.name == "Blueprint" && !data.guides[&part.id].drops.is_empty()
        }));
        assert!(data.listing(ash).iter().any(|entry| entry.set && entry.slug == "ash_prime_set"));
        let corinth = items.iter().find(|item| item.name == "Corinth").unwrap();
        assert!(data.guides(corinth)[0].1.blueprint.as_ref().unwrap().method.contains("Mercado"));
        for (name, kind, slug) in [
            ("Nukor Kuva", MarketKind::Lich, "kuva_nukor"),
            ("Arca Plasmor Tenet", MarketKind::Sister, "tenet_arca_plasmor"),
        ] {
            let item = items.iter().find(|item| item.name == name).unwrap();
            assert!(data.listing(item).iter().any(|entry| entry.kind == kind && entry.slug == slug));
            assert!(data.guides(item)[0].1.adversary.is_some());
        }
        let glast = items.iter().find(|item| item.name == "Agendus Tenet").unwrap();
        assert!(matches!(data.guides(glast)[0].1.adversary, Some(Acquisition::Glast)));
        assert!(data.listing(glast).is_empty());
        let relic = items.iter().find(|item| item.name == "Relíquia Lith A1").unwrap();
        assert!(data.listing(relic).iter().any(|entry| entry.slug == "lith_a1_relic"));
        assert!(!data.guides(relic)[0].1.rewards.is_empty());
        let obtainable = items.iter().find(|item| item.name == "Relíquia Lith A13").unwrap();
        assert!(data.guides(obtainable).iter().any(|(_, guide)| {
            guide.drops.iter().any(|drop| drop.location.contains("Apollodorus"))
        }));
    }
}
