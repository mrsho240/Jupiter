//! การ์ดในคลัง เล่น animation สดทุกใบในหน้าที่เปิดอยู่
//!
//! แต่ละใบมีกล้อง ภาพปลายทาง และชั้นภาพของตัวเอง ใช้วนซ้ำเมื่อเปลี่ยนหน้า

use crate::model::{self, ModelSummary};
use crate::team_color::Team;
use crate::{settings_file, textures, Library};
use bevy::app::Propagate;
use bevy::asset::LoadState;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::cluster::ClusterConfig;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::tasks::{block_on, poll_once, AsyncComputeTaskPool, Task};
use bevy_egui::egui::TextureId;
use bevy_egui::{EguiTextureHandle, EguiUserTextures};
use bevy_wc3::{Wc3Animation, Wc3ModelAsset, Wc3ModelInstance, Wc3NodeCamera};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::{fs, thread};

pub const PAGE_SIZES: [usize; 3] = [10, 30, 50];
const MAX: usize = PAGE_SIZES[PAGE_SIZES.len() - 1];
const SIZE: u32 = 256;
const BACKGROUND: Color = Color::srgb(0.165, 0.13, 0.105);
const PAGE_FILE: &str = "page_size.txt";
/// อ่านไฟล์พร้อมกันไม่เกินเท่านี้
const READERS: usize = 8;
/// เวลาต่อเฟรมที่ให้ใช้วางโมเดลใหม่ หน้าต่างจะได้ไม่ค้างตอนโหลด
const BUDGET_MS: u128 = 8;
/// ถ้าเห็นการ์ดเกินนี้ ให้สลับกันวาดใบละเฟรมเว้นเฟรม
const EVERY_FRAME: usize = 16;

/// ชั้นภาพของการ์ด กล้องหลัก (ชั้น 0) มองไม่เห็น
fn layer(slot: usize) -> RenderLayers {
    RenderLayers::layer(slot + 1)
}

/// ชั้นภาพทั้งหมด สำหรับแสงหลัก
pub fn layers_with_main() -> RenderLayers {
    RenderLayers::from_iter(0..=MAX)
}

/// วางแต่ละใบห่างกัน แสงจากโมเดลจะได้ไม่ไปโดนตัวอื่น
fn place(slot: usize) -> Vec3 {
    const FAR: f32 = 10_000.0;
    Vec3::new((slot % 8) as f32, (slot / 8) as f32, -2.0) * FAR
}

#[derive(Resource)]
pub struct Cards {
    pub page_size: usize,
    /// โมเดลทุกตัวในหน้านี้ หน้าจอใส่ให้ทุกเฟรมที่เปิดคลังอยู่
    pub page: Vec<PathBuf>,
    /// โมเดลที่เห็นบนจอจริง (ไม่ได้เลื่อนเลยไป)
    pub visible: HashSet<PathBuf>,
    slots: Vec<Slot>,
    by_path: HashMap<PathBuf, usize>,
    /// เปิดคลังอยู่
    showing: bool,
    frame: usize,
}

struct Slot {
    camera: Entity,
    texture: TextureId,
    card: Option<Card>,
}

struct Card {
    path: PathBuf,
    started: Instant,
    stage: Stage,
}

enum Stage {
    Queued,
    Reading(Task<Option<ModelSummary>>),
    Loading {
        root: Entity,
        model: Handle<Wc3ModelAsset>,
        textures: Vec<Handle<Image>>,
        sequence: usize,
    },
    Playing {
        root: Entity,
    },
    Failed,
}

#[derive(Component)]
pub struct CardCamera;

/// โมเดลที่อยู่ในการ์ด
#[derive(Component)]
pub struct CardModel;

impl Cards {
    /// ภาพสดของโมเดล ถ้าพร้อมแล้ว
    pub fn picture(&self, path: &Path) -> Option<TextureId> {
        let slot = &self.slots[*self.by_path.get(path)?];
        let playing = matches!(slot.card.as_ref()?.stage, Stage::Playing { .. });
        playing.then_some(slot.texture)
    }

    pub fn failed(&self, path: &Path) -> bool {
        self.by_path.get(path).is_some_and(|slot| {
            let card = self.slots[*slot].card.as_ref();
            card.is_some_and(|card| matches!(card.stage, Stage::Failed))
        })
    }

    /// มีการ์ดเล่นหรือโหลดอยู่บนจอ
    pub fn busy(&self) -> bool {
        self.showing && !self.by_path.is_empty()
    }

    pub fn set_page_size(&mut self, size: usize) {
        self.page_size = size;
        crate::save_text(PAGE_FILE, &size.to_string());
    }

    /// โหลดการ์ดใหม่ทั้งหมด เช่น หลังเลือกโฟลเดอร์เกม
    pub fn reload(&mut self, commands: &mut Commands) {
        for slot in &mut self.slots {
            slot.clear(commands);
        }
        self.by_path.clear();
    }
}

impl Slot {
    fn clear(&mut self, commands: &mut Commands) {
        if let Some(card) = self.card.take()
            && let Stage::Loading { root, .. } | Stage::Playing { root } = card.stage
        {
            commands.entity(root).try_despawn();
        }
    }
}

pub fn setup(mut commands: Commands) {
    let page_size = settings_file(PAGE_FILE)
        .and_then(|file| fs::read_to_string(file).ok())
        .and_then(|text| text.trim().parse().ok())
        .filter(|size| PAGE_SIZES.contains(size))
        .unwrap_or(30);
    commands.insert_resource(Cards {
        page_size,
        page: Vec::new(),
        visible: HashSet::new(),
        slots: Vec::new(),
        by_path: HashMap::new(),
        showing: false,
        frame: 0,
    });
    // รุ่นก่อนเก็บรูปนิ่งไว้ในเครื่อง ตอนนี้ไม่ใช้แล้ว ลบคืนพื้นที่ให้
    if let Some(old) = settings_file("thumbnails") {
        thread::spawn(move || {
            let _ = fs::remove_dir_all(old);
        });
    }
}

fn new_slot(
    index: usize,
    commands: &mut Commands,
    images: &mut Assets<Image>,
    egui_textures: &mut EguiUserTextures,
) -> Slot {
    let target = images.add(Image::new_target_texture(
        SIZE,
        SIZE,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    let camera = commands
        .spawn((
            Camera3d::default(),
            Tonemapping::None,
            Msaa::Sample4,
            ClusterConfig::Single,
            Camera {
                order: -1 - index as isize,
                is_active: false,
                clear_color: ClearColorConfig::Custom(BACKGROUND),
                ..default()
            },
            RenderTarget::Image(target.clone().into()),
            layer(index),
            CardCamera,
        ))
        .id();
    Slot {
        camera,
        texture: egui_textures.add_image(EguiTextureHandle::Strong(target)),
        card: None,
    }
}

/// ให้ช่องต่าง ๆ ตรงกับโมเดลในหน้าที่เปิดอยู่
pub fn assign(
    mut commands: Commands,
    mut cards: ResMut<Cards>,
    mut images: ResMut<Assets<Image>>,
    mut egui_textures: ResMut<EguiUserTextures>,
) {
    let cards = &mut *cards;
    let page = std::mem::take(&mut cards.page);
    cards.showing = !page.is_empty();
    if !cards.showing {
        return; // ดูโมเดลอยู่ เก็บการ์ดไว้ กลับมาจะได้ไม่ต้องโหลดใหม่
    }
    let wanted: HashSet<&PathBuf> = page.iter().collect();
    for slot in &mut cards.slots {
        if slot.card.as_ref().is_some_and(|card| !wanted.contains(&card.path)) {
            slot.clear(&mut commands);
        }
    }
    cards.by_path.retain(|path, _| wanted.contains(path));
    for path in page.into_iter().take(MAX) {
        if cards.by_path.contains_key(&path) {
            continue;
        }
        let free = cards.slots.iter().position(|slot| slot.card.is_none());
        let index = free.unwrap_or_else(|| {
            let index = cards.slots.len();
            let slot = new_slot(index, &mut commands, &mut images, &mut egui_textures);
            cards.slots.push(slot);
            index
        });
        cards.slots[index].card = Some(Card {
            path: path.clone(),
            started: Instant::now(),
            stage: Stage::Queued,
        });
        cards.by_path.insert(path, index);
    }
}

/// โหลด วาง และเล่นโมเดลในการ์ด
pub fn update(
    mut commands: Commands,
    mut cards: ResMut<Cards>,
    mut cameras: Query<(&mut Camera, &mut Transform), With<CardCamera>>,
    mut animations: Query<&mut Wc3Animation, With<CardModel>>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    library: Res<Library>,
    team: Res<Team>,
) {
    let cards = &mut *cards;
    cards.frame = cards.frame.wrapping_add(1);
    let visible = std::mem::take(&mut cards.visible);
    let turns = if visible.len() > EVERY_FRAME { 2 } else { 1 };
    let mut reading = cards
        .slots
        .iter()
        .flat_map(|slot| &slot.card)
        .filter(|card| matches!(card.stage, Stage::Reading(_)))
        .count();
    let frame_start = Instant::now();

    // ใบที่เห็นอยู่ได้โหลดก่อน
    let mut order: Vec<usize> = (0..cards.slots.len()).collect();
    order.sort_by_key(|index| {
        let card = cards.slots[*index].card.as_ref();
        !card.is_some_and(|card| visible.contains(&card.path))
    });
    for index in order {
        let slot = &mut cards.slots[index];
        let Ok((mut camera, mut view)) = cameras.get_mut(slot.camera) else {
            continue; // กล้องเพิ่งสร้าง รอเฟรมหน้า
        };
        let Some(card) = &mut slot.card else {
            set_active(&mut camera, false);
            continue;
        };
        let on_screen = cards.showing && visible.contains(&card.path);
        set_active(
            &mut camera,
            on_screen
                && matches!(card.stage, Stage::Playing { .. })
                && (index + cards.frame) % turns == 0,
        );
        match &mut card.stage {
            Stage::Queued => {
                if cards.showing && reading < READERS {
                    reading += 1;
                    let file = card.path.clone();
                    let task =
                        AsyncComputeTaskPool::get().spawn(async move { model::load(&file).ok() });
                    card.stage = Stage::Reading(task);
                }
            }
            Stage::Reading(task) => {
                if frame_start.elapsed().as_millis() > BUDGET_MS {
                    continue;
                }
                let Some(result) = block_on(poll_once(task)) else {
                    continue;
                };
                let Some(summary) = result else {
                    card.stage = Stage::Failed;
                    continue;
                };
                let bound = textures::bind(
                    &card.path,
                    &summary,
                    *team,
                    library.game.as_ref(),
                    &assets,
                    &mut images,
                );
                let model: Handle<Wc3ModelAsset> = assets.load(card.path.clone());
                let root = commands
                    .spawn((
                        Wc3ModelInstance::new(model.clone()),
                        bound.bindings,
                        Transform::from_translation(place(index)),
                        Propagate(layer(index)),
                        Wc3NodeCamera(slot.camera),
                        CardModel,
                    ))
                    .id();
                *view = frame_model(&summary, place(index));
                card.started = Instant::now();
                card.stage = Stage::Loading {
                    root,
                    model,
                    textures: bound.loading,
                    sequence: first_animation(&summary),
                };
            }
            Stage::Loading {
                root,
                model,
                textures,
                sequence,
            } => {
                let too_long = card.started.elapsed().as_secs() > 30;
                if too_long || matches!(assets.load_state(&*model), LoadState::Failed(_)) {
                    commands.entity(*root).try_despawn();
                    card.stage = Stage::Failed;
                    continue;
                }
                let loaded = textures.iter().all(|texture| {
                    matches!(
                        assets.load_state(texture),
                        LoadState::Loaded | LoadState::Failed(_)
                    )
                });
                if loaded && let Ok(mut animation) = animations.get_mut(*root) {
                    animation.play_immediately(*sequence);
                    card.stage = Stage::Playing { root: *root };
                }
            }
            Stage::Playing { root } => {
                let Ok(mut animation) = animations.get_mut(*root) else {
                    continue;
                };
                // ใบที่ไม่เห็นให้หยุดไว้ ไม่กินแรงเครื่อง
                if animation.playing != on_screen {
                    animation.playing = on_screen;
                }
                if !on_screen {
                    continue;
                }
                // ท่าที่เล่นครั้งเดียว ให้เริ่มใหม่ไปเรื่อย ๆ
                let current = animation.sequence();
                let Some(sequence) = animation.sequences().get(current) else {
                    continue;
                };
                let length = f64::from(sequence.interval[1].saturating_sub(sequence.interval[0]));
                if sequence.flags.non_looping() && animation.elapsed_ms() > length + 400.0 {
                    animation.play_immediately(current);
                }
            }
            Stage::Failed => {}
        }
    }
}

fn set_active(camera: &mut Mut<Camera>, active: bool) {
    if camera.is_active != active {
        camera.is_active = active;
    }
}

/// มุมกล้องที่เห็นโมเดลทั้งตัว
fn frame_model(summary: &ModelSummary, origin: Vec3) -> Transform {
    // เอฟเฟกต์มักเป็นแผ่นแบนบนพื้น ต้องมองจากมุมสูง
    let height = if summary.vertices < 200 { 1.2 } else { 0.25 };
    let direction = Vec3::new(1.0, -0.35, height).normalize();
    let target = origin + summary.center;
    Transform::from_translation(target + direction * summary.radius * 2.4)
        .looking_at(target, Vec3::Z)
}

fn first_animation(summary: &ModelSummary) -> usize {
    summary
        .animations
        .iter()
        .position(|a| a.name.to_lowercase().starts_with("stand"))
        .unwrap_or(0)
}
