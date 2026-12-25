use bevy::asset::Asset;
use bevy::reflect::TypePath;
use serde::{Deserialize, Serialize};
use std::fmt;

pub const SUPPORTED_SCHEMA_VERSION: u32 = 1;
pub const ENTITY_FILE_EXTENSION: &str = "entity.json";

#[derive(Debug)]
pub enum EntitySchemaError {
    Parse(serde_json::Error),
    UnsupportedSchemaVersion {
        found: u32,
        expected: u32,
    },
    InvalidField {
        field: &'static str,
        reason: &'static str,
    },
}

impl fmt::Display for EntitySchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EntitySchemaError::Parse(err) => {
                write!(f, "Failed to parse entity JSON: {err}")
            }
            EntitySchemaError::UnsupportedSchemaVersion { found, expected } => {
                write!(
                    f,
                    "Unsupported entity schema_version {found} (expected {expected})"
                )
            }
            EntitySchemaError::InvalidField { field, reason } => {
                write!(f, "Invalid entity field '{field}': {reason}")
            }
        }
    }
}

impl std::error::Error for EntitySchemaError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            EntitySchemaError::Parse(err) => Some(err),
            EntitySchemaError::UnsupportedSchemaVersion { .. }
            | EntitySchemaError::InvalidField { .. } => None,
        }
    }
}

impl From<serde_json::Error> for EntitySchemaError {
    fn from(err: serde_json::Error) -> Self {
        EntitySchemaError::Parse(err)
    }
}

#[derive(Asset, TypePath, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityDefinition {
    pub schema_version: u32,
    pub id: String,
    pub display_name: String,
    #[serde(flatten)]
    pub entity_type: EntityType,
    pub sprite: SpriteSpec,
    #[serde(default)]
    pub collider: Option<ColliderSpec>,
    #[serde(default)]
    pub tags: Vec<String>,
}

impl EntityDefinition {
    /// Deserializes an `EntityDefinition` from `.entity.json` text and validates it.
    #[allow(dead_code)]
    pub fn from_json_str(json: &str) -> Result<Self, EntitySchemaError> {
        let def: Self = serde_json::from_str(json)?;
        def.validate()?;
        Ok(def)
    }

    /// Deserializes an `EntityDefinition` from raw UTF-8 JSON bytes and validates it.
    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self, EntitySchemaError> {
        let def: Self = serde_json::from_slice(bytes)?;
        def.validate()?;
        Ok(def)
    }

    /// Serializes the `EntityDefinition` to pretty-printed JSON.
    #[allow(dead_code)]
    pub fn to_json_string_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn validate(&self) -> Result<(), EntitySchemaError> {
        if self.schema_version != SUPPORTED_SCHEMA_VERSION {
            return Err(EntitySchemaError::UnsupportedSchemaVersion {
                found: self.schema_version,
                expected: SUPPORTED_SCHEMA_VERSION,
            });
        }
        if self.id.trim().is_empty() {
            return Err(EntitySchemaError::InvalidField {
                field: "id",
                reason: "must not be empty",
            });
        }
        if self.display_name.trim().is_empty() {
            return Err(EntitySchemaError::InvalidField {
                field: "display_name",
                reason: "must not be empty",
            });
        }
        if self.sprite.path.trim().is_empty() {
            return Err(EntitySchemaError::InvalidField {
                field: "sprite.path",
                reason: "must not be empty",
            });
        }
        if self.sprite.render_size[0] <= 0.0 || self.sprite.render_size[1] <= 0.0 {
            return Err(EntitySchemaError::InvalidField {
                field: "sprite.render_size",
                reason: "width and height must be greater than 0",
            });
        }
        if let Some(collider) = &self.collider {
            if collider.size[0] <= 0.0 || collider.size[1] <= 0.0 {
                return Err(EntitySchemaError::InvalidField {
                    field: "collider.size",
                    reason: "width and height must be greater than 0",
                });
            }
        }
        Ok(())
    }
}

/// Internally tagged enum matching `"entity_type": "static" | "animated" | "character"`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "entity_type", rename_all = "snake_case")]
pub enum EntityType {
    Static,
    // Planned future variants:
    // Animated { ... },
    // Character { ... },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpriteSpec {
    pub path: String,
    pub render_size: [f32; 2],
    #[serde(default)]
    pub y_sort_offset: f32,
    /// Optional `[x, y, width, height]` pixel sub-rectangle for packed texture atlases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<[u32; 4]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColliderShape {
    Aabb,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColliderSpec {
    pub shape: ColliderShape,
    pub offset: [f32; 2],
    pub size: [f32; 2],
    #[serde(default = "default_solid")]
    pub solid: bool,
}

fn default_solid() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID_DECIDUOUS_TREE_JSON: &str = r#"{
        "schema_version": 1,
        "id": "deciduous_tree",
        "display_name": "Deciduous Tree",
        "entity_type": "static",
        "sprite": {
            "path": "sprites/world/static/deciduous-tree.png",
            "render_size": [192.0, 192.0],
            "y_sort_offset": -76.0
        },
        "collider": {
            "shape": "aabb",
            "offset": [0.0, -76.0],
            "size": [44.0, 24.0],
            "solid": true
        },
        "tags": ["flora", "tree", "harvestable_wood"]
    }"#;

    #[test]
    fn deserializes_and_roundtrips_valid_static_entity() {
        let def = EntityDefinition::from_json_str(VALID_DECIDUOUS_TREE_JSON)
            .expect("valid static entity should deserialize");

        assert_eq!(def.schema_version, 1);
        assert_eq!(def.id, "deciduous_tree");
        assert_eq!(def.display_name, "Deciduous Tree");
        assert_eq!(def.entity_type, EntityType::Static);
        assert_eq!(
            def.sprite,
            SpriteSpec {
                path: "sprites/world/static/deciduous-tree.png".to_string(),
                render_size: [192.0, 192.0],
                y_sort_offset: -76.0,
                region: None,
            }
        );
        assert_eq!(
            def.collider,
            Some(ColliderSpec {
                shape: ColliderShape::Aabb,
                offset: [0.0, -76.0],
                size: [44.0, 24.0],
                solid: true,
            })
        );
        assert_eq!(def.tags, vec!["flora", "tree", "harvestable_wood"]);

        let serialized = def
            .to_json_string_pretty()
            .expect("entity should serialize cleanly");
        assert!(!serialized.contains("\"region\""));

        let reparsed = EntityDefinition::from_json_str(&serialized)
            .expect("serialized entity should deserialize cleanly");
        assert_eq!(def, reparsed);
    }

    #[test]
    fn roundtrips_packed_atlas_sprite_region() {
        let json = r#"{
            "schema_version": 1,
            "id": "deciduous_tree",
            "display_name": "Deciduous Tree",
            "entity_type": "static",
            "sprite": {
                "path": "sprites/world/packed_world_atlas.png",
                "render_size": [192.0, 192.0],
                "y_sort_offset": -76.0,
                "region": [128, 256, 512, 512]
            }
        }"#;

        let def = EntityDefinition::from_json_str(json)
            .expect("entity with sprite region should deserialize");

        assert_eq!(def.sprite.region, Some([128, 256, 512, 512]));

        let serialized = def.to_json_string_pretty().expect("should serialize");
        let reparsed = EntityDefinition::from_json_str(&serialized).expect("should reparse");
        assert_eq!(def, reparsed);
    }

    #[test]
    fn handles_explicit_null_collider_and_omitted_optional_fields() {
        let json = r#"{
            "schema_version": 1,
            "id": "wildflower_patch",
            "display_name": "Wildflower Patch",
            "entity_type": "static",
            "sprite": {
                "path": "sprites/world/static/wildflower.png",
                "render_size": [32.0, 32.0]
            },
            "collider": null
        }"#;

        let def = EntityDefinition::from_json_str(json)
            .expect("entity with collider: null should deserialize");

        assert_eq!(def.collider, None);
        assert_eq!(def.sprite.y_sort_offset, 0.0);
        assert_eq!(def.sprite.region, None);
        assert!(def.tags.is_empty());
    }

    #[test]
    fn returns_parse_error_for_malformed_json() {
        let malformed = r#"{ "schema_version": 1, "id": "broken" "#;

        let err = EntityDefinition::from_json_str(malformed)
            .expect_err("malformed JSON should return an error");

        assert!(matches!(err, EntitySchemaError::Parse(_)));
        assert!(err.to_string().contains("Failed to parse entity JSON"));
    }

    #[test]
    fn returns_version_error_for_unsupported_schema_version() {
        let future_version_json = r#"{
            "schema_version": 99,
            "id": "future_rock",
            "display_name": "Future Rock",
            "entity_type": "static",
            "sprite": {
                "path": "sprites/world/static/rock.png",
                "render_size": [32.0, 32.0]
            }
        }"#;

        let err = EntityDefinition::from_json_str(future_version_json)
            .expect_err("unsupported schema_version should return an error");

        assert!(matches!(
            err,
            EntitySchemaError::UnsupportedSchemaVersion {
                found: 99,
                expected: SUPPORTED_SCHEMA_VERSION
            }
        ));
        assert!(err
            .to_string()
            .contains("Unsupported entity schema_version 99"));
    }
}
