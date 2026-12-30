use std::path::{Path, PathBuf};

use bevy::{
    diagnostic::{FrameCount, FrameTimeDiagnosticsPlugin, LogDiagnosticsPlugin},
    input::mouse::{MouseScrollUnit, MouseWheel},
    prelude::*,
    render::camera::{Camera, Viewport},
    window::{PresentMode, PrimaryWindow, WindowTheme},
};

use bevy_egui::{egui, EguiContextPass, EguiContexts, EguiPlugin};
use clap::Parser;

use settle_town::{
    entities::{
        schema::{
            ColliderShape, ColliderSpec, EntityDefinition, EntityType, SpriteSpec,
            ENTITY_FILE_EXTENSION, SUPPORTED_SCHEMA_VERSION,
        },
        EntityAssetPlugin,
    },
    event_handling::events::FileOpenRequestedEvent,
    resources::config::{KeyMapping, SettleTownKeyboardMapping},
    systems::keyboard_input::handle_key,
};

struct MainThreadMarker;

/// Command-line arguments for the SettleTown entity editor binary.
#[derive(Parser, Debug)]
#[command(
    author,
    version,
    about = "SettleTown Entity Editor",
    long_about = "An entity editor for SettleTown."
)]
struct Args {
    /// Output exported entity metadata JSON to stdout in addition to saving.
    #[arg(long)]
    output_json: bool,
}

/// Margin between UI elements.
const MARGIN: Val = Val::Px(12.);

pub const DEFAULT_RES_WIDTH: f32 = 1024.0;
pub const DEFAULT_RES_HEIGHT: f32 = 680.0;

const MIN_ZOOM_SCALE: f32 = 0.1; // 1000% zoom in
const MAX_ZOOM_SCALE: f32 = 10.0; // 10% zoom out
const KEYBOARD_ZOOM_FACTOR: f32 = 1.15;
#[derive(Event)]
struct FileSaveRequestedEvent {
    force_dialog: bool,
}

#[derive(Component)]
pub struct EntityCamera;

#[derive(Component)]
struct EmptyStateUi;

#[derive(Component)]
struct PreviewSprite;

pub struct EditableEntity {
    pub definition: EntityDefinition,
    pub save_path: Option<PathBuf>,
    pub tags_input: String,
    pub loaded_sprite_path: String,
}

impl EditableEntity {
    fn from_definition(definition: EntityDefinition, save_path: Option<PathBuf>) -> Self {
        let tags_input = definition.tags.join(", ");
        Self {
            definition,
            save_path,
            tags_input,
            loaded_sprite_path: String::new(),
        }
    }
}

#[derive(Resource, Default)]
pub struct EditorState {
    pub output_json: bool,
    pub current: Option<EditableEntity>,
    pub status_message: Option<String>,
    pub error_message: Option<String>,
}

fn main() {
    let args = Args::parse();

    let mut app = App::new();

    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "SettleTown Entity Editor".into(),
                name: Some("quadribasic.com".into()),
                resolution: (DEFAULT_RES_WIDTH, DEFAULT_RES_HEIGHT).into(),
                present_mode: PresentMode::AutoVsync,
                fit_canvas_to_parent: true,
                prevent_default_event_handling: false,
                window_theme: Some(WindowTheme::Dark),
                enabled_buttons: bevy::window::EnabledButtons {
                    maximize: true,
                    ..Default::default()
                },
                visible: false,
                ..default()
            }),
            ..default()
        }),
        LogDiagnosticsPlugin::default(),
        FrameTimeDiagnosticsPlugin::default(),
        EguiPlugin {
            enable_multipass_for_primary_context: true,
        },
        EntityAssetPlugin,
    ));

    // Register Cmd+O keyboard shortcut
    let mut keyboard_mapping = SettleTownKeyboardMapping::new();
    keyboard_mapping.add_mapping(KeyMapping {
        key: KeyCode::KeyO,
        first_modifiers: Some(vec![KeyCode::SuperLeft, KeyCode::SuperRight]),
        second_modifiers: None,
        event_trigger: Box::new(FileOpenRequestedEvent),
    });

    app.insert_resource(keyboard_mapping);
    app.insert_resource(EditorState {
        output_json: args.output_json,
        ..default()
    });
    app.insert_non_send_resource(MainThreadMarker);

    app.add_systems(Startup, setup_system);
    app.add_systems(EguiContextPass, initialize_ui);
    app.add_event::<FileOpenRequestedEvent>();
    app.add_event::<FileSaveRequestedEvent>();

    app.add_systems(
        Update,
        (
            handle_key,
            listen_for_file_open_requested,
            handle_file_save_requested,
            handle_viewport_zoom,
            sync_preview_sprite,
            draw_editor_overlays,
            make_visible,
        ),
    );

    app.run();
}

fn make_visible(mut window: Single<&mut Window>, frames: Res<FrameCount>) {
    if frames.0 == 3 {
        window.visible = true;
    }
}

fn setup_system(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    keyboard_mapping: Res<SettleTownKeyboardMapping>,
) {
    commands.spawn((Camera2d, EntityCamera));

    let bold_font = asset_server.load("fonts/Montserrat-Bold.ttf");
    let regular_font = asset_server.load("fonts/Montserrat-Regular.ttf");
    let text_font_heading = TextFont {
        font: bold_font,
        font_size: 25.0,
        ..default()
    };
    let text_font_regular = TextFont {
        font: regular_font,
        font_size: 18.0,
        ..default()
    };

    let shortcut_for_load_file = keyboard_mapping
        .get_shortcut_for_event(
            &settle_town::event_handling::events::ShortcutableEvent::FileOpenRequested(
                FileOpenRequestedEvent,
            ),
        )
        .unwrap_or_else(|| "CMD+O".to_string());

    let subtitle = format!(
        "Open a .png sprite or .entity.json file with {} (or use the left panel).",
        shortcut_for_load_file
    );

    commands
        .spawn((
            EmptyStateUi,
            Node {
                width: Val::Percent(100.),
                height: Val::Percent(100.),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                padding: UiRect::all(MARGIN),
                row_gap: MARGIN,
                ..Default::default()
            },
        ))
        .with_children(|builder| {
            spawn_nested_text_bundle(
                builder,
                text_font_heading,
                UiRect::right(MARGIN),
                JustifyText::Center,
                "No Entity Loaded",
            );
            spawn_nested_text_bundle(
                builder,
                text_font_regular,
                UiRect::right(MARGIN),
                JustifyText::Center,
                &subtitle,
            );
        });
}

fn spawn_nested_text_bundle(
    builder: &mut ChildSpawnerCommands,
    font: TextFont,
    margin: UiRect,
    text_justification: JustifyText,
    text: &str,
) {
    builder
        .spawn(Node {
            margin,
            padding: UiRect::axes(Val::Px(5.), Val::Px(1.)),
            width: Val::Percent(100.),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|builder| {
            builder.spawn((
                Text::new(text),
                font,
                TextColor::WHITE,
                TextLayout::new_with_justify(text_justification),
            ));
        });
}

fn initialize_ui(
    mut contexts: EguiContexts,
    mut camera: Single<&mut Camera, With<EntityCamera>>,
    window: Single<&mut Window, With<PrimaryWindow>>,
    mut state: ResMut<EditorState>,
    mut open_events: EventWriter<FileOpenRequestedEvent>,
    mut save_events: EventWriter<FileSaveRequestedEvent>,
) {
    let ctx = contexts.ctx_mut();

    let mut left = egui::SidePanel::left("Entity Options")
        .default_width(300.0)
        .min_width(240.0)
        .resizable(true)
        .show(ctx, |ui| {
            ui.heading("Entity Editor");
            ui.horizontal(|ui| {
                if ui.button("Open... (Cmd+O)").clicked() {
                    open_events.write(FileOpenRequestedEvent);
                }
                if ui.button("New Blank").clicked() {
                    state.current = Some(EditableEntity::from_definition(
                        default_entity_definition("new_entity", "New Entity", ""),
                        None,
                    ));
                    state.status_message = Some("Created new blank entity.".into());
                    state.error_message = None;
                }
            });

            if state.output_json {
                ui.small("CLI --output-json enabled (exports also print to stdout)");
            }

            ui.separator();

            if let Some(err) = &state.error_message {
                ui.colored_label(egui::Color32::from_rgb(240, 90, 90), err);
                ui.separator();
            } else if let Some(msg) = &state.status_message {
                ui.colored_label(egui::Color32::from_rgb(100, 210, 120), msg);
                ui.separator();
            }

            let mut save_requested = false;
            let mut save_as_requested = false;

            egui::ScrollArea::vertical().show(ui, |ui| {
                let Some(editable) = state.current.as_mut() else {
                    ui.label("No entity loaded.");
                    return;
                };

                let def = &mut editable.definition;

                ui.collapsing("Identity", |ui| {
                    ui.horizontal(|ui| {
                        ui.label("ID:");
                        ui.text_edit_singleline(&mut def.id);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Name:");
                        ui.text_edit_singleline(&mut def.display_name);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Type:");
                        egui::ComboBox::from_id_salt("entity_type_combo")
                            .selected_text(match def.entity_type {
                                EntityType::Static => "Static",
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut def.entity_type,
                                    EntityType::Static,
                                    "Static",
                                );
                            });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Tags:");
                        if ui.text_edit_singleline(&mut editable.tags_input).changed() {
                            def.tags = editable
                                .tags_input
                                .split(',')
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect();
                        }
                    });
                });

                ui.separator();

                ui.collapsing("Sprite", |ui| {
                    ui.label("Asset Path (relative to assets/):");
                    ui.text_edit_singleline(&mut def.sprite.path);

                    ui.horizontal(|ui| {
                        ui.label("Render Size:");
                        ui.add(
                            egui::DragValue::new(&mut def.sprite.render_size[0])
                                .prefix("W: ")
                                .speed(1.0)
                                .range(1.0..=4096.0),
                        );
                        ui.add(
                            egui::DragValue::new(&mut def.sprite.render_size[1])
                                .prefix("H: ")
                                .speed(1.0)
                                .range(1.0..=4096.0),
                        );
                    });

                    ui.horizontal(|ui| {
                        ui.label("Y-Sort Offset:");
                        ui.add(
                            egui::DragValue::new(&mut def.sprite.y_sort_offset)
                                .speed(0.5)
                                .suffix(" px"),
                        );
                    });
                });

                ui.separator();

                ui.collapsing("Collider (AABB)", |ui| {
                    let mut has_collider = def.collider.is_some();
                    if ui.checkbox(&mut has_collider, "Enable Collider").changed() {
                        if has_collider {
                            def.collider = Some(ColliderSpec {
                                shape: ColliderShape::Aabb,
                                offset: [0.0, 0.0],
                                size: [32.0, 16.0],
                                solid: true,
                            });
                        } else {
                            def.collider = None;
                        }
                    }

                    if let Some(collider) = def.collider.as_mut() {
                        ui.horizontal(|ui| {
                            ui.label("Offset:");
                            ui.add(
                                egui::DragValue::new(&mut collider.offset[0])
                                    .prefix("X: ")
                                    .speed(0.5),
                            );
                            ui.add(
                                egui::DragValue::new(&mut collider.offset[1])
                                    .prefix("Y: ")
                                    .speed(0.5),
                            );
                        });

                        ui.horizontal(|ui| {
                            ui.label("Size:");
                            ui.add(
                                egui::DragValue::new(&mut collider.size[0])
                                    .prefix("W: ")
                                    .speed(0.5)
                                    .range(1.0..=4096.0),
                            );
                            ui.add(
                                egui::DragValue::new(&mut collider.size[1])
                                    .prefix("H: ")
                                    .speed(0.5)
                                    .range(1.0..=4096.0),
                            );
                        });

                        ui.checkbox(&mut collider.solid, "Solid (blocks movement)");
                    }
                });

                ui.separator();

                ui.horizontal(|ui| {
                    if ui.button("Save / Export JSON").clicked() {
                        save_requested = true;
                    }
                    if ui.button("Save As...").clicked() {
                        save_as_requested = true;
                    }
                });

                if let Some(path) = &editable.save_path {
                    ui.small(format!("Target: {}", path.display()));
                }
            });

            if save_requested {
                save_events.write(FileSaveRequestedEvent {
                    force_dialog: false,
                });
            } else if save_as_requested {
                save_events.write(FileSaveRequestedEvent { force_dialog: true });
            }
        })
        .response
        .rect
        .width();

    // Scale from logical units to physical units and clamp to avoid underflow
    left *= window.scale_factor();
    let pos_x = (left as u32).min(window.physical_width().saturating_sub(1));
    let pos = UVec2::new(pos_x, 0);
    let size = UVec2::new(
        window.physical_width().saturating_sub(pos_x).max(1),
        window.physical_height().max(1),
    );
    camera.viewport = Some(Viewport {
        physical_position: pos,
        physical_size: size,
        ..default()
    });
}

fn handle_viewport_zoom(
    mut contexts: EguiContexts,
    mut scroll_events: EventReader<MouseWheel>,
    keys: Res<ButtonInput<KeyCode>>,
    mut projection: Single<&mut Projection, With<EntityCamera>>,
) {
    let Projection::Orthographic(ortho) = projection.as_mut() else {
        return;
    };

    let ctx = contexts.ctx_mut();
    let mut zoom_multiplier = 1.0_f32;

    // 1. Mouse wheel / trackpad scroll (only when pointer is over the 2D viewport)
    if !ctx.is_pointer_over_area() {
        for event in scroll_events.read() {
            let delta = match event.unit {
                MouseScrollUnit::Line => event.y * 0.12,
                MouseScrollUnit::Pixel => event.y * 0.004,
            };
            // Positive scroll = zoom in (decrease ortho.scale)
            zoom_multiplier *= (1.0 - delta).clamp(0.5, 1.5);
        }
    } else {
        scroll_events.clear();
    }

    // 2. Keyboard shortcuts: Cmd + / Cmd - / Cmd 0
    let cmd_held = keys.any_pressed([KeyCode::SuperLeft, KeyCode::SuperRight]);
    if cmd_held {
        if keys.just_pressed(KeyCode::Equal) || keys.just_pressed(KeyCode::NumpadAdd) {
            zoom_multiplier /= KEYBOARD_ZOOM_FACTOR;
        }
        if keys.just_pressed(KeyCode::Minus) || keys.just_pressed(KeyCode::NumpadSubtract) {
            zoom_multiplier *= KEYBOARD_ZOOM_FACTOR;
        }
        if keys.just_pressed(KeyCode::Digit0) || keys.just_pressed(KeyCode::Numpad0) {
            ortho.scale = 1.0;
            return;
        }
    }

    if (zoom_multiplier - 1.0).abs() > f32::EPSILON {
        ortho.scale = (ortho.scale * zoom_multiplier).clamp(MIN_ZOOM_SCALE, MAX_ZOOM_SCALE);
    }
}

fn handle_file_save_requested(
    mut save_events: EventReader<FileSaveRequestedEvent>,
    mut state: ResMut<EditorState>,
    _main_thread: NonSend<MainThreadMarker>,
) {
    if let Some(event) = save_events.read().next() {
        export_current_entity(&mut state, event.force_dialog);
    }
}

fn listen_for_file_open_requested(
    mut file_open_requested_events: EventReader<FileOpenRequestedEvent>,
    mut state: ResMut<EditorState>,
    _main_thread: NonSend<MainThreadMarker>,
) {
    if file_open_requested_events.read().next().is_none() {
        return;
    }

    // Note: macOS file dialogs filter on the final extension, so "json" covers ".entity.json".
    let picked = rfd::FileDialog::new()
        .set_title("Open Entity JSON or Sprite PNG")
        .add_filter("Entity JSON or PNG", &["json", "png"])
        .pick_file();

    let Some(path) = picked else {
        return;
    };

    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();

    if filename.ends_with(&format!(".{ENTITY_FILE_EXTENSION}"))
        || path.extension().is_some_and(|e| e == "json")
    {
        match std::fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))
            .and_then(|contents| {
                EntityDefinition::from_json_str(&contents).map_err(|e| e.to_string())
            }) {
            Ok(definition) => {
                info!("Loaded entity definition from {:?}", path);
                state.current = Some(EditableEntity::from_definition(definition, Some(path)));
                state.status_message = Some("Loaded .entity.json".into());
                state.error_message = None;
            }
            Err(err) => {
                error!("{err}");
                state.error_message = Some(err);
            }
        }
    } else if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unnamed_entity");
        let id = stem.to_lowercase().replace(['-', ' '], "_");
        let display_name = stem
            .split(['-', '_'])
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut chars = w.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");

        let asset_rel_path = normalize_asset_path(&path);
        let default_save_path = path.with_file_name(format!("{stem}.{ENTITY_FILE_EXTENSION}"));

        let definition = default_entity_definition(&id, &display_name, &asset_rel_path);
        info!("Created draft entity definition from sprite {:?}", path);

        state.current = Some(EditableEntity::from_definition(
            definition,
            Some(default_save_path),
        ));
        state.status_message = Some("Loaded sprite with default metadata.".into());
        state.error_message = None;
    } else {
        state.error_message = Some(format!(
            "Unsupported file type: {} (expected .entity.json or .png)",
            path.display()
        ));
    }
}

fn sync_preview_sprite(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut state: ResMut<EditorState>,
    empty_ui: Query<Entity, With<EmptyStateUi>>,
    mut preview_query: Query<(Entity, &mut Sprite), With<PreviewSprite>>,
) {
    let Some(editable) = state.current.as_mut() else {
        return;
    };

    // Despawn "No Entity Loaded" overlay once an entity is active
    for entity in empty_ui.iter() {
        commands.entity(entity).despawn();
    }

    let desired_size = Some(Vec2::from_array(editable.definition.sprite.render_size));
    let desired_rect = editable
        .definition
        .sprite
        .region
        .map(|[x, y, w, h]| Rect::new(x as f32, y as f32, (x + w) as f32, (y + h) as f32));

    let sprite_path = editable.definition.sprite.path.clone();

    if let Ok((_entity, mut sprite)) = preview_query.single_mut() {
        sprite.custom_size = desired_size;
        sprite.rect = desired_rect;

        if editable.loaded_sprite_path != sprite_path && !sprite_path.trim().is_empty() {
            sprite.image = asset_server.load(sprite_path.clone());
            editable.loaded_sprite_path = sprite_path;
        }
    } else {
        let mut sprite = if sprite_path.trim().is_empty() {
            Sprite::default()
        } else {
            editable.loaded_sprite_path = sprite_path.clone();
            Sprite::from_image(asset_server.load(sprite_path))
        };
        sprite.custom_size = desired_size;
        sprite.rect = desired_rect;

        commands.spawn((
            PreviewSprite,
            sprite,
            Transform::from_translation(Vec3::ZERO),
        ));
    }
}

fn draw_editor_overlays(mut gizmos: Gizmos, state: Res<EditorState>) {
    let Some(editable) = &state.current else {
        return;
    };

    let def = &editable.definition;
    let render_size = Vec2::from_array(def.sprite.render_size);

    // 1. Sprite render bounds (subtle gray outline)
    gizmos.rect_2d(Vec2::ZERO, render_size, Color::srgba(0.75, 0.75, 0.75, 0.6));

    // 2. Y-sort ground contact line (magenta)
    let half_w = render_size.x * 0.5;
    let y_sort = def.sprite.y_sort_offset;
    gizmos.line_2d(
        Vec2::new(-half_w, y_sort),
        Vec2::new(half_w, y_sort),
        Color::srgb(1.0, 0.2, 0.8),
    );

    // 3. Collider AABB overlay (green = solid, yellow = non-solid trigger)
    if let Some(collider) = &def.collider {
        let center = Vec2::from_array(collider.offset);
        let size = Vec2::from_array(collider.size);
        let color = if collider.solid {
            Color::srgb(0.0, 1.0, 0.0)
        } else {
            Color::srgb(1.0, 0.85, 0.0)
        };
        gizmos.rect_2d(center, size, color);
    }
}

fn export_current_entity(state: &mut EditorState, force_dialog: bool) {
    let output_json = state.output_json;
    let Some(editable) = state.current.as_mut() else {
        return;
    };

    if let Err(err) = editable.definition.validate() {
        state.error_message = Some(err.to_string());
        return;
    }

    let json = match editable.definition.to_json_string_pretty() {
        Ok(j) => j,
        Err(err) => {
            state.error_message = Some(format!("Failed to serialize JSON: {err}"));
            return;
        }
    };

    let target_path = if force_dialog || editable.save_path.is_none() {
        let suggested_name = format!("{}.{ENTITY_FILE_EXTENSION}", editable.definition.id);
        let picked = rfd::FileDialog::new()
            .set_title("Export Entity JSON")
            .set_file_name(&suggested_name)
            .add_filter("Entity JSON", &["json"])
            .save_file();

        let Some(mut chosen) = picked else {
            return;
        };

        // Ensure the .entity.json double extension is preserved
        let file_name = chosen
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        if !file_name.ends_with(&format!(".{ENTITY_FILE_EXTENSION}")) {
            let stem = file_name.trim_end_matches(".json");
            chosen.set_file_name(format!("{stem}.{ENTITY_FILE_EXTENSION}"));
        }
        chosen
    } else {
        editable.save_path.clone().unwrap()
    };

    match std::fs::write(&target_path, format!("{json}\n")) {
        Ok(()) => {
            info!("Exported entity JSON to {:?}", target_path);
            if output_json {
                println!("{json}");
            }
            editable.save_path = Some(target_path.clone());
            state.status_message = Some(format!("Saved to {}", target_path.display()));
            state.error_message = None;
        }
        Err(err) => {
            state.error_message = Some(format!("Failed to write {}: {err}", target_path.display()));
        }
    }
}

fn default_entity_definition(id: &str, display_name: &str, sprite_path: &str) -> EntityDefinition {
    EntityDefinition {
        schema_version: SUPPORTED_SCHEMA_VERSION,
        id: id.to_string(),
        display_name: display_name.to_string(),
        entity_type: EntityType::Static,
        sprite: SpriteSpec {
            path: sprite_path.to_string(),
            render_size: [64.0, 64.0],
            y_sort_offset: 0.0,
            region: None,
        },
        collider: Some(ColliderSpec {
            shape: ColliderShape::Aabb,
            offset: [0.0, -16.0],
            size: [32.0, 16.0],
            solid: true,
        }),
        tags: Vec::new(),
    }
}

/// Strips the leading `<workspace>/assets/` prefix when opening a file inside `assets/`
/// so `sprite.path` is directly consumable by Bevy's `AssetServer`.
fn normalize_asset_path(path: &Path) -> String {
    if let Ok(cwd) = std::env::current_dir() {
        let assets_dir = cwd.join("assets");
        if let Ok(stripped) = path.strip_prefix(&assets_dir) {
            return stripped.to_string_lossy().replace('\\', "/");
        }
    }
    path.to_string_lossy().replace('\\', "/")
}
