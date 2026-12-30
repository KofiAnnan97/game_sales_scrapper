use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// DATA IN TRANSIT

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct SaleInfo {
    pub icon_link: String,
    pub title: String,
    pub original_price: f64,
    pub current_price: f64,
    pub discount_percentage: String,
    pub store_page_link: String,
}

#[derive(Debug, Clone)]
pub struct SimpleGameThreshold {
    pub name: String,
    pub price: f64,
}

#[derive(Debug, Clone)]
pub struct SimpleAliasedGameThreshold {
    pub name: String,
    pub alias: String,
    pub price: f64,
}

#[derive(Deserialize, Serialize, Debug, Default)]
pub struct GameThreshold {
    pub title: String,
    pub alias: String,
    pub steam_id: u32,
    pub gog_id: u32,
    pub microsoft_store_id: String,
    pub currency: String,
    pub desired_price: f64,
}

// DATA AT REST

// Version 0

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct SettingsDataV0 {
    pub alias_enabled: u32,
    pub allow_alias_reuse_after_creation: u32,
    pub selected_stores: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct ThresholdDataV0 {
    pub alias_map: HashMap<String, Vec<String>>,
    pub thresholds: Vec<GameThreshold>,
}


// Version 1

#[derive(Debug, Serialize, Deserialize)]
pub struct SettingsDataV1 {
    pub alias_enabled: u32,
    pub allow_alias_reuse_after_creation: u32,
    pub selected_stores: Vec<String>,
    pub steam_cacheless: bool,
    pub version: u32,
}

impl Default for SettingsDataV1 {
    fn default() -> Self {
        Self {
            alias_enabled: 1,
            allow_alias_reuse_after_creation: 0,
            selected_stores: Vec::new(),
            steam_cacheless: false,
            version: 1,
        }
    }
}

impl From<SettingsDataV0> for SettingsDataV1 {
    fn from(value: SettingsDataV0) -> Self {
        SettingsDataV1 {
            alias_enabled: value.alias_enabled,
            allow_alias_reuse_after_creation: value.allow_alias_reuse_after_creation,
            selected_stores: value.selected_stores,
            ..Default::default()
        }
    }
}
