//! Local history in SQLite: every inventory sync (time and balances), the latest stock and the
//! change of each item between syncs, plus the cached market prices.

use rusqlite::{params, Connection, OptionalExtension};
use std::{collections::{BTreeMap, HashMap, HashSet}, path::{Path, PathBuf}};

/// Balances recorded with each sync, by snapshot field name.
pub const BALANCES: [&str; 4] = ["RegularCredits", "PremiumCredits", "FusionPoints", "PrimeBucks"];

pub struct History {
    db: Connection,
}

/// One sync and its balances, oldest first in `History::syncs`.
pub struct Sync {
    pub revision: String,
    pub time: i64,
    pub balances: BTreeMap<String, u64>,
}

/// Quantity change of one item at a sync.
pub struct Change {
    pub time: i64,
    pub item: String,
    pub delta: i64,
}

/// Stock group of the currency balances.
const BALANCE_GROUP: &str = "_saldo";

/// What a snapshot covered: the inventory group of each listed item and the groups that came
/// complete (every row, every quantity).
pub struct Coverage<'a> {
    pub group_of: &'a HashMap<String, String>,
    pub complete: &'a HashSet<String>,
}

/// Recorded farming of an item: gained in total, over `syncs` syncs; `timed` of them had a
/// play gap that counts, adding up to `seconds`.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Pace {
    pub total: i64,
    pub syncs: usize,
    pub timed: usize,
    /// Gained in the timed syncs only, so the hourly pace leaves breaks out.
    pub timed_total: i64,
    pub seconds: i64,
}

impl Pace {
    /// Units per hour of real play, once there are enough timed missions.
    pub fn per_hour(&self) -> Option<f64> {
        (self.timed >= 3 && self.seconds > 0).then(|| self.timed_total as f64 * 3600. / self.seconds as f64)
    }
}

/// Cached market price: median of the lowest sell offers, best buy offer, fetch time.
#[derive(Clone, Copy)]
pub struct Price {
    pub sell: Option<f64>,
    pub buy: Option<f64>,
    pub fetched: i64,
}

pub fn default_path() -> Option<PathBuf> {
    let root = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share")))?;
    Some(root.join("linuxframe/linuxframe.sqlite"))
}

impl History {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        use std::os::unix::fs::PermissionsExt;
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let history = Self::with(Connection::open(path)?)?;
        // Account data: private like the snapshot. SQLite gives its -wal/-shm files the same mode.
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        Ok(history)
    }

    #[cfg(test)]
    fn memory() -> rusqlite::Result<Self> {
        Self::with(Connection::open_in_memory()?)
    }

    fn with(db: Connection) -> rusqlite::Result<Self> {
        // The price worker writes from another connection; wait instead of failing.
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch("
            PRAGMA journal_mode = WAL;
            CREATE TABLE IF NOT EXISTS syncs (revision TEXT PRIMARY KEY, time INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS balances (revision TEXT NOT NULL, name TEXT NOT NULL, amount INTEGER NOT NULL,
                PRIMARY KEY (revision, name));
            CREATE TABLE IF NOT EXISTS stock (item TEXT PRIMARY KEY, quantity INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS changes (revision TEXT NOT NULL, item TEXT NOT NULL, delta INTEGER NOT NULL);
            CREATE INDEX IF NOT EXISTS changes_by_revision ON changes (revision);
            CREATE TABLE IF NOT EXISTS prices (slug TEXT PRIMARY KEY, sell REAL, buy REAL, fetched INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS preferences (key TEXT PRIMARY KEY, value TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS documents (name TEXT PRIMARY KEY, body BLOB NOT NULL, etag TEXT, fetched INTEGER NOT NULL);
        ")?;
        // Older databases: the inventory group of each stock row, to tell a removal from a gap.
        let _ = db.execute("ALTER TABLE stock ADD COLUMN grp TEXT", []);
        Ok(Self { db })
    }

    /// Records a sync once. The first one only sets the reference stock; later ones also store
    /// what changed. An item missing from the snapshot only counts as gone when its inventory
    /// group came complete; otherwise the snapshot just did not cover it and its last quantity
    /// stays. Returns whether it was new.
    pub fn record(&mut self, revision: &str, time: i64, balances: &BTreeMap<String, u64>,
        stock: &HashMap<String, u64>, coverage: &Coverage) -> rusqlite::Result<bool> {
        let tx = self.db.transaction()?;
        if tx.query_row("SELECT 1 FROM syncs WHERE revision = ?1", [revision], |_| Ok(())).optional()?.is_some() {
            return Ok(false);
        }
        // Syncs can arrive out of order; only the newest one moves the stock forward.
        let newest: Option<i64> = tx.query_row("SELECT MAX(time) FROM syncs", [], |row| row.get(0))?;
        tx.execute("INSERT INTO syncs (revision, time) VALUES (?1, ?2)", params![revision, time])?;
        for name in BALANCES {
            if let Some(amount) = balances.get(name) {
                tx.execute("INSERT INTO balances (revision, name, amount) VALUES (?1, ?2, ?3)",
                    params![revision, name, i64::try_from(*amount).unwrap_or(i64::MAX)])?;
            }
        }
        if newest.is_none_or(|newest| time >= newest) {
            // Currencies are farmed like items: their gains go into `changes` under the balance
            // name. Ducats are already the PrimeBucks item.
            let mut stock = stock.clone();
            for (name, amount) in balances.iter().filter(|(name, _)| name.as_str() != "PrimeBucks") {
                stock.insert(name.clone(), *amount);
            }
            let stock = &stock;
            let previous: HashMap<String, (i64, Option<String>)> = tx.prepare("SELECT item, quantity, grp FROM stock")?
                .query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?.collect::<Result<_, _>>()?;
            // An absent item is gone only when its group came complete. A balance missing from
            // the snapshot keeps its last value. Rows from before groups were recorded have no
            // group: they are gone only when every group of the snapshot came complete.
            let whole = !coverage.complete.is_empty() && coverage.group_of.values().all(|group| coverage.complete.contains(group));
            let gone = |group: &Option<String>| match group.as_deref() {
                None => whole,
                Some(group) => group != BALANCE_GROUP && coverage.complete.contains(group),
            };
            let kept = |group: &Option<String>| !gone(group);
            if newest.is_some() {
                let mut insert = tx.prepare("INSERT INTO changes (revision, item, delta) VALUES (?1, ?2, ?3)")?;
                for (item, quantity) in stock {
                    // A balance missing from the reference stock was not tracked yet, not earned.
                    if balances.contains_key(item) && !previous.contains_key(item) {
                        continue;
                    }
                    let quantity = i64::try_from(*quantity).unwrap_or(i64::MAX);
                    let delta = quantity - previous.get(item).map_or(0, |(quantity, _)| *quantity);
                    if delta != 0 {
                        insert.execute(params![revision, item, delta])?;
                    }
                }
                for (item, (quantity, group)) in &previous {
                    if !stock.contains_key(item) && gone(group) {
                        insert.execute(params![revision, item, -quantity])?;
                    }
                }
            }
            tx.execute("DELETE FROM stock", [])?;
            let mut insert = tx.prepare("INSERT INTO stock (item, quantity, grp) VALUES (?1, ?2, ?3)")?;
            for (item, quantity) in stock {
                let group = coverage.group_of.get(item).map(String::as_str).or(balances.contains_key(item).then_some(BALANCE_GROUP));
                insert.execute(params![item, i64::try_from(*quantity).unwrap_or(i64::MAX), group])?;
            }
            // Items the snapshot did not cover keep their last known quantity.
            for (item, (quantity, group)) in &previous {
                if !stock.contains_key(item) && kept(group) {
                    insert.execute(params![item, quantity, group])?;
                }
            }
        }
        tx.commit()?;
        Ok(true)
    }

    pub fn syncs(&self, limit: usize) -> rusqlite::Result<Vec<Sync>> {
        let mut syncs: Vec<Sync> = self.db.prepare("SELECT revision, time FROM syncs ORDER BY time DESC LIMIT ?1")?
            .query_map([limit as i64], |row| Ok(Sync { revision: row.get(0)?, time: row.get(1)?, balances: BTreeMap::new() }))?
            .collect::<Result<_, _>>()?;
        let mut query = self.db.prepare("SELECT name, amount FROM balances WHERE revision = ?1")?;
        for sync in &mut syncs {
            sync.balances = query.query_map([&sync.revision], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?.max(0) as u64)))?
                .collect::<Result<_, _>>()?;
        }
        syncs.reverse();
        Ok(syncs)
    }

    /// Latest item changes, newest first.
    pub fn changes(&self, limit: usize) -> rusqlite::Result<Vec<Change>> {
        self.db.prepare("SELECT syncs.time, changes.item, changes.delta FROM changes JOIN syncs USING (revision)
                ORDER BY syncs.time DESC, ABS(changes.delta) DESC LIMIT ?1")?
            .query_map([limit as i64], |row| Ok(Change { time: row.get(0)?, item: row.get(1)?, delta: row.get(2)? }))?
            .collect()
    }

    /// What the player really farms of these items: total gained, play seconds and syncs with
    /// a gain. A sync closes a mission, so its play time is the gap to the previous sync; gaps
    /// over `max_gap` seconds are breaks, not play, and end a session. Play time counts every
    /// mission from a session's first gain to its last, so missions that dropped nothing slow
    /// the pace down as they should.
    pub fn pace(&self, items: &[String], max_gap: i64) -> rusqlite::Result<Pace> {
        let mut gains: HashMap<String, i64> = HashMap::new();
        let mut query = self.db.prepare("SELECT revision, delta FROM changes WHERE item = ?1 AND delta > 0")?;
        for item in items {
            for row in query.query_map([item], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))? {
                let (revision, delta) = row?;
                *gains.entry(revision).or_default() += delta;
            }
        }
        let syncs: Vec<(String, i64)> = self.db.prepare("SELECT revision, time FROM syncs ORDER BY time")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_, _>>()?;
        let mut pace = Pace::default();
        // Per session: (gap of each sync since the session began, gain of each sync).
        let mut session: Vec<(Option<i64>, i64)> = Vec::new();
        let close = |session: &mut Vec<(Option<i64>, i64)>, pace: &mut Pace| {
            let (Some(first), Some(last)) = (session.iter().position(|(_, gain)| *gain > 0), session.iter().rposition(|(_, gain)| *gain > 0)) else {
                session.clear();
                return;
            };
            // A session's first sync has no gap (it follows a break), so it adds no time.
            for (gap, gain) in &session[first..=last] {
                let Some(gap) = *gap else { continue };
                pace.seconds += gap;
                if *gain > 0 {
                    pace.timed += 1;
                    pace.timed_total += gain;
                }
            }
            session.clear();
        };
        let mut previous: Option<i64> = None;
        for (revision, time) in &syncs {
            let gap = previous.map(|previous| time - previous);
            previous = Some(*time);
            if gap.is_none_or(|gap| gap > max_gap) {
                close(&mut session, &mut pace);
            }
            let gain = gains.get(revision).copied().unwrap_or(0);
            if gain > 0 {
                pace.total += gain;
                pace.syncs += 1;
            }
            session.push((gap.filter(|gap| (30..=max_gap).contains(gap)), gain));
        }
        close(&mut session, &mut pace);
        Ok(pace)
    }

    pub fn preference(&self, key: &str) -> Option<String> {
        self.db.query_row("SELECT value FROM preferences WHERE key = ?1", [key], |row| row.get(0)).ok()
    }

    /// A downloaded data file kept in the database: (body, ETag, fetch time).
    pub fn document(&self, name: &str) -> Option<(Vec<u8>, Option<String>, i64)> {
        self.db.query_row("SELECT body, etag, fetched FROM documents WHERE name = ?1", [name], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).ok()
    }

    pub fn set_document(&self, name: &str, body: &[u8], etag: Option<&str>, fetched: i64) -> rusqlite::Result<()> {
        self.db.execute("INSERT OR REPLACE INTO documents (name, body, etag, fetched) VALUES (?1, ?2, ?3, ?4)", params![name, body, etag, fetched])?;
        Ok(())
    }

    /// Marks a document as checked now without changing it (the server said it is the same).
    pub fn touch_document(&self, name: &str, fetched: i64) -> rusqlite::Result<()> {
        self.db.execute("UPDATE documents SET fetched = ?2 WHERE name = ?1", params![name, fetched])?;
        Ok(())
    }

    pub fn set_preference(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        self.db.execute("INSERT OR REPLACE INTO preferences (key, value) VALUES (?1, ?2)", params![key, value])?;
        Ok(())
    }

    /// Total gained of these items (or balances) over the recorded syncs, and how many syncs
    /// had a gain.
    #[cfg(test)]
    pub fn gains(&self, items: &[String]) -> rusqlite::Result<(i64, usize)> {
        let mut query = self.db.prepare("SELECT revision, delta FROM changes WHERE item = ?1 AND delta > 0")?;
        let mut syncs = std::collections::HashSet::new();
        let mut total = 0;
        for item in items {
            for row in query.query_map([item], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))? {
                let (revision, delta) = row?;
                total += delta;
                syncs.insert(revision);
            }
        }
        Ok((total, syncs.len()))
    }

    pub fn prices(&self) -> rusqlite::Result<HashMap<String, Price>> {
        self.db.prepare("SELECT slug, sell, buy, fetched FROM prices")?
            .query_map([], |row| Ok((row.get(0)?, Price { sell: row.get(1)?, buy: row.get(2)?, fetched: row.get(3)? })))?
            .collect()
    }

    pub fn save_price(&self, slug: &str, price: Price) -> rusqlite::Result<()> {
        self.db.execute("INSERT OR REPLACE INTO prices (slug, sell, buy, fetched) VALUES (?1, ?2, ?3, ?4)",
            params![slug, price.sell, price.buy, price.fetched])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stock(items: &[(&str, u64)]) -> HashMap<String, u64> {
        items.iter().map(|(item, amount)| ((*item).to_owned(), *amount)).collect()
    }

    /// Every item in group "G", which came complete.
    fn full(names: &[&str]) -> (HashMap<String, String>, HashSet<String>) {
        (names.iter().map(|name| ((*name).to_owned(), "G".to_owned())).collect(), HashSet::from(["G".to_owned()]))
    }

    #[test]
    fn an_uncovered_group_is_not_a_loss() {
        let mut history = History::memory().unwrap();
        let none = BTreeMap::new();
        let (group_of, complete) = full(&["Ash"]);
        let covered = Coverage { group_of: &group_of, complete: &complete };
        let empty = HashSet::new();
        let partial = Coverage { group_of: &group_of, complete: &empty };
        history.record("a", 10, &none, &stock(&[("Ash", 1)]), &covered).unwrap();
        history.record("b", 20, &none, &stock(&[]), &partial).unwrap();
        history.record("c", 30, &none, &stock(&[("Ash", 1)]), &covered).unwrap();
        assert!(history.changes(10).unwrap().is_empty(), "the Warframes group missing once is not -1 then +1");
        history.record("d", 40, &none, &stock(&[]), &covered).unwrap();
        assert_eq!(history.changes(10).unwrap().into_iter().map(|change| change.delta).collect::<Vec<_>>(), [-1], "a complete group without it is a real loss");
    }

    #[test]
    fn old_rows_and_missing_balances_make_no_changes() {
        let mut history = History::memory().unwrap();
        let (group_of, complete) = full(&["Ash"]);
        let covered = Coverage { group_of: &group_of, complete: &complete };
        let credits = |amount| BTreeMap::from([("RegularCredits".to_owned(), amount)]);
        history.record("a", 10, &credits(123_456), &stock(&[("Ash", 1)]), &covered).unwrap();
        // A database from before groups: its rows have none.
        history.db.execute("UPDATE stock SET grp = NULL WHERE item = 'Ash'", []).unwrap();
        let empty = HashSet::new();
        let partial = Coverage { group_of: &group_of, complete: &empty };
        history.record("b", 20, &BTreeMap::new(), &stock(&[]), &partial).unwrap();
        history.record("c", 30, &credits(123_456), &stock(&[("Ash", 1)]), &covered).unwrap();
        let changes: Vec<_> = history.changes(10).unwrap().into_iter().map(|change| (change.item, change.delta)).collect();
        assert!(changes.is_empty(), "the old row waits through a partial sync; the balance keeps its value: {changes:?}");
        history.record("d", 40, &credits(123_456), &stock(&[]), &covered).unwrap();
        assert_eq!(history.changes(10).unwrap().len(), 1, "a whole snapshot without Ash is a real loss");
    }

    #[test]
    fn records_changes_between_syncs_once() {
        let mut history = History::memory().unwrap();
        let balances = BTreeMap::from([("RegularCredits".to_owned(), 100)]);
        let (group_of, complete) = full(&["Rubedo", "Ferrite", "Orokin Cell"]);
        let all = Coverage { group_of: &group_of, complete: &complete };
        assert!(history.record("a", 10, &balances, &stock(&[("Rubedo", 5), ("Ferrite", 2)]), &all).unwrap());
        assert!(history.changes(10).unwrap().is_empty(), "the first sync is only the reference");
        assert!(history.record("b", 20, &balances, &stock(&[("Rubedo", 8), ("Orokin Cell", 1)]), &all).unwrap());
        assert!(!history.record("b", 20, &balances, &stock(&[]), &all).unwrap(), "duplicate sync");
        let mut changes: Vec<_> = history.changes(10).unwrap().into_iter().map(|change| (change.item, change.delta)).collect();
        changes.sort();
        assert_eq!(changes, [("Ferrite".to_owned(), -2), ("Orokin Cell".to_owned(), 1), ("Rubedo".to_owned(), 3)]);
        // An older sync arriving late is kept but does not rewind the stock.
        assert!(history.record("old", 5, &balances, &stock(&[("Rubedo", 1)]), &all).unwrap());
        assert_eq!(history.changes(10).unwrap().len(), 3);
        let syncs = history.syncs(10).unwrap();
        assert_eq!(syncs.iter().map(|sync| sync.time).collect::<Vec<_>>(), [5, 10, 20]);
        assert_eq!(syncs[2].balances["RegularCredits"], 100);
    }

    #[test]
    fn currencies_are_recorded_like_items() {
        let mut history = History::memory().unwrap();
        let (group_of, complete) = full(&[]);
        let all = Coverage { group_of: &group_of, complete: &complete };
        let money = |credits, ducats| BTreeMap::from([("RegularCredits".to_owned(), credits), ("PrimeBucks".to_owned(), ducats)]);
        history.record("a", 10, &money(1_000, 5), &stock(&[]), &all).unwrap();
        history.record("b", 20, &money(1_500, 9), &stock(&[]), &all).unwrap();
        let changes: Vec<_> = history.changes(10).unwrap().into_iter().map(|change| (change.item, change.delta)).collect();
        assert_eq!(changes, [("RegularCredits".to_owned(), 500)], "ducats are counted by their item, not twice");
        assert_eq!(history.gains(&["RegularCredits".into()]).unwrap(), (500, 1));
    }

    #[test]
    fn real_pace_uses_mission_gaps() {
        let mut history = History::memory().unwrap();
        let money = BTreeMap::new();
        let (group_of, complete) = full(&["Plastids"]);
        let all = Coverage { group_of: &group_of, complete: &complete };
        // Syncs 5 min apart gaining 300 Plastids each, then a 3 h break, then one more mission.
        for (index, time) in [0, 300, 600, 900, 900 + 3 * 3600].into_iter().enumerate() {
            history.record(&format!("s{index}"), time, &money, &stock(&[("Plastids", 300 * index as u64)]), &all).unwrap();
        }
        let pace = history.pace(&["Plastids".into()], 3600).unwrap();
        assert_eq!(pace, Pace { total: 1200, syncs: 4, timed: 3, timed_total: 900, seconds: 900 });
        assert!((pace.per_hour().unwrap() - 3600.).abs() < 1e-9, "300 per 5 min, the break left out");
        // A mission without a drop in the middle counts as play time too.
        let mut history = History::memory().unwrap();
        for (index, (time, amount)) in [(0, 0), (300, 300), (600, 300), (900, 600), (1200, 900)].into_iter().enumerate() {
            history.record(&format!("s{index}"), time, &money, &stock(&[("Plastids", amount)]), &all).unwrap();
        }
        let pace = history.pace(&["Plastids".into()], 3600).unwrap();
        assert_eq!((pace.timed_total, pace.seconds), (900, 1200), "the empty mission at 600 is in the 20 minutes");
        history.set_preference("farm", "x").unwrap();
        assert_eq!(history.preference("farm").as_deref(), Some("x"));
    }

    #[test]
    fn keeps_prices() {
        let history = History::memory().unwrap();
        history.save_price("ammo_drum", Price { sell: Some(12.), buy: None, fetched: 7 }).unwrap();
        history.save_price("ammo_drum", Price { sell: Some(10.), buy: Some(8.), fetched: 9 }).unwrap();
        let price = history.prices().unwrap()["ammo_drum"];
        assert_eq!((price.sell, price.buy, price.fetched), (Some(10.), Some(8.), 9));
    }
}
