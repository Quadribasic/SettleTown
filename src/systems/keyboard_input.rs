/// A generic keyboard input system that emits events when keys are pressed.
use bevy::prelude::*;

use crate::resources::config::SettleTownKeyboardMapping;

#[allow(dead_code)]
pub fn emit_event_on_keyboard_press(
    first_modifier: Option<KeyCode>,
    second_modifier: Option<KeyCode>,
    key: KeyCode,
) {
    if let Some(first_mod) = first_modifier {
        if let Some(_second_mod) = second_modifier {
        } else {
            info!("Keyboard shortcut registered: {:?} + {:?}", first_mod, key);
        }
    } else {
        info!("Keyboard shortcut registered: {:?}", key);
    }
}

pub fn handle_key(
    mut commands: Commands,
    keyboard_input: Res<ButtonInput<KeyCode>>,
    keyboard_mapping: Res<SettleTownKeyboardMapping>,
    // event_writer: EventWriter<dyn Event<Traversal = ()>>,
) {
    for key_mapping in keyboard_mapping.key_mappings.iter() {
        if let Some(first_modifiers) = &key_mapping.first_modifiers {
            if let Some(second_modifiers) = &key_mapping.second_modifiers {
                // Both sets of modifiers are present, so let's check them against what was pressed.
                for first_modifier in first_modifiers {
                    for second_modifier in second_modifiers {
                        if keyboard_input.pressed(*first_modifier)
                            && keyboard_input.pressed(*second_modifier)
                            && keyboard_input.just_pressed(key_mapping.key)
                        {
                            // info!(
                            //     "Keyboard shortcut seen: {:?} + {:?} + {:?}",
                            //     first_modifier, second_modifier, key_mapping.key
                            // );

                            key_mapping.event_trigger.trigger(&mut commands);
                        }
                        // emit_event_on_keyboard_press(
                        //     Some(*first_modifier),
                        //     Some(*second_modifier),
                        //     key_mapping.key,
                        // );
                    }
                }
            } else {
                // Only one set of modifiers is present, so let's check that against what
                // was pressed.
                for first_modifier in first_modifiers {
                    if keyboard_input.pressed(*first_modifier)
                        && keyboard_input.just_pressed(key_mapping.key)
                    {
                        // info!(
                        //     "Keyboard shortcut seen: {:?} + {:?}",
                        //     first_modifier, key_mapping.key
                        // );

                        key_mapping.event_trigger.trigger(&mut commands);
                    }
                    // emit_event_on_keyboard_press(Some(*first_modifier), None, key_mapping.key);
                }
            }
        } else if keyboard_input.just_pressed(key_mapping.key) {
            // No modifiers, just the key
            // info!("Keyboard shortcut seen: {:?}", key_mapping.key);
            key_mapping.event_trigger.trigger(&mut commands);
        }
    }
}
