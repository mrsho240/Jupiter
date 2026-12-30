//! หน้าจอมีสองหน้า: Library (คลังรูป เป็นหน้าแรก) และ Viewer (ดูโมเดล)

use crate::cards::{Cards, PAGE_SIZES};
use crate::effects::{game_name, Effects};
use crate::model::Sort;
use crate::playback::{self, ModelAnimation, Playback};
use crate::tags::Tags;
use crate::team_color::{Team, TEAMS};
use crate::{is_light, Library, OpenModel, OrbitCamera, Pick, ViewArea, Viewing};
use bevy::camera::Viewport;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::egui::color_picker::{color_picker_color32, Alpha};
use bevy_egui::egui::containers::menu::{MenuButton, MenuConfig};
use bevy_egui::egui::{self, Align, Color32, Key, Layout, RichText, Stroke};
use bevy_egui::EguiContexts;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SEARCH_BOX: &str = "search box";
const TAG_BOX: &str = "tag box";

// สีแถบเมฆของดาวพฤหัส
pub const ACCENT: Color32 = Color32::from_rgb(226, 146, 66);
pub const ON_ACCENT: Color32 = Color32::from_rgb(33, 20, 9);
const BASE: Color32 = Color32::from_rgb(24, 19, 16);
const PANEL: Color32 = Color32::from_rgb(33, 26, 21);
const FIELD: Color32 = Color32::from_rgb(48, 38, 30);
const LINE: Color32 = Color32::from_rgb(72, 57, 44);
const TEXT: Color32 = Color32::from_rgb(240, 228, 212);
const ORANGE: Color32 = Color32::from_rgb(255, 176, 92);
const GREEN: Color32 = Color32::from_rgb(156, 200, 120);
const GOLD: Color32 = Color32::from_rgb(255, 208, 84);

const BACKGROUNDS: [(&str, [u8; 3]); 8] = [
    ("Jupiter", crate::DEFAULT_BACKGROUND),
    ("Black", [0, 0, 0]),
    ("Gray", [92, 92, 92]),
    ("Light", [214, 208, 200]),
    ("White", [255, 255, 255]),
    ("Night", [20, 28, 48]),
    ("Grass", [62, 84, 48]),
    ("Green screen", [0, 200, 0]),
];

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Library,
    Viewer,
}

#[derive(Clone, Copy, PartialEq)]
enum Inspector {
    Animations,
    Info,
    Textures,
    Effects,
    Checks,
}

/// สถานะของหน้าจอ
pub struct State {
    ready: bool,
    screen: Screen,
    inspector: Inspector,
    details: bool,
    /// ขนาดการ์ดในคลัง
    card: f32,
    /// โมเดลล่าสุดที่เห็น ใช้ดูว่ามีการเปิดตัวใหม่
    seen: Option<PathBuf>,
    last_animation: usize,
    page: usize,
    /// เลขหน้าควรพาไปหาโมเดลที่เพิ่งดู
    find_page: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            ready: false,
            screen: Screen::Library,
            inspector: Inspector::Animations,
            details: true,
            card: 170.0,
            seen: None,
            last_animation: 0,
            page: 0,
            find_page: false,
        }
    }
}

fn is_text_box(id: egui::Id) -> bool {
    id == egui::Id::new(SEARCH_BOX) || id == egui::Id::new(TAG_BOX)
}

/// กำลังพิมพ์อยู่ไหม (ถ้าใช่ ปุ่มลูกศรต้องไม่ไปเปลี่ยนโมเดล)
fn is_typing(ui: &egui::Ui) -> bool {
    ui.memory(|memory| memory.focused().is_some_and(is_text_box))
}

fn bar(fill: Color32, x: i8, y: i8) -> egui::Frame {
    egui::Frame::new()
        .fill(fill)
        .inner_margin(egui::Margin::symmetric(x, y))
}

fn primary(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).color(ON_ACCENT)).fill(ACCENT)
}

/// ป้ายกลม ๆ ที่กดเปิดปิดได้
fn chip(ui: &mut egui::Ui, selected: bool, text: &str) -> bool {
    let color = if selected { ON_ACCENT } else { TEXT };
    let button = egui::Button::new(RichText::new(text).color(color))
        .fill(if selected { ACCENT } else { FIELD })
        .corner_radius(12);
    ui.add(button).clicked()
}

/// ดาวพฤหัสดวงเล็ก
fn logo(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(26.0), egui::Sense::hover());
    let (center, radius) = (rect.center(), 12.0);
    let paint = ui.painter();
    paint.circle_filled(center, radius, Color32::from_rgb(236, 196, 146));
    for (y, width, color) in [
        (-6.0, 2.5, Color32::from_rgb(196, 128, 74)),
        (-1.0, 3.5, Color32::from_rgb(178, 104, 56)),
        (4.5, 2.5, Color32::from_rgb(206, 146, 92)),
        (8.5, 1.5, Color32::from_rgb(178, 104, 56)),
    ] {
        let y: f32 = y;
        let half = (radius * radius - y * y).sqrt() - 0.5;
        let x = egui::Rangef::new(center.x - half, center.x + half);
        paint.hline(x, center.y + y, Stroke::new(width, color));
    }
    let spot = center + egui::vec2(4.0, 3.5);
    paint.circle_filled(spot, 2.4, Color32::from_rgb(200, 82, 48));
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
    mut cards: ResMut<Cards>,
    mut area: ResMut<ViewArea>,
    mut camera: Single<&mut Camera, With<OrbitCamera>>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut state: Local<State>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    if !state.ready {
        add_system_fonts(&ctx);
        set_style(&ctx);
        state.ready = true;
    }
    // ปุ่มที่เพิ่งกดไม่ต้องจำไว้ ไม่งั้น Space กับลูกศรจะไปกดปุ่มนั้นซ้ำ
    ctx.memory_mut(|memory| {
        if let Some(focused) = memory.focused()
            && !is_text_box(focused)
        {
            memory.surrender_focus(focused);
        }
    });
    // เปิดโมเดลใหม่จากที่ไหนก็ตาม (รวมถึงลากไฟล์มาวาง) ให้ไปหน้าดูโมเดล
    if state.seen != viewing.path {
        state.seen = viewing.path.clone();
        state.screen = Screen::Viewer;
    }
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    let menu_open = egui::Popup::is_any_open(&ctx);
    let escape = !menu_open && !is_typing(&root) && root.input(|i| i.key_pressed(Key::Escape));
    if escape && effects.picking {
        effects.picking = false;
        state.screen = Screen::Viewer;
    } else if escape {
        state.screen = Screen::Library;
    }

    if state.screen == Screen::Library || effects.picking {
        camera.is_active = false;
        area.rect = Rect::default();
        library_screen(
            &mut root,
            &mut state,
            &mut library,
            &viewing,
            &mut tags,
            &mut effects,
            &mut cards,
            &mut open,
        );
        return Ok(());
    }

    // ---------- หน้าดูโมเดล ----------
    state.find_page = true;
    let shown = shown_models(&library, &tags);
    let current = shown
        .iter()
        .position(|(path, _)| Some(path) == viewing.path.as_ref());
    let mut go = 0;
    if !is_typing(&root) {
        let (left, right, fit) = root.input(|input| {
            (
                input.key_pressed(Key::ArrowLeft),
                input.key_pressed(Key::ArrowRight),
                input.key_pressed(Key::F),
            )
        });
        go = i32::from(right) - i32::from(left);
        area.fit |= fit;
        if let Some(summary) = &viewing.summary {
            playback::shortcuts(&root, summary, &mut animation);
        }
    }

    egui::Panel::top("viewer bar")
        .frame(bar(PANEL, 14, 9))
        .show(&mut root, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .button("⬅  Library")
                    .on_hover_text("Back to all models (Esc)")
                    .clicked()
                {
                    state.screen = Screen::Library;
                }
                ui.add_space(8.0);
                if let Some(path) = &viewing.path {
                    let favorite = tags.is_favorite(path);
                    let star = if favorite {
                        RichText::new("★").color(GOLD).size(18.0)
                    } else {
                        RichText::new("☆").weak().size(18.0)
                    };
                    if ui
                        .add(egui::Button::new(star).frame(false))
                        .on_hover_text("Favorite")
                        .clicked()
                    {
                        tags.toggle_favorite(path);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(path) = &viewing.path
                        && viewing.summary.is_some()
                    {
                        if ui
                            .add_enabled(!library.choosing, primary("Prepare for import"))
                            .on_hover_text(
                                "Copy the model and its textures into one folder, ready for World Editor",
                            )
                            .clicked()
                        {
                            library.choose_folder(Pick::Export(path.clone()));
                        }
                        let details = egui::Button::new("Details").selected(state.details);
                        if ui.add(details).on_hover_text("Show or hide the side panel").clicked() {
                            state.details = !state.details;
                        }
                        ui.separator();
                    }
                    if ui.button("Next  ▶").on_hover_text("Next model (Right)").clicked() {
                        go = 1;
                    }
                    if ui
                        .button("◀  Previous")
                        .on_hover_text("Previous model (Left)")
                        .clicked()
                    {
                        go = -1;
                    }
                    if let Some(index) = current {
                        ui.weak(format!("{} / {}", index + 1, shown.len()));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        if let Some(path) = &viewing.path {
                            let name = path.file_name().unwrap_or_default().to_string_lossy();
                            ui.add(
                                egui::Label::new(RichText::new(name).size(18.0).strong()).truncate(),
                            );
                        }
                    });
                });
            });
            export_result(ui, &viewing);
        });
    if go != 0 && !shown.is_empty() {
        let last = shown.len() as i32;
        let next = current.map_or(0, |index| (index as i32 + go).rem_euclid(last));
        open.write(OpenModel(shown[next as usize].0.clone()));
    }

    if let Some(summary) = &viewing.summary {
        egui::Panel::bottom("playback")
            .exact_size(88.0)
            .resizable(false)
            .frame(bar(PANEL, 14, 9))
            .show(&mut root, |ui| {
                playback::controls(ui, summary, &mut animation, &mut playback);
            });
        if state.details {
            egui::Panel::right("details")
                .default_size(360.0)
                .size_range(300.0..=640.0)
                .frame(bar(PANEL, 14, 10))
                .show(&mut root, |ui| {
                    let problems = viewing.problems.len() + viewing.missing.len();
                    let checks = if problems == 0 {
                        "Checks".to_string()
                    } else {
                        format!("Checks {problems}")
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        for (tab, name) in [
                            (Inspector::Animations, "Animations"),
                            (Inspector::Info, "Info"),
                            (Inspector::Textures, "Textures"),
                            (Inspector::Effects, "Effects"),
                            (Inspector::Checks, &checks),
                        ] {
                            let selected = state.inspector == tab;
                            let mut text = RichText::new(name);
                            if selected {
                                text = text.color(ACCENT);
                            } else if tab == Inspector::Checks && problems > 0 {
                                text = text.color(ORANGE);
                            }
                            let response = ui.add(egui::Button::new(text).frame(false));
                            if selected {
                                let rect = response.rect;
                                let line = Stroke::new(2.0, ACCENT);
                                ui.painter().hline(rect.x_range(), rect.bottom() + 2.0, line);
                            }
                            if response.clicked() {
                                state.inspector = tab;
                            }
                        }
                    });
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt(("details scroll", state.inspector as u8))
                        .auto_shrink(false)
                        .show(ui, |ui| match state.inspector {
                            Inspector::Animations => {
                                animation_list(ui, summary, &mut animation, &mut state.last_animation);
                            }
                            Inspector::Info => {
                                info(ui, &viewing, &library, &mut team);
                                model_tags(ui, &viewing, &mut tags);
                                ui.add_space(6.0);
                                egui::CollapsingHeader::new("Geosets")
                                    .show(ui, |ui| geosets(ui, &viewing));
                            }
                            Inspector::Textures => textures(ui, &viewing),
                            Inspector::Effects => attached_effects(ui, &viewing, &mut effects),
                            Inspector::Checks => checks_list(ui, &viewing, library.game.is_some()),
                        });
                });
        }
    }

    // ที่เหลือตรงกลางคือพื้นที่ 3D
    let rest = root.available_rect_before_wrap();
    area.rect = Rect::new(rest.min.x, rest.min.y, rest.max.x, rest.max.y);
    let scale = window.scale_factor();
    let window_size = window.physical_size();
    let position = (area.rect.min * scale).as_uvec2().min(window_size);
    let size = (area.rect.size() * scale)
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
    let ink = if is_light(area.background) {
        Color32::from_rgb(40, 30, 22)
    } else {
        TEXT
    };
    if let Some(error) = &viewing.error {
        root.scope_builder(egui::UiBuilder::new().max_rect(rest.shrink(20.0)), |ui| {
            ui.centered_and_justified(|ui| {
                let text = format!("Cannot open this model\n\n{error}");
                ui.label(RichText::new(text).size(20.0).color(ink));
            });
        });
    }
    root.painter().text(
        rest.left_bottom() + egui::vec2(14.0, -10.0),
        egui::Align2::LEFT_BOTTOM,
        "Drag: rotate     Right drag: move     Wheel: zoom     F: fit",
        egui::FontId::proportional(12.0),
        ink.gamma_multiply(0.8),
    );
    let over_buttons = view_buttons(&ctx, rest, &mut area);
    area.blocked = menu_open || over_buttons;
    Ok(())
}

/// ปุ่มลอยมุมขวาบนของพื้นที่ 3D: จัดกล้อง พื้น และสีพื้นหลัง
fn view_buttons(ctx: &egui::Context, rest: egui::Rect, area: &mut ViewArea) -> bool {
    let response = egui::Area::new("view buttons".into())
        .fixed_pos(rest.right_top() + egui::vec2(-12.0, 12.0))
        .pivot(egui::Align2::RIGHT_TOP)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(PANEL.gamma_multiply(0.92))
                .stroke(Stroke::new(1.0, LINE))
                .corner_radius(8)
                .inner_margin(6)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("Fit").on_hover_text("Center the model (F)").clicked() {
                            area.fit = true;
                        }
                        if ui
                            .add(egui::Button::new("Floor").selected(area.floor))
                            .clicked()
                        {
                            area.floor = !area.floor;
                        }
                        // ลากเลือกสีได้โดยเมนูไม่ปิด กดข้างนอกถึงจะปิด
                        let stay_open = MenuConfig::new()
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                        MenuButton::new("Background")
                            .config(stay_open)
                            .ui(ui, |ui| background_menu(ui, area));
                    });
                });
        })
        .response;
    let pointer = ctx.input(|input| input.pointer.latest_pos());
    pointer.is_some_and(|pointer| response.rect.contains(pointer))
}

fn background_menu(ui: &mut egui::Ui, area: &mut ViewArea) {
    ui.set_min_width(190.0);
    egui::Grid::new("backgrounds")
        .num_columns(4)
        .spacing([6.0, 6.0])
        .show(ui, |ui| {
            for (index, (name, color)) in BACKGROUNDS.into_iter().enumerate() {
                let [r, g, b] = color;
                let border = if area.background == color {
                    Stroke::new(2.0, ACCENT)
                } else {
                    Stroke::new(1.0, LINE)
                };
                let swatch = egui::Button::new("")
                    .fill(Color32::from_rgb(r, g, b))
                    .stroke(border)
                    .min_size(egui::vec2(42.0, 28.0));
                if ui.add(swatch).on_hover_text(name).clicked() {
                    area.background = color;
                }
                if index % 4 == 3 {
                    ui.end_row();
                }
            }
        });
    ui.separator();
    ui.weak("Custom");
    let [r, g, b] = area.background;
    let mut color = Color32::from_rgb(r, g, b);
    if color_picker_color32(ui, &mut color, Alpha::Opaque) {
        area.background = [color.r(), color.g(), color.b()];
    }
}

fn animation_list(
    ui: &mut egui::Ui,
    summary: &crate::model::ModelSummary,
    animation: &mut ModelAnimation,
    last: &mut usize,
) {
    let Ok(mut animation) = animation.single_mut() else {
        ui.weak("Loading...");
        return;
    };
    if summary.animations.is_empty() {
        ui.weak("This model has no animations");
    }
    let playing = animation.sequence();
    ui.spacing_mut().item_spacing.y = 2.0;
    for (index, info) in summary.animations.iter().enumerate() {
        let selected = playing == index;
        let color = if selected { ON_ACCENT } else { TEXT };
        let button = egui::Button::new(RichText::new(format!("{index}   {}", info.name)).color(color))
            .right_text(RichText::new(format!("{:.2} s", info.seconds)).color(color.gamma_multiply(0.75)))
            .fill(if selected { ACCENT } else { Color32::TRANSPARENT })
            .stroke(Stroke::NONE)
            .truncate()
            .min_size(egui::vec2(ui.available_width(), 26.0));
        let response = ui.add(button);
        if response.clicked() {
            animation.play(index);
        }
        // เปลี่ยนท่าจากปุ่มลัด ให้เลื่อนตามไปด้วย
        if selected && *last != index {
            response.scroll_to_me(None);
        }
    }
    *last = playing;
}

/// ผลของการเตรียมไฟล์ import แสดงใต้แถบบน
fn export_result(ui: &mut egui::Ui, viewing: &Viewing) {
    if viewing.export.is_none() {
        return;
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| match &viewing.export {
        Some(Ok(report)) => {
            let size = report.bytes as f64 / 1_000_000.0;
            ui.colored_label(GREEN, format!("Saved {} files, {size:.1} MB", report.files));
            if ui.button("Show files").clicked() {
                show_folder(&report.folder);
            }
            if !report.notes.is_empty() {
                let notes = format!("{} notes in READ ME FIRST.txt", report.notes.len());
                ui.colored_label(ORANGE, notes)
                    .on_hover_text(report.notes.join("\n"));
            }
        }
        Some(Err(error)) => {
            ui.colored_label(ORANGE, error);
        }
        None => {}
    });
}

// ---------- Library ----------

/// โมเดลที่ผ่านการค้นหาและตัวกรอง พร้อมที่อยู่แบบสั้น
fn shown_models(library: &Library, tags: &Tags) -> Vec<(PathBuf, String)> {
    let folder = library.folder.clone().unwrap_or_default();
    // พิมพ์หลายคำได้ เช่น "pgr attack" จะหาอันที่มีครบทุกคำ
    let search = library.search.to_lowercase();
    let words: Vec<&str> = search.split_whitespace().collect();
    library
        .models
        .iter()
        .filter(|model| tags.shows(&model.path))
        .filter_map(|model| {
            let relative = model.path.strip_prefix(&folder).unwrap_or(&model.path);
            let relative = relative.to_string_lossy().into_owned();
            if !words.is_empty() {
                // ค้นจากแท็กได้ด้วย
                let mut text = relative.to_lowercase();
                for tag in tags.get(&model.path).into_iter().flat_map(|e| &e.tags) {
                    text.push(' ');
                    text.push_str(&tag.to_lowercase());
                }
                if !words.iter().all(|word| text.contains(word)) {
                    return None;
                }
            }
            Some((model.path.clone(), relative))
        })
        .collect()
}

fn library_screen(
    root: &mut egui::Ui,
    state: &mut State,
    library: &mut Library,
    viewing: &Viewing,
    tags: &mut Tags,
    effects: &mut Effects,
    cards: &mut Cards,
    open: &mut MessageWriter<OpenModel>,
) {
    egui::Panel::top("library bar")
        .frame(bar(PANEL, 16, 10))
        .show(root, |ui| {
            // ซ้าย: เลือกโฟลเดอร์   กลาง: ค้นหา   ขวา: การเรียงและไฟล์เกม
            ui.horizontal(|ui| {
                logo(ui);
                ui.label(RichText::new("Jupiter").size(19.0).strong());
                ui.add_space(12.0);
                if ui
                    .add_enabled(!library.choosing, primary("Open folder"))
                    .clicked()
                {
                    library.choose_folder(Pick::Models);
                }
                folder_menu(ui, library);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    game_button(ui, library);
                    sort_menu(ui, library);
                    ui.add(
                        egui::TextEdit::singleline(&mut library.search)
                            .id(egui::Id::new(SEARCH_BOX))
                            .hint_text("Search name, folder or tag")
                            .margin(egui::Margin::symmetric(10, 6))
                            .desired_width(ui.available_width().min(420.0) - 20.0),
                    );
                });
            });
            if let Some(error) = &library.game_error {
                ui.colored_label(ORANGE, error);
            }
        });

    if effects.picking {
        egui::Panel::top("picking")
            .frame(bar(ACCENT, 16, 7))
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    let name = viewing.path.as_ref().and_then(|path| path.file_name());
                    let name = name.unwrap_or_default().to_string_lossy();
                    let text = format!("Click an effect to attach to {name}");
                    ui.label(RichText::new(text).color(ON_ACCENT).strong());
                    if ui.button("Cancel").clicked() {
                        effects.picking = false;
                        state.screen = Screen::Viewer;
                    }
                });
            });
    }

    let shown = shown_models(library, tags);
    if library.folder.is_some() {
        egui::Panel::top("filters")
            .frame(bar(BASE, 16, 8))
            .show_separator_line(false)
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    let count = if library.scanning {
                        "Searching...".to_string()
                    } else if shown.len() == library.models.len() {
                        format!("{} models", shown.len())
                    } else {
                        format!("{} of {} models", shown.len(), library.models.len())
                    };
                    ui.weak(count);
                    ui.add_space(6.0);
                    if chip(ui, tags.only_favorites, "★ Favorites") {
                        tags.only_favorites = !tags.only_favorites;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().slider_width = 110.0;
                        ui.add(egui::Slider::new(&mut state.card, 110.0..=260.0).show_value(false))
                            .on_hover_text("Card size");
                        ui.weak("Size");
                        ui.add_space(8.0);
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            egui::ScrollArea::horizontal()
                                .id_salt("tag chips")
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        for tag in tags.all() {
                                            let selected = tags.filter.as_ref() == Some(&tag);
                                            if chip(ui, selected, &tag) {
                                                tags.filter = (!selected).then_some(tag);
                                            }
                                        }
                                    });
                                });
                        });
                    });
                });
            });
    }

    let pages = shown.len().div_ceil(cards.page_size).max(1);
    if std::mem::take(&mut state.find_page)
        && let Some(index) = shown
            .iter()
            .position(|(path, _)| Some(path) == viewing.path.as_ref())
    {
        state.page = index / cards.page_size;
    }
    state.page = state.page.min(pages - 1);
    if !shown.is_empty() {
        page_bar(root, state, cards, shown.len(), pages);
    }
    let first = state.page * cards.page_size;
    let page = &shown[first..shown.len().min(first + cards.page_size)];

    let rest = root.available_rect_before_wrap();
    root.painter().rect_filled(rest, 0.0, BASE);
    let builder = egui::UiBuilder::new().max_rect(rest.shrink2(egui::vec2(16.0, 4.0)));
    root.scope_builder(builder, |ui| {
        if library.folder.is_none() {
            welcome(ui, library);
            return;
        }
        if shown.is_empty() {
            if !library.scanning {
                ui.centered_and_justified(|ui| {
                    let text = if library.models.is_empty() {
                        "No .mdx or .mdl files in this folder"
                    } else {
                        "No models match your search or filters"
                    };
                    ui.label(RichText::new(text).size(18.0).weak());
                });
            }
            return;
        }
        if let Some(path) = gallery(ui, page, state, viewing, tags, cards) {
            if effects.picking {
                let points = viewing.summary.as_ref().map_or(&[][..], |s| &s.attachments);
                effects.add(path, points);
            } else if viewing.path.as_ref() != Some(&path) {
                open.write(OpenModel(path));
            }
            state.screen = Screen::Viewer;
        }
    });
}

/// แถบเลือกหน้าด้านล่าง
fn page_bar(root: &mut egui::Ui, state: &mut State, cards: &mut Cards, models: usize, pages: usize) {
    if !is_typing(root) {
        let (left, right) = root.input(|input| {
            (
                input.key_pressed(Key::ArrowLeft) || input.key_pressed(Key::PageUp),
                input.key_pressed(Key::ArrowRight) || input.key_pressed(Key::PageDown),
            )
        });
        if left {
            state.page = state.page.saturating_sub(1);
        } else if right {
            state.page = (state.page + 1).min(pages - 1);
        }
    }
    egui::Panel::bottom("pages")
        .exact_size(48.0)
        .resizable(false)
        .frame(bar(PANEL, 16, 9))
        .show(root, |ui| {
            ui.columns(3, |columns| {
                let first = state.page * cards.page_size;
                let last = models.min(first + cards.page_size);
                columns[0].horizontal_centered(|ui| {
                    ui.weak(format!("{} - {last} of {models}", first + 1));
                });
                columns[1].horizontal_centered(|ui| {
                    const BUTTON: egui::Vec2 = egui::vec2(40.0, 28.0);
                    const LABEL: f32 = 110.0;
                    let total = BUTTON.x * 4.0 + LABEL + ui.spacing().item_spacing.x * 4.0;
                    ui.add_space(((ui.available_width() - total) * 0.5).max(0.0));
                    let page = state.page;
                    let mut go = |ui: &mut egui::Ui, icon, hint, enabled, target| {
                        let button = egui::Button::new(icon).min_size(BUTTON);
                        if ui.add_enabled(enabled, button).on_hover_text(hint).clicked() {
                            state.page = target;
                        }
                    };
                    let back = page > 0;
                    let forward = page + 1 < pages;
                    go(ui, "⏮", "First page", back, 0);
                    go(ui, "◀", "Previous page (Left)", back, page.saturating_sub(1));
                    let text = format!("Page {} of {pages}", page + 1);
                    ui.add_sized([LABEL, 28.0], egui::Label::new(text));
                    go(ui, "▶", "Next page (Right)", forward, page + 1);
                    go(ui, "⏭", "Last page", forward, pages - 1);
                });
                let right = Layout::right_to_left(Align::Center);
                columns[2].with_layout(right, |ui| {
                    for size in PAGE_SIZES.into_iter().rev() {
                        if chip(ui, cards.page_size == size, &size.to_string()) {
                            // อยู่หน้าที่มีโมเดลแรกตัวเดิม
                            state.page = state.page * cards.page_size / size;
                            cards.set_page_size(size);
                        }
                    }
                    ui.weak("Per page")
                        .on_hover_text("Show fewer models if your computer feels slow");
                });
            });
        });
}

fn welcome(ui: &mut egui::Ui, library: &mut Library) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.36);
        ui.label(RichText::new("Browse your Warcraft III models").size(26.0).strong());
        ui.add_space(4.0);
        ui.weak("Choose the folder where you keep them, or drop a model or folder here.");
        ui.add_space(14.0);
        let button = primary("Open folder").min_size(egui::vec2(150.0, 38.0));
        if ui.add_enabled(!library.choosing, button).clicked() {
            library.choose_folder(Pick::Models);
        }
    });
}

fn folder_menu(ui: &mut egui::Ui, library: &mut Library) {
    let Some(folder) = library.folder.clone() else {
        return;
    };
    let name = folder.file_name().map_or_else(
        || folder.to_string_lossy().into_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let mut reopen = None;
    ui.menu_button(format!("{name}  ⏷"), |ui| {
        ui.weak(folder.to_string_lossy());
        if ui
            .add_enabled(!library.scanning, egui::Button::new("Rescan this folder"))
            .clicked()
        {
            reopen = Some(folder.clone());
            ui.close();
        }
        let others: Vec<&PathBuf> = library.recent.iter().filter(|f| **f != folder).collect();
        if !others.is_empty() {
            ui.separator();
            ui.weak("Recent");
        }
        for other in others {
            if ui.button(other.to_string_lossy()).clicked() {
                reopen = Some(other.clone());
                ui.close();
            }
        }
    });
    if let Some(folder) = reopen.filter(|folder| folder.is_dir()) {
        crate::save_folder(crate::MODEL_FOLDER, &folder);
        library.open_folder(folder);
    }
}

fn sort_menu(ui: &mut egui::Ui, library: &mut Library) {
    let mut sort = library.sort;
    let current = Sort::ALL.iter().find(|(value, _)| *value == sort);
    egui::ComboBox::from_id_salt("sort")
        .width(118.0)
        .selected_text(current.map_or("", |(_, name)| name))
        .show_ui(ui, |ui| {
            for (value, name) in Sort::ALL {
                ui.selectable_value(&mut sort, value, name);
            }
        });
    if sort != library.sort {
        library.sort = sort;
        sort.apply(&mut library.models);
    }
}

/// เลือกโฟลเดอร์เกม จุดสีบอกว่าตั้งไว้แล้วหรือยัง
fn game_button(ui: &mut egui::Ui, library: &mut Library) {
    let (dot, hint) = match &library.game {
        Some(game) => (
            GREEN,
            format!("{}\n{} archives. Click to change.", game.folder.display(), game.count()),
        ),
        None => (
            ORANGE,
            "Choose the Warcraft III folder (with war3.mpq)\nto show the game's own textures".into(),
        ),
    };
    let button = egui::Button::new("Game files").right_text(RichText::new("●").color(dot).size(10.0));
    if ui
        .add_enabled(!library.choosing, button)
        .on_hover_text(hint)
        .clicked()
    {
        library.choose_folder(Pick::Game);
    }
}

/// การ์ดรูปโมเดลเต็มหน้า
fn gallery(
    ui: &mut egui::Ui,
    page: &[(PathBuf, String)],
    state: &State,
    viewing: &Viewing,
    tags: &mut Tags,
    cards: &mut Cards,
) -> Option<PathBuf> {
    const NAME: f32 = 30.0;
    const GAP: f32 = 12.0;
    ui.spacing_mut().item_spacing = egui::Vec2::splat(GAP);
    let width = ui.available_width() - 14.0; // เว้นให้แถบเลื่อน
    let columns = ((width + GAP) / (state.card + GAP)).floor().max(1.0);
    // ยืดการ์ดให้เต็มความกว้างพอดี
    let side = (width + GAP) / columns - GAP;
    let columns = columns as usize;
    let mut picked = None;
    cards.page = page.iter().map(|(path, _)| path.clone()).collect();
    egui::ScrollArea::vertical()
        .id_salt(("gallery", state.page))
        .auto_shrink(false)
        // วาดเฉพาะแถวที่มองเห็น ใบที่เลื่อนพ้นจอจะหยุดเล่น
        .show_rows(ui, side + NAME, page.len().div_ceil(columns), |ui, rows| {
            for row in rows {
                ui.horizontal(|ui| {
                    for (path, relative) in page.iter().skip(row * columns).take(columns) {
                        let size = egui::vec2(side, side + NAME);
                        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                        let hovered = ui.rect_contains_pointer(rect);
                        let selected = viewing.path.as_ref() == Some(path);
                        ui.painter()
                            .rect_filled(rect, 8.0, if hovered { FIELD } else { PANEL });
                        let image = egui::Rect::from_min_size(rect.min, egui::Vec2::splat(side));
                        paint_picture(ui, image.shrink(4.0), path, cards);
                        let border = if selected {
                            Stroke::new(2.0, ACCENT)
                        } else if hovered {
                            Stroke::new(1.0, ACCENT)
                        } else {
                            Stroke::new(1.0, LINE)
                        };
                        ui.painter()
                            .rect_stroke(rect, 8.0, border, egui::StrokeKind::Inside);
                        let name = path.file_stem().unwrap_or_default().to_string_lossy();
                        let below = egui::Rect::from_min_max(image.left_bottom(), rect.max);
                        let layout = Layout::centered_and_justified(egui::Direction::TopDown);
                        ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(below.shrink2(egui::vec2(8.0, 2.0)))
                                .layout(layout),
                        )
                        .add(
                            egui::Label::new(name)
                                .truncate()
                                .selectable(false)
                                .sense(egui::Sense::hover()),
                        );
                        // ดาวขึ้นเมื่อชี้ หรือเมื่อเป็นรายการโปรดอยู่แล้ว
                        let favorite = tags.is_favorite(path);
                        let corner = egui::Rect::from_min_size(
                            image.right_top() + egui::vec2(-36.0, 8.0),
                            egui::Vec2::splat(28.0),
                        );
                        let star = ui.interact(corner, response.id.with("star"), egui::Sense::click());
                        if favorite || hovered {
                            ui.painter()
                                .circle_filled(corner.center(), 13.0, BASE.gamma_multiply(0.75));
                            ui.painter().text(
                                corner.center(),
                                egui::Align2::CENTER_CENTER,
                                if favorite { "★" } else { "☆" },
                                egui::FontId::proportional(16.0),
                                if favorite { GOLD } else { TEXT },
                            );
                        }
                        if star.clicked() {
                            tags.toggle_favorite(path);
                        } else if response.on_hover_text(relative).clicked() {
                            picked = Some(path.clone());
                        }
                    }
                });
            }
        });
    picked
}

fn paint_picture(
    ui: &egui::Ui,
    rect: egui::Rect,
    path: &Path,
    cards: &mut Cards,
) {
    cards.visible.insert(path.to_path_buf());
    if let Some(id) = cards.picture(path) {
        let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().image(id, rect, whole, Color32::WHITE);
        return;
    }
    let text = if cards.failed(path) { "Cannot open" } else { "Loading..." };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(13.0),
        ui.visuals().weak_text_color(),
    );
}

// ---------- รายละเอียดของโมเดล ----------

fn field(ui: &mut egui::Ui, name: &str, value: impl Into<String>) {
    ui.label(RichText::new(name).weak().size(12.0));
    ui.add(egui::Label::new(value.into()).wrap());
    ui.add_space(5.0);
}

fn info(ui: &mut egui::Ui, viewing: &Viewing, library: &Library, team: &mut ResMut<Team>) {
    let (Some(summary), Some(path)) = (&viewing.summary, &viewing.path) else {
        return;
    };
    field(ui, "File", path.file_name().unwrap_or_default().to_string_lossy());
    field(ui, "Folder", path.parent().unwrap_or(path).to_string_lossy());
    if let Some(file) = library.models.iter().find(|file| file.path == *path) {
        field(ui, "Size", format!("{:.1} KB", file.size as f64 / 1024.0));
    }
    field(ui, "Model name", summary.name.as_str());

    if summary.uses_team_color {
        ui.label(RichText::new("Team color").weak().size(12.0));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
            for (index, (name, [r, g, b])) in TEAMS.into_iter().enumerate() {
                let selected = team.0 == index;
                let border = if selected {
                    Stroke::new(2.0, Color32::WHITE)
                } else {
                    Stroke::NONE
                };
                let swatch = egui::Button::new("")
                    .fill(Color32::from_rgb(r, g, b))
                    .stroke(border)
                    .min_size(egui::vec2(30.0, 16.0));
                if ui.add(swatch).on_hover_text(name).clicked() && !selected {
                    team.0 = index;
                }
            }
        });
        ui.add_space(5.0);
    } else {
        field(ui, "Team color", "Not used");
    }

    egui::Grid::new("counts")
        .num_columns(2)
        .spacing([24.0, 5.0])
        .show(ui, |ui| {
            let mut row = |name: &str, value: String| {
                ui.weak(name);
                ui.label(value);
                ui.end_row();
            };
            row("Format version", summary.version.to_string());
            row("Polygons", summary.polygons.to_string());
            row("Vertices", summary.vertices.to_string());
            row("Geosets", summary.geosets.len().to_string());
            row("Animations", summary.animations.len().to_string());
            for (name, count) in &summary.counts {
                row(name, count.to_string());
            }
        });
    ui.separator();
}

fn textures(ui: &mut egui::Ui, viewing: &Viewing) {
    let Some(summary) = &viewing.summary else {
        return;
    };
    for texture in &summary.textures {
        let missing = viewing.missing.contains(&texture.path);
        ui.horizontal(|ui| {
            ui.weak(texture.index.to_string());
            let text = RichText::new(&texture.path);
            let text = if missing { text.color(ORANGE) } else { text };
            let label = ui.add(egui::Label::new(text).truncate());
            label.on_hover_text(if missing {
                format!("Missing: {}", texture.path)
            } else {
                texture.path.clone()
            });
        });
    }
    if summary.textures.is_empty() {
        ui.weak("No texture files");
    }
}

fn geosets(ui: &mut egui::Ui, viewing: &Viewing) {
    let Some(summary) = &viewing.summary else {
        return;
    };
    egui::Grid::new("geosets")
        .num_columns(4)
        .striped(true)
        .spacing([18.0, 4.0])
        .show(ui, |ui| {
            for title in ["#", "Polygons", "Vertices", "Material"] {
                ui.weak(title);
            }
            ui.end_row();
            for (index, geoset) in summary.geosets.iter().enumerate() {
                ui.weak(index.to_string());
                ui.label(geoset.polygons.to_string());
                ui.label(geoset.vertices.to_string());
                ui.label(geoset.material.to_string());
                ui.end_row();
            }
        });
}

/// ปัญหาที่เจอในโมเดลและ texture ที่หาย
fn checks_list(ui: &mut egui::Ui, viewing: &Viewing, has_game: bool) {
    if viewing.problems.is_empty() && viewing.missing.is_empty() {
        ui.colored_label(GREEN, "No problems found");
        return;
    }
    for problem in &viewing.problems {
        ui.add(egui::Label::new(RichText::new(problem).color(ORANGE)).wrap());
    }
    if !viewing.missing.is_empty() {
        ui.colored_label(ORANGE, format!("Missing textures ({})", viewing.missing.len()));
        ui.weak(if has_game {
            "Put these files next to the model, then click it again."
        } else {
            "These may come from the game. Set \"Game files\" in the library."
        });
        for name in &viewing.missing {
            ui.label(format!("    {name}"));
        }
    }
}

fn show_folder(folder: &std::path::Path) {
    let program = if cfg!(windows) { "explorer" } else { "xdg-open" };
    if let Err(error) = std::process::Command::new(program).arg(folder).spawn() {
        warn!("cannot open folder: {error}");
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
    let hint = "Pick an effect from the library";
    if ui
        .add(egui::Button::new("Attach an effect").selected(effects.picking))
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

// ---------- หน้าตา ----------

fn set_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        for (text, size) in [
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Small, 11.0),
        ] {
            style.text_styles.insert(text, egui::FontId::proportional(size));
        }
        style.spacing.button_padding = egui::vec2(11.0, 5.0);
        style.spacing.item_spacing = egui::vec2(8.0, 7.0);
        style.spacing.interact_size.y = 28.0;
        let visuals = &mut style.visuals;
        visuals.panel_fill = PANEL;
        visuals.window_fill = PANEL;
        visuals.window_stroke = Stroke::new(1.0, LINE);
        visuals.extreme_bg_color = BASE;
        visuals.faint_bg_color = Color32::from_rgb(40, 32, 26);
        visuals.weak_text_color = Some(Color32::from_rgb(172, 152, 132));
        visuals.selection.bg_fill = Color32::from_rgb(126, 74, 30);
        visuals.selection.stroke = Stroke::new(1.0, TEXT);
        visuals.slider_trailing_fill = true;
        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        for (widget, fill, line) in [
            (&mut widgets.inactive, FIELD, LINE),
            (&mut widgets.hovered, Color32::from_rgb(66, 51, 38), ACCENT),
            (&mut widgets.active, Color32::from_rgb(92, 64, 38), ACCENT),
            (&mut widgets.open, FIELD, ACCENT),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0, line);
            widget.fg_stroke = Stroke::new(1.0, TEXT);
            widget.corner_radius = egui::CornerRadius::same(6);
            widget.expansion = 0.0;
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
    // ตัวอังกฤษใช้ Segoe UI เหมือนโปรแกรม Windows ทั่วไป
    if let Ok(bytes) = std::fs::read(folder.join("segoeui.ttf")) {
        fonts
            .font_data
            .insert("segoe".into(), Arc::new(egui::FontData::from_owned(bytes)));
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            family.insert(0, "segoe".into());
        }
    }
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
