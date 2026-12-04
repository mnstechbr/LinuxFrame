//! The player's warframe.market account: sign in, their orders, and listing items. Third-party
//! apps can only sign in through the v1 flow (e-mail and password exchanged for a JWT); the
//! password goes straight to warframe.market and is never stored. The JWT is kept in the
//! system keyring (libsecret, through `secret-tool`). Requests run one at a time on a worker
//! thread, spaced to respect the service's 3 requests per second.

use crate::locale::Language;
use serde::Deserialize;
use serde_json::{json, Value};
#[cfg(unix)]
use std::{io::Write, process::{Command, Stdio}};
use std::{
    collections::HashMap,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

const API: &str = "https://api.warframe.market";
const AGENT: &str = "LinuxFrame/0.1 (desktop inventory; +https://github.com/mnstechbr/LinuxFrame)";
const SPACING: Duration = Duration::from_millis(400);
/// Keyring attributes of the stored token.
#[cfg(unix)]
const SECRET: [&str; 4] = ["application", "linuxframe", "service", "warframe.market"];

/// An item of the market catalog.
#[derive(Clone, Debug, Deserialize, serde::Serialize)]
pub struct CatalogItem {
    pub id: String,
    pub slug: String,
    #[serde(rename = "gameRef", default)]
    pub game_ref: String,
    #[serde(default)]
    i18n: HashMap<String, Names>,
    /// Variants the market lists separately (relic refinements, fish sizes…).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subtypes: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, serde::Serialize)]
struct Names {
    #[serde(default)]
    name: String,
}

impl CatalogItem {
    pub fn name(&self, portuguese: bool) -> &str {
        let english = self.i18n.get("en").map_or(self.slug.as_str(), |names| names.name.as_str());
        if portuguese { self.i18n.get("pt").map_or(english, |names| names.name.as_str()) } else { english }
    }
}

/// One of the player's orders.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MyOrder {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub platinum: u32,
    pub quantity: u32,
    #[serde(default)]
    pub rank: Option<u8>,
    #[serde(default)]
    pub subtype: Option<String>,
    /// Lot size: closing records whole lots.
    #[serde(default)]
    pub per_trade: Option<u32>,
    pub visible: bool,
    #[serde(default)]
    pub item_id: String,
}

pub enum Action {
    SignIn { email: String, password: String },
    SignOut,
    Refresh,
    /// `subtype` is the variant listed (a relic's refinement); `None` takes the item's first.
    Create { slug: String, platinum: u32, quantity: u32, rank: Option<u8>, subtype: Option<String>, visible: bool },
    Update { id: String, platinum: u32, quantity: u32, visible: bool },
    /// Records `quantity` as traded: a full close removes the order.
    Close { id: String, quantity: u32 },
    Delete { id: String },
    /// A trade the game confirmed: close the order it settled.
    Traded(crate::trade::Trade),
}

#[derive(Default)]
pub struct State {
    /// In-game name of the signed-in player.
    pub player: Option<String>,
    pub orders: Vec<MyOrder>,
    pub busy: bool,
    /// Last result to show: (is error, text).
    pub message: Option<(bool, String)>,
    /// Market catalog by item id, and item id by game id (inventory id without the leading slash).
    pub catalog: HashMap<String, CatalogItem>,
    pub by_game: HashMap<String, String>,
    /// Whether the token could be kept in the keyring.
    pub keyring: bool,
}

pub struct Account {
    pub state: Arc<Mutex<State>>,
    send: mpsc::Sender<Action>,
}

impl Account {
    pub fn new(ctx: &eframe::egui::Context) -> Self {
        // Busy from the start: the worker loads the catalog and restores the saved session first.
        let state = Arc::new(Mutex::new(State { keyring: which_secret_tool(), busy: true, ..State::default() }));
        let (send, receive) = mpsc::channel();
        let (shared, ctx) = (state.clone(), ctx.clone());
        let _ = std::thread::Builder::new().name("warframe-market".into()).spawn(move || worker(&shared, &receive, &ctx));
        *SENDER.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(send.clone());
        Self { state, send }
    }

    pub fn run(&self, command: Action) {
        if let Ok(mut state) = self.state.lock() {
            state.busy = true;
            state.message = None;
        }
        let _ = self.send.send(command);
    }
}

/// The worker's queue, for trades read from EE.log on another thread.
static SENDER: Mutex<Option<mpsc::Sender<Action>>> = Mutex::new(None);

/// Hands a finished trade to the worker; without a market account it stays only in the list.
pub fn traded(trade: crate::trade::Trade) {
    if let Some(send) = SENDER.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref() {
        let _ = send.send(Action::Traded(trade));
    }
}

/// Whether a session was kept, so the account starts with the app and follows trades.
pub fn saved_session() -> bool {
    load_token().is_some()
}

fn lock(state: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct Client {
    agent: ureq::Agent,
    token: Option<String>,
    last: Option<Instant>,
    lang: Language,
}

/// A request's outcome: the JSON body, or a message for the player.
type Reply = Result<Value, String>;

impl Client {
    fn call(&mut self, method: &str, path: &str, body: Option<Value>) -> Reply {
        if let Some(last) = self.last {
            std::thread::sleep(SPACING.saturating_sub(last.elapsed()));
        }
        self.last = Some(Instant::now());
        let url = format!("{API}{path}");
        let mut request = ureq::http::Request::builder().method(method).uri(&url)
            .header("User-Agent", AGENT).header("Accept", "application/json")
            .header("Platform", "pc").header("Crossplay", "true").header("Language", "pt");
        if let Some(token) = &self.token {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        let result = match body {
            Some(body) => self.agent.run(request.header("Content-Type", "application/json").body(body.to_string()).map_err(|error| error.to_string())?),
            None => self.agent.run(request.body(()).map_err(|error| error.to_string())?),
        };
        let mut response = result.map_err(|_| self.lang.text("Não foi possível conectar ao warframe.market.", "Could not reach warframe.market.").to_owned())?;
        let status = response.status().as_u16();
        let value: Value = response.body_mut().with_config().limit(4 * 1024 * 1024).read_json().unwrap_or(Value::Null);
        match status {
            200..=299 => Ok(value),
            401 => Err(self.lang.text("Sessão do warframe.market expirada: entre de novo.", "warframe.market session expired: sign in again.").into()),
            429 => Err(self.lang.text("Muitas consultas ao warframe.market: tente em instantes.", "Too many requests to warframe.market: try again shortly.").into()),
            _ => Err(format!("{} ({status}): {}", self.lang.text("warframe.market recusou", "warframe.market refused"), error_text(&value))),
        }
    }

    /// v1 sign-in: the token comes back in the Authorization header.
    fn sign_in(&mut self, email: &str, password: &str) -> Result<String, String> {
        let request = ureq::http::Request::builder().method("POST").uri(format!("{API}/v1/auth/signin"))
            .header("User-Agent", AGENT).header("Content-Type", "application/json").header("Accept", "application/json")
            .header("Authorization", "JWT").header("Platform", "pc").header("Language", "en")
            .body(json!({ "email": email, "password": password, "device_id": "linuxframe", "auth_type": "header" }).to_string())
            .map_err(|error| error.to_string())?;
        let mut response = self.agent.run(request).map_err(|_| self.lang.text("Não foi possível conectar ao warframe.market.", "Could not reach warframe.market.").to_owned())?;
        let status = response.status().as_u16();
        let header = response.headers().get("authorization").and_then(|value| value.to_str().ok()).map(str::to_owned);
        let value: Value = response.body_mut().read_json().unwrap_or(Value::Null);
        match (status, header) {
            (200..=299, Some(header)) => header.split_whitespace().nth(1).map(str::to_owned).ok_or_else(|| self.lang.text("Resposta de login inesperada.", "Unexpected sign-in reply.").into()),
            (400 | 401 | 403, _) => Err(format!("{}: {}", self.lang.text("Login recusado", "Sign-in refused"), error_text(&value))),
            (status, _) => Err(format!("{} ({status}).", self.lang.text("warframe.market recusou o login", "warframe.market refused the sign-in"))),
        }
    }
}

/// The error the service gave, in a short line (never echoes request data back).
fn error_text(value: &Value) -> String {
    let error = value.get("error").unwrap_or(value);
    let text = match error {
        Value::String(text) => text.clone(),
        Value::Null => "-".into(),
        other => other.to_string(),
    };
    text.chars().take(200).collect()
}

fn worker(state: &Mutex<State>, receive: &mpsc::Receiver<Action>, ctx: &eframe::egui::Context) {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).http_status_as_error(false).build().into();
    let mut client = Client { agent, token: load_token(), last: None, lang: Language::current(ctx) };
    let done = |result: Result<String, String>| {
        if let Err(error) = &result {
            crate::diag::event("mercado-erro", serde_json::json!({ "msg": error }));
        }
        let mut state = lock(state);
        state.busy = false;
        state.message = Some(match result {
            Ok(text) => (false, text),
            Err(text) => (true, text),
        });
        ctx.request_repaint();
    };
    // The catalog maps item ids to names and inventory ids; then a saved session comes back.
    match load_catalog(&mut client) {
        Ok(items) => {
            let mut state = lock(state);
            state.by_game = items.values().map(|item| (item.game_ref.trim_start_matches('/').to_owned(), item.id.clone())).collect();
            state.catalog = items;
        }
        Err(error) => done(Err(error)),
    }
    if client.token.is_some() {
        let result = refresh(&mut client, state);
        if result.is_err() {
            client.token = None;
        }
        done(result.map(|()| String::new()));
    } else {
        lock(state).busy = false;
    }
    ctx.request_repaint();
    for command in receive {
        client.lang = Language::current(ctx);
        let lang = client.lang;
        let result = match command {
            Action::SignIn { email, password } => client.sign_in(&email, &password).and_then(|token| {
                let kept = store_token(&token);
                client.token = Some(token);
                lock(state).keyring = kept;
                refresh(&mut client, state).map(|()| lang.text("Conectado ao warframe.market.", "Signed in to warframe.market.").into())
            }),
            Action::SignOut => {
                client.token = None;
                clear_token();
                let mut shared = lock(state);
                shared.player = None;
                shared.orders.clear();
                Ok(lang.text("Você saiu do warframe.market.", "Signed out of warframe.market.").into())
            }
            Action::Refresh => refresh(&mut client, state).map(|()| String::new()),
            Action::Create { slug, platinum, quantity, rank, subtype, visible } => client.call("GET", &format!("/v2/item/{slug}"), None).and_then(|item| {
                let data = &item["data"];
                let mut body = json!({ "itemId": data["id"], "type": "sell", "platinum": platinum, "quantity": quantity, "visible": visible });
                if data.get("maxRank").is_some_and(|rank| !rank.is_null()) {
                    body["rank"] = json!(rank.unwrap_or(0));
                }
                if data["bulkTradable"].as_bool() == Some(true) {
                    body["perTrade"] = json!(1);
                }
                // Sculptures need their stars, which the inventory does not tell.
                if data.get("maxAmberStars").is_some_and(|stars| !stars.is_null()) || data.get("maxCyanStars").is_some_and(|stars| !stars.is_null()) {
                    return Err(lang.text("Esculturas Ayatan precisam das estrelas encaixadas: anuncie pelo site.", "Ayatan sculptures need their socketed stars: list them on the site.").to_owned());
                }
                // Exactly the variant asked for; without one, the item's first (parts "blueprint").
                let subtypes = data["subtypes"].as_array().cloned().unwrap_or_default();
                let chosen = match &subtype {
                    Some(wanted) => Some(subtypes.iter().find(|known| known.as_str() == Some(wanted.as_str())).ok_or_else(|| format!("{} {wanted}.",
                        lang.text("O warframe.market não oferece esta variante:", "warframe.market does not offer this variant:")))?),
                    // Several variants and none chosen: the order would guess.
                    None if subtypes.len() > 1 => return Err(lang.text("Escolha a variante antes de publicar.", "Choose the variant before publishing.").to_owned()),
                    None => subtypes.first(),
                };
                if let Some(chosen) = chosen {
                    body["subtype"] = chosen.clone();
                }
                client.call("POST", "/v2/order", Some(body))
            }).and_then(|_| after(&mut client, state, lang.text("Oferta publicada.", "Order published."))),
            Action::Update { id, platinum, quantity, visible } => client.call("PATCH", &format!("/v2/order/{id}"), Some(json!({ "platinum": platinum, "quantity": quantity, "visible": visible })))
                .and_then(|_| after(&mut client, state, lang.text("Oferta atualizada.", "Order updated."))),
            Action::Close { id, quantity } => client.call("POST", &format!("/v2/order/{id}/close"), Some(json!({ "quantity": quantity })))
                .and_then(|_| after(&mut client, state, lang.text("Venda registrada.", "Sale recorded."))),
            Action::Delete { id } => client.call("DELETE", &format!("/v2/order/{id}"), None)
                .and_then(|_| after(&mut client, state, lang.text("Oferta excluída.", "Order deleted."))),
            Action::Traded(trade) => {
                let result = close_traded(&mut client, state, &trade);
                crate::trade::noted(trade.at, match &result { Ok(text) | Err(text) => text.clone() });
                result
            }
        };
        done(result);
    }
}

/// After a change the site accepted: the order list again. A failed reload still says the change
/// was made, so the player does not repeat it.
fn after(client: &mut Client, state: &Mutex<State>, done: &str) -> Result<String, String> {
    refresh(client, state).map(|()| done.to_owned()).map_err(|error| {
        format!("{done} {} {error}", client.lang.text("A lista de ofertas não atualizou:", "The order list did not reload:"))
    })
}

/// Closes the order a trade settled: items sold for platinum close sell orders, items bought
/// with platinum close buy orders. Trades without platinum are not market deals.
fn close_traded(client: &mut Client, state: &Mutex<State>, trade: &crate::trade::Trade) -> Result<String, String> {
    let lang = client.lang;
    if client.token.is_none() {
        return Err(lang.text("Sem conta do warframe.market: feche a oferta no site.", "No warframe.market account: close the order on the site.").into());
    }
    let (kind, items) = if trade.platinum_got() > 0 {
        ("sell", &trade.gave)
    } else if trade.platinum_gave() > 0 {
        ("buy", &trade.got)
    } else {
        return Ok(lang.text("Troca sem platina: nenhuma oferta alterada.", "Trade without platinum: no order changed.").into());
    };
    refresh(client, state)?;
    let mut closes = Vec::new();
    {
        let shared = lock(state);
        for (name, count) in items.iter().filter(|(name, _)| name != "Platinum") {
            let (plain, subtype) = crate::trade::plain_name(name);
            let found = shared.orders.iter().find(|order| order.kind == kind
                && (subtype.is_none() || order.subtype.as_deref() == subtype)
                && shared.catalog.get(&order.item_id).is_some_and(|item| item.name(false).eq_ignore_ascii_case(plain) || item.name(true).eq_ignore_ascii_case(plain)));
            if let Some(order) = found {
                // The market closes whole lots, at most what the order still has.
                let lot = order.per_trade.unwrap_or(1).max(1).min(order.quantity.max(1));
                let quantity = ((*count).min(order.quantity) / lot * lot).max(lot);
                closes.push((order.id.clone(), quantity, format!("{plain} ×{quantity}")));
            }
        }
    }
    if closes.is_empty() {
        return Ok(lang.text("Nenhuma oferta sua corresponde a esta troca.", "None of your orders matches this trade.").into());
    }
    let mut done = Vec::new();
    for (id, quantity, label) in closes {
        client.call("POST", &format!("/v2/order/{id}/close"), Some(json!({ "quantity": quantity })))?;
        done.push(label);
    }
    after(client, state, &format!("{} {}.", lang.text("Fechado no warframe.market:", "Closed on warframe.market:"), done.join(", ")))
}

/// Player name and orders.
fn refresh(client: &mut Client, state: &Mutex<State>) -> Result<(), String> {
    let me = client.call("GET", "/v2/me", None)?;
    let orders = client.call("GET", "/v2/orders/my", None)?;
    let orders: Vec<MyOrder> = serde_json::from_value(orders["data"].clone()).map_err(|_| client.lang.text("Resposta inesperada do warframe.market.", "Unexpected reply from warframe.market.").to_owned())?;
    let mut state = lock(state);
    state.player = me["data"]["ingameName"].as_str().map(str::to_owned);
    state.orders = orders;
    Ok(())
}

/// The market catalog, kept on disk and fetched again only when its version changes.
fn load_catalog(client: &mut Client) -> Result<HashMap<String, CatalogItem>, String> {
    let path = crate::home_cache().join("warframe-market-items-2.json");
    let version = client.call("GET", "/v2/versions", None).ok().and_then(|value| value["data"]["collections"]["items"].as_str().map(str::to_owned));
    let cached: Option<(String, Vec<CatalogItem>)> = std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let items = match cached {
        Some((tag, items)) if version.as_ref().is_none_or(|version| *version == tag) => items,
        _ => {
            let value = client.call("GET", "/v2/items", None)?;
            let items: Vec<CatalogItem> = serde_json::from_value(value["data"].clone()).map_err(|_| client.lang.text("Catálogo do warframe.market inesperado.", "Unexpected warframe.market catalog.").to_owned())?;
            if let Some(json) = version.and_then(|version| serde_json::to_vec(&(version, &items)).ok()) {
                let _ = path.parent().map(std::fs::create_dir_all);
                let _ = std::fs::write(&path, json);
            }
            items
        }
    };
    Ok(items.into_iter().map(|item| (item.id.clone(), item)).collect())
}

#[cfg(windows)]
fn which_secret_tool() -> bool {
    true
}

#[cfg(windows)]
use crate::win::{clear_secret as clear_token, load_secret as load_token, store_secret as store_token};

#[cfg(unix)]
fn which_secret_tool() -> bool {
    Command::new("secret-tool").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok()
}

#[cfg(unix)]
fn load_token() -> Option<String> {
    let output = Command::new("secret-tool").arg("lookup").args(SECRET).stderr(Stdio::null()).output().ok()?;
    let token = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (output.status.success() && !token.is_empty()).then_some(token)
}

#[cfg(unix)]
fn store_token(token: &str) -> bool {
    let child = Command::new("secret-tool").args(["store", "--label", "LinuxFrame: warframe.market"]).args(SECRET)
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let Ok(mut child) = child else { return false };
    let written = child.stdin.take().is_some_and(|mut stdin| stdin.write_all(token.as_bytes()).is_ok());
    child.wait().is_ok_and(|status| status.success()) && written
}

#[cfg(unix)]
fn clear_token() {
    let _ = Command::new("secret-tool").arg("clear").args(SECRET).stderr(Stdio::null()).status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_and_catalog_read_the_v2_shapes() {
        let orders: Vec<MyOrder> = serde_json::from_str(r#"[{"id":"a","type":"sell","platinum":20,"quantity":2,"perTrade":1,"rank":0,"visible":true,"createdAt":"x","updatedAt":"y","itemId":"i"}]"#).unwrap();
        assert_eq!(orders[0].platinum, 20);
        assert_eq!(orders[0].item_id, "i");
        let item: CatalogItem = serde_json::from_str(r#"{"id":"54aae292e7798909064f1575","slug":"secura_dual_cestra","gameRef":"/Lotus/Weapons/X","i18n":{"en":{"name":"Secura Dual Cestra"},"pt":{"name":"Cestras Duplas Secura"}}}"#).unwrap();
        assert_eq!(item.name(true), "Cestras Duplas Secura");
        assert_eq!(item.name(false), "Secura Dual Cestra");
        assert_eq!(error_text(&json!({"error":{"inputs":{"platinum":"app.field.too_small"}}})), r#"{"inputs":{"platinum":"app.field.too_small"}}"#);
    }
}
