//! แถบเวลา: หยุด เลื่อนทีละเฟรม ปรับความเร็ว และคัดลอกค่าไปใช้ทำสกิล

use crate::model::{AnimationInfo, ModelSummary};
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
    /// เล่นวน ถ้าปิดจะหยุดค้างที่ท่าจบ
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
        let once = sequence.flags.non_looping();
        if !animation.playing {
            continue;
        }
        if playback.repeat && once && animation.elapsed_ms() > length + 500.0 {
            animation.play_immediately(current);
        } else if !playback.repeat && !once && length > 0.0 && animation.elapsed_ms() >= length {
            animation.seek(last_moment(length / 1000.0) * 1000.0);
            animation.playing = false;
        }
    }
}

/// ปุ่มลัด ใช้ได้ไม่ว่าจะเปิดแท็บไหนอยู่
pub fn shortcuts(ui: &egui::Ui, summary: &ModelSummary, animation: &mut ModelAnimation) {
    let count = summary.animations.len();
    let Ok(mut animation) = animation.single_mut() else {
        return;
    };
    let current = animation.sequence();
    let Some(info) = summary.animations.get(current) else {
        return;
    };
    let key = |key| ui.input(|input| input.key_pressed(key));
    if key(Key::ArrowDown) {
        animation.play((current + 1) % count);
    } else if key(Key::ArrowUp) {
        animation.play((current + count - 1) % count);
    } else if key(Key::Space) {
        toggle(&mut animation, info);
    } else if key(Key::Comma) {
        step(&mut animation, info, -STEP);
    } else if key(Key::Period) {
        step(&mut animation, info, STEP);
    }
}

/// เวลาในท่า หน่วยวินาที
fn position(info: &AnimationInfo, elapsed: f64) -> f64 {
    if info.looping && info.seconds > 0.0 {
        elapsed.rem_euclid(info.seconds)
    } else {
        elapsed.clamp(0.0, info.seconds)
    }
}

fn toggle(animation: &mut Wc3Animation, info: &AnimationInfo) {
    let time = position(info, animation.elapsed_ms() / 1000.0);
    if !animation.playing && time >= last_moment(info.seconds) - 0.0005 {
        let current = animation.sequence();
        animation.play_immediately(current); // จบแล้ว เริ่มใหม่
    } else {
        animation.playing = !animation.playing;
    }
}

fn step(animation: &mut Wc3Animation, info: &AnimationInfo, amount: f64) {
    let time = position(info, animation.elapsed_ms() / 1000.0) + amount;
    animation.playing = false;
    animation.seek(time.clamp(0.0, last_moment(info.seconds)) * 1000.0);
}

pub fn controls(
    ui: &mut egui::Ui,
    summary: &ModelSummary,
    animation: &mut ModelAnimation,
    playback: &mut Playback,
) {
    let count = summary.animations.len();
    let Ok(mut animation) = animation.single_mut() else {
        ui.weak("Loading...");
        return;
    };
    if count == 0 {
        ui.weak("This model has no animations");
        return;
    }
    let title = |index: usize| {
        let info = &summary.animations[index];
        format!("[{index}] {}   {:.2} s", info.name, info.seconds)
    };
    let mut chosen = animation.sequence().min(count - 1);
    let before = chosen;
    egui::ComboBox::from_id_salt("animation")
        .width(ui.available_width())
        .height(320.0)
        .selected_text(title(chosen))
        .show_ui(ui, |ui| {
            for index in 0..count {
                ui.selectable_value(&mut chosen, index, title(index));
            }
        });
    if chosen != before {
        animation.play(chosen);
    }

    let index = animation.sequence();
    let info = &summary.animations[index];
    let length = info.seconds;
    let elapsed = animation.elapsed_ms() / 1000.0;
    let mut time = position(info, elapsed);

    ui.horizontal(|ui| {
        if ui.button("Prev").clicked() {
            animation.play((index + count - 1) % count);
        }
        let label = if animation.playing { "Pause" } else { "Play" };
        let button = egui::Button::new(egui::RichText::new(label).color(egui::Color32::WHITE))
            .fill(crate::ui::ACCENT)
            .min_size(egui::vec2(58.0, 0.0));
        if ui.add(button).clicked() {
            toggle(&mut animation, info);
        }
        if ui.button("Next").clicked() {
            animation.play((index + 1) % count);
        }
        ui.separator();
        if ui.button("<").on_hover_text("Back one frame ( , )").clicked() {
            step(&mut animation, info, -STEP);
        }
        if ui.button(">").on_hover_text("Forward one frame ( . )").clicked() {
            step(&mut animation, info, STEP);
        }
        ui.separator();
        ui.weak("Copy");
        if ui
            .button("Index")
            .on_hover_text(format!("{index}, for SetUnitAnimationByIndex"))
            .clicked()
        {
            ui.ctx().copy_text(index.to_string());
        }
        if ui
            .button("Time")
            .on_hover_text(format!("{time:.2} seconds, for a wait or timer"))
            .clicked()
        {
            ui.ctx().copy_text(format!("{time:.2}"));
        }
        let code = format!("call SetUnitAnimationByIndex(udg_unit, {index})");
        if ui.button("JASS").on_hover_text(&code).clicked() {
            ui.ctx().copy_text(code);
        }
    });

    ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 130.0).max(60.0);
        let slider = ui.add_enabled(
            length > 0.0,
            egui::Slider::new(&mut time, 0.0..=last_moment(length).max(0.001)).show_value(false),
        );
        if slider.dragged() || slider.changed() {
            animation.playing = false;
            animation.seek(time * 1000.0);
        }
        ui.label(format!("{:.0} / {:.0} ms", time * 1000.0, length * 1000.0));
    });
    ui.horizontal(|ui| {
        ui.weak("Speed");
        ui.spacing_mut().slider_width = (ui.available_width() - 200.0).max(60.0);
        ui.add(
            egui::Slider::new(&mut playback.speed, 0.1..=3.0)
                .logarithmic(true)
                .fixed_decimals(2)
                .suffix("x"),
        );
        if ui.button("1x").on_hover_text("Normal speed").clicked() {
            playback.speed = 1.0;
        }
        ui.checkbox(&mut playback.repeat, "Loop");
    });
}

/// ถ้าเลื่อนไปที่ความยาวพอดี ท่าที่วนจะกระโดดกลับไปต้นท่า จึงหยุดก่อนถึงนิดเดียว
fn last_moment(length: f64) -> f64 {
    (length - 0.001).max(0.0)
}