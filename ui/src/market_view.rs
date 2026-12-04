//! The Market page: the player's warframe.market account and orders, the trades read from the
//! game, and items from the inventory ready to list. Every change to an order is one click by the
//! player; a trade the game confirms closes its order by itself.

use crate::{art::Art, design::*, locale::Language, profile::block, trade::Trade, wfm::{Account, Action, MyOrder}};
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, Layout, Rect, RichText, ScrollArea, Sense, Ui};
use std::collections::HashMap;

/// An owned tradable item: (name, quantity, median sell price, market slug, max rank, variant, image).
/// The variant is warframe.market's subtype (a relic's refinement), when the copies have one.
pub type Sellable = (String, u64, Option<f64>, String, Option<u8>, Option<&'static str>, Option<String>);

#[derive(Default)]
pub struct Page {
    email: String,
    password: String,
    /// Edited price, quantity and visibility per order id.
    drafts: HashMap<String, (u32, u32, bool)>,
    /// The item being listed: (slug, variant of the row, price, quantity, variant chosen here).
    listing: Option<(String, Option<&'static str>, u32, u32, Option<String>)>,
    /// Order waiting for a second click to be deleted.
    confirm_delete: Option<String>,
    filter: String,
}

const CARD: Color32 = Color32::from_rgb(30, 20, 44);
const CARD_HOVER: Color32 = Color32::from_rgb(42, 28, 60);
const TILE: egui::Vec2 = vec2(116., 152.);
/// Inventory tiles drawn at once; the search finds the rest.
const TILES: usize = 60;

/// Market data the page reads under the account lock, copied out once per frame.
struct Snapshot {
    player: Option<String>,
    orders: Vec<MyOrder>,
    busy: bool,
    message: Option<(bool, String)>,
    keyring: bool,
    /// Item id → (slug, name in the page language).
    names: HashMap<String, (String, String)>,
    subtypes: HashMap<String, Vec<String>>,
    /// Slug of each traded item name, for its picture.
    traded: HashMap<String, String>,
}

pub fn show(ui: &mut Ui, page: &mut Page, account: &Account, sellable: &[Sellable], images: &HashMap<String, String>, art: &mut Art, lang: Language) {
    ui.label(RichText::new(lang.text("Mercado", "Market")).font(pixel(37.)));
    ui.label(RichText::new(lang.text("Suas ofertas no warframe.market, as trocas feitas no jogo e o que dá para anunciar do inventário.",
        "Your warframe.market orders, the trades made in game and what you can list from your inventory.")).size(13.).color(MUTED));
    ui.add_space(6.);
    let trades = crate::trade::recent();
    let Ok(snapshot) = account.state.lock().map(|state| Snapshot {
        player: state.player.clone(), orders: state.orders.clone(), busy: state.busy, message: state.message.clone(), keyring: state.keyring,
        names: state.catalog.iter().map(|(id, item)| (id.clone(), (item.slug.clone(), item.name(lang == Language::Pt).to_owned()))).collect(),
        subtypes: state.catalog.values().filter(|item| item.subtypes.len() > 1).map(|item| (item.slug.clone(), item.subtypes.clone())).collect(),
        traded: trades.iter().flat_map(|trade| trade.gave.iter().chain(&trade.got)).filter_map(|(name, _)| {
            let plain = crate::trade::plain_name(name).0;
            let item = state.catalog.values().find(|item| item.name(false).eq_ignore_ascii_case(plain))?;
            Some((name.clone(), item.slug.clone()))
        }).collect(),
    }) else { return };
    if let Some((error, text)) = snapshot.message.as_ref().filter(|(_, text)| !text.is_empty()) {
        ui.label(RichText::new(text).size(12.).color(if *error { AMBER } else { TEAL }));
    }
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.columns(2, |columns| {
            let (left, right) = columns.split_at_mut(1);
            let (left, right) = (&mut left[0], &mut right[0]);
            match &snapshot.player {
                // Restoring the saved session or signing in: no form to type into meanwhile.
                None if snapshot.busy => block(left, lang.text("Conta", "Account"), |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(lang.text("Conectando ao warframe.market…", "Connecting to warframe.market…")).size(12.).color(SOFT));
                    });
                }),
                None => sign_in(left, page, account, snapshot.busy, lang),
                Some(player) => {
                    signed_in(left, player, account, snapshot.busy, snapshot.keyring, lang);
                    my_orders(left, page, account, &snapshot, images, art, lang);
                }
            }
            recent_trades(left, &trades, &snapshot.traded, images, art, lang);
            let listed: Vec<(&str, Option<&str>)> = snapshot.orders.iter().filter(|order| order.kind == "sell")
                .filter_map(|order| snapshot.names.get(&order.item_id).map(|(slug, _)| (slug.as_str(), order.subtype.as_deref()))).collect();
            new_order(right, page, account, sellable, &snapshot.subtypes, art, lang);
            to_list(right, page, sellable, &listed, snapshot.player.is_some() && !snapshot.busy, art, lang);
        });
    });
}

fn sign_in(ui: &mut Ui, page: &mut Page, account: &Account, busy: bool, lang: Language) {
    block(ui, lang.text("Entrar no warframe.market", "Sign in to warframe.market"), |ui| {
        ui.label(RichText::new(lang.text(
            "Use o e-mail e a senha do warframe.market. A senha vai direto para o site e não é guardada; o app guarda só a chave de acesso, no chaveiro do sistema. Contas criadas pelo Steam ou Discord precisam definir uma senha no site antes.",
            "Use your warframe.market e-mail and password. The password goes straight to the site and is not stored; the app only keeps the access key, in the system keyring. Accounts made with Steam or Discord must set a password on the site first.",
        )).size(11.).color(SOFT));
        ui.add_space(6.);
        ui.add(egui::TextEdit::singleline(&mut page.email).hint_text("e-mail").desired_width(f32::INFINITY));
        let password = ui.add(egui::TextEdit::singleline(&mut page.password).password(true).hint_text(lang.text("senha", "password")).desired_width(f32::INFINITY));
        let ready = !busy && page.email.contains('@') && !page.password.is_empty();
        let enter = password.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        ui.horizontal(|ui| {
            if ui.add_enabled(ready, egui::Button::new(lang.text("Entrar", "Sign in"))).clicked() || enter && ready {
                account.run(Action::SignIn { email: page.email.trim().to_owned(), password: std::mem::take(&mut page.password) });
            }
            if busy {
                ui.spinner();
            }
            ui.hyperlink_to(RichText::new(lang.text("criar conta", "create an account")).size(11.), "https://warframe.market/");
        });
    });
}

fn signed_in(ui: &mut Ui, player: &str, account: &Account, busy: bool, keyring: bool, lang: Language) {
    block(ui, lang.text("Conta", "Account"), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(player).font(pixel(16.)).color(INK));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(!busy, egui::Button::new(lang.text("Sair", "Sign out"))).clicked() {
                    account.run(Action::SignOut);
                }
                if ui.add_enabled(!busy, egui::Button::new(lang.text("Atualizar", "Refresh"))).clicked() {
                    account.run(Action::Refresh);
                }
                if busy {
                    ui.spinner();
                }
            });
        });
        ui.label(RichText::new(lang.text("Trocas feitas no jogo fecham a oferta correspondente sozinhas enquanto o app está aberto.",
            "Trades made in game close the matching order by themselves while the app is open.")).size(11.).color(SOFT));
        if !keyring {
            ui.label(RichText::new(lang.text("Sem chaveiro do sistema (secret-tool): será preciso entrar de novo ao reabrir o app.",
                "No system keyring (secret-tool): you will need to sign in again after reopening the app.")).size(11.).color(AMBER));
        }
    });
}

/// Item picture in a dark slot; the art loads in the background.
fn thumb(ui: &mut Ui, art: &mut Art, image: Option<&str>, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let p = ui.painter();
    panel(p, rect, Color32::from_rgb(18, 12, 28), LINE, 5);
    art.draw(p, image, rect.shrink(4.), false);
}

fn my_orders(ui: &mut Ui, page: &mut Page, account: &Account, snapshot: &Snapshot, images: &HashMap<String, String>, art: &mut Art, lang: Language) {
    let busy = snapshot.busy;
    block(ui, &format!("{} ({})", lang.text("Minhas ofertas", "My orders"), snapshot.orders.len()), |ui| {
        if snapshot.orders.is_empty() {
            ui.label(RichText::new(lang.text("Nenhuma oferta. Escolha um item do inventário ao lado para anunciar.", "No orders. Pick an item from your inventory on the right to list it.")).size(12.).color(MUTED));
        }
        for order in &snapshot.orders {
            let (slug, name) = snapshot.names.get(&order.item_id).map_or(("", order.item_id.as_str()), |(slug, name)| (slug.as_str(), name.as_str()));
            let draft = page.drafts.entry(order.id.clone()).or_insert((order.platinum, order.quantity, order.visible));
            egui::Frame::new().fill(CARD).stroke(egui::Stroke::new(1_f32, if order.visible { LINE } else { Color32::from_rgb(52, 38, 66) }))
                .corner_radius(6).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        thumb(ui, art, images.get(slug).map(String::as_str), 48.);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(name).size(13.).strong().color(if order.visible { INK } else { MUTED }));
                            ui.horizontal(|ui| {
                                let (kind, color) = if order.kind == "sell" { (lang.text("VENDA", "SELL"), TEAL) } else { (lang.text("COMPRA", "BUY"), BLUE) };
                                ui.label(RichText::new(kind).font(mono(10.)).color(color));
                                if let Some(rank) = order.rank {
                                    ui.label(RichText::new(format!("{} {rank}", lang.text("nível", "rank"))).size(10.).color(SOFT));
                                }
                                if let Some(subtype) = &order.subtype {
                                    ui.label(RichText::new(crate::profile::subtype_label(subtype, lang)).size(10.).color(SOFT));
                                }
                                if !order.visible {
                                    ui.label(RichText::new(lang.text("oculta", "hidden")).size(10.).color(AMBER));
                                }
                            });
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(format!("×{}", order.quantity)).font(mono(12.)).color(MUTED));
                            ui.add_space(6.);
                            ui.label(RichText::new(order.platinum.to_string()).font(mono(18.)).color(TEAL));
                            let (rect, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                            currency_glyph(ui.painter(), rect.center(), 7., Currency::Platinum);
                        });
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::DragValue::new(&mut draft.0).range(1..=900_000).suffix(" p"));
                        ui.add(egui::DragValue::new(&mut draft.1).range(1..=9999).prefix("×"));
                        ui.checkbox(&mut draft.2, lang.text("visível", "visible"));
                        let changed = *draft != (order.platinum, order.quantity, order.visible);
                        // The market only takes quantities in whole lots.
                        let lot = order.per_trade.unwrap_or(1).max(1);
                        let whole = draft.1 % lot == 0;
                        if !whole {
                            ui.label(RichText::new(format!("{} {lot}", lang.text("múltiplo de", "multiple of"))).size(10.).color(AMBER));
                        }
                        if ui.add_enabled(!busy && changed && whole, egui::Button::new(lang.text("Salvar", "Save"))).clicked() {
                            account.run(Action::Update { id: order.id.clone(), platinum: draft.0, quantity: draft.1, visible: draft.2 });
                        }
                        // The market closes whole lots.
                        let lot = lot.min(order.quantity.max(1));
                        let done = format!("{} {lot}", if order.kind == "sell" { lang.text("Vendi", "Sold") } else { lang.text("Comprei", "Bought") });
                        if ui.add_enabled(!busy, egui::Button::new(done)).clicked() {
                            account.run(Action::Close { id: order.id.clone(), quantity: lot });
                        }
                        let confirming = page.confirm_delete.as_deref() == Some(order.id.as_str());
                        let label = if confirming { lang.text("Confirmar exclusão", "Confirm delete") } else { lang.text("Excluir", "Delete") };
                        if ui.add_enabled(!busy, egui::Button::new(RichText::new(label).color(if confirming { AMBER } else { MUTED }))).clicked() {
                            if confirming {
                                account.run(Action::Delete { id: order.id.clone() });
                                page.confirm_delete = None;
                            } else {
                                page.confirm_delete = Some(order.id.clone());
                            }
                        }
                    });
                });
        }
    });
}

/// One side of a trade window: its title, items (picture, name, count) and platinum.
struct Side<'a> {
    title: &'a str,
    items: Vec<(Option<&'a str>, String, u32)>,
    platinum: u32,
}

/// Two trade panels side by side, as the game's trade window lays them out.
fn trade_sheet(ui: &mut Ui, art: &mut Art, left: &Side, right: &Side) {
    const ROW: f32 = 38.;
    let rows = |side: &Side| side.items.len() + usize::from(side.platinum > 0 || side.items.is_empty());
    let height = 30. + ROW * rows(left).max(rows(right)) as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter().clone();
    let gap = 26.;
    let half = (rect.width() - gap) / 2.;
    let halves = [Rect::from_min_size(rect.min, vec2(half, height)), Rect::from_min_size(pos2(rect.right() - half, rect.top()), vec2(half, height))];
    // Two opposite arrows between the panels; the fonts have no ⇄ glyph.
    let (c, stroke) = (rect.center(), egui::Stroke::new(1.5_f32, SOFT));
    for (y, dir) in [(-4., 1.), (4., -1.)] {
        let (from, to) = (pos2(c.x - 7. * dir, c.y + y), pos2(c.x + 7. * dir, c.y + y));
        p.line_segment([from, to], stroke);
        p.line_segment([to, to + vec2(-4. * dir, -3.)], stroke);
        p.line_segment([to, to + vec2(-4. * dir, 3.)], stroke);
    }
    for (area, side) in halves.into_iter().zip([left, right]) {
        panel(&p, area, Color32::from_rgb(20, 13, 31), LINE, 6);
        p.text(area.left_top() + vec2(9., 9.), Align2::LEFT_TOP, side.title.to_uppercase(), mono(10.), SOFT);
        let mut y = area.top() + 26.;
        let clipped = p.with_clip_rect(area.shrink(1.));
        for (image, name, count) in &side.items {
            let slot = Rect::from_min_size(pos2(area.left() + 8., y), vec2(32., 32.));
            panel(&clipped, slot, Color32::from_rgb(34, 23, 50), LINE, 4);
            art.draw(&clipped, *image, slot.shrink(2.), false);
            let width = area.right() - slot.right() - 16.;
            let mut job = egui::text::LayoutJob::simple(name.clone(), font(11.), INK, width);
            job.wrap.max_rows = 2;
            let galley = clipped.layout_job(job);
            let text_top = slot.center().y - galley.size().y / 2. - if *count > 1 { 5. } else { 0. };
            clipped.galley(pos2(slot.right() + 8., text_top), galley.clone(), INK);
            if *count > 1 {
                clipped.text(pos2(slot.right() + 8., text_top + galley.size().y + 1.), Align2::LEFT_TOP, format!("×{count}"), mono(10.), MUTED);
            }
            y += ROW;
        }
        if side.platinum > 0 {
            currency_glyph(&clipped, pos2(area.left() + 24., y + 16.), 9., Currency::Platinum);
            clipped.text(pos2(area.left() + 48., y + 16.), Align2::LEFT_CENTER, side.platinum.to_string(), mono(16.), TEAL);
        } else if side.items.is_empty() {
            clipped.text(pos2(area.left() + 10., y + 16.), Align2::LEFT_CENTER, "—", font(12.), MUTED);
        }
    }
}

fn ago(at: u64, lang: Language) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs());
    let minutes = now.saturating_sub(at) / 60;
    match minutes {
        0 => lang.text("agora", "just now").to_owned(),
        1..=59 => format!("{} {minutes} min", lang.text("há", "")).trim().to_owned() + lang.text("", " ago"),
        60..=1439 => format!("{} {} h", lang.text("há", ""), minutes / 60).trim().to_owned() + lang.text("", " ago"),
        _ => format!("{} {} d", lang.text("há", ""), minutes / 1440).trim().to_owned() + lang.text("", " ago"),
    }
}

fn recent_trades(ui: &mut Ui, trades: &[Trade], traded: &HashMap<String, String>, images: &HashMap<String, String>, art: &mut Art, lang: Language) {
    block(ui, lang.text("Trocas recentes", "Recent trades"), |ui| {
        if trades.is_empty() {
            ui.label(RichText::new(lang.text(
                "Nenhuma troca ainda. Com o app aberto, cada troca aceita no jogo aparece aqui e fecha a oferta dela no warframe.market.",
                "No trades yet. With the app open, every trade accepted in game shows up here and closes its order on warframe.market.",
            )).size(12.).color(MUTED));
            return;
        }
        let side = |title, items: &[(String, u32)], platinum| Side {
            title,
            items: items.iter().filter(|(name, _)| name != "Platinum")
                .map(|(name, count)| (traded.get(name).and_then(|slug| images.get(slug)).map(String::as_str), name.clone(), *count)).collect(),
            platinum,
        };
        for trade in trades.iter().take(8) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&trade.partner).size(12.).strong().color(INK));
                ui.label(RichText::new(ago(trade.at, lang)).size(11.).color(SOFT));
            });
            trade_sheet(ui, art, &side(lang.text("Você deu", "You gave"), &trade.gave, trade.platinum_gave()), &side(lang.text("Você recebeu", "You got"), &trade.got, trade.platinum_got()));
            let (note, color) = match &trade.note {
                Some(note) => (note.as_str(), if note.starts_with(lang.text("Fechado", "Closed")) { TEAL } else { MUTED }),
                None => (lang.text("Sem conta do warframe.market conectada: nenhuma oferta fechada.", "No warframe.market account signed in: no order closed."), MUTED),
            };
            ui.label(RichText::new(note).size(11.).color(color));
            ui.add_space(6.);
        }
    });
}

/// The order being written, shown as the trade it would make.
fn new_order(ui: &mut Ui, page: &mut Page, account: &Account, sellable: &[Sellable], subtypes: &HashMap<String, Vec<String>>, art: &mut Art, lang: Language) {
    let Some((slug, variant, unit, count, chosen)) = page.listing.as_mut() else { return };
    let Some((name, quantity, price, _, max_rank, _, image)) = sellable.iter().find(|item| item.3 == *slug && item.5 == *variant) else {
        page.listing = None;
        return;
    };
    let mut publish = false;
    let mut cancel = false;
    block(ui, lang.text("Nova oferta", "New order"), |ui| {
        let title = match variant {
            Some(variant) => format!("{name} · {}", crate::profile::subtype_label(variant, lang)),
            None => name.clone(),
        };
        trade_sheet(ui, art,
            &Side { title: lang.text("Você entrega", "You give"), items: vec![(image.as_deref(), title, *count)], platinum: 0 },
            &Side { title: lang.text("Você recebe", "You get"), items: Vec::new(), platinum: *unit * *count });
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(lang.text("Preço por unidade", "Price each")).size(11.).color(SOFT));
            ui.add(egui::DragValue::new(unit).range(1..=900_000).suffix(" p"));
            ui.label(RichText::new(lang.text("Quantidade", "Quantity")).size(11.).color(SOFT));
            ui.add(egui::DragValue::new(count).range(1..=(*quantity).clamp(1, 9999) as u32).prefix("×"));
            ui.label(RichText::new(format!("{} {quantity}", lang.text("de", "of"))).size(10.).color(SOFT));
        });
        if let Some(price) = price {
            ui.label(RichText::new(format!("{} {} p · {}", lang.text("Sugerido", "Suggested"), price.round(),
                lang.text("mediana das 5 vendas mais baratas no site", "median of the 5 cheapest sell offers on the site"))).size(10.).color(SOFT));
        }
        if max_rank.is_some() {
            ui.label(RichText::new(lang.text("Anunciado no nível 0.", "Listed at rank 0.")).size(10.).color(SOFT));
        }
        // Items the market splits in variants the inventory does not tell (fish sizes): the player picks.
        let options = subtypes.get(slug.as_str()).filter(|_| variant.is_none());
        ui.horizontal(|ui| {
            if let Some(options) = options {
                egui::ComboBox::from_id_salt(("variante", slug.as_str())).width(120.)
                    .selected_text(chosen.as_deref().map_or(lang.text("variante…", "variant…"), |subtype| crate::profile::subtype_label(subtype, lang)))
                    .show_ui(ui, |ui| {
                        for option in options {
                            ui.selectable_value(chosen, Some(option.clone()), crate::profile::subtype_label(option, lang));
                        }
                    });
            }
            publish = ui.add_enabled(options.is_none() || chosen.is_some(), egui::Button::new(RichText::new(lang.text("Publicar oferta", "Publish order")).color(TEAL))).clicked();
            cancel = ui.button(lang.text("Cancelar", "Cancel")).clicked();
        });
    });
    if publish {
        account.run(Action::Create { slug: slug.clone(), platinum: *unit, quantity: *count, rank: max_rank.map(|_| 0), subtype: chosen.clone(), visible: true });
    }
    if publish || cancel {
        page.listing = None;
    }
}

/// One inventory item as a card: picture, name, count and suggested price.
fn tile(ui: &mut Ui, art: &mut Art, item: &Sellable, size: egui::Vec2, listed: bool, selected: bool, lang: Language) -> egui::Response {
    let (name, quantity, price, _, _, variant, image) = item;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter().clone();
    let hovered = response.hovered();
    panel(&p, rect, if hovered || selected { CARD_HOVER } else { CARD }, if selected { TEAL } else if hovered { SOFT } else { LINE }, 7);
    let picture = Rect::from_min_size(rect.min + vec2(10., 10.), vec2(rect.width() - 20., 76.));
    art.draw(&p, image.as_deref(), picture, listed);
    if let Some(variant) = variant {
        let label = crate::profile::subtype_label(variant, lang);
        let chip = Rect::from_min_size(rect.min + vec2(6., 6.), vec2(label.chars().count() as f32 * 5.6 + 10., 14.));
        p.rect_filled(chip, 3, Color32::from_rgba_unmultiplied(18, 12, 28, 220));
        p.text(chip.center(), Align2::CENTER_CENTER, label, font(9.), SOFT);
    }
    if listed {
        let chip = Rect::from_min_size(pos2(rect.right() - 62., rect.top() + 6.), vec2(56., 14.));
        p.rect_filled(chip, 3, Color32::from_rgba_unmultiplied(18, 12, 28, 220));
        p.text(chip.center(), Align2::CENTER_CENTER, lang.text("anunciado", "listed"), font(9.), TEAL);
    }
    let mut job = egui::text::LayoutJob::simple(name.clone(), font(11.), if listed { MUTED } else { INK }, rect.width() - 14.);
    job.halign = Align::Center;
    job.wrap.max_rows = 2;
    let galley = p.layout_job(job);
    p.galley(pos2(rect.center().x, picture.bottom() + 5.), galley, INK);
    let bottom = rect.bottom() - 12.;
    p.text(pos2(rect.left() + 9., bottom), Align2::LEFT_CENTER, format!("×{quantity}"), mono(10.), MUTED);
    match price {
        Some(price) => {
            let text = p.layout_no_wrap(format!("{}", price.round()), mono(12.), TEAL);
            let right = rect.right() - 9.;
            currency_glyph(&p, pos2(right - text.size().x - 8., bottom), 5., Currency::Platinum);
            p.galley(pos2(right - text.size().x, bottom - text.size().y / 2.), text, TEAL);
        }
        None => {
            p.text(pos2(rect.right() - 9., bottom), Align2::RIGHT_CENTER, "—", mono(11.), MUTED);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn to_list(ui: &mut Ui, page: &mut Page, sellable: &[Sellable], listed: &[(&str, Option<&str>)], can_list: bool, art: &mut Art, lang: Language) {
    block(ui, lang.text("Anunciar do inventário", "List from inventory"), |ui| {
        ui.label(RichText::new(lang.text("Itens negociáveis da conta, dos mais valiosos. Clique num item para montar a oferta.",
            "Tradable items in your account, most valuable first. Click an item to set up its order.")).size(11.).color(SOFT));
        ui.add(egui::TextEdit::singleline(&mut page.filter).hint_text(lang.text("Buscar item…", "Search item…")).desired_width(f32::INFINITY));
        if !can_list {
            ui.label(RichText::new(lang.text("Entre na conta para anunciar.", "Sign in to list items.")).size(11.).color(AMBER));
        }
        ui.add_space(4.);
        let needle = page.filter.to_lowercase();
        let shown: Vec<&Sellable> = sellable.iter().filter(|item| needle.is_empty() || item.0.to_lowercase().contains(&needle)).collect();
        // As many columns as fit, stretched to the block's width.
        let columns = ((ui.available_width() + 8.) / (TILE.x + 8.)).floor().max(1.);
        let size = vec2((ui.available_width() - 8. * (columns - 1.)) / columns - 0.5, TILE.y);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8., 8.);
            for item in shown.iter().take(TILES) {
                let (slug, variant) = (item.3.as_str(), item.5);
                let is_listed = listed.iter().any(|(listed, subtype)| *listed == slug && (variant.is_none() || *subtype == variant));
                let selected = page.listing.as_ref().is_some_and(|(listing, listing_variant, ..)| listing == slug && *listing_variant == variant);
                let response = tile(ui, art, item, size, is_listed, selected, lang);
                if response.clicked() && can_list && !is_listed {
                    page.listing = Some((slug.to_owned(), variant, item.2.map_or(1, |price| price.round().max(1.) as u32), 1, variant.map(str::to_owned)));
                }
            }
        });
        if shown.len() > TILES {
            ui.label(RichText::new(format!("+{} {}", shown.len() - TILES, lang.text("itens: use a busca", "items: use the search"))).size(11.).color(MUTED));
        }
    });
}
