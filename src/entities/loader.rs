use std::fmt;

use bevy::{
    app::{App, Plugin},
    asset::{io::Reader, AssetApp, AssetLoader, LoadContext},
};

use super::schema::{EntityDefinition, EntitySchemaError, ENTITY_FILE_EXTENSION};

#[derive(Debug)]
pub enum EntityAssetLoaderError {
    Io(std::io::Error),
    Schema(EntitySchemaError),
}

impl fmt::Display for EntityAssetLoaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EntityAssetLoaderError::Io(err) => {
                write!(f, "Failed to read entity asset file: {err}")
            }
            EntityAssetLoaderError::Schema(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for EntityAssetLoaderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            EntityAssetLoaderError::Io(err) => Some(err),
            EntityAssetLoaderError::Schema(err) => Some(err),
        }
    }
}

impl From<std::io::Error> for EntityAssetLoaderError {
    fn from(err: std::io::Error) -> Self {
        EntityAssetLoaderError::Io(err)
    }
}

impl From<EntitySchemaError> for EntityAssetLoaderError {
    fn from(err: EntitySchemaError) -> Self {
        EntityAssetLoaderError::Schema(err)
    }
}

#[derive(Default)]
pub struct EntityDefinitionLoader;

impl AssetLoader for EntityDefinitionLoader {
    type Asset = EntityDefinition;
    type Settings = ();
    type Error = EntityAssetLoaderError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &Self::Settings,
        _load_context: &mut LoadContext<'_>,
    ) -> Result<Self::Asset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let definition = EntityDefinition::from_json_bytes(&bytes)?;
        Ok(definition)
    }

    fn extensions(&self) -> &[&str] {
        &[ENTITY_FILE_EXTENSION]
    }
}

/// Registers `EntityDefinition` as a Bevy asset and wires up the `.entity.json` loader.
pub struct EntityAssetPlugin;

impl Plugin for EntityAssetPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<EntityDefinition>()
            .init_asset_loader::<EntityDefinitionLoader>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::{AssetPlugin, AssetServer, Handle};

    #[test]
    fn loader_registers_entity_json_extension() {
        let loader = EntityDefinitionLoader;
        assert_eq!(loader.extensions(), &["entity.json"]);
    }

    #[test]
    fn asset_server_returns_typed_handle_without_panicking() {
        let mut app = App::new();
        app.add_plugins((
            bevy::app::TaskPoolPlugin::default(),
            AssetPlugin::default(),
            EntityAssetPlugin,
        ));

        let asset_server = app.world().resource::<AssetServer>();
        let handle: Handle<EntityDefinition> = asset_server.load("entities/pine_tree.entity.json");

        assert_eq!(
            handle.path().map(|p| p.to_string()),
            Some("entities/pine_tree.entity.json".to_string())
        );
    }

    #[test]
    fn rejects_empty_required_fields() {
        let missing_id = br#"{
            "schema_version": 1,
            "id": "   ",
            "display_name": "Broken Tree",
            "entity_type": "static",
            "sprite": {
                "path": "sprites/world/static/deciduous-tree.png",
                "render_size": [192.0, 192.0]
            }
        }"#;

        let err = EntityDefinition::from_json_bytes(missing_id)
            .expect_err("blank id should fail validation");
        assert!(matches!(
            err,
            EntitySchemaError::InvalidField { field: "id", .. }
        ));
    }

    #[test]
    fn rejects_non_positive_render_size() {
        let zero_size = br#"{
            "schema_version": 1,
            "id": "bad_tree",
            "display_name": "Bad Tree",
            "entity_type": "static",
            "sprite": {
                "path": "sprites/world/static/deciduous-tree.png",
                "render_size": [0.0, 192.0]
            }
        }"#;

        let err = EntityDefinition::from_json_bytes(zero_size)
            .expect_err("zero render_size should fail validation");
        assert!(matches!(
            err,
            EntitySchemaError::InvalidField {
                field: "sprite.render_size",
                ..
            }
        ));
    }
}
