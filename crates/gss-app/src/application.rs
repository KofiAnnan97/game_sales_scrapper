use iced::{Element, Subscription, Task, Theme, exit, time, window};
use reqwest::Client;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use stores::pc::steam::SteamSearchType;
use tokio::sync::Semaphore;

use files::csv;
use operations::{settings, thresholds};
use stores::search::provider::SearchProvider;
use types::internal::data::{GameThreshold, SimpleGameThreshold};
use types::internal::store::{DEFAULT_CONCURRENCY_LIMIT, GameStore};

use crate::app::constants::{LOADING_FRAMES_SIZE, SKIP_STORE_SELECTION};
use crate::app::message::{MainMessage, Message};
use crate::app::state::App;
use crate::app::types::{DialogType, SortColumn, SortOrder, Tab, View};
use crate::app::view::view as main_view;
use crate::tabs::thresholds as thrshlds_view;
use crate::utils::actions_utils::{send_sales_email, update_cache};
use crate::utils::file_utils::open_file;
use crate::utils::log_utils::{LogLevel, Logger};
use crate::utils::search_utils::perform_store_search;
use crate::views::logs::Screen;
use crate::views::logs::{LoggingMessage, LoggingView};
use crate::views::preview::{PreviewMessage, PreviewView};
use crate::views::settings::Page;

impl App {
    pub fn new(log_file: String) -> (Self, Task<Message>) {
        let (id, task) = window::open(window::Settings {
            size: iced::Size::new(1200.0, 800.0),
            min_size: Some(iced::Size::new(950.0, 400.0)),
            position: window::Position::Centered,
            resizable: true,
            ..Default::default()
        });

        let mut app = Self {
            // General
            main_window: Some(id),
            tab: Tab::Search,
            active_view: View::Base,
            view_bar: Vec::new(),
            logger: Logger::new(&log_file),
            // Settings
            available_stores: settings::get_available_stores(),
            selected_stores: settings::get_selected_stores().unwrap_or_default(),
            alias_enabled: settings::get_alias_state().unwrap_or(false),
            alias_reuse_enabled: settings::get_alias_reuse_state().unwrap_or(false),
            reveal_sensitive_data: false,
            steam_api_key: properties::get_steam_api_key(false).unwrap_or_default(),
            steam_search_type: if settings::is_steam_search_cacheless().unwrap_or(false) {
                SteamSearchType::CACHELESS
            } else {
                SteamSearchType::CACHED
            },
            recipient_email: properties::get_recipient().unwrap_or_default(),
            smtp_host: properties::get_smtp_host().unwrap_or_default(),
            smtp_port: properties::get_smtp_port().unwrap_or(0).to_string(),
            smtp_email: properties::get_smtp_email().unwrap_or_default(),
            smtp_user: properties::get_smtp_user().unwrap_or_default(),
            smtp_password: properties::get_smtp_pwd(false).unwrap_or_default(),
            project_path: properties::get_project_path().unwrap_or_default(),
            test_path: properties::get_test_path().unwrap_or_default(),
            test_mode: properties::is_testing_enabled().unwrap_or_default(),
            // TODO: Add auto advance to settings under app
            auto_advance_enabled: false,
            // TODO: get current default value or return DEBUG
            default_log_level: "DEBUG".into(),
            // Search
            search_provider: SearchProvider::new(DEFAULT_CONCURRENCY_LIMIT).unwrap_or_else(|_| {
                SearchProvider {
                    client: Client::new(),
                    semaphore: Arc::new(Semaphore::new(DEFAULT_CONCURRENCY_LIMIT)),
                }
            }),
            search_query: String::new(),
            add_alias: String::new(),
            add_price: String::new(),
            search_results_by_store: Vec::new(),
            search_failures: HashMap::new(),
            current_store_search_idx: 0,
            selected_results_by_store: HashMap::new(),
            is_search_in_progress: false,
            is_caching_in_progress: false,
            pending_searches: 0,
            search_loading_frame: 0,
            caching_loading_frame: 0,
            selected_file: None,
            bulk_simple_threshs: Vec::new(),
            bulk_search_index: 0,
            bulk_search_used: false,
            thresholds: thresholds::load_thresholds().unwrap_or_default(),
            threshold_alias_edits: Vec::new(),
            threshold_price_edits: Vec::new(),
            threshold_sort_column: None,
            threshold_sort_order: SortOrder::Original,
            show_dialog: false,
            preview_view: PreviewView::default(),
            logging_view: LoggingView::new(&log_file),
            // Settings view variables
            settings_page: Page::General,
            store_settings_expanded: false,
            //Logging view variables
            dialog_type: DialogType::None,
            message_status: String::from("Ready"),
            message_details: String::new(),
            manual_prune_window: None,
            manual_prune_open: false,
        };

        app.sync_threshold_edits();
        (app, task.map(|id| MainMessage::MainWindowOpened(id).into()))
    }

    pub fn sync_threshold_edits(&mut self) {
        self.threshold_alias_edits = self
            .thresholds
            .iter()
            .map(|threshold| threshold.alias.clone())
            .collect();
        self.threshold_price_edits = self
            .thresholds
            .iter()
            .map(|threshold| threshold.desired_price.to_string())
            .collect();
    }
    pub fn theme(&self) -> Theme {
        Theme::CatppuccinMacchiato
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let log_sub =
            time::every(Duration::from_secs(15)).map(|_| MainMessage::UpdateLogFile.into());
        let main_tick_sub =
            time::every(Duration::from_millis(400)).map(|_| MainMessage::Tick.into());
        let preview_tick_sub =
            time::every(Duration::from_millis(400)).map(|_| PreviewMessage::Tick.into());
        let log_refresh_sub = if self.view_bar.contains(&View::Logs) {
            time::every(Duration::from_millis(800)).map(|_| MainMessage::RefreshLogsView.into())
        } else {
            Subscription::none()
        };
        let close_sub = iced::event::listen_with(|event, _, window_id| match event {
            iced::Event::Window(iced::window::Event::Closed) => {
                Some(Message::CloseWindow(window_id))
            }
            _ => None,
        });

        let fast_lane =
            Subscription::batch([main_tick_sub, preview_tick_sub, log_refresh_sub, close_sub]);
        let slow_lane = Subscription::batch([log_sub]);
        Subscription::batch([fast_lane, slow_lane])
    }

    fn update_main(&mut self, message: MainMessage) -> Task<Message> {
        match message {
            MainMessage::MainWindowOpened(id) => {
                self.main_window = Some(id);
                Task::none()
            }
            MainMessage::TabSelected(tab) => {
                self.tab = tab;
                let screen = match self.tab {
                    Tab::Search => Screen::Search,
                    Tab::Thresholds => Screen::Thresholds,
                };
                self.logger
                    .debug(screen, &format!("Showing {}", tab.label()));
                Task::none()
            }
            MainMessage::ToggleStore(store, enabled) => {
                if enabled {
                    if !self.selected_stores.contains(&store) {
                        self.selected_stores.push(store);
                    }
                } else {
                    self.selected_stores.retain(|id| id != &store);
                }
                match settings::update_selected_stores(self.selected_stores.clone()) {
                    Ok(_) => self.logger.info(Screen::Search, "Updated selected stores"),
                    Err(e) => {
                        let err_msg = format!("Could not update select stores due to {}", e);
                        self.logger.error(Screen::Search, &err_msg);
                        self.dialog_type = DialogType::Message;
                        self.message_status = LogLevel::ERROR.to_string();
                        self.message_details = err_msg;
                        self.show_dialog = true;
                    }
                };
                self.logger.info(Screen::Search, "Updated selected stores");
                Task::none()
            }
            MainMessage::ToggleAliasEnabled(enabled) => {
                self.alias_enabled = enabled;
                match settings::update_alias_state(if enabled { 1 } else { 0 }) {
                    Ok(_) => self.logger.info(
                        Screen::Search,
                        &format!("Alias enabled: {}", self.alias_enabled),
                    ),
                    Err(e) => {
                        let err_msg = format!("Alias enabled could not be set due to {}", e);
                        self.logger.error(Screen::Search, &err_msg);
                        self.dialog_type = DialogType::Message;
                        self.message_status = LogLevel::ERROR.to_string();
                        self.message_details = err_msg;
                        self.show_dialog = true;
                    }
                }
                Task::none()
            }
            MainMessage::ToggleAliasReuse(enabled) => {
                self.alias_reuse_enabled = enabled;
                match settings::update_alias_reuse_state(if enabled { 1 } else { 0 }) {
                    Ok(_) => self.logger.info(
                        Screen::Settings,
                        &format!("Alias reuse enabled: {}", self.alias_reuse_enabled),
                    ),
                    Err(e) => {
                        let err_msg = format!("Alias reuse could not be update due to {}", e);
                        self.logger.error(Screen::Settings, &err_msg);
                        self.dialog_type = DialogType::Message;
                        self.message_status = LogLevel::ERROR.to_string();
                        self.message_details = err_msg;
                        self.show_dialog = true;
                    }
                };
                Task::none()
            }
            MainMessage::OpenBaseView => {
                self.active_view = View::Base;
                self.logger
                    .debug(Screen::Settings, "Switching to Base view");
                Task::none()
            }
            MainMessage::OpenSettings => {
                if self.view_bar.is_empty() || !self.view_bar.contains(&View::Settings) {
                    self.view_bar.push(View::Settings);
                }
                self.active_view = View::Settings;
                self.settings_page = Page::General;
                self.reset_dialog_state();
                self.logger
                    .debug(Screen::Settings, "Switching to Settings view");
                Task::none()
            }
            MainMessage::CloseSettings => {
                self.view_bar.retain(|&view| view != View::Settings);
                self.active_view = if self.view_bar.is_empty() {
                    View::Base
                } else {
                    *self.view_bar.last().unwrap()
                };
                self.show_dialog = false;
                self.logger.debug(Screen::Settings, "Closed settings view");
                Task::none()
            }
            MainMessage::OpenSalesPreview => {
                self.active_view = View::Preview;
                if self.view_bar.is_empty() || !self.view_bar.contains(&View::Preview) {
                    self.view_bar.push(View::Preview);
                }
                self.logger.debug(Screen::Sales, "Open sales view");
                Task::done(Message::Preview(PreviewMessage::ResetToSales))
            }
            MainMessage::CloseSalesPreview => {
                self.view_bar.retain(|&view| view != View::Preview);
                self.active_view = if self.view_bar.is_empty() {
                    View::Base
                } else {
                    *self.view_bar.last().unwrap()
                };
                self.logger.debug(Screen::Sales, "Close sales view");
                Task::none()
            }
            MainMessage::SortThresholds(column) => {
                if self.threshold_sort_column == Some(column) {
                    self.threshold_sort_order = match self.threshold_sort_order {
                        SortOrder::Original => SortOrder::Ascending,
                        SortOrder::Ascending => SortOrder::Descending,
                        SortOrder::Descending => SortOrder::Original,
                    };
                    if self.threshold_sort_order == SortOrder::Original {
                        self.threshold_sort_column = None;
                    }
                } else {
                    self.threshold_sort_column = Some(column);
                    self.threshold_sort_order = SortOrder::Ascending;
                }

                let col_name = match column {
                    SortColumn::Title => "Title",
                    SortColumn::Alias => "Alias",
                    SortColumn::SteamId => "Steam ID",
                    SortColumn::GogId => "GOG ID",
                    SortColumn::MicrosoftId => "Microsoft Store ID",
                    SortColumn::DesiredPrice => "Price",
                };

                let status_str = match self.threshold_sort_order {
                    SortOrder::Original => {
                        format!("Threshold column '{}' is in original order", col_name)
                    }
                    SortOrder::Ascending => {
                        format!("Threshold column '{}' is in ascending order", col_name)
                    }
                    SortOrder::Descending => {
                        format!("Threshold column '{}' is in descending order", col_name)
                    }
                };
                self.logger.debug(Screen::Search, &status_str);
                Task::none()
            }
            MainMessage::ProjectPathChanged(value) => {
                self.project_path = value;
                Task::none()
            }
            MainMessage::TestPathChanged(value) => {
                self.test_path = value;
                Task::none()
            }
            MainMessage::SteamApiKeyChanged(value) => {
                self.steam_api_key = value;
                Task::none()
            }
            MainMessage::SteamSearchTypeChanged(value) => {
                self.steam_search_type = value;
                Task::none()
            }
            MainMessage::RecipientEmailChanged(value) => {
                self.recipient_email = value;
                Task::none()
            }
            MainMessage::SmtpHostChanged(value) => {
                self.smtp_host = value;
                Task::none()
            }
            MainMessage::SmtpPortChanged(value) => {
                self.smtp_port = value;
                Task::none()
            }
            MainMessage::SmtpEmailChanged(value) => {
                self.smtp_email = value;
                Task::none()
            }
            MainMessage::SmtpUserChanged(value) => {
                self.smtp_user = value;
                Task::none()
            }
            MainMessage::SmtpPasswordChanged(value) => {
                self.smtp_password = value;
                Task::none()
            }
            MainMessage::ToggleSensitiveData() => {
                self.reveal_sensitive_data = !self.reveal_sensitive_data;
                Task::none()
            }
            MainMessage::ToggleTestMode(enabled) => {
                self.test_mode = enabled;
                Task::none()
            }
            MainMessage::SearchQueryChanged(value) => {
                self.search_query = value;
                Task::none()
            }
            MainMessage::_UpdateLoggingSettings(
                logs_per_page,
                pages_per_window,
                max_cached_logs,
            ) => Task::batch([
                Task::done(LoggingMessage::SetLogsPerPage(logs_per_page).into()),
                Task::done(LoggingMessage::SetPagesPerWindow(pages_per_window).into()),
                Task::done(
                    LoggingMessage::SetEntriesPerWindow(logs_per_page, pages_per_window).into(),
                ),
                Task::done(LoggingMessage::SetMaxCachedHistoricalLogs(max_cached_logs).into()),
            ]),
            MainMessage::StartSearch => {
                self.bulk_search_used = false;
                self.start_game_search(self.search_query.clone())
            }
            MainMessage::SelectAllStores => {
                self.selected_stores = self.available_stores.clone();
                match settings::update_selected_stores(self.selected_stores.clone()) {
                    Ok(_) => self.logger.info(Screen::Search, "All stores were selected"),
                    Err(e) => {
                        let err_msg = format!("Could not set all stores due to {}", e);
                        self.logger.error(Screen::Search, &err_msg);
                        self.dialog_type = DialogType::Message;
                        self.message_status = LogLevel::ERROR.to_string();
                        self.message_details = err_msg;
                        self.show_dialog = true;
                    }
                };
                Task::none()
            }
            MainMessage::SelectNoStores => {
                self.selected_stores.clear();
                match settings::clear_selected_stores() {
                    Ok(_) => self.logger.info(Screen::Search, "No stores were selected"),
                    Err(e) => {
                        let err_msg = format!("Could not clear stores due to {}", e);
                        self.logger.error(Screen::Search, &err_msg);
                        self.dialog_type = DialogType::Message;
                        self.message_status = LogLevel::ERROR.to_string();
                        self.message_details = err_msg;
                        self.show_dialog = true;
                    }
                };
                Task::none()
            }
            MainMessage::OpenCsv => {
                if self.is_search_in_progress {
                    Task::none()
                } else {
                    self.is_search_in_progress = true;
                    window::oldest()
                        .and_then(|id| window::run(id, open_file))
                        .then(Task::future)
                        .map(|file| Message::Main(MainMessage::CsvOpened(file)))
                }
            }
            MainMessage::CsvOpened(result) => {
                self.is_search_in_progress = false;
                if let Ok((path, contents)) = result {
                    self.selected_file = Some(path);
                    if let Some(path) = &self.selected_file {
                        let data = Arc::try_unwrap(contents).unwrap_or_default();
                        let log_msg;
                        if !data.is_empty() {
                            self.bulk_simple_threshs =
                                csv::parse_game_prices_from_str(&data).unwrap_or_default();
                            self.bulk_search_index = 0;
                            self.bulk_search_used = !self.bulk_simple_threshs.is_empty();
                            if self.bulk_simple_threshs.is_empty() {
                                log_msg = format!(
                                    "Could not convert {:?} to the Simple Game Threshold format. Check that csv file is properly formatted.",
                                    path.display().to_string()
                                );
                                self.logger.error(Screen::Search, &log_msg);
                            } else {
                                log_msg = format!("CSV data: {:?}", self.bulk_simple_threshs);
                                self.logger.info(Screen::Search, &log_msg);
                            }
                        } else {
                            log_msg = format!("{} is empty", path.display());
                            self.logger.debug(Screen::Search, &log_msg);
                        }
                    };
                }
                Task::none()
            }
            MainMessage::Tick => {
                if self.is_search_in_progress {
                    self.search_loading_frame =
                        (self.search_loading_frame + 1) % LOADING_FRAMES_SIZE;
                }
                if self.is_caching_in_progress {
                    self.caching_loading_frame =
                        (self.search_loading_frame + 1) % LOADING_FRAMES_SIZE;
                }
                Task::none()
            }
            MainMessage::ExecuteBulkInsert => {
                self.bulk_search_used = true;
                self.bulk_search_index = 0;

                if self.bulk_simple_threshs.is_empty() {
                    self.logger
                        .warn(Screen::Search, "No games loaded from CSV.");
                    return Task::none();
                }

                if let Some(game) = self.current_bulk_game() {
                    self.search_query = game.name.clone();
                    self.add_price = game.price.to_string();
                    self.start_game_search(self.search_query.clone())
                } else {
                    self.logger
                        .warn(Screen::Search, "No games loaded from CSV.");
                    Task::none()
                }
            }
            MainMessage::SearchResultSelected(selected) => {
                if let Some((game_store, _)) = self
                    .search_results_by_store
                    .get(self.current_store_search_idx)
                {
                    if selected == SKIP_STORE_SELECTION {
                        self.selected_results_by_store.insert(*game_store, None);
                    } else {
                        self.selected_results_by_store
                            .insert(*game_store, Some(selected));
                    }
                }
                if self.auto_advance_enabled {
                    return Task::done(MainMessage::NextStore.into());
                }
                Task::none()
            }
            MainMessage::StoreSearchCompleted(game_store, result) => {
                match result {
                    Ok(result) => {
                        if let Some((_, store_results)) = self
                            .search_results_by_store
                            .iter_mut()
                            .find(|(store, _)| *store == game_store)
                        {
                            *store_results = result.store_searches;
                            self.search_failures.insert(game_store, result.failures);
                        }
                        self.logger.info(
                            Screen::Search,
                            &format!("Search completed for {}", game_store.get_name()),
                        );
                        if !result.errors.is_empty() {
                            let err_msg = result.errors.join(", ");
                            self.logger.error(
                                Screen::Search,
                                &format!(
                                    "The following errors occurred during {} search:  {}",
                                    game_store.get_name(),
                                    err_msg
                                ),
                            );
                        }
                    }
                    Err(err_msg) => {
                        self.logger.error(Screen::Search, &err_msg);
                    }
                }
                if self.pending_searches > 0 {
                    self.pending_searches -= 1;
                }
                if self.pending_searches == 0 {
                    self.is_search_in_progress = false;
                    self.search_loading_frame = 0;

                    if let Some(summary) = self.get_search_summary() {
                        self.dialog_type = DialogType::Message;
                        self.message_status = LogLevel::ERROR.to_string();
                        self.message_details = summary;
                        self.show_dialog = true;
                    }
                }
                Task::none()
            }
            MainMessage::SearchReset => {
                self.search_query.clear();
                self.add_price.clear();
                self.add_alias.clear();
                self.search_results_by_store.clear();
                self.selected_results_by_store.clear();
                self.bulk_search_used = false;
                self.bulk_search_index = 0;
                self.bulk_simple_threshs.clear();
                self.logger.info(Screen::Search, "Reset search results");
                Task::none()
            }
            MainMessage::NextStore => {
                if self.current_store_search_idx < self.search_results_by_store.len() - 1 {
                    self.current_store_search_idx += 1;
                    let (game_store, _) =
                        &self.search_results_by_store[self.current_store_search_idx];
                    //     if results.is_empty() {
                    //         let query = self.search_query.clone();
                    self.logger.info(
                        Screen::Search,
                        &format!("Searching {}", game_store.get_name()),
                    );
                //         let game_store_clone = *game_store;
                //         let provider = Arc::new(self.search_provider.clone());
                //         return Task::perform(
                //             async move {
                //                 perform_store_search_v2(query, game_store_clone, &provider).await
                //             },
                //             move |result| {
                //                 MainMessage::StoreSearchCompleted(game_store_clone, result).into()
                //             },
                //         );
                //     }
                } else {
                    self.logger.info(Screen::Search, "Reached last store.");
                }
                Task::none()
            }
            MainMessage::PreviousStore => {
                if self.current_store_search_idx > 0 {
                    self.current_store_search_idx -= 1;
                    let (store_id, _) =
                        &self.search_results_by_store[self.current_store_search_idx];
                    self.logger.info(
                        Screen::Search,
                        &format!("Viewing results from {}", store_id.get_name()),
                    );
                }
                Task::none()
            }
            MainMessage::AddThreshold => {
                let price = match self.add_price.trim().parse::<f64>() {
                    Ok(price) => price,
                    Err(_) => {
                        self.logger.error(
                            Screen::Search,
                            "Invalid desired price. Must be a decimal or integer value",
                        );
                        return Task::none();
                    }
                };

                let alias = self.add_alias.trim().to_string();
                let mut thresholds_list = thresholds::load_thresholds().unwrap_or_default();
                let mut added_titles = HashSet::new();
                let mut added_count = 0;

                for (store_id, results) in self.search_results_by_store.iter() {
                    if let Some(selected_idx) = self
                        .selected_results_by_store
                        .get(store_id)
                        .and_then(|opt| *opt)
                        && let Some(result) = results.get(selected_idx)
                    {
                        let title = result.title();
                        let (steam_id, gog_id, ms_id) = result.ids();

                        if added_titles.insert(title.to_string()) {
                            Self::insert_threshold(
                                &mut thresholds_list,
                                title,
                                &alias,
                                price,
                                steam_id,
                                gog_id,
                                ms_id,
                            );
                            added_count += 1;
                        } else {
                            if let Some(existing) = thresholds_list
                                .iter_mut()
                                .find(|existing| existing.title == title)
                            {
                                if steam_id != 0 {
                                    existing.steam_id = steam_id;
                                }
                                if gog_id != 0 {
                                    existing.gog_id = gog_id;
                                }
                                if !ms_id.is_empty() {
                                    existing.microsoft_store_id = ms_id.clone();
                                }
                            }
                        }
                    }
                }

                if added_count == 0 {
                    self.logger.info(Screen::Search, "No selected storefront titles were added. Choose a result before adding a threshold.");
                } else {
                    match thresholds::update_thresholds(thresholds_list) {
                        Ok(_) => self
                            .logger
                            .info(Screen::Thresholds, "Thresholds updated successfully"),
                        Err(e) => {
                            let err_msg = format!("Failed to update thresholds due to {}", e);
                            self.logger.error(Screen::Thresholds, &err_msg);
                            self.dialog_type = DialogType::Message;
                            self.message_status = LogLevel::ERROR.to_string();
                            self.message_details = err_msg;
                            self.show_dialog = true;
                        }
                    };
                    added_titles.iter().for_each(|title| {
                        let _ = thresholds::update_threshold_alias(title.to_owned(), &alias);
                    });
                    self.thresholds = thresholds::load_thresholds().unwrap_or_default();
                    self.sync_threshold_edits();
                    self.search_results_by_store.clear();
                    self.selected_results_by_store.clear();
                    self.current_store_search_idx = 0;

                    if self.bulk_search_used {
                        if let Some(next_game) = self.next_bulk_game() {
                            self.search_query = next_game.name.clone();
                            self.add_price = next_game.price.to_string();
                            self.add_alias.clear();

                            self.logger.info(
                                Screen::Search,
                                &format!(
                                    "Added threshold for '{}'. Moving onto the next game {}.",
                                    self.search_query, next_game.name
                                ),
                            );
                            return self.start_game_search(self.search_query.clone());
                        }
                        self.bulk_search_used = false;
                        self.logger
                            .info(Screen::Search, "Finished processing games from CSV file.")
                    }
                }
                self.add_alias.clear();
                self.add_price.clear();

                Task::none()
            }
            MainMessage::SaveSettings => {
                self.message_details = "Settings were saved successfully.".into();
                self.message_status = LogLevel::INFO.to_string();
                let mut settings_updated = false;
                let mut err_msg = String::new();
                match self.settings_page {
                    Page::General => {
                        let mut path_type = String::new();
                        let path = if self.test_mode {
                            path_type.push_str("Test path");
                            &self.test_path
                        } else {
                            path_type.push_str("Project path");
                            &self.project_path
                        };

                        if !path.is_empty() {
                            if !Path::new(path).is_dir() {
                                err_msg.push_str(&format!(
                                    "{} must be an existing directory, ",
                                    path_type
                                ));
                            } else {
                                let path_changed = if self.test_mode {
                                    properties::get_test_path().unwrap_or_default() != *path
                                } else {
                                    properties::get_project_path().unwrap_or_default() != *path
                                };
                                if path_changed {
                                    let try_set_path = if self.test_mode {
                                        properties::set_test_path(path)
                                    } else {
                                        properties::set_project_path(path)
                                    };
                                    match try_set_path {
                                        Ok(_) => settings_updated = true,
                                        Err(_) => err_msg
                                            .push_str(&format!("Failed to set {}, ", path_type)),
                                    }
                                }
                            }
                        }
                        if properties::is_testing_enabled().unwrap_or_default() != self.test_mode {
                            match properties::set_test_mode(self.test_mode) {
                                Ok(_) => settings_updated = true,
                                Err(_) => err_msg.push_str("Failed to set test mode, "),
                            };
                        }
                        if settings::get_selected_stores().unwrap_or_default()
                            != self.selected_stores
                        {
                            match settings::update_selected_stores(self.selected_stores.clone()) {
                                Ok(_) => settings_updated = true,
                                Err(_) => err_msg.push_str("Failed to set selected stores, "),
                            };
                        }
                        if settings::get_alias_state().unwrap_or_default() != self.alias_enabled {
                            match settings::update_alias_state(if self.alias_enabled {
                                1
                            } else {
                                0
                            }) {
                                Ok(_) => settings_updated = true,
                                Err(_) => err_msg.push_str("Failed to set alias state, "),
                            };
                        }
                        if settings::get_alias_reuse_state().unwrap_or_default()
                            != self.alias_reuse_enabled
                        {
                            match settings::update_alias_reuse_state(if self.alias_reuse_enabled {
                                1
                            } else {
                                0
                            }) {
                                Ok(_) => settings_updated = true,
                                Err(_) => err_msg.push_str("Failed to set alias reuse state, "),
                            };
                        }
                    }
                    Page::Email => {
                        if !self.recipient_email.is_empty()
                            && properties::get_recipient().unwrap_or_default()
                                != self.recipient_email
                        {
                            match properties::set_recipient(&self.recipient_email) {
                                Ok(_) => settings_updated = true,
                                Err(_) => err_msg.push_str("Failed to set recipient email, "),
                            };
                        }
                        let smtp_port = self.smtp_port.parse::<u16>().unwrap_or(0);
                        let smtp_changed = (!self.smtp_host.is_empty()
                            && properties::get_smtp_host().unwrap_or_default() != self.smtp_host)
                            || (smtp_port != 0
                                && properties::get_smtp_port().unwrap_or(0) != smtp_port)
                            || (!self.smtp_email.is_empty()
                                && properties::get_smtp_email().unwrap_or_default()
                                    != self.smtp_email)
                            || (!self.smtp_user.is_empty()
                                && properties::get_smtp_user().unwrap_or_default()
                                    != self.smtp_user)
                            || (!self.smtp_password.is_empty()
                                && properties::get_smtp_pwd(false).unwrap_or_default()
                                    != self.smtp_password);
                        if smtp_changed {
                            match properties::set_stmp_vars(
                                self.smtp_host.clone(),
                                smtp_port,
                                self.smtp_email.clone(),
                                self.smtp_user.clone(),
                                self.smtp_password.clone(),
                            ) {
                                Ok(_) => settings_updated = true,
                                Err(_) => err_msg.push_str("Failed to set stmp vars, "),
                            };
                        }
                    }
                    Page::Logging => {}
                    Page::Stores(game_store) => {
                        if game_store == GameStore::STEAM {
                            if !self.steam_api_key.is_empty()
                                && properties::get_steam_api_key(false).unwrap_or_default()
                                    != self.steam_api_key
                            {
                                match properties::set_steam_api_key(self.steam_api_key.clone()) {
                                    Ok(_) => settings_updated = true,
                                    Err(_) => err_msg.push_str("Failed to set steam api key, "),
                                };
                            }
                            let cacheless = settings::is_steam_search_cacheless().unwrap_or(false);
                            if cacheless != (self.steam_search_type == SteamSearchType::CACHELESS) {
                                match settings::update_steam_search_cacheless(
                                    self.steam_search_type == SteamSearchType::CACHELESS,
                                ) {
                                    Ok(_) => {
                                        settings_updated = true;
                                        self.logger.info(
                                            Screen::Settings,
                                            &format!(
                                                "Steam search type set to {}",
                                                self.steam_search_type
                                            ),
                                        )
                                    }
                                    Err(e) => {
                                        err_msg.push_str("Failed to set steam search type");
                                        self.logger.error(
                                            Screen::Settings,
                                            &format!(
                                                "Could not set steam search type due to {}",
                                                e
                                            ),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                self.show_dialog = settings_updated || !err_msg.is_empty();
                if err_msg.is_empty() {
                    if settings_updated {
                        self.logger.info(
                            Screen::Settings,
                            &format!("Saving {} settings", self.settings_page),
                        );
                        self.dialog_type = DialogType::Option;
                    } else {
                        self.dialog_type = DialogType::None;
                    }
                } else {
                    self.logger.error(
                        Screen::Settings,
                        &format!("Saving {} settings failed: {}", self.settings_page, err_msg),
                    );
                    self.dialog_type = DialogType::Message;
                    self.message_status = LogLevel::ERROR.to_string();
                    self.message_details = err_msg.replace(", ", "\n");
                }
                Task::none()
            }
            MainMessage::SendEmailResult(result) => {
                let level;
                let details;
                let (level, details) = match result {
                    Ok(success) => {
                        self.logger.info(Screen::Sales, &success);
                        level = LogLevel::INFO.to_string();
                        details = "Email request has been successfully sent.".into();
                        (level, details)
                    }
                    Err(err) => {
                        self.logger.error(Screen::Sales, &err.to_string());
                        level = LogLevel::ERROR.to_string();
                        details = err.to_string();
                        (level, details)
                    }
                };
                if self.active_view == View::Preview {
                    Task::done(PreviewMessage::GetEmailResult(level, details).into())
                } else {
                    self.show_dialog = true;
                    self.dialog_type = DialogType::Message;
                    self.message_status = level;
                    self.message_details = details;
                    Task::none()
                }
            }
            MainMessage::UpdateCache => {
                self.show_dialog = false;
                self.is_caching_in_progress = true;
                self.logger.info(Screen::Settings, "Updating cache ...");
                let client = self.search_provider.client.clone();
                Task::perform(update_cache(client), |result| {
                    MainMessage::UpdateCacheResult(result).into()
                })
            }
            MainMessage::UpdateCacheResult(result) => {
                self.is_caching_in_progress = false;
                self.logger.info(Screen::Settings, "Retrieving entries...");
                match result {
                    Ok(output) => {
                        self.logger.info(Screen::Settings, &output);
                        self.logger.info(Screen::Settings, "Cache update complete");
                    }
                    Err(err) => {
                        self.logger
                            .error(Screen::Settings, &format!("Cache update failed, {:?}", err));
                        self.dialog_type = DialogType::Message;
                        self.message_status = LogLevel::ERROR.to_string();
                        self.message_details = "An issue occurred trying to cache game titles. Please check your internet connection or try again later.".into();
                        self.show_dialog = true;
                    }
                }
                Task::none()
            }
            MainMessage::ThresholdAliasChanged(idx, value) => {
                if idx == usize::MAX {
                    self.add_alias = value;
                } else if let Some(slot) = self.threshold_alias_edits.get_mut(idx) {
                    *slot = value;
                }
                Task::none()
            }
            MainMessage::ThresholdPriceChanged(idx, value) => {
                if idx == usize::MAX {
                    self.add_price = value;
                } else if let Some(slot) = self.threshold_price_edits.get_mut(idx) {
                    *slot = value;
                }
                Task::none()
            }
            MainMessage::UpdateThresholdRow(idx) => {
                if let Some(threshold) = self.thresholds.get(idx) {
                    let alias = self
                        .threshold_alias_edits
                        .get(idx)
                        .cloned()
                        .unwrap_or_default();
                    let price_str = self
                        .threshold_price_edits
                        .get(idx)
                        .cloned()
                        .unwrap_or_default();
                    if alias != threshold.alias {
                        match thresholds::update_threshold_alias(threshold.title.clone(), &alias) {
                            Ok(_) => self.logger.info(Screen::Thresholds, ""),
                            Err(e) => {
                                let err_msg = format!("Failed to update threshold due to {}", e);
                                self.logger.error(Screen::Thresholds, &err_msg);
                                self.dialog_type = DialogType::Message;
                                self.message_status = LogLevel::ERROR.to_string();
                                self.message_details = err_msg;
                                self.show_dialog = true;
                            }
                        };
                    }
                    if let Ok(price) = price_str.trim().parse::<f64>() {
                        match thresholds::update_price(&threshold.title, price) {
                            Ok(_) => self.logger.info(
                                Screen::Thresholds,
                                &format!("Updated threshold price for {}", threshold.title),
                            ),
                            Err(e) => {
                                let err_msg = format!("Failed to update threshold due to {}", e);
                                self.logger.error(Screen::Thresholds, &err_msg);
                                self.dialog_type = DialogType::Message;
                                self.message_status = LogLevel::ERROR.to_string();
                                self.message_details = err_msg;
                                self.show_dialog = true;
                            }
                        }
                    }
                }
                self.thresholds = thresholds::load_thresholds().unwrap_or_default();
                self.sync_threshold_edits();
                self.logger
                    .info(Screen::Thresholds, "Threshold row updated");
                Task::none()
            }
            MainMessage::RemoveThresholdRow(idx) => {
                if let Some(title) = self
                    .thresholds
                    .get(idx)
                    .map(|threshold| threshold.title.clone())
                {
                    match thresholds::remove(&title) {
                        Ok(_) => self.logger.info(
                            Screen::Thresholds,
                            &format!("Successfully removed threshold for '{}'", title),
                        ),
                        Err(e) => {
                            let err_msg = format!("Failed to remove due to {}", e);
                            self.logger.error(Screen::Thresholds, &err_msg);
                            self.dialog_type = DialogType::Message;
                            self.message_status = LogLevel::ERROR.to_string();
                            self.message_details = err_msg;
                            self.show_dialog = true;
                        }
                    };
                    self.thresholds = thresholds::load_thresholds().unwrap_or_default();
                    self.sync_threshold_edits();
                }
                Task::none()
            }
            MainMessage::Refresh => {
                self.refresh_state();
                self.logger.debug(Screen::None, "Refreshed state");
                Task::none()
            }
            MainMessage::UpdateLogFile => {
                self.logger.flush();
                Task::none()
            }
            MainMessage::HideDialog => {
                self.show_dialog = false;
                self.reset_dialog_state();
                Task::none()
            }
            MainMessage::StoreSettingsExpanded(is_expanded) => {
                self.store_settings_expanded = is_expanded;
                Task::none()
            }
            MainMessage::PageSelected(selected) => {
                if self.active_view != View::Settings {
                    self.active_view = View::Settings;
                    if self.view_bar.is_empty() || !self.view_bar.contains(&View::Settings) {
                        self.view_bar.push(View::Settings);
                    }
                }
                self.settings_page = selected;
                Task::none()
            }
            MainMessage::OpenLogsView => {
                self.active_view = View::Logs;
                if self.view_bar.is_empty() || !self.view_bar.contains(&View::Logs) {
                    self.view_bar.push(View::Logs);
                }
                self.logger.debug(Screen::Logs, "Showing Log View");
                Task::none()
            }
            MainMessage::CloseLogsView => {
                self.view_bar.retain(|&view| view != View::Logs);
                self.active_view = if self.view_bar.is_empty() {
                    View::Base
                } else {
                    *self.view_bar.last().unwrap()
                };
                self.logger.debug(Screen::Logs, "Closed Logs View");
                Task::none()
            }
            MainMessage::LogEvent(screen, level, msg) => {
                self.logger.log(screen, level, &msg);
                Task::none()
            }
            MainMessage::RefreshLogsView => {
                self.logger.flush();
                Task::done(LoggingMessage::RefreshLogs.into())
            }
            MainMessage::SetDefaultLogLevel(level) => {
                self.default_log_level = level;
                // Update settings.json with the new default log_level
                Task::none()
            }
        }
    }

    fn open_manual_prune(&mut self) -> Task<Message> {
        if self.manual_prune_open {
            return Task::none();
        }

        self.manual_prune_open = true;

        let (id, task) = window::open(window::Settings {
            size: iced::Size::new(700.0, 550.0),
            position: window::Position::Centered,
            resizable: false,
            ..Default::default()
        });

        self.manual_prune_window = Some(id);

        task.map(|_| {
            MainMessage::LogEvent(
                Screen::Logs,
                LogLevel::DEBUG,
                "Viewing Manual Prune Window".into(),
            )
            .into()
        })
    }

    fn update_preview(&mut self, message: PreviewMessage) -> Task<Message> {
        match message {
            PreviewMessage::Exit => {
                self.view_bar.retain(|&view| view != View::Preview);
                self.active_view = if self.view_bar.is_empty() {
                    View::Base
                } else {
                    *self.view_bar.last().unwrap()
                };
                Task::none()
            }

            PreviewMessage::SendEmail => {
                self.logger.info(Screen::Sales, "Attempting to send email.");
                Task::perform(send_sales_email(self.search_provider.clone()), |result| {
                    MainMessage::SendEmailResult(result).into()
                })
            }
            PreviewMessage::OpenEmailSettings => {
                self.active_view = View::Settings;
                self.settings_page = Page::Email;
                if self.view_bar.is_empty() || !self.view_bar.contains(&View::Settings) {
                    self.view_bar.push(View::Settings);
                }
                self.reset_dialog_state();
                Task::none()
            }
            PreviewMessage::SendLogEvent(level, msg) => {
                self.logger.log(Screen::Sales, level, &msg);
                Task::none()
            }
            preview_message => self
                .preview_view
                .update(preview_message)
                .map(Message::Preview),
        }
    }

    fn update_logging(&mut self, message: LoggingMessage) -> Task<Message> {
        match message {
            LoggingMessage::OpenManualPrune => self.open_manual_prune(),
            LoggingMessage::PruneCompleted(result) => {
                self.message_details = result.summary();
                if result.failures.is_empty() {
                    self.message_status = LogLevel::INFO.to_string();
                    self.logger.info(Screen::Logs, &self.message_details);
                } else if result.deleted > 0 || result.missing > 0 {
                    self.message_status = LogLevel::WARN.to_string();
                    self.logger.warn(Screen::Logs, &self.message_details);
                } else {
                    self.message_status = LogLevel::ERROR.to_string();
                    self.logger.error(Screen::Logs, &self.message_details);
                }
                self.dialog_type = if result.failures.is_empty() {
                    DialogType::Option
                } else {
                    DialogType::Message
                };
                Task::none()
            }
            LoggingMessage::Exit => {
                self.active_view = View::Base;
                self.view_bar.retain(|&view| view != View::Logs);
                self.active_view = if self.view_bar.is_empty() {
                    View::Base
                } else {
                    *self.view_bar.last().unwrap()
                };
                self.logger.debug(Screen::Logs, "Closed Log view");
                Task::none()
            }

            logging_message => self
                .logging_view
                .update(logging_message)
                .map(Message::Logging),
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::CloseWindow(id) => {
                if Some(id) == self.main_window {
                    self.logger
                        .info(Screen::None, "Application successfully exited.");
                    self.logger.flush();
                    exit()
                } else if Some(id) == self.manual_prune_window {
                    self.manual_prune_open = false;
                    self.manual_prune_window = None;
                    self.reset_dialog_state();
                    window::close(id)
                } else {
                    Task::none()
                }
            }
            Message::Main(message) => self.update_main(message),
            Message::Preview(message) => self.update_preview(message),
            Message::Logging(message) => self.update_logging(message),
        }
    }

    pub fn view(&self, window_id: window::Id) -> Element<'_, Message> {
        main_view(self, window_id)
    }

    pub(crate) fn view_thresholds(&self) -> Element<'_, Message> {
        thrshlds_view::thresholds_tab(self)
    }

    fn refresh_state(&mut self) {
        self.thresholds = thresholds::load_thresholds().unwrap_or_default();
        self.sync_threshold_edits();
        self.available_stores = settings::get_available_stores();
        self.selected_stores = settings::get_selected_stores().unwrap_or_default();
        self.alias_enabled = settings::get_alias_state().unwrap_or(false);
        self.alias_reuse_enabled = settings::get_alias_reuse_state().unwrap_or(false);
        self.steam_api_key = properties::get_steam_api_key(false).unwrap_or_default();
        self.recipient_email = properties::get_recipient().unwrap_or_default();
        self.smtp_host = properties::get_smtp_host().unwrap_or_default();
        self.smtp_port = properties::get_smtp_port().unwrap_or(0).to_string();
        self.smtp_email = properties::get_smtp_email().unwrap_or_default();
        self.smtp_user = properties::get_smtp_user().unwrap_or_default();
        self.smtp_password = properties::get_smtp_pwd(false).unwrap_or_default();
        self.project_path = properties::get_project_path().unwrap_or_default();
        self.test_path = properties::get_test_path().unwrap_or_default();
        self.test_mode = properties::is_testing_enabled().unwrap_or_default();
    }

    fn reset_dialog_state(&mut self) {
        self.dialog_type = DialogType::None;
        self.message_status.clear();
        self.message_details.clear();
    }

    pub fn get_search_summary(&self) -> Option<String> {
        if self.search_failures.is_empty() {
            None
        } else {
            let mut summary = String::new();
            for (games_store, failures) in self.search_failures.iter() {
                let total = failures.store_call + failures.semaphore + failures.task;
                if total > 0 {
                    let mut causes = format!(
                        "{} store call(s), {} search capacity",
                        failures.store_call, failures.semaphore
                    );
                    if failures.task > 0 {
                        causes.push_str(&format!(", {} task", failures.task));
                    }
                    summary.push_str(&format!(
                        "{} search failed: ({})\n",
                        games_store.get_name(),
                        causes
                    ));
                }
            }

            if summary.is_empty() {
                None
            } else {
                Some(summary)
            }
        }
    }

    pub fn insert_threshold(
        thresholds_list: &mut Vec<GameThreshold>,
        title: &str,
        alias: &str,
        price: f64,
        steam_id: u32,
        gog_id: u32,
        ms_id: String,
    ) -> bool {
        if let Some(existing) = thresholds_list
            .iter_mut()
            .find(|existing| existing.title == title)
        {
            existing.alias = alias.to_string();
            existing.desired_price = price;
            existing.steam_id = steam_id;
            existing.gog_id = gog_id;
            existing.microsoft_store_id = ms_id;
            false
        } else {
            thresholds_list.push(GameThreshold {
                title: title.to_string(),
                alias: alias.to_string(),
                steam_id,
                gog_id,
                microsoft_store_id: ms_id,
                currency: String::from("USD"),
                desired_price: price,
            });
            true
        }
    }

    fn start_game_search(&mut self, query: String) -> Task<Message> {
        if query.trim().is_empty() {
            self.logger.info(
                Screen::Search,
                "Search query was empty so no game could be found.",
            );
            return Task::none();
        }

        self.search_results_by_store.clear();
        self.search_failures.clear();
        self.selected_results_by_store.clear();
        self.current_store_search_idx = 0;

        self.search_query = query;

        for store_id in self.selected_stores.iter() {
            self.search_results_by_store.push((*store_id, Vec::new()));
        }

        if self.search_results_by_store.is_empty() {
            self.logger.info(Screen::Search, "No stores to search");
            return Task::none();
        }

        self.pending_searches = self.search_results_by_store.len();
        self.is_search_in_progress = true;
        self.search_loading_frame = 0;

        self.logger.info(
            Screen::Search,
            &format!(
                "Searching {} stores concurrently for '{}'...",
                self.search_results_by_store.len(),
                self.search_query
            ),
        );

        let steam_search_type = self.steam_search_type;

        let query = self.search_query.clone();
        let tasks: Vec<Task<Message>> = self
            .search_results_by_store
            .iter()
            .map(|(store_id, _)| {
                let query = query.clone();
                let store_id = *store_id;
                let provider = Arc::new(self.search_provider.clone());
                Task::perform(
                    async move {
                        perform_store_search(query, store_id, &provider, steam_search_type).await
                    },
                    move |result| MainMessage::StoreSearchCompleted(store_id, result).into(),
                )
            })
            .collect();

        Task::batch(tasks)
    }

    pub fn current_bulk_game(&self) -> Option<SimpleGameThreshold> {
        self.bulk_simple_threshs
            .get(self.bulk_search_index)
            .cloned()
    }

    pub fn next_bulk_game(&mut self) -> Option<SimpleGameThreshold> {
        self.bulk_search_index += 1;
        self.bulk_simple_threshs
            .get(self.bulk_search_index)
            .cloned()
    }
}
