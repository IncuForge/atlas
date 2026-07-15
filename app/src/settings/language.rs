//! Atlas ships an English-only interface. The persisted setting is retained so
//! existing settings files continue to load safely.

use enum_iterator::Sequence;
use serde::{Deserialize, Serialize};
use warp_core::settings::{macros::define_settings_group, SupportedPlatforms, SyncToCloud};

#[derive(
    Default,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    Sequence,
    schemars::JsonSchema,
    settings_value::SettingsValue,
)]
#[schemars(
    description = "The language used in Zap's user interface.",
    rename_all = "snake_case"
)]
pub enum Language {
    /// Legacy system setting. It resolves to the English interface.
    #[default]
    #[serde(alias = "simplified_chinese", alias = "japanese")]
    #[schemars(description = "System default")]
    System,
    #[schemars(description = "English")]
    English,
}

impl std::fmt::Display for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let value = match self {
            Language::System => "System default",
            Language::English => "English",
        };
        write!(f, "{value}")
    }
}

impl Language {
    /// Atlas resolves both supported values to English.
    pub fn to_locale_str(self) -> Option<&'static str> {
        match self {
            Language::System => Some("en"),
            Language::English => Some("en"),
        }
    }
}

define_settings_group!(LanguageSettings, settings: [
    language: LanguageState {
        type: Language,
        default: Language::System,
        supported_platforms: SupportedPlatforms::ALL,
        sync_to_cloud: SyncToCloud::Never,
        private: false,
        storage_key: "Language",
        toml_path: "appearance.language",
        description: "The language used in Atlas's user interface.",
    },
]);
