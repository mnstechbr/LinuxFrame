//! Probability core of the farm routes: pure functions over the published drop chances.
//! The study (ROTAS.md) explains each model and its assumptions.

/// Reward rotation of the n-th reward (0-based) of an endless mission: A, A, B, C, repeating.
/// Survival pays one every 5 minutes, Defense every 5 waves, Interception every round,
/// Excavation every excavator.
pub fn rotation(reward: usize) -> char {
    ['A', 'A', 'B', 'C'][reward % 4]
}

/// Chance of at least one success in `tries` independent tries of chance `p` (0–1).
pub fn at_least_one(p: f64, tries: u32) -> f64 {
    1. - (1. - p.clamp(0., 1.)).powi(tries as i32)
}

/// Tries needed to reach `confidence` (0–1) of at least one success; `None` when `p` is 0.
pub fn tries_for(p: f64, confidence: f64) -> Option<u32> {
    if p <= 0. {
        return None;
    }
    if p >= 1. {
        return Some(1);
    }
    Some(((1. - confidence).ln() / (1. - p).ln()).ceil().max(1.) as u32)
}

/// Expected successes of an endless run of `rewards` rewards, where `chance` gives the chance
/// (0–1) of the wanted item at each rotation letter.
pub fn expected_in_run(rewards: usize, chance: impl Fn(char) -> f64) -> f64 {
    (0..rewards).map(|reward| chance(rotation(reward))).sum()
}

/// One relic's reward table: (value, chance 0–1) per card. Value is anything to maximise:
/// platinum, ducats, or 1/0 for "the part I need".
pub type Table = [(f64, f64)];

/// Expected value of the best card when each player opens one relic and the group may take
/// the best one (radshare, or picking any shown card). Order statistics over the cards'
/// cumulative distributions; with one player it is the plain expectation.
pub fn expected_best(players: &[&Table]) -> f64 {
    let mut values: Vec<f64> = players.iter().flat_map(|table| table.iter().map(|(value, _)| *value)).collect();
    values.sort_by(f64::total_cmp);
    values.dedup();
    let below = |table: &Table, limit: f64, inclusive: bool| -> f64 {
        table.iter().filter(|(value, _)| if inclusive { *value <= limit } else { *value < limit }).map(|(_, p)| p).sum()
    };
    values.iter().map(|&value| {
        let at_most: f64 = players.iter().map(|table| below(table, value, true)).product();
        let under: f64 = players.iter().map(|table| below(table, value, false)).product();
        value * (at_most - under)
    }).sum()
}

/// Value per hour of a route: `per_run` gained in `minutes` of play plus `overhead` minutes
/// of loading, extraction and rewards.
pub fn per_hour(per_run: f64, minutes: f64, overhead: f64) -> f64 {
    let total = minutes + overhead;
    if total <= 0. { 0. } else { per_run * 60. / total }
}

/// Assumed minutes per reward (endless modes) or per run (single reward), before the player's
/// own times are learned from the sync history. Loading and extraction are `OVERHEAD`.
pub const MINUTES: [(&str, f64); 13] = [
    ("Survival", 5.), ("Defense", 4.), ("Interception", 3.), ("Excavation", 2.), ("Disruption", 3.),
    ("Capture", 2.), ("Exterminate", 3.), ("Rescue", 3.), ("Sabotage", 4.), ("Spy", 4.), ("Mobile Defense", 5.),
    ("Assassination", 5.), ("Caches", 6.),
];
pub const OVERHEAD: f64 = 1.5;
pub const ENDLESS: [&str; 5] = ["Survival", "Defense", "Interception", "Excavation", "Disruption"];
/// Assumed minutes of one Void Fissure run (Capture/Exterminate), loading included.
pub const FISSURE_MINUTES: f64 = 5.;
/// Assumed minutes of a whole bounty: each stage reward comes once per bounty.
pub const BOUNTY_MINUTES: f64 = 20.;

/// Expected items per minute of `amount` items at `chance` (0–1) in a mission `mode` at
/// rotation `at`; `None` when the mode has no time assumption.
pub fn mission_rate(mode: &str, at: Option<char>, chance: f64, amount: f64) -> Option<f64> {
    let minutes = MINUTES.iter().find(|(name, _)| *name == mode)?.1;
    Some(match at.filter(|_| ENDLESS.contains(&mode)) {
        // One reward every `minutes`, rotations A, A, B, C.
        Some(letter) => chance * amount * (0..4).filter(|reward| rotation(*reward) == letter).count() as f64 / (4. * minutes),
        None => chance * amount / (minutes + OVERHEAD),
    })
}

/// Void Traces needed to refine one relic from Intact: Exceptional, Flawless, Radiant.
pub const REFINE_COST: [u32; 4] = [0, 25, 50, 100];

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn endless_rotations_cycle_a_a_b_c() {
        assert_eq!((0..8).map(rotation).collect::<String>(), "AABCAABC");
        // 20 minutes of Survival is 4 rewards: one C. An item at 10% on C only:
        let c_only = |letter| if letter == 'C' { 0.1 } else { 0. };
        assert!(close(expected_in_run(4, c_only), 0.1));
        assert!(close(expected_in_run(12, c_only), 0.3));
    }

    #[test]
    fn chances_over_tries() {
        // A rare part of an Intact relic (2%): about 114 relics for 90%.
        assert_eq!(tries_for(0.02, 0.9), Some(114));
        assert!(close(at_least_one(0.1, 4), 1. - 0.9_f64.powi(4)));
        assert_eq!(tries_for(0., 0.9), None);
        assert_eq!(tries_for(1., 0.9), Some(1));
    }

    #[test]
    fn group_takes_the_best_card() {
        // Radiant relic, rare card worth 1 (the needed part): 10% for one player, 34.39% for
        // four players sharing the same relic.
        let radiant: &Table = &[(0., 0.9), (1., 0.1)];
        assert!(close(expected_best(&[radiant]), 0.1));
        assert!(close(expected_best(&[radiant; 4]), 1. - 0.9_f64.powi(4)));
        // Values: 10 at 50%, 100 at 50%; two players: best is 100 unless both draw 10.
        let even: &Table = &[(10., 0.5), (100., 0.5)];
        assert!(close(expected_best(&[even, even]), 10. * 0.25 + 100. * 0.75));
    }

    #[test]
    fn mission_rates() {
        // Rotation C of an endless mission: one in four rewards, 2 min each.
        assert!(close(mission_rate("Excavation", Some('C'), 0.1, 1.).unwrap(), 0.1 / 8.));
        // Single reward: chance over the run plus overhead.
        assert!(close(mission_rate("Capture", None, 0.5, 2.).unwrap(), 1. / 3.5));
        assert!(mission_rate("Conclave", Some('A'), 1., 1.).is_none());
    }

    #[test]
    fn hourly_rate_includes_overhead() {
        assert!(close(per_hour(30., 5., 1.), 300.));
        assert_eq!(per_hour(30., 0., 0.), 0.);
    }
}
