//! ปุ่ม รายชื่อโมเดล และรายชื่อ animation

use crate::playback::{self, ModelAnimation, Playback};
use crate::effects::{game_name, Effects};
use crate::tags::Tags;
use crate::team_color::{Team, TEAMS};
use crate::thumbnails::Thumbnails;
use crate::{Library, OpenModel, OrbitCamera, Pick, ViewArea, Viewing};
use bevy::camera::Viewport;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::egui::{self, Key, RichText};
use bevy_egui::EguiContexts;
use std::path::PathBuf;
use std::sync::Arc;

const SEARCH_BOX: &str = "search box";
const TAG_BOX: &str = "tag box";
const ORANGE: egui::Color32 = egui::Color32::from_rgb(255, 180, 80);
const GOLD: egui::Color32 = egui::Color32::from_rgb(255, 205, 60);

fn is_text_box(id: egui::Id) -> bool {
    id == egui::Id::new(SEARCH_BOX) || id == egui::Id::new(TAG_BOX)
}

/// กำลังพิมพ์อยู่ไหม (ถ้าใช่ ปุ่มลูกศรต้องไม่ไปเปลี่ยนโมเดล)
fn is_typing(ui: &egui::Ui) -> bool {
    ui.memory(|memory| memory.focused().is_some_and(is_text_box))
}

pub fn draw(
    mut contexts: EguiContexts,
    mut library: ResMut<Library>,
    viewing: Res<Viewing>,
    mut open: MessageWriter<OpenModel>,
    mut animation: ModelAnimation,
    mut playback: ResMut<Playback>,
    mut team: ResMut<Team>,
    mut tags: ResMut<Tags>,
    mut effects: ResMut<Effects>,
    mut thumbnails: ResMut<Thumbnails>,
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
            && !is_text_box(focused)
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
        .default_size(290.0)
        .show(&mut root, |ui| {
            let list = &mut List {
                library: &mut library,
                viewing: &viewing,
                tags: &mut tags,
                effects: &mut effects,
                thumbnails: &mut thumbnails,
            };
            model_list(ui, list, &mut open)
        });
    if viewing.summary.is_some() {
        egui::Panel::right("animations")
            .default_size(230.0)
            .show(&mut root, |ui| {
                model_tools(ui, &viewing, &mut library, &mut team);
                model_tags(ui, &viewing, &mut tags);
                attached_effects(ui, &viewing, &mut effects);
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

/// สิ่งที่แผงรายชื่อต้องใช้
struct List<'a> {
    library: &'a mut Library,
    viewing: &'a Viewing,
    tags: &'a mut Tags,
    effects: &'a mut Effects,
    thumbnails: &'a mut Thumbnails,
}

fn model_list(ui: &mut egui::Ui, list: &mut List, open: &mut MessageWriter<OpenModel>) {
    let List {
        library,
        viewing,
        tags,
        effects,
        thumbnails,
    } = list;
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
        ui.colored_label(ORANGE, error);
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

    ui.horizontal_wrapped(|ui| {
        let star = RichText::new("★").color(GOLD);
        if ui
            .selectable_label(tags.only_favorites, star)
            .on_hover_text("Show favorites only")
            .clicked()
        {
            tags.only_favorites = !tags.only_favorites;
        }
        for tag in tags.all() {
            let selected = tags.filter.as_ref() == Some(&tag);
            if ui.selectable_label(selected, &tag).clicked() {
                tags.filter = (!selected).then_some(tag);
            }
        }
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
        .filter(|(path, _)| tags.shows(path))
        .filter(|(path, name)| {
            // ค้นจากแท็กได้ด้วย
            let mut name = name.to_lowercase();
            for tag in tags.get(path).into_iter().flat_map(|entry| &entry.tags) {
                name.push(' ');
                name.push_str(&tag.to_lowercase());
            }
            words.iter().all(|word| name.contains(word))
        })
        .collect();

    ui.horizontal(|ui| {
        if library.scanning {
            ui.label("Searching...");
        } else {
            ui.label(format!("{} of {} models", shown.len(), library.models.len()));
        }
        if ui.checkbox(&mut thumbnails.enabled, "Pictures").changed() {
            thumbnails.save_switch();
        }
    });
    if effects.picking {
        ui.horizontal(|ui| {
            ui.colored_label(ORANGE, "Click an effect to attach");
            if ui.button("Cancel").clicked() {
                effects.picking = false;
            }
        });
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

    let picture = 48.0;
    let row_height = if thumbnails.enabled {
        picture + 4.0
    } else {
        ui.spacing().interact_size.y
    };
    let mut scroll = egui::ScrollArea::vertical().auto_shrink(false);
    if let Some(index) = go_to {
        open.write(OpenModel(shown[index].0.clone()));
        // เลื่อนรายชื่อให้เห็นตัวที่เลือก
        let row = row_height + ui.spacing().item_spacing.y;
        let offset = index as f32 * row - ui.available_height() * 0.5;
        scroll = scroll.vertical_scroll_offset(offset.max(0.0));
    }
    // วาดเฉพาะแถวที่มองเห็น มีเป็นหมื่นโมเดลก็ไม่ช้า
    let points = viewing
        .summary
        .as_ref()
        .map_or(&[][..], |summary| &summary.attachments);
    let mut toggled = None;
    scroll.show_rows(ui, row_height, shown.len(), |ui, rows| {
        for index in rows {
            let (path, relative) = &shown[index];
            let size = egui::vec2(ui.available_width(), row_height);
            let layout = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(size, layout, |ui| {
                let favorite = tags.is_favorite(path);
                let star = if favorite {
                    RichText::new("★").color(GOLD)
                } else {
                    RichText::new("☆").weak()
                };
                if ui.add(egui::Button::new(star).frame(false)).clicked() {
                    toggled = Some((*path).clone());
                }
                if thumbnails.enabled {
                    thumbnails.wanted.push((*path).clone());
                    let size = egui::Vec2::splat(picture);
                    if let Some(id) = thumbnails.get(path) {
                        ui.image((id, size));
                    } else {
                        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                        ui.painter().rect_filled(rect, 3.0, ui.visuals().faint_bg_color);
                        if thumbnails.failed(path) {
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "?",
                                egui::FontId::proportional(20.0),
                                ui.visuals().weak_text_color(),
                            );
                        }
                    }
                }
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let button = egui::Button::selectable(selected == Some(index), name)
                    .right_text("") // ดันชื่อไปชิดซ้าย
                    .truncate()
                    .min_size(egui::vec2(ui.available_width(), row_height));
                let response = ui.add(button).on_hover_text(relative);
                if response.clicked() {
                    response.surrender_focus(); // ให้ปุ่มลูกศรใช้เปลี่ยนโมเดลได้ต่อ
                    if effects.picking {
                        effects.add((*path).clone(), points);
                    } else {
                        open.write(OpenModel((*path).clone()));
                    }
                }
            });
        }
    });
    if let Some(path) = toggled {
        tags.toggle_favorite(&path);
    }
}

/// แท็กของโมเดลที่ดูอยู่
fn model_tags(ui: &mut egui::Ui, viewing: &Viewing, tags: &mut Tags) {
    let Some(path) = &viewing.path else { return };
    let current: Vec<String> = tags
        .get(path)
        .map(|entry| entry.tags.iter().cloned().collect())
        .unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        for tag in current {
            if ui
                .button(format!("{tag}  ×"))
                .on_hover_text("Remove this tag")
                .clicked()
            {
                tags.remove_tag(path, &tag);
            }
        }
    });
    ui.horizontal(|ui| {
        let add = egui::Button::new("Add tag");
        let clicked = ui.add_enabled(!tags.typing.trim().is_empty(), add).clicked();
        let text = ui.add(
            egui::TextEdit::singleline(&mut tags.typing)
                .id(egui::Id::new(TAG_BOX))
                .hint_text("Boss, team 1...")
                .desired_width(f32::INFINITY),
        );
        let entered = text.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        if clicked || entered {
            tags.add_typed(path);
        }
    });
}

/// เอฟเฟกต์ที่ลองติดกับตัวละคร
fn attached_effects(ui: &mut egui::Ui, viewing: &Viewing, effects: &mut Effects) {
    let Some(summary) = &viewing.summary else {
        return;
    };
    let hint = "Then click an effect in the list on the left";
    if ui
        .selectable_label(effects.picking, "Attach an effect")
        .on_hover_text(hint)
        .clicked()
    {
        effects.picking = !effects.picking;
    }
    let mut remove = None;
    let mut move_to = None;
    for (index, effect) in effects.items.iter().enumerate() {
        let name = effect.path.file_name().unwrap_or_default().to_string_lossy();
        let label = |point: &Option<String>| match point {
            Some(point) => game_name(point),
            None => "ground".to_string(),
        };
        ui.push_id(index, |ui| {
            ui.add(egui::Label::new(name.as_ref()).truncate());
            if let Some(error) = &effect.error {
                ui.colored_label(ORANGE, error);
            }
            ui.horizontal(|ui| {
                let mut point = effect.point.clone();
                egui::ComboBox::from_id_salt("point")
                    .width(95.0)
                    .selected_text(label(&point))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut point, None, "ground");
                        for name in &summary.attachments {
                            let value = Some(name.clone());
                            ui.selectable_value(&mut point, value, game_name(name));
                        }
                    });
                if point != effect.point {
                    move_to = Some((index, point));
                }
                let target = match &effect.point {
                    Some(point) => game_name(point),
                    None => "origin".to_string(),
                };
                let code = format!(
                    "call AddSpecialEffectTarget(\"war3mapImported\\\\{name}\", udg_unit, \"{target}\")"
                );
                if ui.button("JASS").on_hover_text(&code).clicked() {
                    ui.ctx().copy_text(code);
                }
                if ui.button("×").on_hover_text("Remove").clicked() {
                    remove = Some(index);
                }
            });
        });
    }
    if let Some((index, point)) = move_to {
        effects.move_to(index, point);
    } else if let Some(index) = remove {
        effects.remove(index);
    }
}

/// สีทีม ผลตรวจ และปุ่มเตรียมไฟล์ import
fn model_tools(ui: &mut egui::Ui, viewing: &Viewing, library: &mut Library, team: &mut ResMut<Team>) {
    let (Some(summary), Some(path)) = (&viewing.summary, &viewing.path) else {
        return;
    };
    ui.add_space(6.0);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    ui.add(egui::Label::new(RichText::new(name).size(16.0)).truncate());
    ui.label(format!("{} vertices", summary.vertices));

    if summary.uses_team_color {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
            for (index, (name, [r, g, b])) in TEAMS.into_iter().enumerate() {
                let selected = team.0 == index;
                let border = if selected {
                    egui::Stroke::new(2.0, egui::Color32::WHITE)
                } else {
                    egui::Stroke::NONE
                };
                let swatch = egui::Button::new("")
                    .fill(egui::Color32::from_rgb(r, g, b))
                    .stroke(border)
                    .min_size(egui::vec2(30.0, 16.0));
                if ui.add(swatch).on_hover_text(name).clicked() && !selected {
                    team.0 = index;
                }
            }
        });
    } else {
        ui.label(RichText::new("No team color in this model").weak());
    }

    if viewing.problems.is_empty() && viewing.missing.is_empty() {
        ui.colored_label(egui::Color32::from_rgb(120, 200, 120), "No problems found");
    }
    for problem in &viewing.problems {
        ui.add(egui::Label::new(RichText::new(format!("- {problem}")).color(ORANGE)).wrap());
    }

    let button = egui::Button::new("Prepare for import");
    if ui
        .add_enabled(!library.choosing, button)
        .on_hover_text("Copy the model and its textures into one folder, ready for World Editor")
        .clicked()
    {
        library.choose_folder(Pick::Export(path.clone()));
    }
    match &viewing.export {
        Some(Ok(report)) => {
            ui.label(format!(
                "Saved {} files, {:.1} MB",
                report.files,
                report.bytes as f64 / 1_000_000.0
            ));
            if !report.notes.is_empty() {
                ui.colored_label(ORANGE, format!("{} notes in READ ME FIRST.txt", report.notes.len()))
                    .on_hover_text(report.notes.join("\n"));
            }
            if ui.button("Show files").clicked() {
                show_folder(&report.folder);
            }
        }
        Some(Err(error)) => {
            ui.add(egui::Label::new(RichText::new(error).color(ORANGE)).wrap());
        }
        None => {}
    }
}

fn show_folder(folder: &std::path::Path) {
    let program = if cfg!(windows) { "explorer" } else { "xdg-open" };
    if let Err(error) = std::process::Command::new(program).arg(folder).spawn() {
        warn!("cannot open folder: {error}");
    }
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