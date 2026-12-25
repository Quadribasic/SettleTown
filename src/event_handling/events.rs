use bevy::prelude::*;
use std::any::Any;
use std::fmt::Debug;

pub enum ShortcutableEvent {
    FileOpenRequested(FileOpenRequestedEvent),
}

/// An action that can be triggered in an application, such as requesting a file be opened.
pub trait Triggerable: Send + Sync + 'static + Debug {
    /// Executes the action (e.g., sends an event) using Bevy Commands.
    fn trigger(&self, commands: &mut Commands);

    /// Provides a way to clone the trait object.
    fn clone_box(&self) -> Box<dyn Triggerable>;

    fn is_event(&self, event: &ShortcutableEvent) -> bool;
}

// Make `Box<dyn Triggerable>` itself cloneable, leveraging `clone_box`.
impl Clone for Box<dyn Triggerable> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

impl<E> Triggerable for E
where
    E: Event<Traversal = ()> + Clone + 'static + Debug + Any, // Add Any to trait bounds
{
    fn trigger(&self, commands: &mut Commands) {
        commands.send_event(self.clone()); // Send a clone of this event
    }

    fn clone_box(&self) -> Box<dyn Triggerable> {
        Box::new(self.clone())
    }

    fn is_event(&self, event: &ShortcutableEvent) -> bool {
        match event {
            ShortcutableEvent::FileOpenRequested(x) => {
                // Downcast using Any
                if let Some(file_open_event) =
                    (self as &dyn Any).downcast_ref::<FileOpenRequestedEvent>()
                {
                    // Check if the event matches the FileOpenRequestedEvent
                    if file_open_event == x {
                        return true;
                    }
                }
                false
            }
        }
    }
}

/// An event that is emitted when an entity is loaded in the editor.
#[derive(Debug, Event)]
#[allow(dead_code)]
pub struct EntityLoadedEvent;

// Editor Events
/// An event that is emitted when a file is requested to be opened in the editor. This should
/// launch the file open dialog.
#[derive(Debug, Event, Clone, PartialEq, Eq, Hash)]
pub struct FileOpenRequestedEvent;

#[allow(dead_code)]
pub fn listen_for_file_open_requested(
    mut file_open_requested_events: EventReader<FileOpenRequestedEvent>,
) {
    for event in file_open_requested_events.read() {
        info!("File open requested: {:?}", event);
    }
}
