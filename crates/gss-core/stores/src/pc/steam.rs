use regex::Regex;
use serde_json::{self, Value};
use std::collections::{HashMap, HashSet};
use std::fs::read_to_string;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;
// use mockall::automock;
use async_trait::async_trait;
use tokio::sync::Semaphore;
use tokio::time::Duration;

use crate::search::fuzzy;
use constants::operations::properties::PROP_STEAM_API_KEY;
use constants::operations::thresholds::{
    LEVENSTEIN_DIST_PERCENTAGE, SMITH_WATERMAN_DIST_PERCENTAGE,
};
use constants::stores::steam::*;
use errors::api::ApiError;
use errors::input::FileOperationError;
use files::general;
use properties;
use types::internal::data::SaleInfo;
use types::internal::store::{DEFAULT_CONCURRENCY_LIMIT, GameStore};
use types::response::steam::{App, AppDetails, AppPrices, PriceOverview, ResponseData};

#[allow(dead_code)]
#[derive(Copy, Clone, PartialEq, Debug)]
enum SearchPattern {
    Exact,
    FuzzyLevenshtein,
    FuzzySmithWatrerman,
}

#[derive(Debug, Default)]
pub struct BulkSearchResult {
    pub sales_info: Vec<SaleInfo>,
    pub errors: Vec<String>,
}

pub enum SteamSearchType {
    CACHED,
    CACHELESS,
}

// #[automock]
#[async_trait]
pub trait SteamApi {
    async fn search_game(&self, keyphrase: &str) -> Result<String, ApiError>;
    async fn search_by_keyphrase(&self, keyphrase: &str) -> Result<Vec<String>, ApiError>;
    async fn search_by_keyphrase_cacheless(&self, keyphrase: &str) -> Result<Vec<App>, ApiError>;
    async fn check_game(&self, name: &str) -> Result<App, ApiError>;
    async fn check_game_cacheless(&self, app: &App) -> Result<bool, ApiError>;
    async fn get_price(&self, app_id: u32) -> Result<PriceOverview, ApiError>;
    async fn get_price_details(&self, app_id: u32) -> Result<SaleInfo, ApiError>;
    async fn get_bulk_filtered_price_details(
        &self,
        app_ids: &[u32],
        desired_prices: &HashMap<String, f64>,
    ) -> Result<BulkSearchResult, ApiError>;
}

pub struct SteamClient<'a> {
    http_client: &'a reqwest::Client,
}

impl<'a> SteamClient<'a> {
    pub fn new(http_client: &'a reqwest::Client) -> Self {
        Self { http_client }
    }
}

#[async_trait]
impl<'a> SteamApi for SteamClient<'a> {
    async fn search_game(&self, keyphrase: &str) -> Result<String, ApiError> {
        match self.search_by_keyphrase(keyphrase).await {
            Ok(search_list) => {
                if !search_list.is_empty() {
                    println!("Steam search results:");
                    for (idx, game_title) in search_list.iter().enumerate() {
                        println!("  [{}] {}", idx, game_title);
                    }
                    println!("  [q] SKIP");
                    let mut input = String::new();
                    print!("Type integer corresponding to game title or type \'q\' to skip: ");
                    let _ = io::stdout().flush();
                    io::stdin()
                        .read_line(&mut input)
                        .map_err(|e| ApiError::Message(e.to_string()))?;
                    if input.trim() == "q" {
                        return Err(ApiError::Message("Request terminated.".into()));
                    } else {
                        match input.trim().parse::<usize>() {
                            Ok(idx) => {
                                if idx < search_list.len() {
                                    let title = search_list[idx].clone();
                                    return Ok(title);
                                } else if idx >= search_list.len() {
                                    return Err(ApiError::Message(format!(
                                        "Integer \"{}\" is invalid. Request terminated.",
                                        idx
                                    )));
                                }
                            }
                            Err(e) => {
                                return Err(ApiError::Message(format!(
                                    "Invalid input: {}\nError: {}",
                                    input, e
                                )));
                            }
                        }
                    }
                } else {
                    return Err(ApiError::Message(format!(
                        "Could not find a game title matching \"{}\" on Steam.",
                        keyphrase
                    )));
                }
            }
            Err(e) => return Err(ApiError::Message(format!("Error: {}", e))),
        }
        Err(ApiError::Message("Failed to search Steam game".into()))
    }

    async fn search_by_keyphrase(&self, keyphrase: &str) -> Result<Vec<String>, ApiError> {
        let mut games_list: Vec<App> = load_cached_games()?;
        if games_list.is_empty() {
            update_cached_games(self.http_client).await?;
            games_list = load_cached_games()?;
        }
        let mut search_list: Vec<String> = Vec::new();
        let search_pattern = SearchPattern::FuzzySmithWatrerman;

        let semaphore = Arc::new(Semaphore::new(DEFAULT_CONCURRENCY_LIMIT));
        let cache_length = &games_list.len();
        let cache_chunk = cache_length / DEFAULT_CONCURRENCY_LIMIT;
        if cache_chunk > 0 {
            let game_chunks = games_list.chunks(cache_chunk);
            match search_pattern {
                SearchPattern::Exact => {
                    let mut tasks: Vec<tokio::task::JoinHandle<Vec<String>>> = Vec::new();
                    for chunk in game_chunks {
                        let sem = Arc::clone(&semaphore);
                        let chunk = chunk.to_vec();
                        let keyphrase_owned = keyphrase.to_string();
                        let keyphrase_ignore_case = format!("(?i){}", keyphrase_owned);
                        let re = Regex::new(&keyphrase_ignore_case).map_err(|e| {
                            ApiError::Message(format!("Failed to search game: {}", e))
                        })?;
                        let task = tokio::spawn(async move {
                            let _permit = sem.acquire().await.ok();
                            let mut temp_list: Vec<String> = Vec::new();
                            for game in chunk.iter() {
                                let caps = re.captures(&game.name);
                                if !caps.is_none() {
                                    temp_list.push(game.name.clone());
                                }
                            }
                            temp_list
                        });
                        tasks.push(task);
                    }
                    let results = futures::future::join_all(tasks).await;
                    for result in results.into_iter().take(SEARCH_SIZE_LIMIT) {
                        let game_names = result.map_err(|e| {
                            ApiError::Message(format!("Steam search task failed: {}", e))
                        })?;
                        search_list.extend(game_names);
                    }
                }
                SearchPattern::FuzzyLevenshtein | SearchPattern::FuzzySmithWatrerman => {
                    let mut tasks: Vec<tokio::task::JoinHandle<HashMap<String, f32>>> = Vec::new();
                    for chunk in game_chunks {
                        let sem = Arc::clone(&semaphore);
                        let chunk = chunk.to_vec();
                        let keyphrase_owned = keyphrase.to_string();
                        let task = tokio::spawn(async move {
                            let _permit = sem.acquire().await.ok();
                            let mut fuzzy_thresholds: HashMap<String, f32> = HashMap::new();
                            let keyphrase_len = keyphrase_owned.chars().count();
                            for app in chunk {
                                if search_pattern == SearchPattern::FuzzyLevenshtein {
                                    let dist =
                                        fuzzy::levenshtein_distance(&keyphrase_owned, &app.name);
                                    if 1.0 - (dist / keyphrase_len as f32)
                                        >= LEVENSTEIN_DIST_PERCENTAGE
                                    {
                                        if fuzzy_thresholds.len() > SEARCH_SIZE_LIMIT / 2 {
                                            break;
                                        }
                                        fuzzy_thresholds.insert(app.name.clone(), dist);
                                    }
                                } else if search_pattern == SearchPattern::FuzzySmithWatrerman {
                                    let score = fuzzy::smith_waterman(&keyphrase_owned, &app.name);
                                    let percentage = score / (2 * keyphrase_len) as f32;
                                    if percentage > SMITH_WATERMAN_DIST_PERCENTAGE {
                                        if fuzzy_thresholds.len() > SEARCH_SIZE_LIMIT / 2 {
                                            break;
                                        }
                                        fuzzy_thresholds.insert(app.name.clone(), percentage);
                                    }
                                }
                            }
                            fuzzy_thresholds
                        });
                        tasks.push(task);
                    }
                    let mut combined_fuzzy_scores: HashMap<String, f32> = HashMap::new();
                    let results = futures::future::join_all(tasks).await;
                    for result in results.into_iter() {
                        let fuzzy_scores = result.map_err(|e| {
                            ApiError::Message(format!("Steam search task failed: {}", e))
                        })?;
                        combined_fuzzy_scores.extend(fuzzy_scores);
                    }
                    search_list = combined_fuzzy_scores.keys().cloned().collect();
                    search_list.sort_by(|a, b| {
                        let score_order =
                            combined_fuzzy_scores[a].total_cmp(&combined_fuzzy_scores[b]);
                        if search_pattern == SearchPattern::FuzzySmithWatrerman {
                            score_order.reverse()
                        } else {
                            score_order
                        }
                    });
                    combined_fuzzy_scores.clear();

                    if !keyphrase.is_empty() && !search_list.is_empty() {
                        prioritize_fuzzy_results(&mut search_list, keyphrase);
                    }
                }
            };
        }
        Ok(search_list)
    }

    async fn search_by_keyphrase_cacheless(&self, keyphrase: &str) -> Result<Vec<App>, ApiError> {
        let max_results = 50000;
        let mut last_appid = 0;
        let mut has_more_results = true;
        let search_pattern = SearchPattern::FuzzySmithWatrerman;

        let semaphore = Arc::new(Semaphore::new(DEFAULT_CONCURRENCY_LIMIT));

        let mut search_list: Vec<App> = Vec::new();
        match search_pattern {
            SearchPattern::Exact => {
                let mut tasks: Vec<tokio::task::JoinHandle<Vec<App>>> = Vec::new();
                while has_more_results {
                    let game_list = get_games(self.http_client, max_results, last_appid).await?;
                    has_more_results = !game_list.is_empty();

                    match game_list.last() {
                        Some(last_app) if last_app.app_id > last_appid => {
                            last_appid = last_app.app_id;
                        }
                        _ => has_more_results = false,
                    }

                    let sem = Arc::clone(&semaphore);
                    let keyphrase_owned = keyphrase.to_string();
                    let keyphrase_ignore_case = format!("(?i){}", keyphrase_owned);
                    let re = Regex::new(&keyphrase_ignore_case)
                        .map_err(|e| ApiError::Message(format!("Failed to search game: {}", e)))?;
                    let task = tokio::spawn(async move {
                        let _permit = sem.acquire().await.ok();
                        let mut temp_list: Vec<App> = Vec::new();
                        for game in game_list.iter() {
                            let caps = re.captures(&game.name);
                            if !caps.is_none() {
                                temp_list.push(game.clone());
                            }
                        }
                        temp_list
                    });
                    tasks.push(task);
                }
                let results = futures::future::join_all(tasks).await;
                for result in results.into_iter().take(SEARCH_SIZE_LIMIT) {
                    let game = result.map_err(|e| {
                        ApiError::Message(format!("Steam search task failed: {}", e))
                    })?;
                    search_list.extend(game);
                }
            }
            SearchPattern::FuzzyLevenshtein | SearchPattern::FuzzySmithWatrerman => {
                let mut tasks: Vec<tokio::task::JoinHandle<HashMap<App, f32>>> = Vec::new();
                while has_more_results {
                    let game_list = get_games(self.http_client, max_results, last_appid).await?;
                    has_more_results = !game_list.is_empty();

                    match game_list.last() {
                        Some(last_app) if last_app.app_id > last_appid => {
                            last_appid = last_app.app_id;
                        }
                        _ => has_more_results = false,
                    }

                    let sem = Arc::clone(&semaphore);
                    let keyphrase_owned = keyphrase.to_string();

                    let task = tokio::spawn(async move {
                        let _permit = sem.acquire().await.ok();
                        let mut fuzzy_thresholds: HashMap<App, f32> = HashMap::new();
                        let keyphrase_len = keyphrase_owned.chars().count();
                        for app in game_list.into_iter() {
                            if search_pattern == SearchPattern::FuzzyLevenshtein {
                                let dist = fuzzy::levenshtein_distance(&keyphrase_owned, &app.name);
                                if 1.0 - (dist / keyphrase_len as f32) >= LEVENSTEIN_DIST_PERCENTAGE
                                {
                                    if fuzzy_thresholds.len() > SEARCH_SIZE_LIMIT / 2 {
                                        break;
                                    }
                                    fuzzy_thresholds.insert(app.clone(), dist);
                                }
                            } else if search_pattern == SearchPattern::FuzzySmithWatrerman {
                                let score = fuzzy::smith_waterman(&keyphrase_owned, &app.name);
                                let percentage = score / (2 * keyphrase_len) as f32;
                                if percentage > SMITH_WATERMAN_DIST_PERCENTAGE {
                                    if fuzzy_thresholds.len() > SEARCH_SIZE_LIMIT / 2 {
                                        break;
                                    }
                                    fuzzy_thresholds.insert(app.clone(), percentage);
                                }
                            }
                        }
                        fuzzy_thresholds
                    });
                    tasks.push(task);
                }
                let mut combined_fuzzy_scores: HashMap<App, f32> = HashMap::new();
                let results = futures::future::join_all(tasks).await;
                for result in results.into_iter() {
                    let fuzzy_scores = result.map_err(|e| {
                        ApiError::Message(format!("Steam search task failed: {}", e))
                    })?;
                    combined_fuzzy_scores.extend(fuzzy_scores);
                }
                search_list = combined_fuzzy_scores.keys().cloned().collect();
                search_list.sort_by(|a, b| {
                    let score_order = combined_fuzzy_scores[a].total_cmp(&combined_fuzzy_scores[b]);
                    if search_pattern == SearchPattern::FuzzySmithWatrerman {
                        score_order.reverse()
                    } else {
                        score_order
                    }
                });
                combined_fuzzy_scores.clear();

                if !keyphrase.is_empty() && !search_list.is_empty() {
                    prioritize_fuzzy_results_cacheless(&mut search_list, keyphrase);
                }
            }
        }
        Ok(search_list)
    }

    async fn check_game(&self, name: &str) -> Result<App, ApiError> {
        let mut games_list: Vec<App> = load_cached_games()?;
        if games_list.is_empty() {
            update_cached_games(self.http_client).await?;
            games_list = load_cached_games()?;
        }
        for elem in games_list.iter() {
            if name == elem.name {
                return Ok(App {
                    name: name.to_owned(),
                    app_id: elem.app_id,
                    last_modified: elem.last_modified,
                    price_change_number: elem.price_change_number,
                });
            }
        }
        Err(ApiError::Message(format!("Game '{}' not found", name)))
    }

    async fn check_game_cacheless(&self, app: &App) -> Result<bool, ApiError> {
        let game: AppDetails = get_game_data(app.app_id, true, self.http_client).await?;
        if let Some(data) = game.app_data {
            Ok(data.price_overview.is_some())
        } else {
            return Err(ApiError::Message(format!(
                "Could not retrieve game data for {}",
                app.name
            )));
        }
    }

    async fn get_price(&self, app_id: u32) -> Result<PriceOverview, ApiError> {
        match get_game_data(app_id, true, self.http_client).await {
            Ok(app_details) => {
                let success = app_details.success;
                let data = app_details.app_data;
                if success && let Some(game_data) = data {
                    if let Some(price_overview) = game_data.price_overview {
                        Ok(PriceOverview {
                            currency: price_overview.currency,
                            discount_percent: price_overview.discount_percent,
                            initial: price_overview.initial / 100.0,
                            final_price: price_overview.final_price / 100.0,
                        })
                    } else {
                        Err(ApiError::Message(format!(
                            "Could not retrieve pricing information for game with id {}.",
                            app_id
                        )))
                    }
                } else {
                    Err(ApiError::Message(format!(
                        "No data available for game with id {}.",
                        app_id
                    )))
                }
            }
            Err(e) => Err(ApiError::Message(format!(
                "An issue was found for Steam game with id: {}, {}",
                app_id, e
            ))),
        }
    }

    async fn get_price_details(&self, app_id: u32) -> Result<SaleInfo, ApiError> {
        match get_game_data(app_id, true, self.http_client).await {
            Ok(app_details) => {
                let success = app_details.success;
                if success {
                    if let Some(data) = app_details.app_data {
                        let price_overview = data
                            .price_overview
                            .ok_or(ApiError::Message("Price details could not be found".into()))?;
                        Ok(SaleInfo {
                            icon_link: data.header_image,
                            title: data.name,
                            original_price: price_overview.initial / 100.0,
                            current_price: price_overview.final_price / 100.0,
                            discount_percentage: format!("{}", price_overview.discount_percent),
                            store_page_link: format!("{}{}", STORE_PAGE_URL, app_id),
                        })
                    } else {
                        Err(ApiError::Message(format!(
                            "Game with id {} was present but info was not available",
                            app_id
                        )))
                    }
                } else {
                    Err(ApiError::Message(format!(
                        "No data available for game with id {}.",
                        app_id
                    )))
                }
            }
            Err(e) => Err(ApiError::Message(format!(
                "An issue was found for Steam game with id: {}, {}",
                app_id, e
            ))),
        }
    }

    async fn get_bulk_filtered_price_details(
        &self,
        app_ids: &[u32],
        desired_prices: &HashMap<String, f64>,
    ) -> Result<BulkSearchResult, ApiError> {
        let mut bulk_result = BulkSearchResult::default();
        match get_bulk_prices(app_ids, self.http_client).await {
            Ok((app_prices, bulk_errs)) => {
                bulk_result.errors.extend(bulk_errs);
                for (app_id, response) in app_prices.prices {
                    match app_id.parse::<u32>() {
                        Ok(id) => match response.data.price_overview {
                            Some(po) => {
                                if let Some(price) = desired_prices.get(&app_id)
                                    && *price >= po.final_price / 100.0
                                {
                                    if let Ok(app_details) =
                                        get_game_data(id, false, self.http_client).await
                                        && let Some(data) = app_details.app_data
                                    {
                                        bulk_result.sales_info.push(SaleInfo {
                                            icon_link: data.header_image,
                                            title: data.name,
                                            original_price: po.initial / 100.0,
                                            current_price: po.final_price / 100.0,
                                            discount_percentage: format!("{}", po.discount_percent),
                                            store_page_link: format!(
                                                "{}{}",
                                                STORE_PAGE_URL, app_id
                                            ),
                                        });
                                    } else {
                                        bulk_result.errors.push(format!(
                                            "Could not be retrieved info for steam id {}",
                                            app_id
                                        ));
                                    }
                                }
                            }
                            None => bulk_result.errors.push(format!(
                                "Could not find pricing info for {} on {}",
                                app_id,
                                GameStore::STEAM.get_name()
                            )),
                        },
                        Err(e) => bulk_result
                            .errors
                            .push(format!("Steam game id could not be parsed. {}", e)),
                    }
                }
            }
            Err(e) => return Err(e),
        }
        Ok(bulk_result)
    }
}

// Caching Functions
fn get_cache_path() -> Result<String, FileOperationError> {
    let path_buf: PathBuf = [properties::get_data_path()?, CACHE_FILENAME.to_string()]
        .iter()
        .collect();
    let cache_file_path = path_buf.display().to_string();
    general::get_path(&cache_file_path)
}

fn get_valid_apps(raw_app_list: &Value) -> Vec<App> {
    let mut valid_apps: Vec<App> = Vec::new();
    if let Some(games) = raw_app_list.as_array() {
        for game in games.iter() {
            match serde_json::from_value::<App>(game.clone()) {
                Ok(app) => valid_apps.push(app),
                Err(_) => continue,
            }
        }
    }
    valid_apps
}

fn load_cached_games() -> Result<Vec<App>, FileOperationError> {
    match get_cache_path() {
        Ok(filepath) => {
            let data = read_to_string(filepath)?;
            let raw_cached_games: Value = serde_json::from_str(&data)?;
            Ok(get_valid_apps(&raw_cached_games))
        }
        Err(e) => Err(e),
    }
}

fn get_last_appid(cached_games: &[App]) -> u32 {
    if !cached_games.is_empty()
        && let Some(app) = cached_games.last()
    {
        app.app_id
    } else {
        0
    }
}

// Adds/updates entries in cache then empties the list contains potentially new games
fn add_entries_to_cache(new_games: &mut Vec<App>, cached_games: &mut Vec<App>) -> bool {
    let mut changed = false;
    // let mut game_idx = 0;
    for ng in new_games.iter() {
        let mut unique = true;
        for i in 0..cached_games.len() {
            let cached_game = cached_games.get_mut(i).unwrap();
            if ng.app_id == cached_game.app_id {
                if ng.last_modified > cached_game.last_modified {
                    cached_game.name = ng.name.to_string();
                    cached_game.last_modified = ng.last_modified;
                    cached_game.price_change_number = ng.price_change_number;
                    changed = true;
                }
                // game_idx = i;
                unique = false;
                break;
            } else if ng.app_id < cached_game.app_id {
                // game_idx = i;
                break;
            }
        }
        if unique && !ng.name.is_empty() {
            cached_games.push(App {
                name: ng.name.clone(),
                app_id: ng.app_id,
                last_modified: ng.last_modified,
                price_change_number: ng.price_change_number,
            });
            changed = true;
        }
    }
    new_games.clear();
    changed
}

// Updated to return a boolean and propagate error
pub async fn update_cached_games(client: &reqwest::Client) -> Result<String, ApiError> {
    // Keep this set to unwrap_or_default; Otherwise a new file won't be created.
    let mut games_list: Vec<App> = load_cached_games().unwrap_or_default();
    let last_appid = get_last_appid(&games_list);
    let mut temp: Vec<App> = get_games(client, NUM_OF_RESULTS, last_appid).await?;
    let mut cache_changed = add_entries_to_cache(&mut temp, &mut games_list);
    let sliding_last_appid = properties::get_sliding_steam_appid()?;
    if temp.is_empty()
        || (sliding_last_appid < last_appid && games_list.len() > SLIDING_UPDATE_START_SIZE)
    {
        temp = get_games(client, NUM_OF_RESULTS, sliding_last_appid).await?;
        if let Some(last_app) = temp.last() {
            properties::set_sliding_steam_appid(last_app.app_id)?;
        } else {
            properties::set_sliding_steam_appid(0)?;
        }
        cache_changed |= add_entries_to_cache(&mut temp, &mut games_list);
    } else {
        properties::set_sliding_steam_appid(0)?;
    }
    if !cache_changed {
        return Ok("Cache already up to date".into());
    }
    games_list.sort_by_key(|a| a.app_id);
    let data_str = serde_json::to_string_pretty(&games_list)?;
    match get_cache_path() {
        Ok(cache_path) => {
            general::write_to_file(cache_path, data_str)?;
            Ok("Cache update complete".into())
        }
        Err(e) => Err(e.into()),
    }
}

// API Functions
async fn get_games(
    client: &reqwest::Client,
    max_results: u32,
    last_appid: u32,
) -> Result<Vec<App>, ApiError> {
    let steam_api_key = properties::get_steam_api_key(false)?;
    if steam_api_key.is_empty() {
        return Err(ApiError::Message(format!(
            "Missing '{}' property.",
            PROP_STEAM_API_KEY
        )));
    }
    let query_string = [
        ("key", steam_api_key.as_str()),
        ("max_results", &max_results.to_string()),
        ("last_appid", &last_appid.to_string()),
        ("format", "json"),
    ];
    let url = format!("{}{}/", API_BASE_URL, APP_LIST_ENDPOINT);
    let resp = match client
        .get(url)
        .timeout(Duration::from_secs(GAME_LIST_TIMEOUT_IN_SECS))
        .query(&query_string)
        .send()
        .await
    {
        Ok(response) => response.text().await?,
        Err(_) => {
            return Err(ApiError::Message(format!(
                "Request failed - error sending request for url {}{}",
                API_BASE_URL, APP_LIST_ENDPOINT
            )));
        }
    };
    let body: Value = serde_json::from_str(&resp)?;
    let app_list = match body
        .get("response")
        .and_then(|response| response.get("apps"))
    {
        Some(apps) if !apps.is_null() => get_valid_apps(apps),
        _ => Vec::new(),
    };
    Ok(app_list)
}

async fn get_game_data(
    app_id: u32,
    with_price: bool,
    client: &reqwest::Client,
) -> Result<AppDetails, ApiError> {
    let app_id_str = app_id.to_string();
    let mut filters = String::from("basic");
    if with_price {
        filters.push_str(",price_overview");
    }
    let query_string = [
        ("appids", app_id_str.as_str()),
        ("filters", filters.as_str()),
    ];
    let url = format!("{}{}", STORE_BASE_URL, DETAILS_ENDPOINT);
    let resp = client
        .get(url)
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_IN_SECS))
        .query(&query_string)
        .send()
        .await?
        .text()
        .await?;

    let body: Value = serde_json::from_str(&resp)?;

    let response: HashMap<String, AppDetails> = serde_json::from_value(body)?;
    if response.is_empty() {
        return Err(ApiError::Message("The response was empty.".into()));
    }
    if response.len() > 1 {
        return Err(ApiError::Message(
            "More than one game was provided in response.".into(),
        ));
    }
    if let Some((_, details)) = response.into_iter().next()
        && let Some(app_data) = &details.app_data
        && app_data.steam_appid == app_id
    {
        Ok(details)
    } else {
        Err(ApiError::Message(
            "The game data is empty or there was some mismatch/missing data.".into(),
        ))
    }
}

async fn get_bulk_prices(
    app_ids: &[u32],
    client: &reqwest::Client,
) -> Result<(AppPrices, Vec<String>), ApiError> {
    let app_ids_str = app_ids
        .iter()
        .map(|id| id.to_string())
        .collect::<Vec<String>>()
        .join(",");
    let query_string = [
        ("appids", app_ids_str.as_str()),
        ("filters", "price_overview"),
    ];
    let url = format!("{}{}", STORE_BASE_URL, DETAILS_ENDPOINT);
    let resp = client
        .get(url)
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_IN_SECS))
        .query(&query_string)
        .send()
        .await?
        .text()
        .await?;

    let body: Value = serde_json::from_str(&resp)?;
    let prices = body.as_object().ok_or_else(|| {
        ApiError::Message("Steam bulk price response was not a JSON object.".into())
    })?;
    let mut app_prices: AppPrices = AppPrices::default();
    let mut errors: Vec<String> = Vec::new();
    let mut remaining_app_ids: HashSet<String> = app_ids.iter().map(|id| id.to_string()).collect();
    for (app_id, data) in prices {
        remaining_app_ids.remove(app_id);
        match serde_json::from_value::<ResponseData>(data.clone()) {
            Ok(response_data) => {
                app_prices.prices.insert(app_id.clone(), response_data);
            }
            Err(_) => {
                errors.push(format!(
                    "Data could not be parsed for Steam app id {}",
                    app_id
                ));
            }
        };
    }
    if !remaining_app_ids.is_empty() {
        for app_id in remaining_app_ids {
            errors.push(format!(
                "Steam did not return data for the following app id: {}",
                app_id
            ));
        }
    }
    Ok((app_prices, errors))
}

pub async fn get_price(app_id: u32, client: &reqwest::Client) -> Result<PriceOverview, ApiError> {
    SteamClient::new(client).get_price(app_id).await
}

pub async fn get_price_details(
    app_id: u32,
    client: &reqwest::Client,
) -> Result<SaleInfo, ApiError> {
    SteamClient::new(client).get_price_details(app_id).await
}

// Search Functions
pub async fn check_game(name: &str, client: &reqwest::Client) -> Result<App, ApiError> {
    SteamClient::new(client).check_game(name).await
}

pub async fn check_game_cacheless(app: &App, client: &reqwest::Client) -> Result<bool, ApiError> {
    SteamClient::new(client).check_game_cacheless(app).await
}

pub async fn search_by_keyphrase(
    keyphrase: &str,
    client: &reqwest::Client,
) -> Result<Vec<String>, ApiError> {
    SteamClient::new(client)
        .search_by_keyphrase(keyphrase)
        .await
}

pub async fn search_by_keyphrase_cacheless(
    keyphrase: &str,
    client: &reqwest::Client,
) -> Result<Vec<App>, ApiError> {
    SteamClient::new(client)
        .search_by_keyphrase_cacheless(keyphrase)
        .await
}

pub async fn search_game(keyphrase: &str, client: &reqwest::Client) -> Result<String, ApiError> {
    SteamClient::new(client).search_game(keyphrase).await
}

pub async fn get_bulk_filtered_price_details(
    app_ids: &[u32],
    desired_prices: &HashMap<String, f64>,
    client: &reqwest::Client,
) -> Result<BulkSearchResult, ApiError> {
    SteamClient::new(client)
        .get_bulk_filtered_price_details(app_ids, desired_prices)
        .await
}

fn prioritize_fuzzy_results(search_list: &mut Vec<String>, keyphrase: &str) {
    let mut exact_matches: Vec<String> = Vec::new();
    let mut substring_matches: Vec<String> = Vec::new();
    let mut remaining_matches: Vec<String> = Vec::new();

    for title in search_list.drain(..) {
        if title.eq_ignore_ascii_case(keyphrase) {
            exact_matches.push(title);
        } else if title.contains(keyphrase) || keyphrase.contains(&title) {
            substring_matches.push(title);
        } else {
            remaining_matches.push(title);
        }
    }

    search_list.extend(exact_matches);
    search_list.extend(substring_matches);
    search_list.extend(remaining_matches);
}

fn prioritize_fuzzy_results_cacheless(search_list: &mut Vec<App>, keyphrase: &str) {
    let mut exact_matches: Vec<App> = Vec::new();
    let mut substring_matches: Vec<App> = Vec::new();
    let mut remaining_matches: Vec<App> = Vec::new();

    for app in search_list.drain(..) {
        if app.name.eq_ignore_ascii_case(keyphrase) {
            exact_matches.push(app);
        } else if app.name.contains(keyphrase) || keyphrase.contains(&app.name) {
            substring_matches.push(app);
        } else {
            remaining_matches.push(app);
        }
    }

    search_list.extend(exact_matches);
    search_list.extend(substring_matches);
    search_list.extend(remaining_matches);
}
