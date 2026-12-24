use serde_json::{Value, json};
use std::fs::{metadata, read_to_string};
use std::path::PathBuf;

use constants::operations::{settings::*, versions::*};
use errors::input::FileOperationError;
use files::general;
use properties;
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
                let settings = json!({
                    SELECTED_STORES.to_string(): [],
                    ALIASES_ENABLED.to_string(): 1,
                    ALLOW_ALIAS_REUSE_AFTER_CREATION.to_string(): 0,
                    STEAM_CACHELESS: false,
                    VERSION_TAG: SETTINGS_VER
                });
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

pub fn load_data() -> Result<Value, FileOperationError> {
    let filepath = get_path()?;
    let data = read_to_string(filepath)?;
    let body: Value = serde_json::from_str(&data)?;
    Ok(body)
}

pub fn get_available_stores() -> Vec<GameStore> {
    GameStore::get_all_stores().to_vec()
}

pub fn get_selected_stores() -> Result<Vec<GameStore>, FileOperationError> {
    let filepath = get_path()?;
    let mut stores: Vec<GameStore> = Vec::new();
    let data = read_to_string(filepath)?;
    let body: Value = serde_json::from_str(&data)?; //.expect("Get selected stores - could not convert to JSON");
    let selected = serde_json::to_string(&body[SELECTED_STORES.to_string()])?;
    match serde_json::from_str::<Vec<String>>(&selected) {
        Ok(data) => {
            for id in data.iter() {
                if id == GameStore::STEAM.get_id() {
                    stores.push(GameStore::STEAM);
                } else if id == GameStore::GOOD_OLD_GAMES.get_id() {
                    stores.push(GameStore::GOOD_OLD_GAMES);
                } else if id == GameStore::MICROSOFT_STORE_PC.get_id() {
                    stores.push(GameStore::MICROSOFT_STORE_PC)
                }
            }
        }
        Err(e) => return Err(FileOperationError::Message(format!("Error: {}", e))),
    };
    Ok(stores)
}

pub fn get_alias_state() -> Result<bool, FileOperationError> {
    let filepath = get_path()?;
    let data = read_to_string(filepath)?;
    let body: Value = serde_json::from_str(&data)?; //.expect("Get alias state - could not convert to JSON");
    let alias_enabled = serde_json::to_string(&body[ALIASES_ENABLED.to_string()])?;
    Ok(serde_json::from_str::<i32>(&alias_enabled)? == 1) // {
}

pub fn get_alias_reuse_state() -> Result<bool, FileOperationError> {
    let filepath = get_path()?;
    let data = read_to_string(filepath)?;
    let body: Value = serde_json::from_str(&data)?; //.expect("Get alias dup state - could not convert to JSON");
    let allow_dups = serde_json::to_string(&body[ALLOW_ALIAS_REUSE_AFTER_CREATION.to_string()])?;
    Ok(serde_json::from_str::<i32>(&allow_dups)? == 1) // {
}

pub fn is_steam_search_cacheless() -> Result<bool, FileOperationError> {
    let filepath = get_path()?;
    let data = read_to_string(filepath)?;
    let body: Value = serde_json::from_str(&data)?;
    let is_cacheless = serde_json::to_string(&body[STEAM_CACHELESS.to_string()])?;
    Ok(serde_json::from_str::<bool>(&is_cacheless)?)
}

pub fn get_version() -> Result<i32, FileOperationError> {
    let filepath = get_path()?;
    let data = read_to_string(filepath)?;
    let body: Value = serde_json::from_str(&data)?;
    let version = serde_json::to_string(&body[VERSION_TAG.to_string()])?;
    Ok(serde_json::from_str::<i32>(&version)?)
}

pub fn is_up_to_date() -> Result<bool, FileOperationError> {
    let current_version = get_version()?;
    Ok(current_version == SETTINGS_VER)
}

pub fn update_selected_stores(selected: Vec<GameStore>) -> Result<(), FileOperationError> {
    let mut settings = load_data()?;
    let selected_stores =
        settings
            .get_mut(SELECTED_STORES.to_string())
            .ok_or(FileOperationError::Message(format!(
                "Missing '{}' in settings",
                SELECTED_STORES
            )))?;
    let mut unique_stores: Vec<String> =
        selected.iter().map(|store| store.get_id().into()).collect();
    unique_stores.dedup();
    *selected_stores = json!(unique_stores);
    let settings_str = serde_json::to_string_pretty(&settings)?;
    general::write_to_file(
        get_path()?,
        settings_str, //.expect("Cannot update store search settings"),
    )?;
    Ok(())
}

pub fn update_alias_state(is_enabled: i32) -> Result<(), FileOperationError> {
    let mut settings = load_data()?;
    let enabled_status = if is_enabled == ENABLED_STATE || is_enabled == DISABLED_STATE {
        is_enabled
    } else {
        DISABLED_STATE
    };
    *settings
        .get_mut(ALIASES_ENABLED.to_string())
        .ok_or(FileOperationError::Message(format!(
            "Missing '{}' in settings",
            ALIASES_ENABLED
        )))? = json!(enabled_status);
    let settings_str = serde_json::to_string_pretty(&settings)?;
    general::write_to_file(
        get_path()?,
        settings_str, //.expect("Cannot set state of aliases"),
    )?;
    Ok(())
}

pub fn update_alias_reuse_state(is_enabled: i32) -> Result<(), FileOperationError> {
    let mut settings = load_data()?;
    let enabled_status = if is_enabled == ENABLED_STATE || is_enabled == DISABLED_STATE {
        is_enabled
    } else {
        DISABLED_STATE
    };
    *settings
        .get_mut(ALLOW_ALIAS_REUSE_AFTER_CREATION.to_string())
        .ok_or(FileOperationError::Message(format!(
            "Missing '{}' in settings",
            ALLOW_ALIAS_REUSE_AFTER_CREATION
        )))? = json!(enabled_status);
    let settings_str = serde_json::to_string_pretty(&settings);
    general::write_to_file(
        get_path()?,
        settings_str.expect("Cannot set state of alias duplicates"),
    )?;
    Ok(())
}

pub fn update_steam_search_cacheless(is_enabled: bool) -> Result<(), FileOperationError> {
    let mut settings = load_data()?;
    *settings
        .get_mut(STEAM_CACHELESS.to_string())
        .ok_or(FileOperationError::Message(format!(
            "Missing '{}' in settings",
            STEAM_CACHELESS
        )))? = json!(is_enabled);
    let settings_str = serde_json::to_string_pretty(&settings);
    general::write_to_file(
        get_path()?,
        settings_str.expect("Cannot set state for steam search type"),
    )?;
    Ok(())
}

pub fn clear_selected_stores() -> Result<(), FileOperationError> {
    let mut settings = load_data()?;
    let selected_stores =
        settings
            .get_mut(SELECTED_STORES.to_string())
            .ok_or(FileOperationError::Message(format!(
                "Missing '{}' in settings",
                SELECTED_STORES
            )))?;
    *selected_stores = json!([]);
    let settings_str = serde_json::to_string_pretty(&settings);
    general::write_to_file(
        get_path()?,
        settings_str.expect("Cannot clear store search settings"),
    )?;
    Ok(())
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
