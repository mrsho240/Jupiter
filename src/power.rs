//! ลดการใช้ CPU และการ์ดจอ: วาดภาพใหม่ถี่เฉพาะตอนที่มีอะไรขยับ

use crate::playback::ModelAnimation;
use crate::thumbnails::Thumbnails;
use crate::{Library, OrbitCamera, Viewing};
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::winit::{UpdateMode, WinitSettings};
use bevy_egui::egui::{Event, Modifiers};
use bevy_egui::EguiInput;
use std::time::Duration;

pub fn update(
    mut settings: ResMut<WinitSettings>,
    mut last_active: Local<Option<Instant>>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    library: Res<Library>,
    thumbnails: Res<Thumbnails>,
    viewing: Res<Viewing>,
    animation: ModelAnimation,
    camera: Single<&Camera, With<OrbitCamera>>,
) {
    let input = motion.delta != Vec2::ZERO
        || scroll.delta != Vec2::ZERO
        || keys.get_pressed().len() > 0
        || buttons.get_pressed().len() > 0;
    let loading = viewing.path.is_some() && viewing.error.is_none() && animation.is_empty();
    let playing = camera.is_active && animation.iter().any(|animation| animation.playing);
    let working = library.scanning || library.choosing || thumbnails.busy();
    if input || loading || playing || working {
        *last_active = Some(Instant::now());
    }
    // ทำงานต่ออีกหนึ่งวินาทีหลังหยุดขยับ ให้ปุ่มและคำแนะนำแสดงผลจบก่อน
    let active = last_active.is_none_or(|time| time.elapsed().as_secs_f32() < 1.0);
    let (focused, unfocused) = if active { (60.0, 30.0) } else { (4.0, 2.0) };
    let wait = |per_second: f64| Duration::from_secs_f64(1.0 / per_second);
    settings.focused_mode = UpdateMode::reactive(wait(focused));
    settings.unfocused_mode = UpdateMode::reactive_low_power(wait(unfocused));
}

/// bevy_egui 0.42 ส่ง ModifiersChanged ทุกเฟรมแม้ Ctrl/Shift/Alt ไม่ได้เปลี่ยน
/// egui เลยขอวาดใหม่ไม่หยุด จึงตัดอันที่ค่าเท่าเดิมทิ้งก่อนส่งต่อ
pub fn drop_repeated_modifiers(
    mut inputs: Query<&mut EguiInput>,
    mut last: Local<Option<Modifiers>>,
) {
    for mut input in &mut inputs {
        input.events.retain(|event| match event {
            Event::ModifiersChanged(now) => last.replace(*now) != Some(*now),
            _ => true,
        });
    }
}
