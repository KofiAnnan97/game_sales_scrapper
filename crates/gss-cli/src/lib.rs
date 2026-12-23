use std::collections::HashMap;
use std::sync::Arc;

use constants::stores::gog::VERSION as GOG_VERSION;
use errors::GenericError;
use notifications::email;
use operations::{inputs, settings, thresholds};
use stores::pc::steam::SteamSearchType;
use stores::pc::{gog, microsoft_store, steam};
use stores::search::provider::SearchProvider;
use tokio::task::JoinHandle;
use types::internal::{
    data::SaleInfo,
    store::{BULK_SEARCH_LIMIT, GameStore, StorePriceResult},
};
use types::response::gog::GameInfo as GOGGameInfo;
use types::response::microsoft_store::ProductInfo;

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

pub async fn steam_insert_sequence(
    alias: &str,
    title: &str,
    price: f64,
    provider: &SearchProvider,
    search_type: SteamSearchType,
) -> Result<String, GenericError> {
    if title.trim().is_empty() {
        return Err(GenericError::Message(
            "The provided title was empty.".into(),
        ));
    }

    match search_type {
        SteamSearchType::CACHED => {
            steam_insert_sequence_cached(alias, title, price, provider).await
        }
        SteamSearchType::CACHELESS => {
            steam_insert_sequence_cacheless(alias, title, price, provider).await
        }
    }
}

pub async fn steam_insert_sequence_cached(
    alias: &str,
    title: &str,
    price: f64,
    provider: &SearchProvider,
) -> Result<String, GenericError> {
    match steam::check_game(title, &provider.client).await {
        Ok(data) => {
            Ok(
                thresholds::add_steam_game(alias.to_string(), data, price, &provider.client)
                    .await?,
            )
        }
        Err(_) => match steam::search_game(title, &provider.client).await {
            Ok(t) => match steam::check_game(&t, &provider.client).await {
                Ok(data) => Ok(thresholds::add_steam_game(
                    alias.to_string(),
                    data,
                    price,
                    &provider.client,
                )
                .await?),
                Err(e) => Err(e.into()),
            },
            Err(e) => Err(e.into()),
        },
    }
}

pub async fn steam_insert_sequence_cacheless(
    alias: &str,
    title: &str,
    price: f64,
    provider: &SearchProvider,
) -> Result<String, GenericError> {
    let search_list = steam::search_by_keyphrase_cacheless(title, &provider.client).await?;
    if !search_list.is_empty() {
        println!("Steam search results:");
        for (idx, game) in search_list.iter().enumerate() {
            println!("  [{}] {}", idx, game.name);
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
                        let selected_app = search_list[idx].clone();
                        if steam::check_game_cacheless(&selected_app, &provider.client).await? {
                            Ok(thresholds::add_steam_game(
                                alias.into(),
                                selected_app,
                                price,
                                &provider.client,
                            )
                            .await?)
                        } else {
                            Err(GenericError::Message(format!(
                                "{} does not have pricing info at this time.",
                                selected_app.name
                            )))
                        }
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
            "Could not find a game title matching \"{}\" on Steam.",
            title
        )))
    }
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
