use std::time::Duration;

use bevy::{
    prelude::Component,
    time::{Timer, TimerMode},
};

#[derive(Component, Debug, Clone)]
pub struct AnimationConfig {
    pub idle_sprite_index: usize,
    pub first_sprite_index: usize,
    pub last_sprite_index: usize,
    pub fps: u8,
    pub frame_timer: Timer,
    pub should_run_animation: bool,
}

impl AnimationConfig {
    pub fn new(first_frame: usize, last_frame: usize, fps: u8) -> Self {
        Self {
            idle_sprite_index: first_frame,
            first_sprite_index: first_frame,
            last_sprite_index: last_frame,
            fps,
            frame_timer: Self::timer_from_fps(fps),
            should_run_animation: false,
        }
    }

    pub fn with_idle(mut self, idle_frame: usize) -> Self {
        self.idle_sprite_index = idle_frame;
        self
    }

    pub fn timer_from_fps(fps: u8) -> Timer {
        Timer::new(Duration::from_secs_f32(1.0 / (fps as f32)), TimerMode::Once)
    }
}
