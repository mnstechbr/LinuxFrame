//! Live capture: rewrites the snapshot file at every inventory sync of the running game.
//! Used by the collector's `--watch` and by the desktop app, which runs it in a thread.

use crate::{
    capture::{find_process, stopped, Collector},
    inventory::{changes, Changes, Export, Snapshot},
    write_json, Result,
};
use serde::Serialize;
use serde_json::Value;
use std::{collections::HashSet, io, path::Path, thread, time::Duration};

/// `origem` of snapshots read from the running game.
pub const LIVE: &str = "warframe_linux_proton";

#[derive(Default)]
struct WatchState {
    previous: Option<(Value, Export)>,
    latest_second: String,
    processed: HashSet<String>,
}

#[derive(Serialize)]
struct WatchExport<'a> {
    #[serde(flatten)]
    snapshot: &'a Export,
    alteracoes: Option<&'a Changes>,
}

impl WatchState {
    fn save(&mut self, destination: &Path, snapshot: Snapshot, report: &mut dyn FnMut(&str)) -> Result<()> {
        let second = &snapshot.revision[..8];
        if second < self.latest_second.as_str() || self.processed.contains(&snapshot.revision) {
            return Ok(());
        }
        let account = snapshot.account_reference();
        let result = snapshot.export(LIVE);
        let delta = self.previous.as_ref().filter(|(prior_account, _)| *prior_account == account)
            .map(|(_, prior)| changes(prior, &result)).transpose()?;
        write_json(destination, &WatchExport { snapshot: &result, alteracoes: delta.as_ref() })?;
        if second > self.latest_second.as_str() {
            self.latest_second = second.to_owned();
            self.processed.clear();
        }
        self.processed.insert(snapshot.revision);
        self.previous = Some((account, result));
        match delta {
            Some(delta) => report(&format!("Inventário atualizado. Variações: {}.", delta.itens.len())),
            None => report("Inventário de referência salvo."),
        }
        Ok(())
    }
}

/// Waits for the game, follows its syncs and saves each one to `destination`, until the
/// interrupt handler (if installed) stops it. `report` receives each status line.
pub fn watch(destination: &Path, diagnostics: bool, report: &mut dyn FnMut(&str)) -> Result<()> {
    let mut state = WatchState::default();
    report("Aguardando o Warframe.");
    while !stopped() {
        let Some(process) = find_process()? else {
            // The game takes far longer than this to start; scanning /proc less often keeps the recorder idle.
            thread::sleep(Duration::from_secs(3));
            continue;
        };
        let mut collector = match Collector::open(&process) {
            Ok(reader) => reader,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        if collector.reader_count() == 0 {
            thread::sleep(Duration::from_secs(1));
            continue;
        }
        report(&format!("Monitorando o Warframe (PID {}).", process.file_name().unwrap_or_default().to_string_lossy()));
        while let Some(batch) = collector.next_batch(None, diagnostics) {
            for snapshot in batch {
                state.save(destination, snapshot, report)?;
            }
        }
        report("Aguardando o Warframe.");
    }
    Ok(())
}
