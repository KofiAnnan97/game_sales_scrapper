use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::{env, fs};

use constants::operations::properties::{
    CONFIG_DIR, DATA_DIR, DEFAULT_TEST_DIR, ENV_FILENAME, PROJECT_PATH_ENV, RECIPIENT_EMAIL_ENV,
    SMTP_EMAIL_ENV, SMTP_HOST_ENV, SMTP_PASSWORD_ENV, SMTP_PORT_ENV, SMTP_USERNAME_ENV,
    STEAM_API_KEY_ENV, TEST_PATH_ENV,
};
use constants::operations::settings::{
    ALIASES_ENABLED, ALLOW_ALIAS_REUSE_AFTER_CREATION, SELECTED_STORES, SETTINGS_FILENAME,
    STEAM_CACHELESS,
};
use constants::operations::thresholds::{ALIAS_MAP, THRESHOLD_FILENAME, THRESHOLDS};
use constants::operations::versions::*;
use constants::stores::steam::CACHE_FILENAME;
use files::general;
use types::response::steam::App;

static TMP_DIR_PREFIX: &str = "gss_tests";
static TEST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

// Utility functions for setting up temporary environment for tests

pub fn test_lock() -> &'static Mutex<()> {
    TEST_LOCK.get_or_init(|| Mutex::new(()))
}

pub fn retrieve_env_var(env_var: &str) -> Option<String> {
    env::var(env_var).ok()
}

pub fn restore_env_var(env_var: &str, value: Option<String>) {
    match value {
        Some(data) => unsafe { env::set_var(env_var, data) },
        None => unsafe { env::remove_var(env_var) },
    }
}

// Temporary environment setup
pub struct TempEnvironment {
    pub _guard: MutexGuard<'static, ()>,
    pub temp_dir: PathBuf,
    pub prev_project_path: Option<String>,
    pub prev_test_path: Option<String>,
    pub prev_dir: PathBuf,
    prev_dotenv_vars: Vec<(String, Option<String>)>,
}

impl Drop for TempEnvironment {
    fn drop(&mut self) {
        for (env_var, value) in &self.prev_dotenv_vars {
            restore_env_var(env_var, value.clone());
        }
        clean_up(
            &self.prev_dir,
            &self.temp_dir,
            self.prev_project_path.clone(),
            self.prev_test_path.clone(),
        );
    }
}

impl TempEnvironment {
    pub fn tear_down(self) {
        drop(self)
    }

    pub fn track_env_var(&mut self, env_var: &str) {
        if !self
            .prev_dotenv_vars
            .iter()
            .any(|(tracked_env_var, _)| tracked_env_var == env_var)
        {
            self.prev_dotenv_vars
                .push((env_var.to_string(), retrieve_env_var(env_var)));
        }
    }
}

fn get_dir(title: &str) -> PathBuf {
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = env::temp_dir().join(format!("{}_{}_{}", TMP_DIR_PREFIX, title, timestamp));
    fs::create_dir_all(&path).unwrap();
    path
}

pub fn create(title: &str, steam_cache: Vec<App>) -> PathBuf {
    // Initial file setup for testing
    let settings_json = serde_json::to_string_pretty(&json!({
        SELECTED_STORES.to_string(): [],
        ALIASES_ENABLED.to_string(): 1,
        ALLOW_ALIAS_REUSE_AFTER_CREATION.to_string(): 1,
        STEAM_CACHELESS.to_string(): false,
        VERSION_TAG.to_string(): SETTINGS_VER
    }))
    .expect("Failed to write settings for testing");

    if !steam_cache.is_empty() {
        println!("Steam cache contains {} titles", steam_cache.len());
    } else {
        println!("Steam cache is empty.")
    }

    let thresholds_json = serde_json::to_string_pretty(&json!({
        THRESHOLDS.to_string(): [],
        ALIAS_MAP.to_string(): {}
    }))
    .expect("Failed to write thresholds for testing");

    // Setup based temporary directory structure for testing
    let base_dir = get_dir(title);
    let data_dir = base_dir.join(DATA_DIR);
    let config_dir = base_dir.join(CONFIG_DIR);

    general::create_dir(&data_dir.display().to_string()).expect("Data directory was not created.");
    general::create_dir(&config_dir.display().to_string())
        .expect("Config directory was not created.");

    let tmp_thresholds_file = data_dir
        .join(THRESHOLD_FILENAME)
        .with_extension("json")
        .display()
        .to_string();
    let tmp_settings_file = config_dir
        .join(SETTINGS_FILENAME)
        .with_extension("json")
        .display()
        .to_string();
    let tmp_steam_cache_file = data_dir
        .join(CACHE_FILENAME)
        .with_extension("json")
        .display()
        .to_string();

    let _ = general::write_to_file(
        tmp_steam_cache_file,
        serde_json::to_string_pretty(&steam_cache)
            .expect("Failed to write steam cache for testing"),
    );
    let _ = general::write_to_file(tmp_settings_file, settings_json.clone());
    let _ = general::write_to_file(tmp_thresholds_file, thresholds_json.clone());

    // Setup default test subdirectory structure within the temporary directory (in case properties sets test to subdirectory)
    let test_root = base_dir.join(DEFAULT_TEST_DIR);
    let test_data_dir = test_root.join(DATA_DIR);
    let test_config_dir = test_root.join(CONFIG_DIR);

    general::create_dir(&test_data_dir.display().to_string())
        .expect("Test data directory was not created.");
    general::create_dir(&test_config_dir.display().to_string())
        .expect("Test config directory was not created.");

    let tmp_thresholds_file_test = test_data_dir
        .join(THRESHOLD_FILENAME)
        .with_extension("json")
        .display()
        .to_string();
    let tmp_settings_file_test = test_config_dir
        .join(SETTINGS_FILENAME)
        .with_extension("json")
        .display()
        .to_string();
    let tmp_steam_cache_file_test = test_data_dir
        .join(CACHE_FILENAME)
        .with_extension("json")
        .display()
        .to_string();

    let _ = general::write_to_file(
        tmp_steam_cache_file_test,
        serde_json::to_string_pretty(&steam_cache)
            .expect("Failed to write steam cache for testing"),
    );
    let _ = general::write_to_file(tmp_settings_file_test, settings_json.clone());
    let _ = general::write_to_file(tmp_thresholds_file_test, thresholds_json.clone());

    base_dir
}

pub fn setup_tmp_environment(
    title: &str,
    steam_cache: Vec<App>,
    dotenv_vars: Vec<(&str, &str)>,
) -> TempEnvironment {
    let guard = test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let temp_dir = create(title, steam_cache);
    let prev_project_path = retrieve_env_var(PROJECT_PATH_ENV);
    let prev_test_path = retrieve_env_var(TEST_PATH_ENV);
    let prev_dir = env::current_dir().unwrap();

    let managed_dotenv_vars = [
        STEAM_API_KEY_ENV,
        RECIPIENT_EMAIL_ENV,
        SMTP_HOST_ENV,
        SMTP_PORT_ENV,
        SMTP_EMAIL_ENV,
        SMTP_USERNAME_ENV,
        SMTP_PASSWORD_ENV,
    ];
    let prev_dotenv_vars = managed_dotenv_vars
        .iter()
        .map(|env_var| (env_var.to_string(), retrieve_env_var(env_var)))
        .collect::<Vec<_>>();

    let temp_env = TempEnvironment {
        _guard: guard,
        temp_dir,
        prev_project_path,
        prev_test_path,
        prev_dir,
        prev_dotenv_vars,
    };

    unsafe {
        env::set_var(PROJECT_PATH_ENV, temp_env.temp_dir.display().to_string());
        env::set_var(
            TEST_PATH_ENV,
            temp_env
                .temp_dir
                .join(DEFAULT_TEST_DIR)
                .display()
                .to_string(),
        );
    }

    for env_var in managed_dotenv_vars {
        unsafe {
            env::remove_var(env_var);
        }
    }

    if !dotenv_vars.is_empty() {
        let env_data = dotenv_vars
            .iter()
            .map(|(env_var, value)| format!("{env_var}=\"{value}\""))
            .collect::<Vec<_>>()
            .join("\n");
        general::write_file(&temp_env.temp_dir, ENV_FILENAME, &env_data)
            .expect("Could not write the test environment file.");
        env::set_current_dir(&temp_env.temp_dir)
            .expect("Could not set the current directory to the test environment.");
    }

    temp_env
}

pub fn test_dotenv_vars() -> Vec<(&'static str, &'static str)> {
    vec![
        (STEAM_API_KEY_ENV, "test-api-key"),
        (RECIPIENT_EMAIL_ENV, "test@example.com"),
        (SMTP_HOST_ENV, "localhost"),
        (SMTP_PORT_ENV, "2525"),
        (SMTP_EMAIL_ENV, "test@example.com"),
        (SMTP_USERNAME_ENV, "test-user"),
        (SMTP_PASSWORD_ENV, "test-password"),
    ]
}

pub fn clean_up(
    prev_dir: &Path,
    temp_dir: &Path,
    prev_project_path: Option<String>,
    prev_test_path: Option<String>,
) {
    env::set_current_dir(prev_dir)
        .unwrap_or_else(|e| eprintln!("Failed to reset the current directory: {}", e));
    restore_env_var(PROJECT_PATH_ENV, prev_project_path);
    restore_env_var(TEST_PATH_ENV, prev_test_path);
    if temp_dir.exists() {
        if let Err(e) = fs::remove_dir_all(temp_dir) {
            eprintln!(
                "Failed to remove temporary directory {}: {}",
                temp_dir.display(),
                e
            );
        } else {
            println!("Cleaned up temporary directory: {}", temp_dir.display());
        }
    }
}
