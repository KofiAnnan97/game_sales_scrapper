use constants::operations::{
    settings::{DEFAULT_ALIAS_STATE, DISABLED_STATE, ENABLED_STATE},
    versions::SETTINGS_VER,
};
use gss_tests::utils::tmp_setup;
use operations::settings;
use properties;
use std::collections::HashMap;
use types::internal::store::GameStore;

static TMP_DIR_TITLE: &str = "settings";

#[test]
fn get_available_stores() {
    let tmp_env =
        tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, Vec::new(), tmp_setup::test_dotenv_vars());
    properties::load_properties()
        .expect("Could not load properties for the available-stores test.");

    let available_stores = settings::get_available_stores();
    let mut all_stores_valid = true;
    for store in &available_stores {
        if store != &GameStore::STEAM
            && store != &GameStore::GOOD_OLD_GAMES
            && store != &GameStore::MICROSOFT_STORE_PC
        {
            all_stores_valid = false;
            break;
        }
    }
    assert!(
        all_stores_valid,
        "One of the follow are not valid: {:?}",
        available_stores
    );

    tmp_env.tear_down();
}

#[test]
fn get_proper_store_name() {
    let tmp_env =
        tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, Vec::new(), tmp_setup::test_dotenv_vars());
    properties::load_properties().expect("Could not load properties for the store-name test.");

    let mut store_name = GameStore::STEAM.get_name();
    assert_eq!("Steam", store_name, "{} != {}", store_name, "Steam");
    store_name = GameStore::GOOD_OLD_GAMES.get_name();
    assert_eq!(
        "Good Old Games (GOG)", store_name,
        "{} != {}",
        "Good Old Games (GOG)", store_name
    );
    store_name = GameStore::MICROSOFT_STORE_PC.get_name();
    assert_eq!(
        "Microsoft Store (PC)", store_name,
        "{} != {}",
        "Microsoft Store (PC)", store_name
    );

    tmp_env.tear_down();
}

#[test]
fn get_selected_stores() {
    let tmp_env =
        tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, Vec::new(), tmp_setup::test_dotenv_vars());
    properties::load_properties().expect("Could not load properties for the selected-stores test.");

    let stores = vec![GameStore::STEAM, GameStore::GOOD_OLD_GAMES];
    settings::update_selected_stores(stores).expect("Could not save the selected stores.");
    let selected_stores =
        settings::get_selected_stores().expect("Could not retrieve the selected stores.");
    let mut is_steam_selected = false;
    let mut is_gog_selected = false;
    let mut is_ms_store_selected = false;
    for store in &selected_stores {
        if store == &GameStore::STEAM {
            is_steam_selected = true
        } else if store == &GameStore::GOOD_OLD_GAMES {
            is_gog_selected = true
        }
        if store == &GameStore::MICROSOFT_STORE_PC {
            is_ms_store_selected = true
        }
    }
    assert!(is_steam_selected, "{} should be selected", GameStore::STEAM);
    assert!(
        is_gog_selected,
        "{} should be selected",
        GameStore::GOOD_OLD_GAMES
    );
    assert!(
        !is_ms_store_selected,
        "{} should not be selected",
        GameStore::MICROSOFT_STORE_PC
    );

    tmp_env.tear_down();
}

#[test]
fn get_alias_state() {
    let tmp_env =
        tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, Vec::new(), tmp_setup::test_dotenv_vars());
    properties::load_properties().expect("Could not load properties for the alias-state test.");

    let are_aliases_enabled =
        settings::get_alias_state().expect("Could not retrieve the alias-enabled setting.");
    assert!(are_aliases_enabled, "Aliases should be enabled.");

    tmp_env.tear_down();
}

#[test]
fn is_steam_search_cacheless() {
    let tmp_env =
        tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, Vec::new(), tmp_setup::test_dotenv_vars());
    properties::load_properties().expect("Could not load properties for the steam cacheless test.");

    let is_cacheless = settings::is_steam_search_cacheless()
        .expect("Could not retrieve the steam_cacheless setting.");
    assert!(
        !is_cacheless,
        "Steam search should default to the cached solution"
    );
    tmp_env.tear_down();
}

#[test]
fn get_version() {
    let tmp_env =
        tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, Vec::new(), tmp_setup::test_dotenv_vars());
    properties::load_properties().expect("Could not load properties for the steam cacheless test.");

    let version = settings::get_version().expect("Could not retrieve the version for the test");
    assert_eq!(
        SETTINGS_VER, version,
        "Version should equal {} not {}",
        SETTINGS_VER, version
    );
    tmp_env.tear_down();
}

#[test]
fn is_up_to_date() {
    let tmp_env =
        tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, Vec::new(), tmp_setup::test_dotenv_vars());
    properties::load_properties().expect("Could not load properties for the steam cacheless test.");

    let is_updated = settings::is_up_to_date().expect("Could check if the version up to date.");
    assert!(
        is_updated,
        "Default version should be at the latest version"
    );

    // TODO: Add logic to update
    tmp_env.tear_down();
}

#[test]
fn update_selected_stores() {
    let tmp_env =
        tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, Vec::new(), tmp_setup::test_dotenv_vars());
    properties::load_properties().expect("Could not load properties for the selected-stores test.");

    let mut selected_stores =
        settings::get_selected_stores().expect("Could not retrieve the selected stores.");
    assert_eq!(
        0,
        selected_stores.len(),
        "No stores should be selected by default"
    );
    // Check that stores are added to settings
    settings::update_selected_stores(vec![GameStore::STEAM, GameStore::GOOD_OLD_GAMES])
        .expect("Could not save the selected stores.");
    selected_stores =
        settings::get_selected_stores().expect("Could not retrieve the updated selected stores.");
    assert_eq!(
        2,
        selected_stores.len(),
        "The number of selected stores should be 2 not {}",
        selected_stores.len()
    );
    assert_eq!(
        GameStore::STEAM,
        selected_stores[0],
        "\'{}\' != \'{}\'",
        GameStore::STEAM,
        selected_stores[0]
    );
    assert_eq!(
        GameStore::GOOD_OLD_GAMES,
        selected_stores[1],
        "\'{}\' != \'{}\'",
        GameStore::GOOD_OLD_GAMES,
        selected_stores[1]
    );
    // Check that no duplicates exist
    settings::update_selected_stores(vec![
        GameStore::STEAM,
        GameStore::STEAM,
        GameStore::STEAM,
        GameStore::GOOD_OLD_GAMES,
        GameStore::GOOD_OLD_GAMES,
        GameStore::MICROSOFT_STORE_PC,
    ])
    .expect("Could not save the selected stores with duplicates.");
    selected_stores = settings::get_selected_stores()
        .expect("Could not retrieve the selected stores after removing duplicates.");
    let mut store_count: HashMap<String, i32> = HashMap::new();
    for store in selected_stores {
        let val = store_count.entry(store.to_string()).or_insert(0);
        *val += 1;
    }
    let store_limit = 1;
    for store in store_count {
        let count = &store.1;
        assert_eq!(
            store_limit, *count,
            "\'{}\' should not have more than 1 entry.",
            store.0
        );
    }

    tmp_env.tear_down();
}

#[test]
fn update_alias_state() {
    let tmp_env =
        tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, Vec::new(), tmp_setup::test_dotenv_vars());
    properties::load_properties().expect("Could not load properties for the alias-state test.");

    let mut are_aliases_enabled =
        settings::get_alias_state().expect("Could not retrieve the default alias-enabled setting.");
    // Check default alias state is true
    assert_eq!(
        DEFAULT_ALIAS_STATE, are_aliases_enabled,
        "Aliases should be enabled by default."
    );
    // Check that aliases are disabled
    settings::update_alias_state(DISABLED_STATE)
        .expect("Could not disable aliases in the properties.");
    are_aliases_enabled =
        settings::get_alias_state().expect("Could not retrieve the updated alias-enabled setting.");
    assert!(!are_aliases_enabled, "Aliases should not be enabled.");
    // Check that behavior of values that are not 1 or 0
    for i in -10..10 {
        if i != ENABLED_STATE && i != DISABLED_STATE {
            settings::update_alias_state(i)
                .expect("Could not save the alias state for the test value.");
            let are_aliases_enabled = settings::get_alias_state()
                .expect("Could not retrieve the alias-enabled setting for the test value.");
            assert!(
                !are_aliases_enabled,
                "Aliases should not be enabled given input: {}.",
                i
            );
        }
    }

    tmp_env.tear_down();
}

#[test]
fn update_steam_search_cacheless() {
    let tmp_env =
        tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, Vec::new(), tmp_setup::test_dotenv_vars());
    properties::load_properties().expect("Could not load properties for the alias-state test.");

    let mut is_cacheless = settings::is_steam_search_cacheless()
        .expect("Could not retrieve the steam_cacheless setting.");
    assert!(
        !is_cacheless,
        "Steam search should default to the cached solution"
    );

    let _ = settings::update_steam_search_cacheless(true);

    is_cacheless = settings::is_steam_search_cacheless()
        .expect("Could not retrieve the steam_cacheless setting.");
    assert!(
        is_cacheless,
        "Steam search should be set to cacheless option"
    );

    tmp_env.tear_down();
}
