use std::collections::HashMap;
use std::sync::Arc;

use constants::operations::thresholds::LEVENSTEIN_DIST_PERCENTAGE;
use constants::stores::gog::VERSION as GOG_VERSION;
use errors::GenericError;
use notifications::email;
use operations::{inputs, settings, thresholds};
use stores::pc::steam::SteamSearchType;
use stores::pc::{gog, microsoft_store, steam};
use stores::search::fuzzy;
use stores::search::provider::SearchProvider;
use tokio::task::JoinHandle;
use types::internal::{
    data::SaleInfo,
    store::{BULK_SEARCH_LIMIT, GameStore, StorePriceResult},
};
use types::response::gog::GameInfo as GOGGameInfo;
use types::response::microsoft_store::ProductInfo;
use types::response::steam::App;

pub fn storefront_check() -> Result<Vec<GameStore>, GenericError> {
    let selected_stores = settings::get_selected_stores()?;
    if selected_stores.is_empty() {
        return Err(GenericError::Message(
            "Please configure which stores to query. Run \'game_sales_scrapper config --help\' for more info.".into()
        ));
    }
    Ok(selected_stores)
}

pub fn print_test_flag() {
    if let Ok(testing_enabled) = properties::is_testing_enabled()
        && testing_enabled
    {
        print_title("* TEST MODE IS ENABLED *");
    }
}

pub fn print_title(title: &str) {
    println!(
        "+{}+\n| {} |\n+{}+",
        "-".repeat(title.len() + 2),
        title,
        "-".repeat(title.len() + 2)
    );
}

pub fn get_simple_prices_str(store_name: GameStore, sales: Vec<SaleInfo>) -> String {
    let mut prices_str = String::new();
    for game in sales.iter() {
        prices_str.push_str(&format!(
            "\n\t- {} : {} -> {} ({}% off)",
            game.title, game.original_price, game.current_price, game.discount_percentage
        ));
    }
    if !prices_str.is_empty() {
        let header_str = format!(
            "\n{} game(s) that met your desired price:",
            store_name.get_name()
        );
        prices_str = header_str + &prices_str;
    }
    prices_str
}

fn format_email_output(sales: Vec<SaleInfo>, store_type: GameStore, use_html: bool) -> String {
    if !sales.is_empty() {
        if use_html {
            email::create_store_cards(store_type, sales)
        } else {
            get_simple_prices_str(store_type, sales)
        }
    } else {
        String::new()
    }
}

fn parse_idx(input: String, quit_char: &str, list_size: usize) -> Result<usize, GenericError> {
    if input.trim() == quit_char {
        return Err(GenericError::Message("Request terminated.".into()));
    }

    match input.trim().parse::<usize>() {
        Ok(idx) if idx < list_size => Ok(idx),
        Ok(idx) => Err(GenericError::Message(format!(
            "Integer \"{}\" is invalid. Request terminated.",
            idx
        ))),
        Err(e) => Err(GenericError::Message(format!(
            "Invalid input: {}\nError: {}",
            input, e
        ))),
    }
}

pub async fn check_prices(
    use_html: bool,
    provider: &Arc<SearchProvider>,
) -> Result<String, GenericError> {
    let thresholds = thresholds::load_thresholds()?;

    let mut tasks: Vec<(GameStore, JoinHandle<StorePriceResult>)> = Vec::new();

    let mut steam_app_ids: Vec<u32> = Vec::new();
    let mut desired_prices: HashMap<String, f64> = HashMap::new();
    let mut steam_iter = thresholds.iter().peekable();

    while let Some(elem) = steam_iter.next() {
        if elem.steam_id != 0 {
            steam_app_ids.push(elem.steam_id);
            desired_prices
                .entry(elem.steam_id.to_string())
                .or_insert(elem.desired_price);
        }
        if steam_app_ids.len() >= BULK_SEARCH_LIMIT || steam_iter.peek().is_none() {
            let ids = steam_app_ids.clone();
            let prices = desired_prices.clone();
            let steam_provider = Arc::clone(provider);

            let task = tokio::spawn(async move {
                let result = steam_provider
                    .result_search(|| async {
                        steam::get_bulk_filtered_price_details(
                            &ids,
                            &prices,
                            &steam_provider.client,
                        )
                        .await
                    })
                    .await;
                match result {
                    Ok(bulk_results) => {
                        if bulk_results.errors.is_empty() {
                            StorePriceResult::Success(bulk_results.sales_info)
                        } else {
                            StorePriceResult::Partial(bulk_results.sales_info, bulk_results.errors)
                        }
                    }
                    Err(e) => StorePriceResult::Error(e.to_string()),
                }
            });
            tasks.push((GameStore::STEAM, task));

            steam_app_ids.clear();
            desired_prices.clear();
        }
    }

    for elem in thresholds.iter() {
        if elem.gog_id != 0 && GOG_VERSION == 2 {
            let title = elem.title.clone();
            let desired_price = elem.desired_price;
            let gog_provider = Arc::clone(provider);

            let task = tokio::spawn(async move {
                let result = gog_provider
                    .result_search(|| async {
                        gog::get_price_details_v2(&title, &gog_provider.client).await
                    })
                    .await;

                match result {
                    Ok(info) if desired_price >= info.current_price => {
                        StorePriceResult::Success(vec![info])
                    }
                    Err(e) => StorePriceResult::Error(e.to_string()),
                    _ => StorePriceResult::Success(vec![]),
                }
            });
            tasks.push((GameStore::GOOD_OLD_GAMES, task));
        }

        if !elem.microsoft_store_id.is_empty() {
            let store_id = elem.microsoft_store_id.clone();
            let desired_price = elem.desired_price;
            let ms_provider = Arc::clone(provider);

            let task = tokio::spawn(async move {
                let result = ms_provider
                    .result_search(|| async {
                        microsoft_store::get_price_details(&store_id, &ms_provider.client).await
                    })
                    .await;

                match result {
                    Ok(info) if desired_price >= info.current_price => {
                        StorePriceResult::Success(vec![info])
                    }
                    Err(e) => StorePriceResult::Error(e.to_string()),
                    _ => StorePriceResult::Success(vec![]),
                }
            });
            tasks.push((GameStore::MICROSOFT_STORE_PC, task));
        }
    }

    let mut steam_sales: Vec<SaleInfo> = Vec::new();
    let mut gog_sales: Vec<SaleInfo> = Vec::new();
    let mut microsoft_store_sales: Vec<SaleInfo> = Vec::new();

    let results = futures::future::join_all(
        tasks
            .into_iter()
            .map(|(store, task)| async move { (store, task.await) }),
    )
    .await;
    let mut store_errs: Vec<String> = Vec::new();
    let mut join_errs: Vec<String> = Vec::new();
    for (game_store, price_result) in results.into_iter() {
        match price_result {
            Ok(StorePriceResult::Success(mut sales)) => match game_store {
                GameStore::STEAM => steam_sales.append(&mut sales),
                GameStore::GOOD_OLD_GAMES => gog_sales.append(&mut sales),
                GameStore::MICROSOFT_STORE_PC => microsoft_store_sales.append(&mut sales),
            },
            Ok(StorePriceResult::Partial(mut sales, errors)) => {
                match game_store {
                    GameStore::STEAM => steam_sales.append(&mut sales),
                    GameStore::GOOD_OLD_GAMES => gog_sales.append(&mut sales),
                    GameStore::MICROSOFT_STORE_PC => microsoft_store_sales.append(&mut sales),
                }
                errors.into_iter().for_each(|err_msg| {
                    store_errs.push(format!(
                        "{} game search failed: {}",
                        game_store.get_name(),
                        err_msg
                    ))
                });
            }
            Ok(StorePriceResult::Error(e)) => {
                store_errs.push(format!(
                    "{} game search failed: {}",
                    game_store.get_name(),
                    e
                ));
            }
            Err(e) => join_errs.push(format!(
                "{} had an issue with a task: {}",
                game_store.get_name(),
                e
            )),
        }
    }

    // Format output
    let mut output = String::new();
    output.push_str(&format_email_output(
        steam_sales,
        GameStore::STEAM,
        use_html,
    ));
    output.push_str(&format_email_output(
        gog_sales,
        GameStore::GOOD_OLD_GAMES,
        use_html,
    ));
    output.push_str(&format_email_output(
        microsoft_store_sales,
        GameStore::MICROSOFT_STORE_PC,
        use_html,
    ));

    let mut failure_summary = String::new();
    if !store_errs.is_empty() {
        let err_str = store_errs.into_iter().collect::<Vec<String>>().join("\n");
        failure_summary.push_str("\nThese game searches failed due to:\n");
        failure_summary.push_str(&err_str);
    }
    if !join_errs.is_empty() {
        let err_str = join_errs.into_iter().collect::<Vec<String>>().join("\n");
        failure_summary.push_str("\nThese tasks failed due to:\n");
        failure_summary.push_str(&err_str);
    }

    // Print Errors
    if !failure_summary.is_empty() {
        if output.is_empty() {
            return Err(GenericError::Message(format!(
                "No sales could be returned;  lookup failures occurred, so results may be incomplete\n{}",
                failure_summary
            )));
        }
        eprintln!(
            "Some lookup failures occurred; displayed sales may be incomplete:\n{}",
            failure_summary
        );
    }

    Ok(output)
}

// Insert Sequences

pub fn get_steam_search_type() -> SteamSearchType {
    match settings::is_steam_search_cacheless() {
        Ok(is_enabled) => {
            if is_enabled {
                SteamSearchType::CACHELESS
            } else {
                SteamSearchType::CACHED
            }
        }
        Err(e) => {
            eprintln!("{}\nDefaulting to a cached-based search.", e);
            SteamSearchType::CACHED
        }
    }
}

fn get_steam_input(search_list: &[App]) -> Result<usize, GenericError> {
    println!("Steam search results:");
    for (idx, game) in search_list.iter().enumerate() {
        println!("  [{}] {}", idx, game.name);
    }
    println!("  [q] SKIP");
    let input = inputs::get_string_input(
        "Type integer corresponding to game title or type \'q\' to skip:",
    )?;

    parse_idx(input, "q", search_list.len())
}

pub async fn steam_insert_sequence(
    alias: &str,
    title: &str,
    price: f64,
    provider: &SearchProvider,
) -> Result<String, GenericError> {
    if title.trim().is_empty() {
        return Err(GenericError::Message(
            "The provided title was empty.".into(),
        ));
    }

    let search_type = get_steam_search_type();
    let steam_app = match search_type {
        SteamSearchType::CACHED => match steam::check_game(title, &provider.client).await {
            Ok(app) => app,
            Err(_) => {
                let search_list = steam::search_by_keyphrase(title, &provider.client).await?;
                if search_list.is_empty() {
                    return Err(GenericError::Message(format!(
                        "Could not find a game title matching \"{}\" on Steam.",
                        title
                    )));
                }
                let idx = get_steam_input(&search_list)?;
                let selected_app = search_list[idx].clone();
                if !steam::is_game_in_store(&selected_app, search_type, &provider.client).await? {
                    return Err(GenericError::Message(format!(
                        "{} could not be found in the cache.",
                        selected_app.name
                    )));
                }
                selected_app
            }
        },
        SteamSearchType::CACHELESS => {
            let search_list = steam::search_by_keyphrase_cacheless(title, &provider.client).await?;
            if search_list.is_empty() {
                return Err(GenericError::Message(format!(
                    "Could not find a game title matching \"{}\" on Steam.",
                    title
                )));
            }

            let idx = get_steam_input(&search_list)?;
            let selected_app = search_list[idx].clone();
            if !steam::is_game_in_store(&selected_app, search_type, &provider.client).await? {
                return Err(GenericError::Message(format!(
                    "{} does not have pricing info at this time.",
                    selected_app.name
                )));
            }
            selected_app
        }
    };
    thresholds::add_steam_game(alias.into(), steam_app, price, &provider.client).await
}

pub async fn gog_insert_sequence(
    alias: &str,
    title: &str,
    price: f64,
    provider: &SearchProvider,
) -> Result<String, GenericError> {
    let search_list: Vec<GOGGameInfo> =
        gog::search_game_by_title_v2(title, &provider.client).await?;
    if !search_list.is_empty() {
        println!("GOG search results:");
        for (i, game) in search_list.iter().enumerate() {
            let price = match &game.price {
                Some(po) => po.base_money.amount.clone(),
                None => String::from("0"),
            };
            println!("  [{}] {} - ${}", i, game.title, price);
        }
        println!("  [q] SKIP");
        let input = inputs::get_string_input(
            "Type integer corresponding to game title or type \'q\' to skip",
        )?;
        if input.trim() == "q" {
            Err(GenericError::Message("Request terminated.".into()))
        } else {
            match input.trim().parse::<usize>() {
                Ok(idx) => {
                    if idx < search_list.len() {
                        //title = &search_list[idx].title;
                        let game = &search_list[idx];
                        Ok(thresholds::add_gog_game(alias.to_string(), game, price)?)
                    } else {
                        Err(GenericError::Message(format!(
                            "Integer \"{}\" is invalid. Request terminated.",
                            idx
                        )))
                    }
                }
                Err(e) => Err(GenericError::Message(format!(
                    "Invalid input: {}\nError: {}",
                    input, e
                ))),
            }
        }
    } else {
        Err(GenericError::Message(format!(
            "Could not find a game title matching \"{}\" on GOG.",
            title
        )))
    }
}

pub async fn microsoft_store_insert_sequence(
    alias: &str,
    title: &str,
    price: f64,
    provider: &SearchProvider,
) -> Result<String, GenericError> {
    let search_list: Vec<ProductInfo> =
        microsoft_store::search_game_by_title(title, &provider.client).await?;
    if !search_list.is_empty() {
        println!("Microsoft Store search results:");
        for (i, game) in search_list.iter().enumerate() {
            println!(
                "  [{}] {} - ${}",
                i,
                game.title,
                game.price_info.msrp.unwrap_or_default()
            );
        }
        println!("  [q] SKIP");
        let input = inputs::get_string_input(
            "Type integer corresponding to game title or type \'q\' to skip:",
        )?;
        if input.trim() == "q" {
            Err(GenericError::Message("Request terminated.".into()))
        } else {
            match input.trim().parse::<usize>() {
                Ok(idx) => {
                    if idx < search_list.len() {
                        let game = &search_list[idx];
                        Ok(thresholds::add_microsoft_store_game(
                            alias.to_string(),
                            game,
                            price,
                        )?)
                    } else {
                        Err(GenericError::Message(format!(
                            "Integer \"{}\" is invalid. Request terminated.",
                            idx
                        )))
                    }
                }
                Err(e) => Err(GenericError::Message(format!(
                    "Invalid input: {}\nError: {}",
                    input, e
                ))),
            }
        }
    } else {
        Err(GenericError::Message(format!(
            "Could not find a game title matching \"{}\" on the Microsoft Store.",
            title
        )))
    }
}

// Fuzzy functions

fn get_fuzzy_input(input_text: &str, fuzzy_list: &[String]) -> Result<usize, GenericError> {
    println!("Did you mean one of the following?");
    for (idx, game_title) in fuzzy_list.iter().enumerate() {
        println!("  [{}] {}", idx, game_title);
    }
    println!("  [c] Cancel");
    let input = inputs::get_string_input(input_text)?;

    parse_idx(input, "c", fuzzy_list.len())
}

pub fn update_threshold_alias_fuzzy(
    game_title: String,
    new_alias: &str,
) -> Result<(), GenericError> {
    // Try to run normal update alias first
    let alias_updated = thresholds::update_threshold_alias(game_title.clone(), new_alias)?;

    let mut fuzzy_thresholds: Vec<String> = Vec::new();
    if !alias_updated {
        // Find other potential game thresholds
        let thresholds = thresholds::load_thresholds()?;
        for thresh in thresholds {
            let mut dist = fuzzy::levenshtein_distance(&game_title, thresh.title.as_str());
            if 1.0 - (dist / thresh.title.len() as f32) >= LEVENSTEIN_DIST_PERCENTAGE {
                fuzzy_thresholds.push(thresh.title);
            } else if !thresh.alias.is_empty() {
                dist = fuzzy::levenshtein_distance(&game_title, thresh.alias.as_str());
                if 1.0 - (dist / thresh.alias.len() as f32) >= LEVENSTEIN_DIST_PERCENTAGE {
                    fuzzy_thresholds.push(thresh.title);
                }
            }
        }

        if fuzzy_thresholds.is_empty() {
            return Err(GenericError::Message(
                "Could not find any thresholds with the provided title".into(),
            ));
        }

        let idx = get_fuzzy_input(
            "Update alias by index or type \'c\' to cancel:",
            &fuzzy_thresholds,
        )?;
        let fuzzy_title = fuzzy_thresholds[idx].clone();
        thresholds::update_threshold_alias(fuzzy_title, new_alias)?;
    }
    Err(GenericError::Message(format!(
        "Could not update the alias for {}",
        game_title
    )))
}

pub fn update_price_fuzzy(title: &str, price: f64) -> Result<(), GenericError> {
    //Try to run the normal update price first
    let price_updated = thresholds::update_price(title, price)?;

    if !price_updated {
        // Find other potential game thresholds
        let thresholds = thresholds::load_thresholds()?;
        let mut fuzzy_thresholds: Vec<String> = Vec::new();
        let mut fuzzy_alias: Vec<String> = Vec::new();
        for thresh in thresholds {
            let mut dist = fuzzy::levenshtein_distance(title, thresh.title.as_str());
            if 1.0 - (dist / thresh.title.len() as f32) >= LEVENSTEIN_DIST_PERCENTAGE {
                fuzzy_thresholds.push(thresh.title);
                fuzzy_alias.push(thresh.alias);
            } else if !thresh.alias.is_empty() {
                dist = fuzzy::levenshtein_distance(title, thresh.alias.as_str());
                if 1.0 - (dist / thresh.alias.len() as f32) >= LEVENSTEIN_DIST_PERCENTAGE {
                    fuzzy_thresholds.push(thresh.title);
                    fuzzy_alias.push(thresh.alias);
                }
            }
        }

        if fuzzy_thresholds.is_empty() {
            return Err(GenericError::Message(
                "Could not find any thresholds with the provided title".into(),
            ));
        }

        let idx = get_fuzzy_input(
            "Update price by index or type \'c\' to cancel:",
            &fuzzy_thresholds,
        )?;
        let alias = fuzzy_alias[idx].as_str();
        if !alias.is_empty() {
            return match thresholds::update_price(alias, price) {
                Ok(_) => Ok(()),
                Err(e) => Err(e.into()),
            };
        } else {
            return match thresholds::update_price(&fuzzy_thresholds[idx], price) {
                Ok(_) => Ok(()),
                Err(e) => Err(e.into()),
            };
        }
    }
    Err(GenericError::Message(format!(
        "Could not update the price for {}",
        title
    )))
}

pub fn remove_fuzzy(title: &str) -> Result<(), GenericError> {
    //Try to run the normal remove first
    let is_removed = thresholds::remove(title)?;

    if !is_removed {
        // Find other potential game thresholds
        let thresholds = thresholds::load_thresholds()?;
        let mut fuzzy_thresholds: Vec<String> = Vec::new();
        for thresh in thresholds {
            let mut dist = fuzzy::levenshtein_distance(title, thresh.title.as_str());
            if 1.0 - (dist / thresh.title.len() as f32) >= LEVENSTEIN_DIST_PERCENTAGE {
                fuzzy_thresholds.push(thresh.title);
            } else if !thresh.alias.is_empty() {
                dist = fuzzy::levenshtein_distance(title, thresh.alias.as_str());
                if 1.0 - (dist / thresh.alias.len() as f32) >= LEVENSTEIN_DIST_PERCENTAGE {
                    fuzzy_thresholds.push(thresh.title);
                }
            }
        }

        if fuzzy_thresholds.is_empty() {
            return Err(GenericError::Message(
                "Could not find any games that match the provided title".into(),
            ));
        }

        let idx = get_fuzzy_input(
            "Remove game title by index or type \'c\' to cancel:",
            &fuzzy_thresholds,
        )?;
        return match thresholds::remove(&fuzzy_thresholds[idx]) {
            Ok(_) => Ok(()),
            Err(e) => Err(e.into()),
        };
    }
    Err(GenericError::Message(format!(
        "Could not remove game given title/alias {}",
        title
    )))
}
