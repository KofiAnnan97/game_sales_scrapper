use crate::internal::data::SaleInfo;
use std::{fmt::Display, write};
// Store IDs
const STEAM_STORE_ID: &str = "steam";
const GOG_STORE_ID: &str = "gog";
const MICROSOFT_STORE_ID: &str = "microsoft_store";

// Store Names (Plain text)
const STEAM_STORE_NAME: &str = "Steam";
const GOG_STORE_NAME: &str = "Good Old Games (GOG)";
const MICROSOFT_STORE_NAME: &str = "Microsoft Store (PC)";

// Concurrency limit for searches
pub const DEFAULT_CONCURRENCY_LIMIT: usize = 8;

// Bulk search limit
pub const BULK_SEARCH_LIMIT: usize = 10;

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
#[allow(nonstandard_style)]
pub enum GameStore {
    STEAM,
    GOOD_OLD_GAMES,
    MICROSOFT_STORE_PC,
}

impl GameStore {
    pub fn get_id(self) -> &'static str {
        match self {
            GameStore::STEAM => STEAM_STORE_ID,
            GameStore::GOOD_OLD_GAMES => GOG_STORE_ID,
            GameStore::MICROSOFT_STORE_PC => MICROSOFT_STORE_ID,
        }
    }

    pub fn get_name(self) -> &'static str {
        match self {
            GameStore::STEAM => STEAM_STORE_NAME,
            GameStore::GOOD_OLD_GAMES => GOG_STORE_NAME,
            GameStore::MICROSOFT_STORE_PC => MICROSOFT_STORE_NAME,
        }
    }

    pub fn get_all_stores() -> [GameStore; 3] {
        [
            GameStore::STEAM,
            GameStore::GOOD_OLD_GAMES,
            GameStore::MICROSOFT_STORE_PC,
        ]
    }
}

impl Display for GameStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "GamesStore {{ id: {}, name: {} }}",
            self.get_id(),
            self.get_name()
        )
    }
}

#[derive(Debug, Clone)]
pub enum StorePriceResult {
    Success(Vec<SaleInfo>),
    Partial(Vec<SaleInfo>, Vec<String>),
    Error(String),
}
