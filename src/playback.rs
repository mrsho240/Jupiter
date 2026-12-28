//! แถบเวลา: หยุด เลื่อนทีละเฟรม ปรับความเร็ว และคัดลอกค่าไปใช้ทำสกิล

use crate::model::ModelSummary;
use crate::thumbnails::ThumbnailModel;
use crate::MainModel;
use bevy::prelude::*;
use bevy_egui::egui::{self, Key};
use bevy_wc3::Wc3Animation;

/// animation ของโมเดลหลัก ไม่รวมโมเดลย่อยที่ติดอยู่กับตัว
pub type ModelAnimation<'w, 's> = Query<'w, 's, &'static mut Wc3Animation, With<MainModel>>;

/// หนึ่งเฟรมที่ 30 เฟรมต่อวินาที
const STEP: f64 = 1.0 / 30.0;

/// ค่าที่ใช้ต่อเมื่อเปลี่ยนโมเดล
#[derive(Resource)]
pub struct Playback {
    speed: f64,
    repeat: bool,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            speed: 1.0,
            repeat: true,
        }
    }
}

pub fn apply(
    playback: Res<Playback>,
    mut animations: Query<(&mut Wc3Animation, Has<MainModel>), Without<ThumbnailModel>>,
) {
    for (mut animation, is_main) in &mut animations {
        animation.speed = playback.speed;
        if !is_main {
            continue;
        }
        // ท่าที่เล่นครั้งเดียว ให้ค้างท่าจบครึ่งวินาทีแล้วเริ่มใหม่
        let current = animation.sequence();
        let Some(sequence) = animation.sequences().get(current) else {
            continue;
        };
        let length = f64::from(sequence.interval[1].saturating_sub(sequence.interval[0]));
        if playback.repeat
            && animation.playing
            && sequence.flags.non_looping()
            && animation.elapsed_ms() > length + 500.0
        {
            animation.play_immediately(current);
        }
    }
}

pub fn controls(
    ui: &mut egui::Ui,
    summary: &ModelSummary,
    animation: &mut ModelAnimation,
    playback: &mut Playback,
    shortcuts: bool,
) {
    let Ok(mut animation) = animation.single_mut() else {
        return;
    };
    let index = animation.sequence();
    let Some(info) = summary.animations.get(index) else {
        return;
    };
    let length = info.seconds;
    let elapsed = animation.elapsed_ms() / 1000.0;
    let mut time = if info.looping && length > 0.0 {
        elapsed.rem_euclid(length)
    } else {
        elapsed.clamp(0.0, length)
    };

    let (space, back, forward) = ui.input(|input| {
        (
            shortcuts && input.key_pressed(Key::Space),
            shortcuts && input.key_pressed(Key::Comma),
            shortcuts && input.key_pressed(Key::Period),
        )
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let label = if animation.playing { "Pause" } else { "Play" };
        let button = egui::Button::new(label).min_size(egui::vec2(52.0, 0.0));
        if ui.add(button).clicked() || space {
            let at_end = !info.looping && time >= length;
            if !animation.playing && at_end {
                animation.play_immediately(index); // จบแล้ว เริ่มใหม่
            } else {
                animation.playing = !animation.playing;
            }
        }
        let mut step = 0.0;
        if ui.button("<").on_hover_text("Back one frame ( , )").clicked() || back {
            step = -STEP;
        }
        if ui.button(">").on_hover_text("Forward one frame ( . )").clicked() || forward {
            step = STEP;
        }
        if step != 0.0 {
            animation.playing = false;
            time = (time + step).clamp(0.0, last_moment(length));
            animation.seek(time * 1000.0);
        }

        let text = format!("{time:.2} / {length:.2} s");
        ui.add_sized([90.0, 18.0], egui::Label::new(text));
        ui.spacing_mut().slider_width = (ui.available_width() - 8.0).max(50.0);
        let slider = ui.add_enabled(
            length > 0.0,
            egui::Slider::new(&mut time, 0.0..=last_moment(length).max(0.001)).show_value(false),
        );
        if slider.dragged() || slider.changed() {
            animation.playing = false;
            animation.seek(time * 1000.0);
        }
    });
    ui.horizontal(|ui| {
        ui.label("Speed");
        for (label, speed) in [("0.1x", 0.1), ("0.25x", 0.25), ("0.5x", 0.5), ("1x", 1.0), ("2x", 2.0)]
        {
            if ui
                .selectable_label(playback.speed == speed, label)
                .clicked()
            {
                playback.speed = speed;
            }
        }
        ui.checkbox(&mut playback.repeat, "Repeat")
            .on_hover_text("Replay animations that normally play once, such as Death");
        ui.separator();
        ui.label("Copy");
        if ui
            .button(format!("Index {index}"))
            .on_hover_text("For SetUnitAnimationByIndex")
            .clicked()
        {
            ui.ctx().copy_text(index.to_string());
        }
        if ui
            .button(format!("Time {time:.2}"))
            .on_hover_text("The current moment in seconds, for a wait or timer")
            .clicked()
        {
            ui.ctx().copy_text(format!("{time:.2}"));
        }
        let code = format!("call SetUnitAnimationByIndex(udg_unit, {index})");
        if ui.button("JASS").on_hover_text(&code).clicked() {
            ui.ctx().copy_text(code);
        }
    });
    ui.add_space(2.0);
}

/// ถ้าเลื่อนไปที่ความยาวพอดี ท่าที่วนจะกระโดดกลับไปต้นท่า จึงหยุดก่อนถึงนิดเดียว
fn last_moment(length: f64) -> f64 {
    (length - 0.001).max(0.0)
}