//! Player trades read from EE.log. Accepting a trade opens a confirmation dialog whose text lists
//! both sides over several lines; "The trade was successful!" follows when it goes through. The
//! finished trades are kept in a small JSON Lines file and handed to the warframe.market worker,
//! which closes the matching order. Format as written by the English client (other open-source
//! trackers parse the same lines).

use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Mutex, time::{SystemTime, UNIX_EPOCH}};

const HEADER: &str = "Are you sure you want to accept this trade? You are offering";
const RECEIVE: &str = "and will receive from ";
const FOLLOWING: &str = " the following:";
const END: &str = "leftItem=/Menu/Confirm_Item_Ok";
const SUCCESS: &str = "The trade was successful!";
const FAILED: [&str; 3] = ["The trade failed", "The trade was cancelled", "OnTradeAccepted failed"];
/// Trades kept on the Market page.
const KEPT: usize = 30;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Trade {
    /// Unix seconds when the game said it went through.
    pub at: u64,
    pub partner: String,
    /// Items as the game names them, with their counts; platinum is the item "Platinum".
    pub gave: Vec<(String, u32)>,
    pub got: Vec<(String, u32)>,
    /// What the app did with it on warframe.market, once known.
    #[serde(default)]
    pub note: Option<String>,
}

impl Trade {
    pub fn platinum_gave(&self) -> u32 {
        platinum(&self.gave)
    }

    pub fn platinum_got(&self) -> u32 {
        platinum(&self.got)
    }
}

fn platinum(side: &[(String, u32)]) -> u32 {
    side.iter().filter(|(name, _)| name == "Platinum").map(|(_, count)| count).sum()
}

/// The item's name without the mod rarity and rank or the relic refinement the dialog adds, and
/// the relic refinement as warframe.market's subtype.
pub fn plain_name(name: &str) -> (&str, Option<&'static str>) {
    let mut plain = name.trim();
    let mut subtype = None;
    if let Some((base, tag)) = plain.rsplit_once(" [").filter(|(_, tag)| tag.ends_with(']')) {
        subtype = match tag.trim_end_matches(']').to_ascii_lowercase().as_str() {
            "intact" => Some("intact"),
            "exceptional" => Some("exceptional"),
            "flawless" => Some("flawless"),
            "radiant" => Some("radiant"),
            _ => None,
        };
        plain = base;
    }
    if let Some((base, _)) = plain.rsplit_once(" (").filter(|(_, tag)| tag.contains("RANK")) {
        plain = base;
    }
    (plain.trim(), subtype)
}

/// Reads the dialog text (header line onwards, lines joined with '\n') into a trade.
fn parse(text: &str) -> Option<Trade> {
    let after = text.split_once(HEADER)?.1;
    let (offered, rest) = after.split_once(RECEIVE)?;
    let (partner, received) = rest.split_once(FOLLOWING)?;
    let received = received.split(", title=").next()?.split(", leftItem=").next()?;
    // Names carry private-use platform glyphs after them.
    let partner: String = partner.chars().filter(|c| !('\u{e000}'..='\u{f8ff}').contains(c)).collect();
    Some(Trade { at: 0, partner: partner.trim().to_owned(), gave: items(offered.trim_start_matches(':')), got: items(received), note: None })
}

fn items(list: &str) -> Vec<(String, u32)> {
    let mut items: Vec<(String, u32)> = Vec::new();
    for line in list.lines() {
        let line = line.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        if line.is_empty() {
            continue;
        }
        let (name, count) = match line.rsplit_once(" x ") {
            Some((name, count)) if count.parse::<u32>().is_ok() => (name.trim(), count.parse().unwrap_or(1)),
            _ => (line, 1),
        };
        match items.iter_mut().find(|(known, _)| known == name) {
            Some((_, total)) => *total += count,
            None => items.push((name.to_owned(), count)),
        }
    }
    items
}

/// Follows the log line by line: the dialog being written, and the last one shown.
#[derive(Default)]
pub struct Reader {
    block: Option<String>,
    pending: Option<Trade>,
}

impl Reader {
    /// One EE.log line; a trade when the game confirms it went through.
    pub fn line(&mut self, line: &str) -> Option<Trade> {
        if line.contains(HEADER) {
            self.pending = None;
            self.block = Some(String::new());
        }
        if let Some(block) = self.block.as_mut() {
            block.push_str(line);
            block.push('\n');
            if line.contains(END) || block.len() > 64 * 1024 {
                self.pending = self.block.take().and_then(|text| parse(&text));
            }
            return None;
        }
        if line.contains(SUCCESS) {
            let mut trade = self.pending.take()?;
            trade.at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
            return Some(trade);
        }
        if FAILED.iter().any(|text| line.contains(text)) {
            self.pending = None;
        }
        None
    }
}

fn path() -> Option<PathBuf> {
    Some(crate::history::default_path()?.parent()?.join("trocas.jsonl"))
}

static RECENT: Mutex<Option<Vec<Trade>>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<Vec<Trade>>> {
    RECENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn loaded(recent: &mut Option<Vec<Trade>>) -> &mut Vec<Trade> {
    recent.get_or_insert_with(|| {
        let text = path().and_then(|path| std::fs::read_to_string(path).ok()).unwrap_or_default();
        let mut trades: Vec<Trade> = text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
        trades.reverse();
        trades.truncate(KEPT);
        trades
    })
}

/// The latest trades, newest first.
pub fn recent() -> Vec<Trade> {
    loaded(&mut lock()).clone()
}

/// A finished trade: kept, and its note filled in later by `noted`.
pub fn record(trade: &Trade) {
    let mut recent = lock();
    let trades = loaded(&mut recent);
    trades.insert(0, trade.clone());
    trades.truncate(KEPT);
    save(trades);
}

/// What was done on warframe.market for the trade made at `at`.
pub fn noted(at: u64, note: String) {
    let mut recent = lock();
    let trades = loaded(&mut recent);
    if let Some(trade) = trades.iter_mut().find(|trade| trade.at == at) {
        trade.note = Some(note);
    }
    save(trades);
}

fn save(trades: &[Trade]) {
    let Some(path) = path() else { return };
    let text: String = trades.iter().rev().filter_map(|trade| serde_json::to_string(trade).ok()).map(|line| line + "\n").collect();
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::write(path, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(log: &str) -> Vec<Trade> {
        let mut reader = Reader::default();
        log.split('\n').filter_map(|line| reader.line(line)).collect()
    }

    #[test]
    fn reads_both_sides_and_waits_for_success() {
        let log = "12347.038 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade? You are offering:
Goopolla (L)
Goopolla (M)
Platinum x 12
Goopolla (S)

and will receive from TestSquadA\u{e000} the following:
Noctua Swarm (RARE RANK 0), title= leftItem=/Menu/Confirm_Item_Ok, rightItem=/Menu/Confirm_Item_Cancel)
12350.471 Script [Info]: Dialog.lua: Dialog::SendResult(4)
12351.305 Script [Info]: Dialog.lua: Dialog::CreateOk(description=The trade was successful!, title= leftItem=/Menu/Confirm_Item_Ok)";
        let trades = read(log);
        assert_eq!(trades.len(), 1);
        let trade = &trades[0];
        assert_eq!(trade.partner, "TestSquadA");
        assert_eq!(trade.platinum_gave(), 12);
        assert_eq!(trade.gave.len(), 4);
        assert_eq!(trade.got, vec![("Noctua Swarm (RARE RANK 0)".to_owned(), 1)]);
        assert_eq!(plain_name(&trade.got[0].0), ("Noctua Swarm", None));
    }

    #[test]
    fn counts_repeated_lines_and_ignores_declined_trades() {
        let sale = "440.130 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade? You are offering:
\rAmmo Case (COMMON RANK 0)
\r\u{feff}Ammo Case (COMMON RANK 0)
\rLith C5 Relic [RADIANT] x 2
\r
and will receive from Nydra0\u{e000}\u{e001} the following:
\rPlatinum x 15, title= leftItem=/Menu/Confirm_Item_Ok, rightItem=/Menu/Confirm_Item_Cancel)";
        let declined = format!("{sale}\n500.0 Script [Info]: Dialog.lua: Dialog::CreateOk(description=The trade failed., title= leftItem=/Menu/Confirm_Item_Ok)\n501.0 Script [Info]: Dialog.lua: Dialog::CreateOk(description=The trade was successful!, title=)");
        assert!(read(&declined).is_empty());
        let trades = read(&format!("{sale}\n441.0 Script [Info]: Dialog.lua: Dialog::CreateOk(description=The trade was successful!, title=)"));
        assert_eq!(trades[0].gave, vec![("Ammo Case (COMMON RANK 0)".to_owned(), 2), ("Lith C5 Relic [RADIANT]".to_owned(), 2)]);
        assert_eq!(trades[0].platinum_got(), 15);
        assert_eq!(trades[0].partner, "Nydra0");
        assert_eq!(plain_name("Lith C5 Relic [RADIANT]"), ("Lith C5 Relic", Some("radiant")));
    }
}
