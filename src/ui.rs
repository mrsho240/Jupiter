//! ปุ่ม รายชื่อโมเดล และรายชื่อ animation

use crate::playback::{self, ModelAnimation, Playback};
use crate::{Library, OpenModel, OrbitCamera, Pick, ViewArea, Viewing};
use bevy::camera::Viewport;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::egui::{self, Key, RichText};
use bevy_egui::EguiContexts;
use std::path::PathBuf;
use std::sync::Arc;

const SEARCH_BOX: &str = "search box";

/// กำลังพิมพ์ในช่องค้นหาอยู่ไหม (ถ้าใช่ ปุ่มลูกศรต้องไม่ไปเปลี่ยนโมเดล)
fn is_typing(ui: &egui::Ui) -> bool {
    ui.memory(|memory| memory.has_focus(egui::Id::new(SEARCH_BOX)))
}

pub fn draw(
    mut contexts: EguiContexts,
    mut library: ResMut<Library>,
    viewing: Res<Viewing>,
    mut open: MessageWriter<OpenModel>,
    mut animation: ModelAnimation,
    mut playback: ResMut<Playback>,
    mut area: ResMut<ViewArea>,
    mut camera: Single<&mut Camera, With<OrbitCamera>>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut fonts_ready: Local<bool>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    if !*fonts_ready {
        add_system_fonts(&ctx);
        *fonts_ready = true;
    }
    // ปุ่มที่เพิ่งกดไม่ต้องจำไว้ ไม่งั้น Space กับลูกศรจะไปกดปุ่มนั้นซ้ำ
    ctx.memory_mut(|memory| {
        if let Some(focused) = memory.focused()
            && focused != egui::Id::new(SEARCH_BOX)
        {
            memory.surrender_focus(focused);
        }
    });
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );

    egui::Panel::bottom("help").show(&mut root, |ui| {
        ui.label(
            "Left drag: rotate   |   Right drag: move   |   Scroll: zoom   |   \
             Up/Down: animation   |   Left/Right: model   |   Space: pause   |   , and . : step",
        );
    });
    if let Some(summary) = &viewing.summary
        && !summary.animations.is_empty()
    {
        egui::Panel::bottom("timeline").show(&mut root, |ui| {
            playback::controls(ui, summary, &mut animation, &mut playback, !is_typing(ui));
        });
    }
    egui::Panel::left("models")
        .default_size(270.0)
        .show(&mut root, |ui| {
            model_list(ui, &mut library, &viewing, &mut open)
        });
    if viewing.summary.is_some() {
        egui::Panel::right("animations")
            .default_size(230.0)
            .show(&mut root, |ui| {
                model_info(ui, &viewing, library.game.is_some(), &mut animation)
            });
    }

    // ที่เหลือตรงกลางคือพื้นที่ 3D
    let rest = root.available_rect_before_wrap();
    area.0 = Rect::new(rest.min.x, rest.min.y, rest.max.x, rest.max.y);
    let scale = window.scale_factor();
    let window_size = window.physical_size();
    let position = (area.0.min * scale).as_uvec2().min(window_size);
    let size = (area.0.size() * scale)
        .as_uvec2()
        .min(window_size - position);
    camera.is_active = size.x > 0 && size.y > 0;
    if camera.is_active {
        camera.viewport = Some(Viewport {
            physical_position: position,
            physical_size: size,
            ..default()
        });
    }

    let message = if let Some(error) = &viewing.error {
        Some(format!("Cannot open this model\n\n{error}"))
    } else if viewing.path.is_none() {
        Some(if library.folder.is_none() {
            "Click \"Open folder\" and choose where your models are,\nor drop a .mdx file here"
                .to_string()
        } else {
            "Click a model on the left".to_string()
        })
    } else {
        None
    };
    if let Some(message) = message {
        root.scope_builder(egui::UiBuilder::new().max_rect(rest.shrink(20.0)), |ui| {
            ui.centered_and_justified(|ui| ui.label(RichText::new(message).size(20.0)));
        });
    }
    Ok(())
}

fn model_list(
    ui: &mut egui::Ui,
    library: &mut Library,
    viewing: &Viewing,
    open: &mut MessageWriter<OpenModel>,
) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let button = egui::Button::new(RichText::new("Open folder").size(16.0));
        if ui.add_enabled(!library.choosing, button).clicked() {
            library.choose_folder(Pick::Models);
        }
        if let Some(folder) = library.folder.clone()
            && ui
                .add_enabled(!library.scanning, egui::Button::new("Refresh"))
                .clicked()
        {
            library.open_folder(folder);
        }
        let game = egui::Button::new("Game folder").selected(library.game.is_some());
        let hint = match &library.game {
            Some(game) => format!("Game textures: {}", game.folder.display()),
            None => "Choose the Warcraft III folder (with war3.mpq)\nto show the game's own textures"
                .to_string(),
        };
        if ui
            .add_enabled(!library.choosing, game)
            .on_hover_text(hint)
            .clicked()
        {
            library.choose_folder(Pick::Game);
        }
    });
    if let Some(error) = &library.game_error {
        ui.colored_label(egui::Color32::from_rgb(255, 180, 80), error);
    }
    let Some(folder) = library.folder.clone() else {
        return;
    };
    ui.add(egui::Label::new(RichText::new(folder.to_string_lossy()).weak()).truncate());
    ui.horizontal(|ui| {
        let clear = ui.add_enabled(!library.search.is_empty(), egui::Button::new("Clear"));
        if clear.clicked() {
            library.search.clear();
        }
        ui.add(
            egui::TextEdit::singleline(&mut library.search)
                .id(egui::Id::new(SEARCH_BOX))
                .hint_text("Search models")
                .desired_width(f32::INFINITY),
        );
    });

    // พิมพ์หลายคำได้ เช่น "pgr attack" จะหาอันที่มีครบทุกคำ
    let search = library.search.to_lowercase();
    let words: Vec<&str> = search.split_whitespace().collect();
    let shown: Vec<(&PathBuf, String)> = library
        .models
        .iter()
        .map(|path| {
            let relative = path.strip_prefix(&folder).unwrap_or(path);
            (path, relative.to_string_lossy().into_owned())
        })
        .filter(|(_, name)| {
            let name = name.to_lowercase();
            words.iter().all(|word| name.contains(word))
        })
        .collect();

    if library.scanning {
        ui.label("Searching...");
    } else {
        ui.label(format!("{} of {} models", shown.len(), library.models.len()));
    }
    ui.separator();

    let selected = shown
        .iter()
        .position(|(path, _)| Some(*path) == viewing.path.as_ref());
    let mut go_to = None;
    if !shown.is_empty() && !is_typing(ui) {
        let (next, previous) = ui.input(|input| {
            (
                input.key_pressed(Key::ArrowRight),
                input.key_pressed(Key::ArrowLeft),
            )
        });
        if next {
            go_to = Some(selected.map_or(0, |i| (i + 1) % shown.len()));
        } else if previous {
            go_to = Some(selected.map_or(0, |i| (i + shown.len() - 1) % shown.len()));
        }
    }

    let row_height = ui.spacing().interact_size.y;
    let mut scroll = egui::ScrollArea::vertical().auto_shrink(false);
    if let Some(index) = go_to {
        open.write(OpenModel(shown[index].0.clone()));
        // เลื่อนรายชื่อให้เห็นตัวที่เลือก
        let row = row_height + ui.spacing().item_spacing.y;
        let offset = index as f32 * row - ui.available_height() * 0.5;
        scroll = scroll.vertical_scroll_offset(offset.max(0.0));
    }
    // วาดเฉพาะแถวที่มองเห็น มีเป็นหมื่นโมเดลก็ไม่ช้า
    scroll.show_rows(ui, row_height, shown.len(), |ui, rows| {
        for index in rows {
            let (path, relative) = &shown[index];
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let button = egui::Button::selectable(selected == Some(index), name)
                .truncate()
                .min_size(egui::vec2(ui.available_width(), row_height));
            let response = ui.add(button).on_hover_text(relative);
            if response.clicked() {
                response.surrender_focus(); // ให้ปุ่มลูกศรใช้เปลี่ยนโมเดลได้ต่อ
                open.write(OpenModel((*path).clone()));
            }
        }
    });
}

fn model_info(
    ui: &mut egui::Ui,
    viewing: &Viewing,
    has_game: bool,
    animation: &mut ModelAnimation,
) {
    let Some(summary) = &viewing.summary else {
        return;
    };
    ui.add_space(6.0);
    if let Some(name) = viewing.path.as_ref().and_then(|path| path.file_name()) {
        ui.add(egui::Label::new(RichText::new(name.to_string_lossy()).size(16.0)).truncate());
    }
    ui.label(format!("{} vertices", summary.vertices));

    if !viewing.missing.is_empty() {
        let title = RichText::new(format!("Missing textures ({})", viewing.missing.len()))
            .color(egui::Color32::from_rgb(255, 180, 80));
        egui::CollapsingHeader::new(title)
            .id_salt("missing")
            .default_open(true)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("missing list")
                    .max_height(140.0)
                    .show(ui, |ui| {
                        for name in &viewing.missing {
                            ui.add(egui::Label::new(name).wrap());
                        }
                    });
                ui.label(
                    RichText::new(if has_game {
                        "Put these files next to the model, then click it again."
                    } else {
                        "These may come from the game. Click \"Game folder\" on the left."
                    })
                    .weak(),
                );
            });
    }
    ui.separator();
    ui.label(format!("{} animations", summary.animations.len()));

    let count = summary.animations.len();
    let Ok(mut animation) = animation.single_mut() else {
        return; // กำลังโหลด
    };
    let mut moved = false;
    if count > 0 && !is_typing(ui) {
        let current = animation.sequence();
        let (down, up) = ui.input(|input| {
            (
                input.key_pressed(Key::ArrowDown),
                input.key_pressed(Key::ArrowUp),
            )
        });
        if down {
            animation.play((current + 1) % count);
        } else if up {
            animation.play((current + count - 1) % count);
        }
        moved = down || up;
    }
    let playing = animation.sequence();
    egui::ScrollArea::vertical()
        .id_salt("animation list")
        .auto_shrink(false)
        .show(ui, |ui| {
            for (index, info) in summary.animations.iter().enumerate() {
                let mut length = RichText::new(format!("{:.2}s", info.seconds));
                if playing != index {
                    length = length.weak();
                }
                let name = format!("{index}  {}", info.name);
                let button = egui::Button::selectable(playing == index, name)
                    .right_text(length)
                    .truncate()
                    .min_size(egui::vec2(ui.available_width(), 0.0));
                let response = ui.add(button);
                if response.clicked() {
                    animation.play(index);
                }
                if moved && playing == index {
                    response.scroll_to_me(None);
                }
            }
        });
}

/// ใช้ฟอนต์ของ Windows ช่วยแสดงชื่อไฟล์ภาษาไทย จีน ญี่ปุ่น และเกาหลี
fn add_system_fonts(ctx: &egui::Context) {
    let folder = std::env::var_os("WINDIR").map_or_else(
        || PathBuf::from("/usr/share/fonts"),
        |windows| PathBuf::from(windows).join("Fonts"),
    );
    let mut fonts = egui::FontDefinitions::default();
    for file in ["LeelawUI.ttf", "msyh.ttc", "YuGothM.ttc", "malgun.ttf"] {
        if let Ok(bytes) = std::fs::read(folder.join(file)) {
            fonts
                .font_data
                .insert(file.into(), Arc::new(egui::FontData::from_owned(bytes)));
            for family in fonts.families.values_mut() {
                family.push(file.into());
            }
        }
    }
    ctx.set_fonts(fonts);
}