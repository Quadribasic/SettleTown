use std::{collections::HashSet, env, fmt::Display, path::PathBuf};

use bevy::{
    ecs::event::Event,
    input::keyboard::{Key, KeyCode},
    log::info,
    prelude::Resource,
};
use cargo_metadata::MetadataCommand;
use directories::ProjectDirs;
use serde::Deserialize;

use crate::event_handling::events::{FileOpenRequestedEvent, ShortcutableEvent, Triggerable};

/// A configuration resource that should available whenever the game is running.
/// Serialized and deserialized from a config file using serde in toml format.
#[derive(Debug, Resource)]
pub struct SettleTownConfig {
    _config_dir: PathBuf,
    pub base_config: BaseConfig,
}

#[derive(Debug, Deserialize)]
#[serde(rename = "config")]
pub struct BaseConfig {
    pub world: WorldConfig,
}

#[derive(Debug, Deserialize)]
#[serde(rename = "world")]
pub struct WorldConfig {
    pub enable_aabbs: bool,
}

impl SettleTownConfig {
    pub fn clobber_from_default() -> Self {
        let config_dir = SettleTownConfig::get_config_directory();

        // Copy the default configuration file, overwriting if it does exist
        let config_file = config_dir.join("config.toml");
        let default_config = std::path::Path::new("assets/config/default.toml");
        if default_config.exists() {
            std::fs::copy(default_config, &config_file)
                .expect("Failed to copy default configuration file");
            info!("Copied default configuration file to {:?}", config_file);
        } else {
            info!(
                "Default configuration file not found at {:?}",
                default_config
            );
        }

        SettleTownConfig::parse_config_file(config_dir, &config_file)
    }

    pub fn create_from_default() -> Self {
        let config_dir = SettleTownConfig::get_config_directory();

        // Copy the default configuration file if it doesn't exist
        let config_file = config_dir.join("config.toml");
        if !config_file.exists() {
            let default_config = std::path::Path::new("assets/config/default.toml");
            if default_config.exists() {
                std::fs::copy(default_config, &config_file)
                    .expect("Failed to copy default configuration file");
                info!("Copied default configuration file to {:?}", config_file);
            } else {
                info!(
                    "Default configuration file not found at {:?}",
                    default_config
                );
            }
        }

        SettleTownConfig::parse_config_file(config_dir, &config_file)
    }

    pub fn get_config_directory() -> PathBuf {
        let metadata = MetadataCommand::new()
            .exec()
            .expect("Failed to read Cargo.toml metadata");

        let package = metadata.root_package().expect("Failed to get root package");

        let qualifier = package
            .metadata
            .get("settletown")
            .and_then(|s| s.get("qualifier"))
            .and_then(|q| q.as_str())
            .expect("Failed to get qualifier from Cargo.toml");

        let organization = package
            .metadata
            .get("settletown")
            .and_then(|s| s.get("organization"))
            .and_then(|o| o.as_str())
            .expect("Failed to get organization from Cargo.toml");

        let project_dirs = ProjectDirs::from(
            qualifier,
            organization,
            &env::var("CARGO_PKG_NAME").unwrap_or_else(|_| "SettleTown".to_string()),
        )
        .expect("Failed to get project directories");

        info!("Project directories are: {:?}", project_dirs);

        let config_dir = project_dirs.config_dir().to_path_buf();

        // Create the config directory if it doesn't exist
        std::fs::create_dir_all(&config_dir).expect("Failed to create config directory");

        config_dir
    }

    pub fn parse_config_file(config_dir: PathBuf, config_file: &PathBuf) -> Self {
        // Parse the configuration file
        let config =
            std::fs::read_to_string(config_file).expect("Failed to read configuration file");
        let config: BaseConfig =
            toml::from_str(&config).expect("Failed to parse configuration file");

        info!("Found configuration: {:?}", config);

        Self {
            _config_dir: config_dir,
            base_config: config,
        }
    }
}

#[derive(Debug)]
// #[serde(rename = "key_mapping")]
pub struct KeyMapping {
    pub first_modifiers: Option<Vec<KeyCode>>,
    pub second_modifiers: Option<Vec<KeyCode>>,
    pub key: KeyCode,
    pub event_trigger: Box<dyn Triggerable>,
}

// impl Display for KeyMapping {
//     fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
//         let mut first_modifier_keys: HashSet<Key> = HashSet::new();
//         let mut second_modifier_keys: HashSet<Key> = HashSet::new();
//         if let Some(first_modifiers) = &self.first_modifiers {
//             for modifier in first_modifiers {
//                 first_modifier_keys.insert(Key::Code(*modifier));
//             }
//         }

//         if let Some(second_modifiers) = &self.second_modifiers {
//             for modifier in second_modifiers {
//                 second_modifier_keys.insert(Key::Code(*modifier));
//             }
//         }

//         write!(
//             f,
//             "KeyMapping {{ first_modifiers: {:?}, second_modifiers: {:?}, key: {:?} }}",
//             self.first_modifiers, self.second_modifiers, self.key
//         )
//     }
// }

#[derive(Debug, Resource)]
pub struct SettleTownKeyboardMapping {
    pub key_mappings: Vec<KeyMapping>,
}

impl SettleTownKeyboardMapping {
    pub fn new() -> Self {
        Self {
            key_mappings: Vec::new(),
        }
    }

    pub fn add_mapping(&mut self, key_mapping: KeyMapping) {
        self.key_mappings.push(key_mapping);
    }

    pub fn get_shortcut_for_event(&self, event: &ShortcutableEvent) -> Option<String> {
        match event {
            ShortcutableEvent::FileOpenRequested(_) => {
                for key_mapping in &self.key_mappings {
                    if key_mapping.event_trigger.is_event(event) {
                        info!("Found event for shortcut: {:?}", key_mapping);
                        return Some("CMD + O".to_string());
                    }
                }
                None
            }
        }
    }
}
