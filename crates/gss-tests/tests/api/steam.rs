use std::path::{Path, PathBuf};

use constants::operations::properties::DATA_DIR;
use constants::stores::steam::CACHE_FILENAME;
use gss_tests::utils::{file_operations, tmp_setup};
use stores::pc::steam;

// Constants
static GAME_TITLE: &str = "Half-Life 2";
static GAME_ID: u32 = 220;
static TMP_DIR_TITLE: &str = "steam_api";

#[tokio::test]
async fn search_game() {
    let mut cache_filepath: PathBuf = [
        &properties::get_test_path().expect("Could not get test path for cache"),
        DATA_DIR,
        CACHE_FILENAME,
    ]
    .iter()
    .collect();
    let cache_is_valid = |path: &Path| {
        std::fs::read_to_string(path)
            .ok()
            .is_some_and(|data| serde_json::from_str::<serde_json::Value>(&data).is_ok())
    };
    if !cache_is_valid(&cache_filepath) {
        cache_filepath = [
            &properties::get_project_path().expect("Could not get project path for cache "),
            DATA_DIR,
            CACHE_FILENAME,
        ]
        .iter()
        .collect();
    }

    let steam_cache = if cache_is_valid(&cache_filepath) {
        file_operations::load_steam_cache(&cache_filepath)
    } else {
        eprintln!("Could not load any steam games. Cache set to 0.");
        Vec::new()
    };
    let _test_env = tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, steam_cache, Vec::new());
    let _ = properties::load_properties();
    match properties::set_test_mode(true) {
        Ok(_) => (),
        Err(_) => eprintln!("Setting test mode true for Steam search failed"),
    };

    let client = reqwest::Client::new();
    let search_list = steam::search_by_keyphrase(GAME_TITLE, &client)
        .await
        .unwrap_or_else(|_| Vec::new());
    let mut is_game_present = false;
    for title in search_list {
        if title == GAME_TITLE {
            is_game_present = true;
            break;
        }
    }
    assert!(is_game_present, "Could not find game: {}", GAME_TITLE);

    _test_env.tear_down();
}

#[tokio::test]
async fn get_price_info() {
    let client = reqwest::Client::new();
    match steam::get_price_details(GAME_ID, &client).await {
        Ok(info) => {
            assert_eq!(info.title, GAME_TITLE, "{} != {}", info.title, GAME_TITLE);
            assert_ne!(
                f64::MAX,
                info.original_price,
                "Original price field is empty"
            );
            assert_ne!(f64::MAX, info.current_price, "Current price field is empty");
            assert_ne!("", info.discount_percentage, "Discount % field is empty");
            assert_ne!("", info.icon_link, "Icon link field is empty");
            //assert_ne!("", info.store_page_link, "Store page link field is empty");
        }
        Err(e) => unreachable!("Game with id {} does not exist\nError: {}", GAME_ID, e),
    }
}
