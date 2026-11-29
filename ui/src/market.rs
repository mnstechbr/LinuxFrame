use crate::locale::Language;
use crate::profile_data::{Listing, MarketKind};
use eframe::egui::Context;
use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

impl MarketKind {
    pub fn contract_type(self) -> Option<&'static str> {
        match self {
            Self::Order => None,
            Self::Lich => Some("lich"),
            Self::Sister => Some("sister"),
        }
    }
}

const TTL: Duration = Duration::from_secs(180);
const MIN_INTERVAL: Duration = Duration::from_millis(450);

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Query {
    slug: String,
    kind: MarketKind,
    pub element: Option<String>,
    pub min_bonus: u8,
    pub ephemera: bool,
    pub rank: Option<u8>,
    pub subtype: Option<String>,
    pub charges: Option<u8>,
    pub amber: Option<u8>,
    pub cyan: Option<u8>,
}

impl Query {
    pub fn slug(&self) -> &str {
        &self.slug
    }

    pub fn new(listing: &Listing) -> Self {
        Self {
            slug: listing.slug.clone(),
            kind: listing.kind,
            element: None,
            min_bonus: 25,
            ephemera: false,
            rank: listing.max_rank.map(|_| 0),
            subtype: listing.subtypes.iter().find(|value| *value == "intact" || *value == "regular")
                .or_else(|| listing.subtypes.first()).cloned(),
            charges: listing.max_charges,
            amber: listing.max_amber_stars.map(|_| 0),
            cyan: listing.max_cyan_stars.map(|_| 0),
        }
    }
}

pub enum Prices {
    Orders(Orders),
    Contracts(Vec<Contract>),
}

#[derive(Deserialize)]
struct AuctionResponse {
    payload: AuctionPayload,
}

#[derive(Deserialize)]
struct AuctionPayload {
    auctions: Vec<Contract>,
}

#[derive(Deserialize)]
pub struct Contract {
    pub id: String,
    pub buyout_price: Option<u32>,
    visible: bool,
    closed: bool,
    is_direct_sell: bool,
    platform: String,
    crossplay: bool,
    pub owner: ContractOwner,
    pub item: ContractItem,
}

#[derive(Deserialize)]
pub struct ContractOwner {
    pub status: String,
}

#[derive(Deserialize)]
pub struct ContractItem {
    #[serde(rename = "type")]
    kind: String,
    weapon_url_name: String,
    pub element: String,
    pub damage: f64,
    pub having_ephemera: bool,
}

#[derive(Deserialize)]
struct Response {
    data: Orders,
}

#[derive(Deserialize)]
pub struct Orders {
    pub buy: Vec<Order>,
    pub sell: Vec<Order>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Order {
    pub platinum: u32,
    pub quantity: u32,
    pub per_trade: Option<u32>,
}

impl Order {
    pub fn lot(&self) -> u32 {
        self.per_trade.unwrap_or(1).max(1)
    }

    pub fn unit_price(&self) -> f64 {
        f64::from(self.platinum) / f64::from(self.lot())
    }
}

#[derive(Clone, Copy)]
pub enum MarketError {
    InvalidItem,
    RateLimited,
    Http(u16),
    Connection,
    ResponseFormat,
    Worker,
}

impl MarketError {
    pub fn message(self, lang: Language) -> String {
        match self {
            Self::Http(status) => format!("Warframe.market · HTTP {status}"),
            Self::InvalidItem => lang.text("Identificador inválido no catálogo do Mercado.", "Invalid item in the market catalog.").into(),
            Self::RateLimited => lang.text("Limite de consultas atingido. Tente em instantes.", "Request limit reached. Try again shortly.").into(),
            Self::Connection => lang.text("Não foi possível conectar ao Warframe.market.", "Could not connect to Warframe.market.").into(),
            Self::ResponseFormat => lang.text("O Mercado retornou uma resposta inesperada.", "The market returned an unexpected response.").into(),
            Self::Worker => lang.text("O serviço de consulta está indisponível.", "The price lookup is unavailable.").into(),
        }
    }
}

fn request_error(error: ureq::Error) -> MarketError {
    match error {
        ureq::Error::StatusCode(429) => MarketError::RateLimited,
        ureq::Error::StatusCode(code) => MarketError::Http(code),
        _ => MarketError::Connection,
    }
}

#[derive(Default)]
pub struct Quote {
    pub prices: Option<(Instant, Prices)>,
    pub error: Option<MarketError>,
}

impl Quote {
    fn fresh(&self) -> bool {
        self.prices.as_ref().is_some_and(|(time, _)| time.elapsed() < TTL)
    }
}

type Update = (Query, Result<Prices, MarketError>);

pub struct Market {
    send: Sender<Query>,
    receive: Receiver<Update>,
    cache: HashMap<Query, Quote>,
    in_flight: Option<Query>,
}

impl Market {
    pub fn new(ctx: &Context) -> Self {
        let context = ctx.clone();
        let (send, queue) = mpsc::channel::<Query>();
        let (reply, receive) = mpsc::channel::<Update>();
        std::thread::spawn(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(8))).build().into();
            let mut previous: Option<Instant> = None;
            let mut previous_contract: Option<Instant> = None;
            for query in queue {
                if let Some(time) = previous {
                    std::thread::sleep(MIN_INTERVAL.saturating_sub(time.elapsed()));
                }
                if query.kind.contract_type().is_some() {
                    if let Some(time) = previous_contract {
                        std::thread::sleep(Duration::from_secs(6).saturating_sub(time.elapsed()));
                    }
                    previous_contract = Some(Instant::now());
                }
                previous = Some(Instant::now());
                let result = fetch(&agent, &query);
                if reply.send((query, result)).is_err() {
                    break;
                }
                context.request_repaint();
            }
        });
        Self { send, receive, cache: HashMap::new(), in_flight: None }
    }

    pub fn poll(&mut self) {
        if let Ok((key, result)) = self.receive.try_recv() {
            self.in_flight = None;
            if self.cache.len() >= 256 && !self.cache.contains_key(&key) {
                self.cache.retain(|_, quote| quote.fresh());
                if self.cache.len() >= 256 {
                    self.cache.clear();
                }
            }
            let quote = self.cache.entry(key).or_default();
            match result {
                Ok(prices) => {
                    quote.error = None;
                    quote.prices = Some((Instant::now(), prices));
                }
                Err(error) => quote.error = Some(error),
            }
        }
    }

    pub fn pending(&self) -> bool {
        self.in_flight.is_some()
    }

    pub fn quote(&mut self, key: &Query, retry: bool) -> Option<&Quote> {
        let needs_update = retry || self.cache.get(key)
            .is_none_or(|quote| !quote.fresh() && quote.error.is_none());
        if self.in_flight.is_none() && needs_update {
            match self.send.send(key.clone()) {
                Ok(()) => self.in_flight = Some(key.clone()),
                Err(_) => self.cache.entry(key.clone()).or_default()
                    .error = Some(MarketError::Worker),
            }
        }
        self.cache.get(key)
    }
}

/// Best online offers of a regular (non-contract) item.
pub fn top_orders(agent: &ureq::Agent, query: &Query) -> Result<Orders, MarketError> {
    match fetch(agent, query)? {
        Prices::Orders(orders) => Ok(orders),
        Prices::Contracts(_) => Err(MarketError::InvalidItem),
    }
}

fn fetch(agent: &ureq::Agent, query: &Query) -> Result<Prices, MarketError> {
    if query.slug.is_empty() || !query.slug.bytes().all(|b| b.is_ascii_lowercase()
        || b.is_ascii_digit() || b == b'_' || b == b'-') {
        return Err(MarketError::InvalidItem);
    }
    if let Some(kind) = query.kind.contract_type() {
        return fetch_contracts(agent, query, kind).map(Prices::Contracts);
    }
    let mut request = agent.get(format!("https://api.warframe.market/v2/orders/item/{}/top", query.slug))
        .header("User-Agent", "LinuxFrame/0.1 (desktop inventory profile)")
        .header("Platform", "pc")
        .header("Crossplay", "true");
    for (name, value) in [
        ("rank", query.rank), ("charges", query.charges), ("amberStars", query.amber), ("cyanStars", query.cyan),
    ] {
        if let Some(value) = value {
            request = request.query(name, value.to_string());
        }
    }
    if let Some(subtype) = &query.subtype {
        request = request.query("subtype", subtype);
    }
    let mut response = request.call().map_err(request_error)?;
    let body: Response = response.body_mut().with_config().limit(256 * 1024).read_json()
        .map_err(|_| MarketError::ResponseFormat)?;
    Ok(Prices::Orders(body.data))
}

fn fetch_contracts(agent: &ureq::Agent, query: &Query, kind: &str) -> Result<Vec<Contract>, MarketError> {
    let mut request = agent.get("https://api.warframe.market/v1/auctions/search")
        .header("User-Agent", "LinuxFrame/0.1 (desktop inventory profile)")
        .header("Platform", "pc")
        .header("Crossplay", "true")
        .query("type", kind)
        .query("weapon_url_name", &query.slug)
        .query("buyout_policy", "direct")
        .query("sort_by", "price_asc")
        .query("damage_min", query.min_bonus.to_string());
    if let Some(element) = &query.element {
        request = request.query("element", element);
    }
    if query.ephemera {
        request = request.query("having_ephemera", "true");
    }
    let mut response = request.call().map_err(request_error)?;
    let body: AuctionResponse = response.body_mut().with_config().limit(1024 * 1024).read_json()
        .map_err(|_| MarketError::ResponseFormat)?;
    let mut listings: Vec<_> = body.payload.auctions.into_iter().filter(|listing| {
        listing.visible && !listing.closed && listing.is_direct_sell && listing.buyout_price.is_some()
            && (listing.crossplay || listing.platform == "pc")
            && listing.item.kind == kind && listing.item.weapon_url_name == query.slug
            && listing.item.damage >= f64::from(query.min_bonus)
            && query.element.as_ref().is_none_or(|element| *element == listing.item.element)
            && (!query.ephemera || listing.item.having_ephemera)
    }).collect();
    listings.sort_by_key(|listing| listing.buyout_price);
    listings.truncate(10);
    Ok(listings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculates_unit_price_from_transaction_lot() {
        let order: Order = serde_json::from_str(r#"{"platinum":38,"quantity":12,"perTrade":6}"#).unwrap();
        assert_eq!(order.lot(), 6);
        assert!((order.unit_price() - 38.0 / 6.0).abs() < f64::EPSILON);
    }
}
