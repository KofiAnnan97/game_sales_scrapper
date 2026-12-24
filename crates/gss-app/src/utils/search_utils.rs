use futures::StreamExt;
use std::sync::Arc;

use errors::api::ApiError;
use stores::pc::{gog, microsoft_store, steam};
use stores::search::provider::{SearchError, SearchProvider};
use types::internal::store::{DEFAULT_CONCURRENCY_LIMIT, GameStore};

use crate::app::constants::MAX_RESULTS;
use crate::app::types::{StoreFailures, StoreSearchResult};

type FetchError = SearchError<ApiError>;

#[derive(Debug, Clone, Default)]
pub struct SearchFetchResult {
    pub store_searches: Vec<StoreSearchResult>,
    pub failures: StoreFailures,
    pub errors: Vec<String>,
    pub attempted_lookups: usize,
}

pub async fn perform_store_search(
    query: String,
    game_store: GameStore,
    provider: &Arc<SearchProvider>,
) -> Result<Vec<StoreSearchResult>, String> {
    if query.trim().is_empty() {
        return Err(String::from("Please enter a search query."));
    }
    let mut results = Vec::new();

    match game_store {
        GameStore::STEAM => match steam::search_by_keyphrase(&query, &provider.client).await {
            Ok(list) => {
                for app in list.into_iter().take(MAX_RESULTS) {
                    let steam_id = steam::check_game(&app.name, &provider.client)
                        .await
                        .map(|app| app.app_id)
                        .map_err(|e| e.to_string())?;
                    results.push(StoreSearchResult::Steam {
                        title: app.name,
                        steam_id,
                    });
                }
            }
            Err(e) => return Err(format!("Steam search error: {}", e)),
        },
        GameStore::GOOD_OLD_GAMES => {
            match gog::search_game_by_title_v2(&query, &provider.client).await {
                Ok(list) => {
                    for game_info in list.into_iter().take(MAX_RESULTS) {
                        if game_info.price.is_some()
                            && game_info
                                .price
                                .unwrap()
                                .final_money
                                .amount
                                .parse::<f64>()
                                .unwrap_or(0.)
                                > 0.
                        {
                            let gog_id = game_info.id.parse::<u32>().unwrap_or(0);
                            results.push(StoreSearchResult::Gog {
                                title: game_info.title,
                                gog_id,
                            });
                        }
                    }
                }
                Err(e) => return Err(format!("GOG search error: {}", e)),
            }
        }
        GameStore::MICROSOFT_STORE_PC => {
            match microsoft_store::search_game_by_title(&query, &provider.client).await {
                Ok(list) => {
                    for info in list.into_iter().take(MAX_RESULTS) {
                        if info.price_info.price.is_some() && info.price_info.price.unwrap() > 0. {
                            results.push(StoreSearchResult::Microsoft {
                                title: info.title,
                                ms_id: info.product_id.clone(),
                            });
                        }
                    }
                }
                Err(e) => return Err(format!("Microsoft Store search error: {}", e)),
            }
        }
    }

    if results.is_empty() {
        Ok(Vec::new())
    } else {
        Ok(results)
    }
}

pub async fn perform_store_search_v2(
    query: String,
    game_store: GameStore,
    provider: &Arc<SearchProvider>,
) -> Result<SearchFetchResult, String> {
    if query.trim().is_empty() {
        return Err(String::from("Please enter a search query."));
    }

    let mut tasks: Vec<(
        GameStore,
        tokio::task::JoinHandle<Result<SearchFetchResult, FetchError>>,
    )> = Vec::new();

    match game_store {
        GameStore::STEAM => {
            let steam_provider = Arc::clone(provider);
            let query_val = query.clone();
            let task = tokio::spawn(async move {
                let result = steam_provider
                    .result_search(|| async {
                        steam::search_by_keyphrase(&query_val, &steam_provider.client).await
                    })
                    .await;

                let store_list = result?;
                let mut search_results: Vec<StoreSearchResult> = Vec::new();
                let mut fetch_result = SearchFetchResult::default();
                let checks = futures::stream::iter(store_list.into_iter().take(MAX_RESULTS))
                    .map(|app| {
                        let steam_provider = Arc::clone(&steam_provider);
                        async move {
                            let result = steam_provider
                                .result_search(|| async {
                                    steam::check_game(&app.name, &steam_provider.client).await
                                })
                                .await;
                            (app.name, result)
                        }
                    })
                    .buffered(DEFAULT_CONCURRENCY_LIMIT)
                    .collect::<Vec<_>>()
                    .await;
                for (title, check_result) in checks {
                    match check_result {
                        Ok(app) => search_results.push(StoreSearchResult::Steam {
                            title: app.name,
                            steam_id: app.app_id,
                        }),
                        Err(SearchError::SemaphoreError(e)) => {
                            fetch_result.failures.semaphore += 1;
                            fetch_result.errors.push(format!(
                                "{} search capacity failure while checking {}: {}",
                                GameStore::STEAM.get_name(),
                                title,
                                e
                            ));
                        }
                        Err(SearchError::StoreError(e)) => {
                            fetch_result.failures.store_call += 1;
                            fetch_result.errors.push(format!(
                                "Unable to check {} game {}: {}",
                                GameStore::STEAM.get_name(),
                                title,
                                e
                            ));
                        }
                    }
                }
                fetch_result.store_searches = search_results;
                Ok(fetch_result)
            });
            tasks.push((GameStore::STEAM, task));
        }
        GameStore::GOOD_OLD_GAMES => {
            let gog_provider = Arc::clone(provider);
            let query_val = query.clone();
            let task = tokio::spawn(async move {
                let result = gog_provider
                    .result_search(|| async {
                        gog::search_game_by_title_v2(&query_val, &gog_provider.client).await
                    })
                    .await;

                let store_list = result?;
                let mut search_results: Vec<StoreSearchResult> = Vec::new();
                for game_info in store_list.into_iter().take(MAX_RESULTS) {
                    if game_info.price.is_some()
                        && game_info
                            .price
                            .unwrap()
                            .final_money
                            .amount
                            .parse::<f64>()
                            .unwrap_or(0.)
                            > 0.
                    {
                        let gog_id = game_info.id.parse::<u32>().unwrap_or(0);
                        search_results.push(StoreSearchResult::Gog {
                            title: game_info.title,
                            gog_id,
                        });
                    }
                }
                Ok(SearchFetchResult {
                    store_searches: search_results,
                    ..SearchFetchResult::default()
                })
            });
            tasks.push((GameStore::GOOD_OLD_GAMES, task));
        }
        GameStore::MICROSOFT_STORE_PC => {
            let ms_provider = Arc::clone(provider);
            let query_val = query.clone();
            let task = tokio::spawn(async move {
                let result = ms_provider
                    .result_search(|| async {
                        microsoft_store::search_game_by_title(&query_val, &ms_provider.client).await
                    })
                    .await;

                let store_list = result?;
                let mut search_results: Vec<StoreSearchResult> = Vec::new();
                for info in store_list.into_iter().take(MAX_RESULTS) {
                    if info.price_info.price.is_some() && info.price_info.price.unwrap() > 0. {
                        search_results.push(StoreSearchResult::Microsoft {
                            title: info.title,
                            ms_id: info.product_id.clone(),
                        });
                    }
                }
                Ok(SearchFetchResult {
                    store_searches: search_results,
                    ..SearchFetchResult::default()
                })
            });
            tasks.push((GameStore::MICROSOFT_STORE_PC, task));
        }
    }

    let mut fetch_result = SearchFetchResult {
        attempted_lookups: tasks.len(),
        ..SearchFetchResult::default()
    };

    for (store, result) in futures::future::join_all(
        tasks
            .into_iter()
            .map(|(store, task)| async move { (store, task.await) }),
    )
    .await
    {
        match result {
            Ok(Ok(store_result)) => {
                fetch_result
                    .store_searches
                    .extend(store_result.store_searches);
                fetch_result.errors.extend(store_result.errors);
                fetch_result.failures.store_call += store_result.failures.store_call;
                fetch_result.failures.semaphore += store_result.failures.semaphore;
                fetch_result.failures.task += store_result.failures.task;
            }
            Ok(Err(failure)) => match failure {
                SearchError::SemaphoreError(e) => {
                    fetch_result.failures.semaphore += 1;
                    fetch_result.errors.push(format!(
                        "{} search capacity failure: {}",
                        store.get_name(),
                        e
                    ))
                }
                SearchError::StoreError(e) => {
                    fetch_result.failures.store_call += 1;
                    fetch_result.errors.push(format!(
                        "Unable to search games from {}: {}",
                        store.get_name(),
                        e
                    ))
                }
            },
            Err(e) => {
                fetch_result.failures.task += 1;
                fetch_result
                    .errors
                    .push(format!("{} lookup task failed: {}", store.get_name(), e));
            }
        }
    }
    Ok(fetch_result)
}
