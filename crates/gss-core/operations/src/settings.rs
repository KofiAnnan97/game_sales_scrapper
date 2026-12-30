use serde_json::Value;
use std::fs::{metadata, read_to_string};
use std::path::PathBuf;

use constants::operations::{settings::*, versions::*};
use errors::input::FileOperationError;
use files::general;
use properties;
use types::internal::data::{SettingsDataV0, SettingsDataV1};
use types::internal::store::GameStore;

fn get_path() -> Result<String, FileOperationError> {
    let path_buf: PathBuf = [
        properties::get_config_path()?,
        SETTINGS_FILENAME.to_string(),
    ]
    .iter()
    .collect();
    let config_path = path_buf.display().to_string();
    let path_str = general::get_path(&config_path)?; //Creates file if it does not exist already
    match metadata(&path_str) {
        Ok(md) => {
            if md.len() == 0 {
                let settings = serde_json::to_value(SettingsDataV1::default())?;
                match serde_json::to_string_pretty(&settings) {
                    Ok(settings_str) => {
                        general::write_to_file(config_path.to_string(), settings_str)?
                    }
                    Err(e) => {
                        return Err(FileOperationError::Message(format!(
                            "Initial settings could not be created. {}",
                            e
                        )));
                    }
                }
            }
        }
        Err(e) => return Err(FileOperationError::Message(format!("{}", e))),
    }
    Ok(path_str)
}

fn parse_settings(json: &str) -> Result<SettingsDataV1, FileOperationError> {
    if let Ok(v1) = serde_json::from_str::<SettingsDataV1>(json) {
        return Ok(v1);
    }

    // Mapping V0 -> V1
    serde_json::from_str::<SettingsDataV0>(json)
        .map(SettingsDataV1::from)
        .map_err(Into::into)
}

pub fn load_data() -> Result<SettingsDataV1, FileOperationError> {
    let filepath = get_path()?;
    let data = read_to_string(filepath)?;
    parse_settings(&data)
}

fn update_settings(value: &Value, err_msg: &str) -> Result<(), FileOperationError> {
    let settings_str = serde_json::to_string_pretty(&value)?;
    general::write_to_file(get_path()?, settings_str)
        .map_err(|e| FileOperationError::Message(format!("{} due to {}", err_msg, e)))?;
    Ok(())
}

pub fn get_available_stores() -> Vec<GameStore> {
    GameStore::get_all_stores().to_vec()
}

pub fn get_selected_stores() -> Result<Vec<GameStore>, FileOperationError> {
    let mut stores: Vec<GameStore> = Vec::new();
    let selected = load_data()?.selected_stores;
    for id in selected.iter() {
        if id == GameStore::STEAM.get_id() {
            stores.push(GameStore::STEAM);
        } else if id == GameStore::GOOD_OLD_GAMES.get_id() {
            stores.push(GameStore::GOOD_OLD_GAMES);
        } else if id == GameStore::MICROSOFT_STORE_PC.get_id() {
            stores.push(GameStore::MICROSOFT_STORE_PC)
        }
    }
    Ok(stores)
}

pub fn get_alias_state() -> Result<bool, FileOperationError> {
    let alias_enabled = load_data()?.alias_enabled;
    Ok(alias_enabled == 1)
}

pub fn get_alias_reuse_state() -> Result<bool, FileOperationError> {
    let allow_dups = load_data()?.allow_alias_reuse_after_creation;
    Ok(allow_dups == 1)
}

pub fn is_steam_search_cacheless() -> Result<bool, FileOperationError> {
    let is_cacheless = load_data()?.steam_cacheless;
    Ok(is_cacheless)
}

pub fn get_version() -> Result<i32, FileOperationError> {
    let version = load_data()?.version;
    Ok(version as i32)
}

pub fn is_up_to_date() -> Result<bool, FileOperationError> {
    let current_version = get_version()?;
    Ok(current_version == SETTINGS_VER)
}

pub fn update_selected_stores(selected: Vec<GameStore>) -> Result<(), FileOperationError> {
    let mut settings = load_data()?;
    let mut unique_stores: Vec<String> =
        selected.iter().map(|store| store.get_id().into()).collect();
    unique_stores.dedup();
    settings.selected_stores = unique_stores;
    let settings_val = serde_json::to_value(settings)?;
    update_settings(&settings_val, "Cannot update store search settings")
}

pub fn update_alias_state(is_enabled: i32) -> Result<(), FileOperationError> {
    let mut settings = load_data()?;
    let enabled_status = if is_enabled == ENABLED_STATE || is_enabled == DISABLED_STATE {
        is_enabled
    } else {
        DISABLED_STATE
    };
    settings.alias_enabled = enabled_status as u32;
    let settings_val = serde_json::to_value(settings)?;
    update_settings(&settings_val, "Cannot set state of aliases")
}

pub fn update_alias_reuse_state(is_enabled: i32) -> Result<(), FileOperationError> {
    let mut settings = load_data()?;
    let enabled_status = if is_enabled == ENABLED_STATE || is_enabled == DISABLED_STATE {
        is_enabled
    } else {
        DISABLED_STATE
    };
    settings.allow_alias_reuse_after_creation = enabled_status as u32;
    let settings_val = serde_json::to_value(&settings)?;
    update_settings(&settings_val, "Cannot set state of alias duplicates")
}

pub fn update_steam_search_cacheless(is_enabled: bool) -> Result<(), FileOperationError> {
    let mut settings = load_data()?;
    settings.steam_cacheless = is_enabled;
    let settings_val = serde_json::to_value(&settings)?;
    update_settings(&settings_val, "Cannot set state for steam search type")
}

pub fn clear_selected_stores() -> Result<(), FileOperationError> {
    let mut settings = load_data()?;
    settings.selected_stores.clear();
    let settings_val = serde_json::to_value(&settings)?;
    update_settings(&settings_val, "Cannot clear store search settings")
}

pub fn list_selected_stores() -> Result<(), FileOperationError> {
    let available_stores = get_available_stores();
    let selected = get_selected_stores()?;
    println!("Selected Stores");
    for store in available_stores.iter() {
        let is_selected = selected.contains(store);
        if is_selected {
            println!("  [X] {}", store.get_name());
        } else {
            println!("  [ ] {}", store.get_name());
        }
    }
    Ok(())
}
