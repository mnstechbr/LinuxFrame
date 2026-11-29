//! Statistics page: balances over the recorded syncs, estimated value of the tradeable
//! stock, collection by category and the latest inventory changes.

use crate::{catalog::Section, design::*, history::Sync, locale::Language, profile::block};
use eframe::egui::{self, pos2, vec2, Color32, RichText, ScrollArea, Sense, Shape, Stroke, Ui};

/// Everything the page shows, gathered by the app from the history and the catalog.
#[derive(Default)]
pub struct Data {
    pub syncs: Vec<Sync>,
    /// (time, item name, change), newest first.
    pub changes: Vec<(i64, String, i64)>,
    /// (category, owned, known total).
    pub collection: Vec<(Section, usize, usize)>,
    pub value: Value,
    pub mastery: Mastery,
    pub sets: Vec<crate::rewards::SetSale>,
}

/// Mastery from gear (the game does not send the star chart's share).
#[derive(Default)]
pub struct Mastery {
    pub points: u64,
    pub maxed: usize,
    /// Catalog gear below its max rank, owned or not.
    pub missing: usize,
    /// Owned gear still giving mastery: (name, rank, max rank, points left), most points first.
    pub to_level: Vec<(String, u64, u64, u64)>,
}

#[derive(Default)]
pub struct Value {
    /// Sum of quantity × median sell price over the priced items.
    pub total: f64,
    pub priced: usize,
    pub tradeable: usize,
    /// Most valuable holdings: (name, quantity, unit price).
    pub top: Vec<(String, u64, f64)>,
    /// Items in the current price round and how many were fetched.
    pub round: (usize, usize),
}

const BALANCES: [(&str, Currency); 4] = [("RegularCredits", Currency::Credits), ("PremiumCredits", Currency::Platinum),
    ("FusionPoints", Currency::Endo), ("PrimeBucks", Currency::Ducats)];

fn balance_name(currency: Currency, lang: Language) -> &'static str {
    match currency {
        Currency::Credits => lang.text("Créditos", "Credits"),
        Currency::Platinum => lang.text("Platina", "Platinum"),
        Currency::Endo => "Endo",
        Currency::Ducats => lang.text("Ducados", "Ducats"),
    }
}

/// Display name of a balance recorded in the history under its snapshot field name.
pub fn currency_name(field: &str, lang: Language) -> Option<&'static str> {
    match field {
        "PremiumCreditsFree" => Some(lang.text("Platina (presente)", "Platinum (gifted)")),
        _ => BALANCES.iter().find(|(name, _)| *name == field).map(|(_, currency)| balance_name(*currency, lang)),
    }
}

pub fn show(ui: &mut Ui, data: &Data, lang: Language, when: impl Fn(i64) -> String) {
    ui.label(RichText::new(lang.text("Estatísticas", "Statistics")).font(pixel(37.)));
    if let Some(first) = data.syncs.first() {
        ui.label(RichText::new(format!("{} {} {}", lang.number(data.syncs.len() as u64),
            lang.text("sincronizações gravadas desde", "syncs recorded since"), when(first.time))).size(13.).color(MUTED));
    } else {
        ui.label(RichText::new(lang.text("Aguardando a primeira sincronização: abra o Warframe com o coletor ligado e termine uma missão.",
            "Waiting for the first sync: start Warframe with the recorder on and finish a mission.")).size(13.).color(AMBER));
    }
    ui.add_space(6.);
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        // Balances only mean something once a sync was recorded.
        if !data.syncs.is_empty() {
            balances(ui, data, lang);
            ui.add_space(6.);
        }
        ui.columns(2, |columns| {
            value(&mut columns[0], &data.value, lang);
            sets(&mut columns[0], &data.sets, lang);
            collection(&mut columns[0], &data.collection, lang);
            mastery(&mut columns[1], &data.mastery, lang);
            changes(&mut columns[1], &data.changes, lang, &when);
        });
    });
}

fn balances(ui: &mut Ui, data: &Data, lang: Language) {
    let latest = data.syncs.last();
    let previous = data.syncs.len().checked_sub(2).and_then(|index| data.syncs.get(index));
    ui.columns(4, |columns| {
        for ((field, currency), ui) in BALANCES.iter().zip(columns.iter_mut()) {
            let series: Vec<u64> = data.syncs.iter().filter_map(|sync| sync.balances.get(*field).copied()).collect();
            block(ui, "", |ui| {
                ui.horizontal(|ui| {
                    let (icon, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
                    currency_glyph(ui.painter(), icon.center(), 7., *currency);
                    ui.label(RichText::new(balance_name(*currency, lang)).font(pixel(13.)).color(MUTED));
                });
                let current = latest.and_then(|sync| sync.balances.get(*field).copied());
                ui.label(RichText::new(current.map_or("—".to_owned(), |value| lang.number(value))).font(mono(20.)).color(INK));
                let delta = current.zip(previous.and_then(|sync| sync.balances.get(*field).copied()))
                    .map(|(now, before)| now as i64 - before as i64);
                let (text, color) = match delta {
                    Some(0) | None => (lang.text("sem variação na última sincronização", "no change at the last sync").to_owned(), SOFT),
                    Some(delta) => (format!("{}{} {}", if delta > 0 { "+" } else { "−" }, lang.number(delta.unsigned_abs()),
                        lang.text("na última sincronização", "at the last sync")), if delta > 0 { TEAL } else { AMBER }),
                };
                ui.label(RichText::new(text).size(11.).color(color));
                sparkline(ui, &series);
            });
        }
    });
}

/// Balance over the recorded syncs; a flat line until there are two of them.
fn sparkline(ui: &mut Ui, series: &[u64]) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
    let p = ui.painter();
    p.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0_f32, LINE));
    if series.len() < 2 {
        return;
    }
    let (low, high) = series.iter().fold((u64::MAX, 0), |(low, high), value| (low.min(*value), high.max(*value)));
    let span = (high - low).max(1) as f32;
    let points = series.iter().enumerate().map(|(index, value)| pos2(
        rect.left() + rect.width() * index as f32 / (series.len() - 1) as f32,
        rect.bottom() - 2. - (rect.height() - 4.) * (value - low) as f32 / span,
    )).collect();
    p.add(Shape::line(points, Stroke::new(1.5_f32, TEAL)));
}

fn sets(ui: &mut Ui, sets: &[crate::rewards::SetSale], lang: Language) {
    block(ui, lang.text("Vender peças ou conjunto?", "Sell parts or the set?"), |ui| {
        ui.label(RichText::new(lang.text("Conjuntos que as suas peças completam, com o preço do conjunto e a soma das peças avulsas.",
            "Sets your parts complete, with the set price and the sum of the loose parts.")).size(11.).color(SOFT));
        ui.add_space(4.);
        if sets.is_empty() {
            ui.label(RichText::new(lang.text("Nenhum conjunto completo com as suas peças agora.", "Your parts complete no set right now.")).size(12.).color(MUTED));
            return;
        }
        for sale in sets.iter().take(10) {
            let set_wins = sale.set_price >= sale.parts_price;
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}{}", sale.title, if sale.copies > 1 { format!(" ×{}", sale.copies) } else { String::new() })).size(12.).color(INK));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let verdict = if set_wins { lang.text("conjunto", "set") } else { lang.text("peças", "parts") };
                    ui.label(RichText::new(format!("{verdict} +{}", (sale.set_price - sale.parts_price).abs().round())).font(mono(12.)).color(TEAL));
                    ui.label(RichText::new(format!("{} / {}", sale.set_price.round(), sale.parts_price.round())).font(mono(12.)).color(MUTED));
                });
            });
        }
        ui.label(RichText::new(lang.text("conjunto / peças, em platina", "set / parts, in platinum")).size(10.).color(SOFT));
    });
}

fn mastery(ui: &mut Ui, mastery: &Mastery, lang: Language) {
    block(ui, lang.text("Maestria de equipamento", "Gear mastery"), |ui| {
        ui.label(RichText::new(lang.number(mastery.points)).font(mono(26.)).color(INK));
        ui.label(RichText::new(format!("{} {} · {} {}", lang.number(mastery.maxed as u64), lang.text("no nível máximo", "at max rank"),
            lang.number(mastery.missing as u64), lang.text("ainda sem maestria completa", "not fully mastered"))).size(12.).color(MUTED));
        ui.label(RichText::new(lang.text("Missões e junções do mapa estelar não entram: o jogo não as envia.",
            "Star chart missions and junctions are not counted: the game does not send them.")).size(11.).color(SOFT));
        if mastery.to_level.is_empty() {
            return;
        }
        ui.add_space(6.);
        ui.label(RichText::new(format!("{} ({})", lang.text("Já na conta, falta upar", "Owned, still to level"), mastery.to_level.len())).font(pixel(13.)).color(MUTED));
        for (name, rank, cap, left) in mastery.to_level.iter().take(12) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).size(12.).color(INK));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("+{}", lang.number(*left))).font(mono(12.)).color(TEAL));
                    ui.label(RichText::new(format!("{rank}/{cap}")).font(mono(12.)).color(MUTED));
                });
            });
        }
    });
}

fn value(ui: &mut Ui, value: &Value, lang: Language) {
    block(ui, lang.text("Valor estimado do estoque", "Estimated stock value"), |ui| {
        ui.horizontal(|ui| {
            let (icon, _) = ui.allocate_exact_size(vec2(22., 22.), Sense::hover());
            currency_glyph(ui.painter(), icon.center(), 9., Currency::Platinum);
            ui.label(RichText::new(lang.number(value.total.round() as u64)).font(mono(26.)).color(INK));
        });
        ui.label(RichText::new(format!("{} {} {} {}", lang.number(value.priced as u64), lang.text("de", "of"),
            lang.number(value.tradeable as u64), lang.text("itens negociáveis da conta com cotação", "tradeable account items priced")))
            .size(12.).color(MUTED));
        let (total, done) = value.round;
        if done < total {
            ui.label(RichText::new(format!("{} {done}/{total}", lang.text("Atualizando cotações em segundo plano:", "Updating prices in the background:")))
                .size(11.).color(AMBER));
        }
        ui.label(RichText::new(lang.text(
            "Mediana das 5 ofertas de venda online mais baratas do Warframe.market (PC, crossplay), vezes a quantidade. Mods valem como nível 0 e relíquias como intactas; o preço de venda real pode ser menor.",
            "Median of the 5 cheapest online sell offers on Warframe.market (PC, crossplay), times the quantity. Mods count as rank 0 and relics as intact; an actual sale may get less.",
        )).size(11.).color(SOFT));
        if !value.top.is_empty() {
            ui.add_space(4.);
            egui::Grid::new("top-value").num_columns(3).striped(false).spacing(vec2(12., 4.)).show(ui, |ui| {
                for (name, quantity, unit) in &value.top {
                    ui.label(RichText::new(name).size(12.).color(INK));
                    ui.label(RichText::new(format!("×{}", lang.number(*quantity))).font(mono(12.)).color(MUTED));
                    ui.label(RichText::new(format!("{} p", lang.number((unit * *quantity as f64).round() as u64))).font(mono(12.)).color(TEAL));
                    ui.end_row();
                }
            });
        }
    });
}

fn collection(ui: &mut Ui, rows: &[(Section, usize, usize)], lang: Language) {
    block(ui, lang.text("Coleção por categoria", "Collection by category"), |ui| {
        for (section, owned, total) in rows {
            ui.horizontal(|ui| {
                let (icon, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
                glyph(ui.painter(), icon.center(), 7., *section, MUTED);
                ui.allocate_ui_with_layout(vec2(118., 18.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(118.);
                    ui.add(egui::Label::new(RichText::new(section.label(lang)).size(12.).color(INK)).truncate());
                });
                let share = if *total == 0 { 0. } else { *owned as f32 / *total as f32 };
                let (bar, _) = ui.allocate_exact_size(vec2((ui.available_width() - 92.).max(40.), 8.), Sense::hover());
                ui.painter().rect_filled(bar, 3, Color32::from_rgb(36, 22, 58));
                ui.painter().rect_filled(egui::Rect::from_min_size(bar.min, vec2(bar.width() * share, bar.height())), 3, TEAL);
                ui.label(RichText::new(format!("{}/{}", lang.number(*owned as u64), lang.number(*total as u64))).font(mono(11.)).color(MUTED));
            });
        }
        ui.label(RichText::new(lang.text(
            "Itens com posse confirmada sobre os itens do catálogo com posse conhecida.",
            "Items owned out of the catalog items whose ownership is known.",
        )).size(11.).color(SOFT));
    });
}

fn changes(ui: &mut Ui, changes: &[(i64, String, i64)], lang: Language, when: &impl Fn(i64) -> String) {
    block(ui, lang.text("Mudanças recentes", "Recent changes"), |ui| {
        if changes.is_empty() {
            ui.label(RichText::new(lang.text(
                "As mudanças aparecem a partir da segunda sincronização gravada: entre e saia de uma missão ou do relé.",
                "Changes show from the second recorded sync: finish a mission or leave a relay.",
            )).size(12.).color(MUTED));
            return;
        }
        let mut last = None;
        for (time, name, delta) in changes {
            if last != Some(*time) {
                last = Some(*time);
                ui.add_space(4.);
                ui.label(RichText::new(when(*time)).font(pixel(13.)).color(BLUE));
            }
            ui.horizontal(|ui| {
                let (sign, color) = if *delta > 0 { ("+", TEAL) } else { ("−", AMBER) };
                ui.add_sized([74., 16.], egui::Label::new(RichText::new(format!("{sign}{}", lang.number(delta.unsigned_abs())))
                    .font(mono(12.)).color(color)));
                ui.add(egui::Label::new(RichText::new(name).size(12.).color(INK)).truncate());
            });
        }
    });
}
