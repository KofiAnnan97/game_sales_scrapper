use gss_tests::utils::tmp_setup;
use stores::pc::steam;
use types::response::steam::App;

// Constants
static GAME_TITLE: &str = "Half-Life 2";
static GAME_ID: u32 = 220;
static TMP_DIR_TITLE: &str = "steam_api";

#[tokio::test]
async fn search_game_with_cache() {
    let steam_cache = (0..10)
        .map(|index| App {
            app_id: GAME_ID + index as u32,
            name: if index == 0 {
                GAME_TITLE.to_string()
            } else {
                format!("Test Game {index}")
            },
            last_modified: 0,
            price_change_number: 0,
        })
        .collect();

    let tmp_env = tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, steam_cache, Vec::new());
    let _ = properties::load_properties();
    match properties::set_test_mode(true) {
        Ok(_) => (),
        Err(_) => eprintln!("Setting test mode true for Steam search failed"),
    };

    let client = reqwest::Client::new();
    let search_list = steam::search_by_keyphrase(GAME_TITLE, &client)
        .await
        .unwrap_or(Vec::new());
    let is_game_present = if search_list.is_empty() {
        false
    } else {
        search_list.iter().any(|app| app.name == GAME_TITLE)
    };
    assert!(
        is_game_present,
        "Could not find game: '{}' via cached solution",
        GAME_TITLE
    );

    tmp_env.tear_down();
}

#[tokio::test]
async fn search_game_cacheless() {
    let steam_api_key = {
        let _guard = tmp_setup::test_lock()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        properties::get_steam_api_key(false)
            .expect("Could not retrieve Steam API key for cacheless search")
    };
    if steam_api_key.is_empty() {
        eprintln!("Skipping cacheless Steam search: no Steam API key is configured.");
        return;
    }

    let tmp_env = tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, Vec::new(), Vec::new());
    properties::load_properties().expect("Could not load test properties for cacheless search");
    properties::set_steam_api_key(steam_api_key)
        .expect("Could not set Steam API key for cacheless search");

    let client = reqwest::Client::new();
    let search_list = steam::search_by_keyphrase_cacheless(GAME_TITLE, &client)
        .await
        .expect("Steam cacheless search failed.");
    let is_game_present = if search_list.is_empty() {
        false
    } else {
        search_list.iter().any(|app| app.name == GAME_TITLE)
    };
    assert!(
        is_game_present,
        "Could not find game: '{}' via cacheless solution",
        GAME_TITLE
    );

    tmp_env.tear_down();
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
