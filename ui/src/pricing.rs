//! Background price cache: fetches Warframe.market offers item by item, slower than the
//! profile's Market tab so both stay under the service's request limit, and keeps them in
//! the local history database.

use crate::{
    history::{History, Price},
    market::{top_orders, MarketError, Orders, Query},
};
use eframe::egui::Context;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, SystemTime},
};

/// A cached price younger than this is not fetched again.
pub const FRESH: i64 = 24 * 60 * 60;
const INTERVAL: Duration = Duration::from_millis(1200);

pub struct Pricing {
    send: Sender<Vec<Query>>,
    /// Fetched prices; `None` when the fetch failed and the cached price stays.
    receive: Receiver<(String, Option<Price>)>,
    pub prices: HashMap<String, Price>,
    /// Items in the current round and how many of them were fetched.
    pub round: (usize, usize),
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64)
}

/// Estimate from the best online offers: median of the (up to five) cheapest sell offers and
/// the best buy offer, per unit.
pub fn estimate(orders: &Orders, fetched: i64) -> Price {
    let mut sell: Vec<f64> = orders.sell.iter().map(|order| order.unit_price()).collect();
    sell.sort_by(f64::total_cmp);
    sell.truncate(5);
    let median = (!sell.is_empty()).then(|| {
        let middle = sell.len() / 2;
        if sell.len() % 2 == 0 { (sell[middle - 1] + sell[middle]) / 2. } else { sell[middle] }
    });
    let buy = orders.buy.iter().map(|order| order.unit_price()).max_by(f64::total_cmp);
    Price { sell: median, buy, fetched }
}

impl Pricing {
    /// Without a database (previews) nothing is fetched; the cached `prices` still show.
    pub fn new(ctx: &Context, database: Option<PathBuf>, prices: HashMap<String, Price>) -> Self {
        let (send, jobs) = mpsc::channel::<Vec<Query>>();
        let (reply, receive) = mpsc::channel();
        let ctx = ctx.clone();
        let Some(database) = database else { return Self { send, receive, prices, round: (0, 0) } };
        std::thread::Builder::new().name("cotacoes".into()).spawn(move || {
            let Ok(history) = History::open(&database) else { return };
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(8))).build().into();
            let mut queue: Vec<Query> = Vec::new();
            loop {
                // A new list replaces the rest of the current one.
                let next = if queue.is_empty() {
                    let Ok(list) = jobs.recv() else { return };
                    Some(list)
                } else {
                    jobs.try_recv().ok()
                };
                if let Some(list) = next {
                    queue = list;
                    queue.reverse();
                }
                let Some(query) = queue.pop() else { continue };
                std::thread::sleep(INTERVAL);
                match top_orders(&agent, &query) {
                    Ok(orders) => {
                        let price = estimate(&orders, now());
                        let _ = history.save_price(query.slug(), price);
                        if reply.send((query.slug().to_owned(), Some(price))).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                    Err(MarketError::RateLimited) => {
                        queue.push(query);
                        std::thread::sleep(Duration::from_secs(30));
                    }
                    Err(MarketError::InvalidItem | MarketError::Http(404)) => {
                        // Items the market does not have are marked as fetched so a round does not retry them.
                        let price = Price { sell: None, buy: None, fetched: now() };
                        let _ = history.save_price(query.slug(), price);
                        let _ = reply.send((query.slug().to_owned(), Some(price)));
                    }
                    Err(_) => {
                        // Offline or a server error: the last good price stays and is tried again next round.
                        let _ = reply.send((query.slug().to_owned(), None));
                    }
                }
            }
        }).ok();
        Self { send, receive, prices, round: (0, 0) }
    }

    /// Fetches the items whose cached price is missing or old, in the given priority order.
    pub fn refresh(&mut self, queries: Vec<Query>) {
        let stale: Vec<Query> = queries.into_iter()
            .filter(|query| self.prices.get(query.slug()).is_none_or(|price| now() - price.fetched > FRESH))
            .collect();
        self.round = (stale.len(), 0);
        let _ = self.send.send(stale);
    }

    /// Takes in the prices fetched since the last frame; returns whether any arrived.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok((slug, price)) = self.receive.try_recv() {
            if let Some(price) = price {
                self.prices.insert(slug, price);
            }
            self.round.1 = (self.round.1 + 1).min(self.round.0);
            changed = true;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market::Order;

    fn order(platinum: u32) -> Order {
        Order { platinum, quantity: 1, per_trade: None }
    }

    #[test]
    fn estimates_from_the_cheapest_offers() {
        let orders = Orders { sell: [30, 10, 12, 11, 50, 13].map(order).into(), buy: [8, 9].map(order).into() };
        let price = estimate(&orders, 1);
        assert_eq!((price.sell, price.buy), (Some(12.), Some(9.)));
        let empty = estimate(&Orders { sell: Vec::new(), buy: Vec::new() }, 1);
        assert_eq!((empty.sell, empty.buy), (None, None));
    }
}
