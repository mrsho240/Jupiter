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

const SPEEDS: [f64; 7] = [0.1, 0.25, 0.5, 1.0, 1.5, 2.0, 3.0];

/// แถบเล่น: เส้นเวลาอยู่บน ด้านล่างแบ่งซ้าย (ชื่อท่า) กลาง (ปุ่มเล่น) ขวา (ตัวเลือก)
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
    let index = animation.sequence();
    let Some(info) = summary.animations.get(index) else {
        ui.weak("This model has no animations");
        return;
    };
    let length = info.seconds;
    let mut time = position(info, animation.elapsed_ms() / 1000.0);

    ui.horizontal(|ui| {
        ui.add_sized([52.0, 18.0], egui::Label::new(format!("{time:.2} s")));
        ui.spacing_mut().slider_width = (ui.available_width() - 66.0).max(60.0);
        let slider = ui.add_enabled(
            length > 0.0,
            egui::Slider::new(&mut time, 0.0..=last_moment(length).max(0.001)).show_value(false),
        );
        if slider.dragged() || slider.changed() {
            animation.playing = false;
            animation.seek(time * 1000.0);
        }
        ui.weak(format!("{length:.2} s"));
    });

    ui.columns(3, |columns| {
        columns[0].horizontal_centered(|ui| {
            ui.weak(index.to_string());
            ui.add(egui::Label::new(egui::RichText::new(&info.name).strong()).truncate());
        });
        columns[1].horizontal_centered(|ui| {
            const SMALL: egui::Vec2 = egui::vec2(34.0, 30.0);
            const BIG: egui::Vec2 = egui::vec2(64.0, 30.0);
            let gap = ui.spacing().item_spacing.x;
            let total = SMALL.x * 4.0 + BIG.x + gap * 4.0;
            ui.add_space(((ui.available_width() - total) * 0.5).max(0.0));
            let small = |ui: &mut egui::Ui, icon: &str, hint: &str| {
                ui.add(egui::Button::new(icon).min_size(SMALL))
                    .on_hover_text(hint)
                    .clicked()
            };
            if small(ui, "⏮", "Previous animation (Up)") {
                animation.play((index + count - 1) % count);
            }
            if small(ui, "−1", "Back one frame ( , )") {
                step(&mut animation, info, -STEP);
            }
            let icon = if animation.playing { "⏸" } else { "▶" };
            let play = egui::Button::new(egui::RichText::new(icon).color(crate::ui::ON_ACCENT))
                .fill(crate::ui::ACCENT)
                .min_size(BIG);
            if ui.add(play).on_hover_text("Play or pause (Space)").clicked() {
                toggle(&mut animation, info);
            }
            if small(ui, "+1", "Forward one frame ( . )") {
                step(&mut animation, info, STEP);
            }
            if small(ui, "⏭", "Next animation (Down)") {
                animation.play((index + 1) % count);
            }
        });
        let right = egui::Layout::right_to_left(egui::Align::Center);
        columns[2].with_layout(right, |ui| {
            ui.menu_button("Copy", |ui| {
                let code = format!("call SetUnitAnimationByIndex(udg_unit, {index})");
                for (label, text) in [
                    (format!("Index: {index}"), index.to_string()),
                    (format!("Time: {time:.2}"), format!("{time:.2}")),
                    ("JASS to play this animation".into(), code),
                ] {
                    if ui.button(label).clicked() {
                        ui.ctx().copy_text(text);
                        ui.close();
                    }
                }
            });
            egui::ComboBox::from_id_salt("speed")
                .width(64.0)
                .selected_text(format!("{}x", playback.speed))
                .show_ui(ui, |ui| {
                    for speed in SPEEDS {
                        ui.selectable_value(&mut playback.speed, speed, format!("{speed}x"));
                    }
                });
            ui.checkbox(&mut playback.repeat, "Loop");
        });
    });
}

/// ถ้าเลื่อนไปที่ความยาวพอดี ท่าที่วนจะกระโดดกลับไปต้นท่า จึงหยุดก่อนถึงนิดเดียว
fn last_moment(length: f64) -> f64 {
    (length - 0.001).max(0.0)
}
