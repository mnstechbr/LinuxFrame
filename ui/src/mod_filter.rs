//! Mod categories and sort orders of the game's mod screen, applied to the Mods grid.

use crate::{catalog::Presence, guide_sources::ModCard, locale::Language};
use std::cmp::Ordering;

/// The game's mod-screen categories, in its order.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Category {
    #[default]
    All,
    Warframe,
    Aura,
    Exilus,
    Primary,
    Secondary,
    Melee,
    Stance,
    Parazon,
    ArchMelee,
    ArchGun,
    Archwing,
    Necramech,
    Companion,
    Railjack,
    KDrive,
    Riven,
    Other,
    Duplicates,
}

impl Category {
    pub const ALL: [Self; 19] = [Self::All, Self::Warframe, Self::Aura, Self::Exilus, Self::Primary, Self::Secondary,
        Self::Melee, Self::Stance, Self::Parazon, Self::ArchMelee, Self::ArchGun, Self::Archwing, Self::Necramech,
        Self::Companion, Self::Railjack, Self::KDrive, Self::Riven, Self::Other, Self::Duplicates];

    /// Categories decided by the mod type alone; Other takes whatever none of them does.
    const TYPES: [Self; 14] = [Self::Warframe, Self::Aura, Self::Primary, Self::Secondary, Self::Melee, Self::Stance,
        Self::Parazon, Self::ArchMelee, Self::ArchGun, Self::Archwing, Self::Necramech, Self::Companion, Self::Railjack,
        Self::KDrive];

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::All => lang.text("Todas", "All"),
            Self::Warframe => "Warframe",
            Self::Aura => "Aura",
            Self::Exilus => "Exilus",
            Self::Primary => lang.text("Primária", "Primary"),
            Self::Secondary => lang.text("Secundária", "Secondary"),
            Self::Melee => lang.text("Corpo a corpo", "Melee"),
            Self::Stance => lang.text("Postura", "Stance"),
            Self::Parazon => "Parazon",
            Self::ArchMelee => "Arch-Melee",
            Self::ArchGun => "Arch-Gun",
            Self::Archwing => "Archwing",
            Self::Necramech => "Necramech",
            Self::Companion => lang.text("Companheiro", "Companion"),
            Self::Railjack => "Railjack",
            Self::KDrive => "K-Drive",
            Self::Riven => "Riven",
            Self::Other => lang.text("Outros", "Other"),
            Self::Duplicates => lang.text("Duplicatas", "Duplicates"),
        }
    }

    /// Mods without data in the index only show under All, Other and Duplicates.
    pub fn accepts(self, card: Option<&ModCard>, presence: Presence) -> bool {
        let kind = card.and_then(|card| card.kind.as_deref()).unwrap_or("");
        match self {
            Self::All => true,
            Self::Warframe => kind == "Warframe Mod",
            Self::Aura => kind == "Aura",
            Self::Exilus => card.is_some_and(|card| card.exilus),
            Self::Primary => matches!(kind, "Primary Mod" | "Shotgun Mod"),
            Self::Secondary => kind == "Secondary Mod",
            Self::Melee => kind == "Melee Mod",
            Self::Stance => matches!(kind, "Stance Mod" | "Posture Mod"),
            Self::Parazon => kind == "Parazon Mod",
            Self::ArchMelee => kind == "Arch-Melee Mod",
            Self::ArchGun => kind == "Arch-Gun Mod",
            Self::Archwing => kind == "Archwing Mod",
            Self::Necramech => kind == "Necramech Mod",
            Self::Companion => kind == "Companion Mod",
            Self::Railjack => matches!(kind, "Railjack Mod" | "Plexus Mod"),
            Self::KDrive => kind == "K-Drive Mod",
            Self::Riven => kind.contains("Riven"),
            Self::Other => !kind.contains("Riven") && !Self::TYPES.iter().any(|category| category.accepts(card, presence)),
            // More than one copy, like the game's duplicates filter.
            Self::Duplicates => matches!(presence, Presence::Owned(count) if count > 1),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Name,
    Rarity,
    Polarity,
    Type,
    Rank,
    Duplicates,
    Price,
}

impl Sort {
    pub const ALL: [Self; 7] = [Self::Name, Self::Rarity, Self::Polarity, Self::Type, Self::Rank, Self::Duplicates, Self::Price];

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Name => lang.text("Nome", "Name"),
            Self::Rarity => lang.text("Raridade", "Rarity"),
            Self::Polarity => lang.text("Polaridade", "Polarity"),
            Self::Type => lang.text("Tipo", "Type"),
            Self::Rank => lang.text("Nível", "Rank"),
            Self::Duplicates => lang.text("Duplicatas", "Duplicates"),
            Self::Price => lang.text("Preço", "Price"),
        }
    }

    /// Order of two mods by this key, ties broken by name. `price` is the cached market price;
    /// the caller puts mods without one last.
    pub fn compare(self, a: Entry, b: Entry) -> Ordering {
        let key = |(_, card, presence, price): Entry| -> (u8, String, u64) {
            match self {
                Self::Name => (0, String::new(), 0),
                Self::Rarity => (rarity(card.map_or("", |card| &card.rarity)), String::new(), 0),
                Self::Polarity => (polarity(card.and_then(|card| card.polarity.as_deref())), String::new(), 0),
                Self::Type => (0, card.and_then(|card| card.kind.clone()).unwrap_or_default(), 0),
                Self::Rank => (card.and_then(|card| card.rank).unwrap_or(0), String::new(), 0),
                Self::Duplicates => (0, String::new(), match presence { Presence::Owned(count) => count, _ => 0 }),
                Self::Price => (0, String::new(), price.map_or(0, |price| (price * 100.).round() as u64)),
            }
        };
        key(a).cmp(&key(b)).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    }
}

/// What a mod is sorted by: shown name, card data, ownership and cached price.
pub type Entry<'a> = (&'a str, Option<&'a ModCard>, Presence, Option<f64>);

fn rarity(name: &str) -> u8 {
    ["Common", "Uncommon", "Rare", "Legendary"].iter().position(|rarity| *rarity == name).map_or(4, |index| index as u8)
}

fn polarity(name: Option<&str>) -> u8 {
    let order = ["madurai", "vazarin", "naramon", "zenurik", "unairu", "penjaga", "umbra", "aura", "universal"];
    name.and_then(|name| order.iter().position(|polarity| *polarity == name)).map_or(9, |index| index as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(kind: &str, exilus: bool) -> ModCard {
        ModCard { kind: Some(kind.to_owned()), exilus, ..ModCard::default() }
    }

    #[test]
    fn categories_follow_the_game_grouping() {
        let missing = Presence::Missing;
        let shotgun = card("Shotgun Mod", true);
        assert!(Category::Primary.accepts(Some(&shotgun), missing) && Category::Exilus.accepts(Some(&shotgun), missing));
        assert!(!Category::Other.accepts(Some(&shotgun), missing));
        assert!(Category::Other.accepts(Some(&card("Tektolyst Artifact Mod", false)), missing));
        assert!(Category::Other.accepts(None, missing) && !Category::Warframe.accepts(None, missing));
        let riven = card("Arch-Gun Riven Mod", false);
        assert!(Category::Riven.accepts(Some(&riven), missing) && !Category::ArchGun.accepts(Some(&riven), missing));
        assert!(!Category::Other.accepts(Some(&riven), missing));
        assert!(Category::Duplicates.accepts(None, Presence::Owned(2)) && !Category::Duplicates.accepts(None, Presence::Owned(1)));
    }

    #[test]
    fn sorts_by_key_then_name() {
        let rare = ModCard { rarity: "Rare".into(), ..ModCard::default() };
        let common = ModCard { rarity: "Common".into(), ..ModCard::default() };
        let order = Sort::Rarity.compare(("Zeta", Some(&common), Presence::Missing, None), ("Alfa", Some(&rare), Presence::Missing, None));
        assert_eq!(order, Ordering::Less);
        let order = Sort::Duplicates.compare(("A", None, Presence::Owned(3), None), ("B", None, Presence::Owned(12), None));
        assert_eq!(order, Ordering::Less);
        assert_eq!(Sort::Name.compare(("b", None, Presence::Missing, None), ("A", None, Presence::Missing, None)), Ordering::Greater);
        let order = Sort::Price.compare(("A", None, Presence::Missing, Some(25.)), ("B", None, Presence::Missing, Some(4.5)));
        assert_eq!(order, Ordering::Greater);
    }
}
