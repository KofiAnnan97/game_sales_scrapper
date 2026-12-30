use iced::widget::{
    Button, Checkbox, Column, Scrollable, TextInput, button, center, column, container, pick_list,
    row, stack, text,
};
use iced::{Element, Length};
use std::fmt::Display;

use constants::icons::{DOWN_ARROW, LEFT_ARROW};
use stores::pc::steam::SteamSearchType;
use types::internal::store::GameStore;

use crate::app::constants::{CLOSED_EYES, LOADING_FRAMES_SIZE, OPEN_EYES};
use crate::app::message::{MainMessage, Message};
use crate::app::state::App;
use crate::app::types::DialogType;
use crate::components::custom_styles as cs;
use crate::components::custom_widgets as cw;
use crate::utils::log_utils::LogLevel;
use crate::views::logs::LoggingMessage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    General,
    Email,
    // Customize,
    Logging,
    Stores(GameStore),
}

impl Display for Page {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Page::General => write!(f, "General"),
            Page::Email => write!(f, "Email"),
            Page::Logging => write!(f, "Logging"),
            Page::Stores(game_store) => match game_store {
                GameStore::STEAM => write!(f, "{}", GameStore::STEAM),
                _ => write!(f, "NOT IMPLEMENTED"),
            },
        }
    }
}

pub fn view(app: &App) -> Element<'_, Message> {
    let store_arrow_orientation = if app.store_settings_expanded {
        DOWN_ARROW
    } else {
        LEFT_ARROW
    };
    let mut stores_subsection = column![
        button(text(format!("{}  Store(s)", store_arrow_orientation)))
            .on_press(MainMessage::StoreSettingsExpanded(!app.store_settings_expanded).into())
            .width(Length::Fill)
            .style(button::text),
    ];
    if app.store_settings_expanded {
        stores_subsection = stores_subsection.push(row![
            button(text(format!("{}Steam", " ".repeat(8))))
                .on_press(MainMessage::PageSelected(Page::Stores(GameStore::STEAM)).into())
                .width(Length::Fill)
                .style(|theme, status| cs::highlight_on_click_style(
                    theme,
                    status,
                    app.settings_page == Page::Stores(GameStore::STEAM)
                ))
        ])
    }

    let sidebar = column![
        button(text("General"))
            .on_press(MainMessage::PageSelected(Page::General).into())
            .width(Length::Fill)
            .style(|theme, status| cs::highlight_on_click_style(
                theme,
                status,
                app.settings_page == Page::General
            )),
        button(text("Email"))
            .on_press(MainMessage::PageSelected(Page::Email).into())
            .width(Length::Fill)
            .style(|theme, status| cs::highlight_on_click_style(
                theme,
                status,
                app.settings_page == Page::Email
            )),
        button(text("Logging"))
            .on_press(MainMessage::PageSelected(Page::Logging).into())
            .width(Length::Fill)
            .style(|theme, status| cs::highlight_on_click_style(
                theme,
                status,
                app.settings_page == Page::Logging
            )),
        // button(text("Customize"))
        //     .on_press(MainMessage::PageSelected(Page::Customize).into())
        //     .width(Length::Fill)
        //     .style(|theme, status| cs::highlight_on_click_style(theme, status, app.settings_page == Page::Customize)),
        stores_subsection,
    ]
    .spacing(8)
    .padding(20)
    .width(Length::Fixed(220.0));

    let content: Element<'_, Message> = match app.settings_page {
        Page::General => general_settings(app),
        Page::Email => email_settings(app),
        // Page::Customize => customize_settings(app),
        Page::Logging => logging_settings(app),
        Page::Stores(store_page) => match store_page {
            GameStore::STEAM => steam_settings(app),
            GameStore::GOOD_OLD_GAMES => todo!(),
            GameStore::MICROSOFT_STORE_PC => todo!(),
        },
    };

    let body = row![
        container(sidebar).style(container::bordered_box),
        container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(32),
    ]
    .height(Length::Fill);

    let content = column![body,].width(Length::Fill).height(Length::Fill);

    match app.dialog_type {
        DialogType::None => content.into(),
        DialogType::Message => stack![
            content,
            cs::backdrop(MainMessage::HideDialog.into()),
            center(cw::message_dialog(
                &app.message_status,
                &app.message_details,
                MainMessage::CloseSettings.into()
            ))
        ]
        .into(),
        DialogType::Option => stack![
            content,
            cs::backdrop(MainMessage::HideDialog.into()),
            center(cw::option_dialog(
                &app.message_status,
                &app.message_details,
                "Continue",
                MainMessage::HideDialog.into(),
                "Close Settings",
                MainMessage::CloseSettings.into()
            ))
        ]
        .into(),
    }
}

pub fn store_selection(app: &App) -> Column<'_, Message> {
    app.available_stores
        .iter()
        .fold(column![], |column, game_store| {
            let label = game_store.get_name();
            column.push(
                Checkbox::new(app.selected_stores.contains(game_store))
                    .label(label)
                    .on_toggle(move |enabled| MainMessage::ToggleStore(*game_store, enabled).into())
                    .width(Length::Fill),
            )
        })
}

pub fn alias_settings(app: &App) -> Column<'_, Message> {
    column![
        Checkbox::new(app.alias_enabled)
            .label("Enable aliases")
            .on_toggle(|toggle| MainMessage::ToggleAliasEnabled(toggle).into())
            .width(Length::Fill),
        Checkbox::new(app.alias_reuse_enabled)
            .label("Enable alias reuse")
            .on_toggle(|toggle| MainMessage::ToggleAliasReuse(toggle).into())
            .width(Length::Fill),
    ]
}

fn general_settings(app: &App) -> Element<'_, Message> {
    let content = column![
        row![
            if app.test_mode {
                column![
                    text("Test path"),
                    TextInput::new("Enter test path", &app.test_path)
                        .on_input(|input| MainMessage::TestPathChanged(input).into())
                        .padding(5)
                        .width(Length::Fill),
                ]
                .spacing(4)
            } else {
                column![
                    text("Project path"),
                    TextInput::new("Enter project path", &app.project_path)
                        .on_input(|input| MainMessage::ProjectPathChanged(input).into())
                        .padding(5)
                        .width(Length::Fill),
                ]
                .spacing(4)
            },
            Checkbox::new(app.test_mode)
                .label("Enable test mode")
                .on_toggle(|toggle| MainMessage::ToggleTestMode(toggle).into())
                .width(Length::Fixed(150.))
                .spacing(10),
        ]
        .spacing(10),
        text("Selected Stores"),
        store_selection(app),
        row![
            Button::new(text("Select None"))
                .on_press(MainMessage::SelectNoStores.into())
                .padding(4),
            Button::new(text("Select All"))
                .on_press(MainMessage::SelectAllStores.into())
                .padding(4),
        ]
        .spacing(10),
        text("Alias Settings"),
        alias_settings(app),
    ]
    .spacing(12)
    .padding(10);

    let scrollable_content = Scrollable::new(content).height(Length::Fill);

    column![
        scrollable_content.height(Length::Fill),
        container(
            row![
                Button::new(text("Save"))
                    .on_press(MainMessage::SaveSettings.into())
                    .padding(10),
                Button::new(text("Close"))
                    .on_press(MainMessage::CloseSettings.into())
                    .padding(10)
            ]
            .spacing(10)
        )
        .align_right(Length::Fill)
    ]
    .into()
}

fn email_settings(app: &App) -> Element<'_, Message> {
    let content = column![
        column![
            text("Recipient email"),
            TextInput::new("Enter recipient email", &app.recipient_email)
                .on_input(|input| MainMessage::RecipientEmailChanged(input).into())
                .padding(5)
                .width(Length::Fill),
        ]
        .spacing(4),
        row![
            column![
                text("SMTP host"),
                TextInput::new("Enter SMTP host", &app.smtp_host)
                    .on_input(|input| MainMessage::SmtpHostChanged(input).into())
                    .padding(5)
                    .width(Length::Fill),
            ]
            .spacing(4)
            .width(Length::Fill),
            column![
                text("SMTP port"),
                TextInput::new("Enter SMTP port", &app.smtp_port)
                    .on_input(|input| MainMessage::SmtpPortChanged(input).into())
                    .padding(5)
                    .width(Length::Fill),
            ]
            .spacing(4)
            .width(Length::Fill),
        ]
        .spacing(8),
        row![
            column![
                text("SMTP email"),
                TextInput::new("Enter SMTP email", &app.smtp_email)
                    .on_input(|input| MainMessage::SmtpEmailChanged(input).into())
                    .padding(5)
                    .width(Length::Fill),
            ]
            .spacing(4)
            .width(Length::Fill),
            column![
                text("SMTP user"),
                TextInput::new("Enter SMTP user", &app.smtp_user)
                    .on_input(|input| MainMessage::SmtpUserChanged(input).into())
                    .padding(5)
                    .width(Length::Fill),
            ]
            .spacing(4)
            .width(Length::Fill),
        ]
        .spacing(8),
        column![
            text("SMTP password"),
            row![
                TextInput::new("Enter SMTP password", &app.smtp_password)
                    .on_input(|input| MainMessage::SmtpPasswordChanged(input).into())
                    .secure(!app.reveal_sensitive_data)
                    .padding(5)
                    .width(Length::Fill),
                Button::new(cs::bold_text(if app.reveal_sensitive_data {
                    OPEN_EYES
                } else {
                    CLOSED_EYES
                }))
                .on_press(MainMessage::ToggleSensitiveData().into())
                .padding(4),
            ]
            .spacing(4),
        ]
        .spacing(4),
    ]
    .spacing(12)
    .padding(10);

    let scrollable_content = Scrollable::new(content).height(Length::Fill);

    column![
        scrollable_content.height(Length::Fill),
        container(
            row![
                Button::new(text("Save"))
                    .on_press(MainMessage::SaveSettings.into())
                    .padding(10),
                Button::new(text("Close"))
                    .on_press(MainMessage::CloseSettings.into())
                    .padding(10)
            ]
            .spacing(10)
        )
        .align_right(Length::Fill)
    ]
    .into()
}

// fn customize_settings(_app: &crate::App) -> Element<'_, Message> {
//     text("Customize Settings").size(18)
//         .into()
// }

fn logging_settings(app: &App) -> Element<'_, Message> {
    column![
        row![
            text("Default Log Level: "),
            pick_list(
                LogLevel::get_options(),
                Some(app.default_log_level.clone()),
                |level| MainMessage::SetDefaultLogLevel(level).into(),
            ),
        ]
        .spacing(10),
        Button::new("Prune All Logs")
            .on_press(LoggingMessage::DeleteAllButCurrent.into())
            .padding(8),
    ]
    .into()
}

fn steam_settings(app: &App) -> Element<'_, Message> {
    let cache_loading = cw::text_loading_indicator(
        "Retrieve games to cache",
        app.caching_loading_frame,
        LOADING_FRAMES_SIZE,
    );

    let cache_button_with_msg = if !app.is_caching_in_progress {
        row![
            Button::new(text("Update Game Cache"))
                .on_press(MainMessage::UpdateCache.into())
                .padding(8)
        ]
    } else {
        row![
            Button::new(text("Update Game Cache")).padding(8),
            cache_loading
        ]
        .spacing(10)
    };

    let mut content = column![
        row![
            text("Steam API key"),
            TextInput::new("Enter Steam API key", &app.steam_api_key)
                .on_input(|input| MainMessage::SteamApiKeyChanged(input).into())
                .secure(!app.reveal_sensitive_data)
                .padding(5)
                .width(Length::Fill),
            Button::new(cs::bold_text(if app.reveal_sensitive_data {
                OPEN_EYES
            } else {
                CLOSED_EYES
            }))
            .on_press(MainMessage::ToggleSensitiveData().into())
            .padding(4),
        ]
        .spacing(4),
        row![
            text("Search type: "),
            pick_list(
                SteamSearchType::OPTIONS,
                Some(app.steam_search_type),
                |search_type| MainMessage::SteamSearchTypeChanged(search_type).into()
            ),
        ]
        .padding(4)
        .spacing(4),
    ]
    .spacing(8);

    if app.steam_search_type == SteamSearchType::CACHED {
        content = content.push(cache_button_with_msg);
    }

    let scrollable_content = Scrollable::new(content).height(Length::Fill);

    column![
        scrollable_content.height(Length::Fill),
        container(
            row![
                Button::new(text("Save"))
                    .on_press(MainMessage::SaveSettings.into())
                    .padding(10),
                Button::new(text("Close"))
                    .on_press(MainMessage::CloseSettings.into())
                    .padding(10)
            ]
            .spacing(10)
        )
        .align_right(Length::Fill)
    ]
    .into()
}
