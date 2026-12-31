use serde_json::Value;
use std::collections::HashMap;
use std::fs::{metadata, read_to_string};
use std::path::PathBuf;

use constants::operations::thresholds::*;
use errors::GenericError;
use errors::config::ConfigError;
use errors::input::FileOperationError;
use files::general;
use properties;
use stores::pc::steam; //, gog, microsoft_store};
use types::internal::data::ThresholdDataV0;
use types::internal::{data::GameThreshold, store::GameStore};
use types::response::{gog::GameInfo as GOGGameInfo, microsoft_store::ProductInfo, steam::App};

use crate::{inputs, settings};

pub fn get_path() -> Result<String, FileOperationError> {
    let path_buf: PathBuf = [properties::get_data_path()?, THRESHOLD_FILENAME.to_string()]
        .iter()
        .collect();
    let thresh_path = path_buf.display().to_string();
    let path_str = general::get_path(&thresh_path)?;
    match metadata(&path_str) {
        Ok(md) => {
            if md.len() == 0 {
                let data = serde_json::to_value(ThresholdDataV0::default())?;
                match serde_json::to_string_pretty(&data) {
                    Ok(data_str) => general::write_to_file(thresh_path.to_string(), data_str)?,
                    Err(e) => return Err(FileOperationError::Message(format!("{}", e))),
                };
            }
        }
        Err(e) => return Err(FileOperationError::Message(format!("Error: {}", e))),
    }
    Ok(path_str)
}

fn parse_thresholds(json: &str) -> Result<ThresholdDataV0, FileOperationError> {
    serde_json::from_str::<ThresholdDataV0>(json).map_err(|e| e.into())
}

pub fn load_data() -> Result<ThresholdDataV0, FileOperationError> {
    let filepath = get_path()?;
    let data = read_to_string(&filepath)?;
    parse_thresholds(&data)
}

fn write_to_file(value: &Value, err_msg: &str) -> Result<(), FileOperationError> {
    let thresholds_str = serde_json::to_string_pretty(value)?;
    general::write_to_file(get_path()?, thresholds_str)
        .map_err(|e| FileOperationError::Message(format!("{} due to {}", err_msg, e)))?;
    Ok(())
}

pub fn load_thresholds() -> Result<Vec<GameThreshold>, FileOperationError> {
    let thresholds = load_data()?.thresholds;
    Ok(thresholds)
}

pub fn load_alias_map() -> Result<HashMap<String, Vec<String>>, FileOperationError> {
    let alias_map = load_data()?.alias_map;
    Ok(alias_map)
}

pub fn update_thresholds(thresholds: Vec<GameThreshold>) -> Result<(), FileOperationError> {
    let mut thresholds_data = load_data()?;
    thresholds_data.thresholds = thresholds;
    let data_val = serde_json::to_value(&thresholds_data)?;
    write_to_file(&data_val, "Could not update thresholds")
}

pub fn update_thresholds_and_alias_map(
    mut thresholds: Vec<GameThreshold>,
    game_title: &str,
    alias: &str,
) -> Result<(), FileOperationError> {
    let mut alias_map = load_alias_map()?;

    // Remove old alias for game in alias map
    let old_alias;
    if let Some(i) = thresholds
        .iter()
        .position(|threshold| threshold.title == game_title)
    {
        old_alias = thresholds[i].alias.to_string();
        thresholds[i].alias = String::from(alias);
    } else {
        return Ok(());
    }

    if !old_alias.is_empty() && alias_map.contains_key(&old_alias) {
        let alias_list = alias_map.get_mut(&old_alias).unwrap();
        if let Some(j) = alias_list
            .iter()
            .position(|threshold_title| threshold_title == game_title)
        {
            alias_list.remove(j);
        }
        if alias_list.is_empty() {
            alias_map.remove(&old_alias);
        }
    }

    // Add new alias for game in alias map
    if !alias.is_empty() {
        if alias_map.contains_key(alias) {
            alias_map
                .get_mut(alias)
                .unwrap()
                .push(game_title.to_string());
        } else {
            alias_map.insert(alias.to_string(), vec![game_title.to_string()]);
        }
    }

    let mut thresholds_data = load_data()?;
    thresholds_data.thresholds = thresholds;
    thresholds_data.alias_map = alias_map;
    let data_val = serde_json::to_value(&thresholds_data)?;
    write_to_file(&data_val, "Could not update the thresholds and aliases")
}

pub fn update_alias_map(alias_map: HashMap<String, Vec<String>>) -> Result<(), FileOperationError> {
    let mut threshold_data = load_data()?;
    threshold_data.alias_map = alias_map;
    let data_val = serde_json::to_value(&threshold_data)?;
    write_to_file(&data_val, "Could not update the aliases")
}

pub fn update_threshold_alias(
    game_title: String,
    new_alias: &str,
) -> Result<bool, FileOperationError> {
    let mut alias_map = load_alias_map()?;

    // Remove old alias for game in alias map
    let mut thresholds = load_thresholds()?;
    let old_alias;
    if let Some(i) = thresholds
        .iter()
        .position(|threshold| *threshold.title == game_title)
    {
        old_alias = thresholds[i].alias.to_string();
        thresholds[i].alias = String::from(new_alias);
    } else {
        return Ok(false);
    }

    if !old_alias.is_empty() && alias_map.contains_key(&old_alias) {
        let alias_list = alias_map.get_mut(&old_alias).unwrap();
        if let Some(j) = alias_list
            .iter()
            .position(|threshold_title| *threshold_title == game_title)
        {
            alias_list.remove(j);
        }
        if alias_list.is_empty() {
            alias_map.remove(&old_alias);
        }
    }

    // Add new alias for game in alias map
    if !new_alias.is_empty() {
        if alias_map.contains_key(new_alias) {
            alias_map
                .get_mut(new_alias)
                .unwrap()
                .push(game_title.clone());
        } else {
            alias_map.insert(new_alias.to_string(), vec![game_title.clone()]);
        }
    }

    // Save changes to thresholds and alias map
    let mut thresholds_data = load_data()?;
    thresholds_data.alias_map = alias_map;
    thresholds_data.thresholds = thresholds;
    let data_val = serde_json::to_value(&thresholds_data)?;
    write_to_file(&data_val, "Could not update threshold alias")?;
    Ok(true)
}

pub fn does_alias_exist(alias_name: &str) -> Result<bool, FileOperationError> {
    let alias_map = load_alias_map()?;
    Ok(alias_map.contains_key(alias_name))
}

fn is_threshold(title: &str, game_thresh: &GameThreshold) -> bool {
    title == game_thresh.title || title == game_thresh.alias
}

pub async fn add_steam_game(
    new_alias: String,
    app: App,
    price: f64,
    client: &reqwest::Client,
) -> Result<String, GenericError> {
    let mut thresholds = load_thresholds()?;
    match steam::get_price(app.app_id, client).await {
        Ok(po) => {
            let mut unique: bool = true;
            for elem in thresholds.iter() {
                if is_threshold(&app.name, elem) {
                    unique = false;
                    if elem.steam_id == 0 {
                        update_id(&elem.title, GameStore::STEAM, app.app_id)?;
                    }
                    break;
                }
            }
            let alias_str = new_alias;
            if unique {
                thresholds.push(GameThreshold {
                    title: app.name.clone(),
                    alias: alias_str.clone(),
                    steam_id: app.app_id,
                    gog_id: 0,
                    microsoft_store_id: String::new(),
                    currency: po.currency,
                    desired_price: price,
                });
                update_thresholds_and_alias_map(thresholds, &app.name, &alias_str)?;
            } else if !alias_str.is_empty() {
                update_threshold_alias(app.name.clone(), &alias_str)?;
            }
            Ok(app.name)
        }
        Err(e) => Err(e.into()),
    }
}

pub fn add_gog_game(
    new_alias: String,
    game: &GOGGameInfo,
    price: f64,
) -> Result<String, ConfigError> {
    let mut thresholds = load_thresholds()?;
    let mut unique: bool = true;
    for elem in thresholds.iter() {
        if is_threshold(&game.title, elem) {
            unique = false;
            if elem.gog_id == 0 {
                let game_id = game
                    .id
                    .parse::<u32>()
                    .map_err(|e| ConfigError::Message(e.to_string()))?;
                update_id(&elem.title, GameStore::GOOD_OLD_GAMES, game_id)?;
            }
            break;
        }
    }
    let alias_str = new_alias;
    if unique {
        let currency_code = match &game.price {
            Some(price_data) => price_data.base_money.currency.clone(),
            None => "USD".to_string(),
        };
        thresholds.push(GameThreshold {
            title: game.title.clone(),
            alias: alias_str.clone(),
            steam_id: 0,
            gog_id: game
                .id
                .parse::<u32>()
                .map_err(|e| ConfigError::Message(e.to_string()))?,
            microsoft_store_id: String::new(),
            //currency: game.price.currency.clone(), // Version 1
            currency: currency_code,
            desired_price: price,
        });
        update_thresholds_and_alias_map(thresholds, &game.title, &alias_str)?;
    } else if !alias_str.is_empty() {
        update_threshold_alias(game.title.clone(), &alias_str)?;
    }
    Ok(game.title.clone())
}

pub fn add_microsoft_store_game(
    new_alias: String,
    game: &ProductInfo,
    price: f64,
) -> Result<String, ConfigError> {
    let mut thresholds = load_thresholds()?;
    let mut unique: bool = true;
    for elem in thresholds.iter() {
        if is_threshold(&game.title, elem) {
            unique = false;
            if elem.microsoft_store_id.is_empty() {
                let game_id = &game.product_id;
                update_id_str(&elem.title, GameStore::MICROSOFT_STORE_PC, game_id)?;
            }
            break;
        }
    }
    let alias_str = new_alias;
    if unique {
        thresholds.push(GameThreshold {
            title: game.title.clone(),
            alias: alias_str.clone(),
            steam_id: 0,
            gog_id: 0,
            microsoft_store_id: game.product_id.clone(),
            currency: String::from("USD"),
            desired_price: price,
        });
        update_thresholds_and_alias_map(thresholds, &game.title, &alias_str)?;
    } else if !alias_str.is_empty() {
        update_threshold_alias(game.title.clone(), &alias_str)?;
    }
    Ok(game.title.clone())
}

pub fn get_alias_if_available(alias: &str) -> Result<(String, bool), FileOperationError> {
    if alias.is_empty() || !does_alias_exist(alias)? {
        return Ok((alias.to_string(), true));
    }

    if settings::get_alias_reuse_state()? {
        Ok((alias.to_string(), true))
    } else {
        Ok((String::new(), false))
    }
}

pub fn set_game_alias() -> Result<String, ConfigError> {
    let mut alias = String::new();
    match settings::get_alias_state() {
        Ok(_) => {
            let input = inputs::get_string_input("Do you want to assign an alias [Y\\N]?")?;
            if input.trim() == "Yes" || input.trim() == "Y" || input.trim() == "YES" {
                let alias_input = inputs::get_string_input("Alias name:")?;
                alias = alias_input;
            }
        }
        Err(e) => return Err(e.into()),
    }
    Ok(alias)
}

pub fn update_price(title: &str, price: f64) -> Result<bool, FileOperationError> {
    let mut thresholds = load_thresholds()?;
    let mut price_updated = false;
    for threshold in thresholds.iter_mut() {
        if is_threshold(title, threshold) {
            if price != threshold.desired_price {
                let old_threshold = threshold.desired_price;
                threshold.desired_price = price;
                println!(
                    "\"{}\": updated price threshold from {} to {}",
                    threshold.title, old_threshold, threshold.desired_price
                );
                price_updated = true;
            } else {
                println!(
                    "Price was not updated because it is already set to {}",
                    price
                );
            }
        }
    }
    if price_updated {
        update_thresholds(thresholds)?;
        Ok(true)
    } else {
        // println!("\"{}\" does not have a configured threshold.", title);
        Ok(false)
    }
}

pub fn update_id(title: &str, store_type: GameStore, id: u32) -> Result<(), FileOperationError> {
    let mut thresholds = load_thresholds()?;
    let idx = thresholds
        .iter()
        .position(|threshold| is_threshold(title, threshold));
    if let Some(i) = idx {
        let mut updated_id: bool = false;
        match store_type {
            GameStore::STEAM => {
                thresholds[i].steam_id = id;
                updated_id = true;
            }
            GameStore::GOOD_OLD_GAMES => {
                thresholds[i].gog_id = id;
                updated_id = true;
            }
            _ => eprintln!("Unknown store type: {}", store_type),
        }
        if updated_id {
            let _update_err = format!(
                "Could not convert the {} id update to a string object.",
                store_type
            );
            update_thresholds(thresholds)?;
            // println!("Updated {} ID for \"{}\"", store_name, title);
        }
    }
    Ok(())
}

pub fn update_id_str(
    title: &str,
    store_type: GameStore,
    id: &str,
) -> Result<(), FileOperationError> {
    let mut thresholds = load_thresholds()?;
    let idx = thresholds
        .iter()
        .position(|threshold| is_threshold(title, threshold));
    if let Some(i) = idx {
        let mut updated_id: bool = false;
        match store_type {
            GameStore::MICROSOFT_STORE_PC => {
                thresholds[i].microsoft_store_id = id.to_string();
                updated_id = true;
            }
            _ => eprintln!("Unknown store type: {}", store_type),
        }
        if updated_id {
            let _update_err = format!(
                "Could not convert the {} id update to a string object.",
                store_type
            );
            update_thresholds(thresholds)?;
            // println!("Updated {} ID for \"{}\"", store_name, title);
        }
    }
    Ok(())
}

pub fn remove(title: &str) -> Result<bool, FileOperationError> {
    let mut alias_map: HashMap<String, Vec<String>> = load_alias_map()?;
    let mut thresholds = load_thresholds()?;
    let mut threshold_removed = false;
    if does_alias_exist(title)? {
        let title_list = alias_map.get(title).unwrap();
        for game_title in title_list.iter() {
            if let Some(idx) = thresholds
                .iter()
                .position(|threshold| *game_title == threshold.title)
            {
                // println!("Removing \"{}\".", thresholds[idx].title);
                thresholds.remove(idx);
                threshold_removed = true;
            };
        }
        alias_map.remove(title);
    } else {
        for i in (0..thresholds.len()).rev() {
            if is_threshold(title, &thresholds[i]) {
                if !thresholds[i].alias.is_empty()
                    && let Some(aliases) = alias_map.get_mut(&thresholds[i].alias)
                {
                    if let Some(idx) = aliases
                        .iter()
                        .position(|title| title == &thresholds[i].title)
                    {
                        aliases.remove(idx);
                    };
                    if aliases.is_empty() {
                        alias_map.remove(&thresholds[i].alias);
                    }
                }
                // println!("Removing \"{}\".", thresholds[i].title);
                thresholds.remove(i);
                threshold_removed = true;
            }
        }
    }
    if threshold_removed {
        update_alias_map(alias_map)?;
        update_thresholds(thresholds)?;
        Ok(true)
    } else {
        // println!("Failed to remove game using title/alias: \"{}\".", title);
        Ok(false)
    }
}

pub fn list_games() {
    match load_thresholds() {
        Ok(games) => {
            if !games.is_empty() {
                println!("Price Thresholds");
            } else {
                println!("No game thresholds are present.")
            }
            games.iter().for_each(|gt| {
                if gt.alias.is_empty() {
                    println!("  - {} => {} ({})", gt.title, gt.desired_price, gt.currency);
                } else {
                    println!(
                        "  - {} [{}] => {} ({})",
                        gt.title, gt.alias, gt.desired_price, gt.currency
                    );
                }
            });
        }
        Err(e) => println!("Can't show games: {}", e),
    }
}
