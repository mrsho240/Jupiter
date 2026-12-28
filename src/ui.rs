//! รูปตัวอย่างโมเดล วาดหลายตัวพร้อมกันอยู่เบื้องหลัง แล้วเก็บเป็น PNG ไว้ใช้ครั้งหน้า

use crate::model::{self, ModelSummary};
use crate::team_color::Team;
use crate::{settings_file, textures, Library};
use bevy::app::Propagate;
use bevy::asset::{LoadState, RenderAssetUsages};
use bevy::camera::visibility::RenderLayers;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::tasks::{block_on, poll_once, AsyncComputeTaskPool, Task};
use bevy_egui::egui::TextureId;
use bevy_egui::{EguiTextureHandle, EguiUserTextures};
use bevy_wc3::{Wc3Animation, Wc3ModelAsset, Wc3ModelInstance, Wc3NodeCamera};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::{fs, thread};

const SIZE: u32 = 192;
/// จำนวนรูปที่ทำพร้อมกัน แต่ละช่องมีกล้องและชั้นภาพของตัวเอง
const SLOTS: usize = 4;
/// จำนวนรูปที่เก็บในหน่วยความจำ
const KEEP: usize = 400;
const FOLDER: &str = "thumbnails";
const SWITCH: &str = "pictures.txt";
const BACKGROUND: Color = Color::srgb(0.09, 0.12, 0.17);

/// ชั้นภาพของช่อง กล้องหลัก (ชั้น 0) มองไม่เห็น
fn layer(slot: usize) -> RenderLayers {
    RenderLayers::layer(slot + 1)
}

/// ชั้นภาพทั้งหมด สำหรับแสงหลัก
pub fn layers_with_main() -> RenderLayers {
    RenderLayers::from_iter(0..=SLOTS)
}

/// วางแต่ละช่องไว้ไกลกัน แสงจากโมเดลจะได้ไม่ไปโดนตัวอื่น
fn place(slot: usize) -> Vec3 {
    Vec3::new(0.0, 0.0, -50_000.0 * (slot + 1) as f32)
}

#[derive(Resource)]
pub struct Thumbnails {
    /// แสดงรูปในรายชื่อด้านซ้าย
    pub enabled: bool,
    /// โมเดลที่กำลังแสดงอยู่บนจอ
    pub wanted: Vec<PathBuf>,
    ready: HashMap<PathBuf, (Handle<Image>, TextureId)>,
    failed: HashSet<PathBuf>,
    slots: [Option<Job>; SLOTS],
    targets: Vec<Handle<Image>>,
    /// เคยถ่ายติดแล้ว แปลว่าการ์ดจอพร้อม รูปที่ว่างหลังจากนี้คือว่างจริง
    proven: bool,
}

struct Job {
    path: PathBuf,
    cache: Option<PathBuf>,
    started: Instant,
    step: Step,
}

enum Step {
    Reading(Task<Option<ModelSummary>>),
    Drawing {
        root: Entity,
        model: Handle<Wc3ModelAsset>,
        textures: Vec<Handle<Image>>,
        sequence: usize,
        /// เวลาที่โหลดครบ
        posed: Option<Instant>,
        is_effect: bool,
        attempts: u32,
        /// ลายนิ้วมือของภาพครั้งก่อน ใช้ดูว่าโมเดลขึ้นครบแล้วหรือยัง
        last: Option<u64>,
        capturing: bool,
    },
}

#[derive(Component)]
pub struct ThumbnailCamera(usize);

#[derive(Component)]
pub struct ThumbnailModel;

impl Thumbnails {
    pub fn get(&self, path: &Path) -> Option<TextureId> {
        self.ready.get(path).map(|(_, id)| *id)
    }

    pub fn failed(&self, path: &Path) -> bool {
        self.failed.contains(path)
    }

    pub fn save_switch(&self) {
        if let Some(file) = settings_file(SWITCH) {
            let _ = fs::create_dir_all(file.parent().unwrap_or(Path::new("")));
            let _ = fs::write(file, if self.enabled { "on" } else { "off" });
        }
    }

    /// ทำรูปทั้งหมดใหม่ เช่น หลังเลือกโฟลเดอร์เกม
    pub fn redo(&mut self, egui_textures: &mut EguiUserTextures) {
        for (_, (image, _)) in self.ready.drain() {
            egui_textures.remove_image(image.id());
        }
        self.failed.clear();
        if let Some(folder) = settings_file(FOLDER) {
            let _ = fs::remove_dir_all(folder);
        }
    }
}

pub fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut targets = Vec::new();
    for slot in 0..SLOTS {
        let target = images.add(Image::new_target_texture(
            SIZE,
            SIZE,
            TextureFormat::Rgba8UnormSrgb,
            None,
        ));
        commands.spawn((
            Camera3d::default(),
            Tonemapping::None,
            Msaa::Sample4,
            Camera {
                order: -1 - slot as isize,
                is_active: false,
                clear_color: ClearColorConfig::Custom(BACKGROUND),
                ..default()
            },
            RenderTarget::Image(target.clone().into()),
            layer(slot),
            ThumbnailCamera(slot),
        ));
        targets.push(target);
    }
    let enabled = settings_file(SWITCH)
        .and_then(|file| fs::read_to_string(file).ok())
        .is_some_and(|text| text.trim() == "on");
    commands.insert_resource(Thumbnails {
        enabled,
        wanted: Vec::new(),
        ready: HashMap::new(),
        failed: HashSet::new(),
        slots: [const { None }; SLOTS],
        targets,
        proven: false,
    });
}

/// ชื่อไฟล์รูปเปลี่ยนตามวันที่และขนาดของโมเดล แก้โมเดลแล้วจะได้รูปใหม่
fn cache_file(path: &Path) -> Option<PathBuf> {
    let details = fs::metadata(path).ok()?;
    let mut hasher = DefaultHasher::new();
    (path, details.len(), details.modified().ok()?, SIZE).hash(&mut hasher);
    Some(settings_file(FOLDER)?.join(format!("{:016x}.png", hasher.finish())))
}

/// เลือกโมเดลถัดไปที่ต้องทำรูป
pub fn start(
    mut thumbnails: ResMut<Thumbnails>,
    mut egui_textures: ResMut<EguiUserTextures>,
    assets: Res<AssetServer>,
) {
    let thumbnails = &mut *thumbnails;
    let wanted = std::mem::take(&mut thumbnails.wanted);
    if thumbnails.ready.len() > KEEP {
        let visible: HashSet<&PathBuf> = wanted.iter().collect();
        thumbnails.ready.retain(|path, (image, _)| {
            let keep = visible.contains(path);
            if !keep {
                egui_textures.remove_image(image.id());
            }
            keep
        });
    }
    for path in wanted {
        let busy = thumbnails.slots.iter().flatten().any(|job| job.path == path);
        if busy || thumbnails.ready.contains_key(&path) || thumbnails.failed.contains(&path) {
            continue;
        }
        let free = thumbnails.slots.iter().position(Option::is_none);
        let cache = cache_file(&path);
        if let Some(file) = cache.as_ref().filter(|file| file.is_file()) {
            let image: Handle<Image> = assets.load(file.clone());
            let id = egui_textures.add_image(EguiTextureHandle::Strong(image.clone()));
            thumbnails.ready.insert(path, (image, id));
        } else if let Some(slot) = free {
            let file = path.clone();
            // อ่านไฟล์เบื้องหลัง หน้าต่างจะได้ไม่กระตุก
            let task = AsyncComputeTaskPool::get().spawn(async move { model::load(&file).ok() });
            thumbnails.slots[slot] = Some(Job {
                path,
                cache,
                started: Instant::now(),
                step: Step::Reading(task),
            });
        }
    }
}

/// รอให้โหลดครบ จัดท่า แล้วถ่ายรูป
pub fn work(
    mut commands: Commands,
    mut thumbnails: ResMut<Thumbnails>,
    mut animations: Query<&mut Wc3Animation, With<ThumbnailModel>>,
    mut cameras: Query<(Entity, &ThumbnailCamera, &mut Camera, &mut Transform)>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    library: Res<Library>,
    team: Res<Team>,
) {
    let thumbnails = &mut *thumbnails;
    for (camera_entity, &ThumbnailCamera(slot), mut camera, mut view) in &mut cameras {
        let Some(job) = &mut thumbnails.slots[slot] else {
            continue;
        };
        let too_long = job.started.elapsed().as_secs() > 30;
        match &mut job.step {
            Step::Reading(task) => {
                let Some(result) = block_on(poll_once(task)) else {
                    continue;
                };
                let Some(summary) = result else {
                    thumbnails.failed.insert(job.path.clone());
                    thumbnails.slots[slot] = None;
                    continue;
                };
                let bound = textures::bind(
                    &job.path,
                    &summary,
                    *team,
                    library.game.as_ref(),
                    &assets,
                    &mut images,
                );
                let model: Handle<Wc3ModelAsset> = assets.load(job.path.clone());
                let root = commands
                    .spawn((
                        Wc3ModelInstance::new(model.clone()),
                        bound.bindings,
                        Transform::from_translation(place(slot)),
                        Propagate(layer(slot)),
                        Wc3NodeCamera(camera_entity),
                        ThumbnailModel,
                    ))
                    .id();
                let is_effect = summary.vertices < 200;
                // เอฟเฟกต์มักเป็นแผ่นแบนบนพื้น ต้องมองจากมุมสูง
                let height = if is_effect { 1.2 } else { 0.25 };
                let direction = Vec3::new(1.0, -0.35, height).normalize();
                let target = place(slot) + summary.center;
                *view = Transform::from_translation(target + direction * summary.radius * 2.4)
                    .looking_at(target, Vec3::Z);
                camera.is_active = true;
                let sequence = summary
                    .animations
                    .iter()
                    .position(|a| a.name.to_lowercase().starts_with("stand"))
                    .unwrap_or(0);
                job.step = Step::Drawing {
                    root,
                    model,
                    textures: bound.loading,
                    sequence,
                    posed: None,
                    is_effect,
                    attempts: 0,
                    last: None,
                    capturing: false,
                };
            }
            Step::Drawing {
                root,
                model,
                textures,
                sequence,
                posed,
                is_effect,
                attempts,
                capturing,
                ..
            } => {
                if too_long || matches!(assets.load_state(&*model), LoadState::Failed(_)) {
                    commands.entity(*root).try_despawn();
                    camera.is_active = false;
                    thumbnails.failed.insert(job.path.clone());
                    thumbnails.slots[slot] = None;
                    continue;
                }
                if *capturing {
                    continue;
                }
                let Ok(mut animation) = animations.get_mut(*root) else {
                    continue;
                };
                let Some(since) = *posed else {
                    let loaded = textures.iter().all(|texture| {
                        matches!(
                            assets.load_state(texture),
                            LoadState::Loaded | LoadState::Failed(_)
                        )
                    });
                    if loaded {
                        animation.play_immediately(*sequence);
                        *posed = Some(Instant::now());
                    }
                    continue;
                };
                // เอฟเฟกต์ต้องเล่นสักพักถึงจะเห็น
                let wait = match (*attempts, *is_effect) {
                    (0, true) => 400,
                    _ => 100,
                };
                if since.elapsed().as_millis() < wait {
                    continue;
                }
                animation.playing = false; // หยุดนิ่งไว้ จะได้เทียบภาพสองครั้งได้
                *capturing = true;
                commands
                    .spawn((
                        Screenshot::image(thumbnails.targets[slot].clone()),
                        Shot(slot),
                    ))
                    .observe(finish);
            }
        }
    }
}

/// รูปที่ถ่ายเป็นของช่องไหน
#[derive(Component)]
struct Shot(usize);

fn finish(
    captured: On<ScreenshotCaptured>,
    shots: Query<&Shot>,
    mut commands: Commands,
    mut thumbnails: ResMut<Thumbnails>,
    mut egui_textures: ResMut<EguiUserTextures>,
    mut images: ResMut<Assets<Image>>,
    mut cameras: Query<(&ThumbnailCamera, &mut Camera)>,
) {
    let Ok(&Shot(slot)) = shots.get(captured.entity) else {
        return;
    };
    let mut image = captured.image.clone();
    image.asset_usage = RenderAssetUsages::default();
    let mut blank = true;
    let mut hasher = DefaultHasher::new();
    if let Some(data) = &mut image.data {
        let first = [data[0], data[1], data[2]];
        for pixel in data.chunks_exact_mut(4) {
            blank &= pixel[..3] == first;
            pixel[3] = 255;
        }
        data.hash(&mut hasher);
    }
    thumbnails.proven |= !blank;
    let proven = thumbnails.proven;
    let Some(mut job) = thumbnails.slots[slot].take() else {
        return;
    };
    let Step::Drawing {
        root,
        posed,
        attempts,
        last,
        capturing,
        ..
    } = &mut job.step
    else {
        return;
    };
    // โมเดลอาจขึ้นมาทีละส่วน ภาพต้องเหมือนกันสองครั้งติดถึงจะใช้ได้
    // และถ้ายังว่าง การ์ดจออาจยังเตรียม shader ไม่เสร็จ
    *attempts += 1;
    let fingerprint = Some(hasher.finish());
    let same = std::mem::replace(last, fingerprint) == fingerprint;
    if *attempts < 8 && (!same || (blank && !proven)) {
        *posed = Some(Instant::now());
        *capturing = false;
        thumbnails.slots[slot] = Some(job);
        return;
    }
    commands.entity(*root).try_despawn();
    for (camera, mut settings) in &mut cameras {
        if camera.0 == slot {
            settings.is_active = false;
        }
    }
    if let Some(file) = job.cache.filter(|_| !blank || proven) {
        let picture = image.clone();
        thread::spawn(move || {
            let Ok(picture) = picture.try_into_dynamic() else {
                return;
            };
            let _ = fs::create_dir_all(file.parent().unwrap_or(Path::new("")));
            // สลับไฟล์ตอนเขียนเสร็จ จะได้ไม่มีใครอ่านเจอไฟล์ครึ่ง ๆ
            let temporary = file.with_extension("new.png");
            let saved = picture
                .save(&temporary)
                .map_err(|error| error.to_string())
                .and_then(|_| fs::rename(&temporary, &file).map_err(|error| error.to_string()));
            if let Err(error) = saved {
                warn!("cannot save thumbnail: {error}");
            }
        });
    }
    let handle = images.add(image);
    let id = egui_textures.add_image(EguiTextureHandle::Strong(handle.clone()));
    thumbnails.ready.insert(job.path, (handle, id));
}