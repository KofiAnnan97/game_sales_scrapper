use std::env;
use std::panic;
use std::path::PathBuf;

use constants::operations::properties::*;
use files::general;
use gss_tests::utils::{file_operations, tmp_setup};
use properties::env_vars::EnvVar;
use properties::{
    self,
    env_vars::{self, get_decrypt_key},
};

const TMP_DIR_TITLE: &str = "env_vars";

fn delete_decrypt_key() {
    let path_buf: PathBuf = [CONFIG_DIR.to_string(), DECRYPT_FILENAME.to_string()]
        .iter()
        .collect();
    let key_deleted = general::delete_file(path_buf.display().to_string()).is_ok();
    if key_deleted {
        println!("Successfully deleted decryption key.");
    }
}

#[test]
fn check_environment_variables() {
    let tmp_env = tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, Vec::new(), Vec::new());
    let steam_api_key_val = "INITIAL";
    let recipient_email_val = "recipient@example.com";
    let smtp_host_val = "smtp.initial.com";
    let smtp_port_val: u16 = 587;
    let smtp_email_val = "user@initial.com";
    let smtp_username_val = "initial_user";
    let smtp_password_val = "initial_pwd";
    let env_data = file_operations::create_env_str(
        steam_api_key_val,
        recipient_email_val,
        smtp_host_val,
        smtp_port_val,
        smtp_email_val,
        smtp_username_val,
        smtp_password_val,
        &tmp_env.temp_dir,
    );
    general::write_file(&tmp_env.temp_dir, ENV_FILENAME, &env_data)
        .expect("Could not write the environment variables to the test .env file.");

    unsafe {
        env::remove_var(STEAM_API_KEY_ENV);
        env::remove_var(RECIPIENT_EMAIL_ENV);
        env::remove_var(SMTP_HOST_ENV);
        env::remove_var(SMTP_PORT_ENV);
        env::remove_var(SMTP_EMAIL_ENV);
        env::remove_var(SMTP_USERNAME_ENV);
        env::remove_var(SMTP_PASSWORD_ENV);
        env::remove_var(PROJECT_PATH_ENV);
        env::remove_var(TEST_PATH_ENV);
    }
    env::set_current_dir(&tmp_env.temp_dir)
        .expect("Could not set the current directory to the environment-variable test directory.");

    let vars =
        env_vars::get_variables().expect("Could not load variables from the test environment.");
    println!("Test Environment Variables: {:?}", vars);
    if vars.is_empty() {
        unreachable!("No environment variables found.");
    } else {
        let api_key = vars.get(STEAM_API_KEY_ENV).and_then(EnvVar::as_password);
        let recipient = vars.get(RECIPIENT_EMAIL_ENV).and_then(EnvVar::as_str);
        let host = vars.get(SMTP_HOST_ENV).and_then(EnvVar::as_str);
        let port = vars.get(SMTP_PORT_ENV).and_then(EnvVar::as_u16);
        let email = vars.get(SMTP_EMAIL_ENV).and_then(EnvVar::as_str);
        let user = vars.get(SMTP_USERNAME_ENV).and_then(EnvVar::as_str);
        let pass = vars.get(SMTP_PASSWORD_ENV).and_then(EnvVar::as_password);
        let project_path = vars.get(PROJECT_PATH_ENV).and_then(EnvVar::as_str);
        let test_path = vars.get(TEST_PATH_ENV).and_then(EnvVar::as_str);

        let pwd_decode = panic::catch_unwind(|| {
            let project_path = properties::get_project_path()
                .expect("Could not retrieve the project path for the environment-variable test.");
            let decrypt_key = get_decrypt_key(project_path)
                .expect("Could not retrieve the decryption key for the environment-variable test.");
            assert_eq!(
                steam_api_key_val,
                api_key
                    .unwrap()
                    .get_value(Some(&decrypt_key))
                    .expect("Could not decrypt the Steam API key from the environment."),
                "Environment variable should be {} not {}",
                STEAM_API_KEY_ENV,
                api_key
                    .unwrap()
                    .get_value(Some(&decrypt_key))
                    .expect("Could not decrypt the Steam API key from the environment.")
            );
            assert_eq!(
                smtp_password_val,
                pass.unwrap()
                    .get_value(Some(&decrypt_key))
                    .expect("Could not decrypt the SMTP password from the environment."),
                "Environment variable should be {} not {}",
                SMTP_PASSWORD_ENV,
                pass.unwrap()
                    .get_value(Some(&decrypt_key))
                    .expect("Could not decrypt the SMTP password from the environment.")
            );
        });
        match pwd_decode {
            Ok(_) => println!("Decryption successful"),
            Err(_) => delete_decrypt_key(),
        }

        assert_eq!(
            recipient_email_val,
            recipient.unwrap(),
            "Environment variable should be {} not {}",
            recipient_email_val,
            recipient.unwrap()
        );
        assert_eq!(
            smtp_host_val,
            host.unwrap(),
            "Environment variable should be {} not {}",
            smtp_host_val,
            host.unwrap()
        );
        assert_eq!(
            smtp_port_val,
            port.unwrap(),
            "{} should be 0 not {}",
            smtp_port_val,
            port.unwrap()
        );
        assert_eq!(
            smtp_email_val,
            email.unwrap(),
            "Environment variable should be {} not {}",
            smtp_email_val,
            email.unwrap()
        );
        assert_eq!(
            smtp_username_val,
            user.unwrap(),
            "Environment variable should be {} not {}",
            smtp_username_val,
            user.unwrap()
        );
        assert_eq!(
            tmp_env.temp_dir.display().to_string(),
            project_path.unwrap(),
            "Environment variable should be {} not {}",
            tmp_env.temp_dir.display(),
            project_path.unwrap()
        );
        let expected_test_path = tmp_env.temp_dir.join(DEFAULT_TEST_DIR);
        assert_eq!(
            expected_test_path.display().to_string(),
            test_path.unwrap(),
            "Environment variable should be {} not {}",
            expected_test_path.display(),
            test_path.unwrap()
        );

        tmp_env.tear_down();
    }
}

#[test]
fn no_variables() {
    let tmp_env = tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, Vec::new(), Vec::new());
    let steam_api_key_val = "";
    let recipient_email_val = "";
    let smtp_host_val = "";
    let smtp_port_val = 0;
    let smtp_email_val = "";
    let smtp_username_val = "";
    let smtp_password_val = "";
    let env_data = file_operations::create_env_str(
        steam_api_key_val,
        recipient_email_val,
        smtp_host_val,
        smtp_port_val,
        smtp_email_val,
        smtp_username_val,
        smtp_password_val,
        &tmp_env.temp_dir,
    );
    general::write_file(&tmp_env.temp_dir, ENV_FILENAME, &env_data)
        .expect("Could not write empty environment variables to the test .env file.");

    unsafe {
        env::remove_var(STEAM_API_KEY_ENV);
        env::remove_var(RECIPIENT_EMAIL_ENV);
        env::remove_var(SMTP_HOST_ENV);
        env::remove_var(SMTP_PORT_ENV);
        env::remove_var(SMTP_EMAIL_ENV);
        env::remove_var(SMTP_USERNAME_ENV);
        env::remove_var(SMTP_PASSWORD_ENV);
        env::remove_var(PROJECT_PATH_ENV);
        env::remove_var(TEST_PATH_ENV);
    }
    env::set_current_dir(&tmp_env.temp_dir)
        .expect("Could not set the current directory to the empty-environment test directory.");

    let vars = env_vars::get_variables()
        .expect("Could not load variables from the empty test environment.");
    println!("Test Environment Variables: {:?}", vars);

    let api_key = vars.get(STEAM_API_KEY_ENV).and_then(EnvVar::as_password);
    let recipient = vars.get(RECIPIENT_EMAIL_ENV).and_then(EnvVar::as_str);
    let host = vars.get(SMTP_HOST_ENV).and_then(EnvVar::as_str);
    let port = vars.get(SMTP_PORT_ENV).and_then(EnvVar::as_u16);
    let email = vars.get(SMTP_EMAIL_ENV).and_then(EnvVar::as_str);
    let user = vars.get(SMTP_USERNAME_ENV).and_then(EnvVar::as_str);
    let pass = vars.get(SMTP_PASSWORD_ENV).and_then(EnvVar::as_password);
    let project_path = vars.get(PROJECT_PATH_ENV).and_then(EnvVar::as_str);
    let test_path = vars.get(TEST_PATH_ENV).and_then(EnvVar::as_str);

    let pwd_decode = panic::catch_unwind(|| {
        let project_path = properties::get_project_path()
            .expect("Could not retrieve the project path for the empty-environment test.");
        let decrypt_key = get_decrypt_key(project_path)
            .expect("Could not retrieve the decryption key for the empty-environment test.");
        assert_eq!(
            steam_api_key_val,
            api_key
                .unwrap()
                .get_value(Some(&decrypt_key))
                .expect("Could not decrypt the Steam API key from the environment."),
            "Environment variable should be {} not {}",
            STEAM_API_KEY_ENV,
            api_key
                .unwrap()
                .get_value(Some(&decrypt_key))
                .expect("Could not decrypt the Steam API key from the environment.")
        );
        assert_eq!(
            smtp_password_val,
            pass.unwrap()
                .get_value(Some(&decrypt_key))
                .expect("Could not decrypt the SMTP password from the environment."),
            "Environment variable should be {} not {}",
            SMTP_PASSWORD_ENV,
            pass.unwrap()
                .get_value(Some(&decrypt_key))
                .expect("Could not decrypt the SMTP password from the environment.")
        );
    });
    match pwd_decode {
        Ok(_) => println!("Decryption successful"),
        Err(_) => delete_decrypt_key(),
    }

    assert_eq!(
        recipient_email_val,
        recipient.unwrap(),
        "Environment variable should be {} not {}",
        recipient_email_val,
        recipient.unwrap()
    );
    assert_eq!(
        smtp_host_val,
        host.unwrap(),
        "Environment variable should be {} not {}",
        smtp_host_val,
        host.unwrap()
    );
    assert_eq!(0, port.unwrap(), "{} should be 0 not {}", 0, port.unwrap());
    assert_eq!(
        smtp_email_val,
        email.unwrap(),
        "Environment variable should be {} not {}",
        smtp_email_val,
        email.unwrap()
    );
    assert_eq!(
        smtp_username_val,
        user.unwrap(),
        "Environment variable should be {} not {}",
        smtp_username_val,
        user.unwrap()
    );
    assert_eq!(
        tmp_env.temp_dir.display().to_string(),
        project_path.unwrap(),
        "Environment variable should be {} not {}",
        tmp_env.temp_dir.display(),
        project_path.unwrap()
    );
    let expected_test_path = tmp_env.temp_dir.join(DEFAULT_TEST_DIR);
    assert_eq!(
        expected_test_path.display().to_string(),
        test_path.unwrap(),
        "Environment variable should be {} not {}",
        expected_test_path.display(),
        test_path.unwrap()
    );

    tmp_env.tear_down();
}

#[test]
fn decrypt_key_created() {
    let tmp_env = tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, Vec::new(), Vec::new());

    let decrypt_file: PathBuf = [
        tmp_env.temp_dir.display().to_string(),
        CONFIG_DIR.to_string(),
        DECRYPT_FILENAME.to_string(),
    ]
    .iter()
    .collect();

    assert!(
        !decrypt_file.exists(),
        "Decrypt key should not exist before creation"
    );
    let initial_key = get_decrypt_key(tmp_env.temp_dir.display().to_string())
        .expect("Could not create or retrieve the initial decryption key.");
    assert_eq!(
        32,
        initial_key.len(),
        "Decrypt key should be 32 characters long"
    );
    assert!(decrypt_file.is_file(), "Decrypt key file should be created");

    let curr_key = get_decrypt_key(tmp_env.temp_dir.display().to_string())
        .expect("Could not retrieve the previously created decryption key.");
    assert_eq!(
        initial_key, curr_key,
        "Decrypt key should be reused from the same file"
    );

    tmp_env.tear_down();
}

#[test]
fn read_custom_env_file() {
    let mut tmp_env = tmp_setup::setup_tmp_environment(TMP_DIR_TITLE, Vec::new(), Vec::new());
    let env_var_name = "CUSTOM_VAR";
    tmp_env.track_env_var(env_var_name);
    unsafe {
        env::remove_var(env_var_name);
    }

    env::set_current_dir(&tmp_env.temp_dir)
        .expect("Could not set the current directory to the custom dotenv test directory.");

    let env_filename = "custom.env";
    let env_var_value = "CUSTOM_VALUE";
    let env_data = format!("{}=\"{}\"\n", env_var_name, env_var_value);
    general::write_file(&tmp_env.temp_dir, env_filename, &env_data)
        .expect("Could not write the custom dotenv test file.");

    env_vars::load_dotenv(Some(env_filename)).expect("Could not load the custom dotenv test file.");
    assert_eq!(
        env::var(env_var_name)
            .expect("Could not retrieve the variable loaded from the custom dotenv file."),
        env_var_value,
        "Environment variable should be {} not {}",
        env_var_value,
        env::var(env_var_name)
            .expect("Could not retrieve the variable loaded from the custom dotenv file.")
    );

    tmp_env.tear_down();
}
