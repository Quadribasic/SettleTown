use bevy::{
    ecs::{bundle::Bundle, component::Component},
    prelude::{InheritedVisibility, Transform, ViewVisibility, Visibility},
    sprite::Sprite,
    transform::components::GlobalTransform,
};

pub const SPRITE_FRAMES_PER_ROW: usize = 8;

#[derive(Clone, Component, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    North = 0,
    West = 1,
    #[default]
    South = 2,
    East = 3,
}

impl From<Direction> for usize {
    fn from(val: Direction) -> Self {
        val as usize
    }
}

impl Direction {
    pub fn to_row(&self) -> usize {
        match self {
            Direction::West => 0,  // Row 0: Facing left
            Direction::East => 1,  // Row 1: Facing right
            Direction::South => 2, // Row 2: Facing forward (camera)
            Direction::North => 3, // Row 3: Facing backward (away)
        }
    }
}

/// Specifies the direction an entity is facing (given that the entity _can_ face more than one
/// direction). This is designed for the player character and NPCs, but can be used for any sprites
/// that have multiple directions it can face.
#[derive(Bundle, Clone, Debug, Default)]
pub struct DirectionalSpriteBundle {
    /// Specifies the rendering properties of the sprite, such as color tint and flip.
    pub sprite: Sprite,
    /// The local transform of the sprite, relative to its parent.
    pub transform: Transform,
    /// The absolute transform of the sprite. This should generally not be written to directly.
    pub global_transform: GlobalTransform,
    /// User indication of whether an entity is visible
    pub visibility: Visibility,
    /// Inherited visibility of an entity.
    pub inherited_visibility: InheritedVisibility,
    /// Algorithmically-computed indication of whether an entity is visible and should be extracted
    /// for rendering
    pub view_visibility: ViewVisibility,
    /// The direction the sprite is facing
    pub facing: Direction,
}

impl DirectionalSpriteBundle {
    pub fn new(sprite: Sprite, transform: Transform, facing: Direction) -> Self {
        Self {
            sprite,
            transform,
            facing,
            ..Default::default()
        }
    }
}

/// Marker struct for any directional sprite.
#[derive(Component, Debug)]
pub struct DirectionalSprite;

// A sprite that doesn't animate with the parent entity to which it is attached. Thus, there are
// only four different frames to the texture atlas: the four cardinal directions.
// pub type NonAnimatedApparelSpriteBundle = DirectionalSpriteBundle;

// impl From<NonAnimatedApparel> for NonAnimatedApparelSpriteBundle {
//     fn from(value: NonAnimatedApparel) -> Self {
//         Self {
//             sprite: Sprite::default(),
//             facing: Direction::default(),
//             texture: value.texture,
//             transform: Transform::from_scale(Vec3::splat(1.0)).with_translation(Vec3::new(
//                 value.offset.x,
//                 value.offset.y,
//                 2.0,
//             )),
//             global_transform: GlobalTransform::default(),
//             visibility: Visibility::default(),
//             inherited_visibility: InheritedVisibility::default(),
//             view_visibility: ViewVisibility::default(),
//             atlas: TextureAtlas {
//                 layout: value.texture_atlas_layout,
//                 index: 3,
//             },
//         }
//     }
// }

// impl From<&NonAnimatedApparel> for NonAnimatedApparelSpriteBundle {
//     fn from(value: &NonAnimatedApparel) -> Self {
//         Self {
//             sprite: Sprite::default(),
//             facing: Direction::default(),
//             texture: value.texture.clone(),
//             transform: Transform::from_scale(Vec3::splat(1.0)).with_translation(Vec3::new(
//                 value.offset.x,
//                 value.offset.y,
//                 2.0,
//             )),
//             global_transform: GlobalTransform::default(),
//             visibility: Visibility::default(),
//             inherited_visibility: InheritedVisibility::default(),
//             view_visibility: ViewVisibility::default(),
//             atlas: TextureAtlas {
//                 layout: value.texture_atlas_layout.clone(),
//                 index: 3,
//             },
//         }
//     }
// }

// #[derive(Component)]
// pub struct Apparel;

// #[derive(Clone, Debug)]
// pub struct NonAnimatedApparel {
//     /// The vertical and horizontal offset of the sprite from the center of the parent
//     pub offset: Vec2,

//     /// The image representing the sprite in the game
//     pub texture: Handle<Image>,

//     /// The `TextureAtlasLayout` that defines how the different images within the image file
// should     /// be interpreted as a texture atlas.
//     pub texture_atlas_layout: Handle<TextureAtlasLayout>,

//     /// The Entity for which this apparel is attached
//     pub parent_id: Entity,
// }

// impl NonAnimatedApparel {
//     pub fn new(
//         parent: Entity,
//         offset: Vec2,
//         texture: Handle<Image>,
//         texture_atlas_layout: Handle<TextureAtlasLayout>,
//     ) -> Self {
//         NonAnimatedApparel {
//             offset: offset,
//             parent_id: parent,
//             texture: texture,
//             texture_atlas_layout: texture_atlas_layout,
//         }
//     }

//     pub fn spawn(&self, mut commands: Commands) {
//         let hat_bundle = (Apparel, NonAnimatedApparelSpriteBundle::from(self));
//         commands.spawn(hat_bundle).set_parent(self.parent_id);
//     }
// }
