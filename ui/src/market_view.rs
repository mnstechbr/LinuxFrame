//! The Market page: the player's warframe.market account and orders, and items from the
//! inventory ready to list. Every change to an order is one click by the player.

use crate::{design::*, locale::Language, profile::block, wfm::{Account, Action, MyOrder}};
use eframe::egui::{self, Align, Layout, RichText, ScrollArea, Ui};
use std::collections::HashMap;

/// An owned tradable item: (name, quantity, median sell price, market slug, max rank, variant).
/// The variant is warframe.market's subtype (a relic's refinement), when the copies have one.
pub type Sellable = (String, u64, Option<f64>, String, Option<u8>, Option<&'static str>);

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

pub fn show(ui: &mut Ui, page: &mut Page, account: &Account, sellable: &[Sellable], lang: Language) {
    ui.label(RichText::new(lang.text("Mercado", "Market")).font(pixel(37.)));
    ui.label(RichText::new(lang.text("Suas ofertas no warframe.market e o que dá para anunciar do inventário.",
        "Your warframe.market orders and what you can list from your inventory.")).size(13.).color(MUTED));
    ui.add_space(6.);
    let state = account.state.lock().map(|state| (state.player.clone(), state.orders.clone(), state.busy, state.message.clone(), state.keyring,
        state.catalog.iter().map(|(id, item)| (id.clone(), (item.slug.clone(), item.name(lang == Language::Pt).to_owned()))).collect::<HashMap<_, _>>(),
        state.catalog.values().filter(|item| item.subtypes.len() > 1).map(|item| (item.slug.clone(), item.subtypes.clone())).collect::<Vec<_>>()));
    let Ok((player, orders, busy, message, keyring, names, catalog_subtypes)) = state else { return };
    if let Some((error, text)) = message.filter(|(_, text)| !text.is_empty()) {
        ui.label(RichText::new(text).size(12.).color(if error { AMBER } else { TEAL }));
    }
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.columns(2, |columns| {
            match &player {
                None => sign_in(&mut columns[0], page, account, busy, lang),
                Some(player) => {
                    signed_in(&mut columns[0], player, account, busy, keyring, lang);
                    my_orders(&mut columns[0], page, account, &orders, &names, busy, lang);
                }
            }
            let subtypes: HashMap<&str, &[String]> = catalog_subtypes.iter().map(|(slug, subtypes)| (slug.as_str(), subtypes.as_slice())).collect();
            let listed: Vec<(&str, Option<&str>)> = orders.iter().filter(|order| order.kind == "sell")
                .filter_map(|order| names.get(&order.item_id).map(|(slug, _)| (slug.as_str(), order.subtype.as_deref()))).collect();
            to_list(&mut columns[1], page, account, sellable, &listed, &subtypes, player.is_some() && !busy, lang);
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
        if !keyring {
            ui.label(RichText::new(lang.text("Sem chaveiro do sistema (secret-tool): será preciso entrar de novo ao reabrir o app.",
                "No system keyring (secret-tool): you will need to sign in again after reopening the app.")).size(11.).color(AMBER));
        }
    });
}

fn my_orders(ui: &mut Ui, page: &mut Page, account: &Account, orders: &[MyOrder], names: &HashMap<String, (String, String)>, busy: bool, lang: Language) {
    block(ui, &format!("{} ({})", lang.text("Minhas ofertas", "My orders"), orders.len()), |ui| {
        if orders.is_empty() {
            ui.label(RichText::new(lang.text("Nenhuma oferta. Anuncie itens do inventário ao lado.", "No orders. List items from your inventory on the right.")).size(12.).color(MUTED));
        }
        for order in orders {
            let name = names.get(&order.item_id).map_or(order.item_id.as_str(), |(_, name)| name.as_str());
            let draft = page.drafts.entry(order.id.clone()).or_insert((order.platinum, order.quantity, order.visible));
            ui.horizontal_wrapped(|ui| {
                let kind = if order.kind == "sell" { lang.text("venda", "sell") } else { lang.text("compra", "buy") };
                ui.label(RichText::new(format!("{name}{}", order.rank.map_or(String::new(), |rank| format!(" [{rank}]")) + &order.subtype.as_deref().map_or(String::new(), |subtype| format!(" · {}", crate::profile::subtype_label(subtype, lang))))).size(12.).color(if order.visible { INK } else { MUTED }));
                ui.label(RichText::new(kind).size(10.).color(SOFT));
            });
            ui.horizontal(|ui| {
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
                let lot = order.per_trade.unwrap_or(1).max(1).min(order.quantity.max(1));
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
            ui.add_space(4.);
        }
    });
}

fn to_list(ui: &mut Ui, page: &mut Page, account: &Account, sellable: &[Sellable], listed: &[(&str, Option<&str>)], subtypes: &HashMap<&str, &[String]>, can_list: bool, lang: Language) {
    block(ui, lang.text("Anunciar do inventário", "List from inventory"), |ui| {
        ui.label(RichText::new(lang.text("Itens negociáveis da conta, dos mais valiosos. O preço sugerido é a mediana das 5 ofertas de venda mais baratas.",
            "Tradable items in your account, most valuable first. The suggested price is the median of the 5 cheapest sell offers.")).size(11.).color(SOFT));
        ui.add(egui::TextEdit::singleline(&mut page.filter).hint_text(lang.text("Buscar item…", "Search item…")).desired_width(f32::INFINITY));
        let needle = page.filter.to_lowercase();
        for (name, quantity, price, slug, max_rank, variant) in sellable.iter().filter(|(name, ..)| needle.is_empty() || name.to_lowercase().contains(&needle)).take(40) {
            let variant_name = variant.map(|variant| crate::profile::subtype_label(variant, lang));
            let this = (slug.as_str(), *variant);
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).size(12.).color(INK));
                if let Some(variant_name) = variant_name {
                    ui.label(RichText::new(variant_name).size(11.).color(SOFT));
                }
                ui.label(RichText::new(format!("×{quantity}")).font(mono(11.)).color(MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if listed.iter().any(|(listed, subtype)| *listed == this.0 && (this.1.is_none() || *subtype == this.1)) {
                        ui.label(RichText::new(lang.text("anunciado", "listed")).size(11.).color(TEAL));
                    } else if ui.add_enabled(can_list, egui::Button::new(lang.text("Anunciar", "List"))).clicked() {
                        page.listing = Some((slug.clone(), *variant, price.map_or(1, |price| price.round().max(1.) as u32), 1, variant.map(str::to_owned)));
                    }
                    ui.label(RichText::new(price.map_or("—".to_owned(), |price| format!("{} p", price.round()))).font(mono(12.)).color(TEAL));
                });
            });
            if let Some((_, _, platinum, count, chosen)) = page.listing.as_mut().filter(|(listing, listed_variant, ..)| listing == slug && listed_variant == variant) {
                let mut publish = false;
                let mut cancel = false;
                ui.horizontal(|ui| {
                    ui.add_space(12.);
                    ui.add(egui::DragValue::new(platinum).range(1..=900_000).suffix(" p"));
                    ui.add(egui::DragValue::new(count).range(1..=(*quantity).clamp(1, 9999) as u32).prefix("×"));
                    ui.label(RichText::new(format!("{} {quantity}{}", lang.text("de", "of"), variant_name.map_or(String::new(), |name| format!(" · {name}")))).size(10.).color(SOFT));
                    if max_rank.is_some() {
                        ui.label(RichText::new(lang.text("nível 0", "rank 0")).size(10.).color(SOFT));
                    }
                    // Items the market splits in variants the inventory does not tell (fish sizes): the player picks.
                    let options = subtypes.get(slug.as_str()).filter(|_| variant.is_none());
                    if let Some(options) = options {
                        egui::ComboBox::from_id_salt(("variante", slug.as_str())).width(110.)
                            .selected_text(chosen.as_deref().map_or(lang.text("variante…", "variant…"), |subtype| crate::profile::subtype_label(subtype, lang)))
                            .show_ui(ui, |ui| {
                                for option in options.iter() {
                                    ui.selectable_value(chosen, Some(option.clone()), crate::profile::subtype_label(option, lang));
                                }
                            });
                    }
                    publish = ui.add_enabled(options.is_none() || chosen.is_some(), egui::Button::new(lang.text("Publicar", "Publish"))).clicked();
                    cancel = ui.button(lang.text("Cancelar", "Cancel")).clicked();
                });
                if publish {
                    account.run(Action::Create { slug: slug.clone(), platinum: *platinum, quantity: *count, rank: max_rank.map(|_| 0), subtype: chosen.clone(), visible: true });
                }
                if publish || cancel {
                    page.listing = None;
                }
            }
        }
        if !can_list {
            ui.add_space(4.);
            ui.label(RichText::new(lang.text("Entre na conta para anunciar.", "Sign in to list items.")).size(11.).color(MUTED));
        }
    });
}
