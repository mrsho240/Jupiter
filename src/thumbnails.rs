//! รูปตัวอย่างในรายชื่อ วาดทีละตัวอยู่เบื้องหลัง แล้วเก็บเป็น PNG ไว้ใช้ครั้งหน้า

use crate::team_color::Team;
use crate::{model, settings_file, textures, Library};
use bevy::app::Propagate;
use bevy::asset::{LoadState, RenderAssetUsages};
use bevy::camera::visibility::RenderLayers;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy_egui::egui::TextureId;
use bevy_egui::{EguiTextureHandle, EguiUserTextures};
use bevy_wc3::{Wc3Animation, Wc3ModelAsset, Wc3ModelInstance, Wc3NodeCamera};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::{fs, thread};

/// ขนาดรูปที่วาด (แสดงเล็กกว่านี้ครึ่งหนึ่ง จะได้คมบนจอความละเอียดสูง)
const SIZE: u32 = 96;
/// ชั้นภาพของโมเดลที่กำลังถ่ายรูป กล้องหลักมองไม่เห็น
pub const LAYER: usize = 1;
/// วางไว้ไกลจากโมเดลหลัก แสงจากโมเดลจะได้ไม่ไปโดนกัน
const FAR_AWAY: Vec3 = Vec3::new(0.0, 0.0, -50_000.0);
/// จำนวนรูปที่เก็บในหน่วยความจำ
const KEEP: usize = 600;
const FOLDER: &str = "thumbnails";
const SWITCH: &str = "pictures.txt";
const BACKGROUND: Color = Color::srgb(0.17, 0.18, 0.22);

#[derive(Resource)]
pub struct Thumbnails {
    pub enabled: bool,
    /// โมเดลที่กำลังแสดงอยู่ในรายชื่อ
    pub wanted: Vec<PathBuf>,
    ready: HashMap<PathBuf, (Handle<Image>, TextureId)>,
    failed: HashSet<PathBuf>,
    job: Option<Job>,
    target: Handle<Image>,
}

struct Job {
    path: PathBuf,
    cache: Option<PathBuf>,
    root: Entity,
    model: Handle<Wc3ModelAsset>,
    textures: Vec<Handle<Image>>,
    sequence: usize,
    started: Instant,
    /// เวลาที่โหลดครบ
    posed: Option<Instant>,
    /// แผ่นเอฟเฟกต์ต้องเล่นสักพักถึงจะเห็น
    is_effect: bool,
    attempts: u32,
    capturing: bool,
}

#[derive(Component)]
pub struct ThumbnailCamera;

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
}

pub fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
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
            order: -1,
            is_active: false,
            clear_color: ClearColorConfig::Custom(BACKGROUND),
            ..default()
        },
        RenderTarget::Image(target.clone().into()),
        RenderLayers::layer(LAYER),
        ThumbnailCamera,
    ));
    let enabled = settings_file(SWITCH)
        .and_then(|file| fs::read_to_string(file).ok())
        .is_none_or(|text| text.trim() != "off");
    commands.insert_resource(Thumbnails {
        enabled,
        wanted: Vec::new(),
        ready: HashMap::new(),
        failed: HashSet::new(),
        job: None,
        target,
    });
}

/// ชื่อไฟล์รูปเปลี่ยนตามวันที่และขนาดของโมเดล แก้โมเดลแล้วจะได้รูปใหม่
fn cache_file(path: &Path) -> Option<PathBuf> {
    let details = fs::metadata(path).ok()?;
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    details.len().hash(&mut hasher);
    details.modified().ok()?.hash(&mut hasher);
    Some(settings_file(FOLDER)?.join(format!("{:016x}.png", hasher.finish())))
}

/// เลือกโมเดลถัดไปที่ต้องทำรูป
pub fn start(
    mut commands: Commands,
    mut thumbnails: ResMut<Thumbnails>,
    mut egui_textures: ResMut<EguiUserTextures>,
    camera: Single<(Entity, &mut Camera, &mut Transform), With<ThumbnailCamera>>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    library: Res<Library>,
    team: Res<Team>,
) {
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
    let (camera_entity, mut camera, mut view) = camera.into_inner();
    for path in wanted {
        if thumbnails.ready.contains_key(&path) || thumbnails.failed.contains(&path) {
            continue;
        }
        if thumbnails.job.as_ref().is_some_and(|job| job.path == path) {
            continue;
        }
        let cache = cache_file(&path);
        if let Some(file) = cache.as_ref().filter(|file| file.is_file()) {
            let image: Handle<Image> = assets.load(file.clone());
            let id = egui_textures.add_image(EguiTextureHandle::Strong(image.clone()));
            thumbnails.ready.insert(path, (image, id));
            continue;
        }
        if thumbnails.job.is_some() {
            continue;
        }
        let Ok(summary) = model::load(&path) else {
            thumbnails.failed.insert(path);
            continue;
        };
        let bound = textures::bind(
            &path,
            &summary,
            *team,
            library.game.as_ref(),
            &assets,
            &mut images,
        );
        let handle: Handle<Wc3ModelAsset> = assets.load(path.clone());
        let root = commands
            .spawn((
                Wc3ModelInstance::new(handle.clone()),
                bound.bindings,
                Transform::from_translation(FAR_AWAY),
                Propagate(RenderLayers::layer(LAYER)),
                Wc3NodeCamera(camera_entity),
                ThumbnailModel,
            ))
            .id();
        let target = FAR_AWAY + summary.center;
        let is_effect = summary.vertices < 200;
        // เอฟเฟกต์มักเป็นแผ่นแบนบนพื้น ต้องมองจากมุมสูง
        let height = if is_effect { 1.2 } else { 0.25 };
        let direction = Vec3::new(1.0, -0.35, height).normalize();
        *view = Transform::from_translation(target + direction * summary.radius * 2.1)
            .looking_at(target, Vec3::Z);
        camera.is_active = true;
        let sequence = summary
            .animations
            .iter()
            .position(|a| a.name.to_lowercase().starts_with("stand"))
            .unwrap_or(0);
        thumbnails.job = Some(Job {
            path,
            cache,
            root,
            model: handle,
            textures: bound.loading,
            sequence,
            started: Instant::now(),
            posed: None,
            is_effect,
            attempts: 0,
            capturing: false,
        });
    }
}

/// รอให้โหลดครบ จัดท่า แล้วถ่ายรูป
pub fn work(
    mut commands: Commands,
    mut thumbnails: ResMut<Thumbnails>,
    mut animations: Query<&mut Wc3Animation, With<ThumbnailModel>>,
    mut camera: Single<&mut Camera, With<ThumbnailCamera>>,
    assets: Res<AssetServer>,
) {
    let thumbnails = &mut *thumbnails;
    let Some(job) = &mut thumbnails.job else {
        return;
    };
    let broken = matches!(assets.load_state(&job.model), LoadState::Failed(_));
    if broken || job.started.elapsed().as_secs() > 30 {
        commands.entity(job.root).try_despawn();
        camera.is_active = false;
        thumbnails.failed.insert(job.path.clone());
        thumbnails.job = None;
        return;
    }
    if job.capturing {
        return;
    }
    let Ok(mut animation) = animations.get_mut(job.root) else {
        return;
    };
    let Some(posed) = job.posed else {
        let loaded = job.textures.iter().all(|texture| {
            matches!(
                assets.load_state(texture),
                LoadState::Loaded | LoadState::Failed(_)
            )
        });
        if loaded {
            animation.play_immediately(job.sequence);
            job.posed = Some(Instant::now());
        }
        return;
    };
    let wait = if job.is_effect { 700 } else { 250 };
    if posed.elapsed().as_millis() < wait {
        return;
    }
    job.capturing = true;
    commands
        .spawn(Screenshot::image(thumbnails.target.clone()))
        .observe(finish);
}

fn finish(
    captured: On<ScreenshotCaptured>,
    mut commands: Commands,
    mut thumbnails: ResMut<Thumbnails>,
    mut egui_textures: ResMut<EguiUserTextures>,
    mut images: ResMut<Assets<Image>>,
    mut camera: Single<&mut Camera, With<ThumbnailCamera>>,
) {
    let Some(mut job) = thumbnails.job.take() else {
        return;
    };
    let mut image = captured.image.clone();
    image.asset_usage = RenderAssetUsages::default();
    let mut blank = true;
    if let Some(data) = &mut image.data {
        let first = [data[0], data[1], data[2]];
        for pixel in data.chunks_exact_mut(4) {
            blank &= pixel[..3] == first;
            pixel[3] = 255;
        }
    }
    // การ์ดจออาจยังเตรียม shader ไม่เสร็จ รอแล้วลองใหม่
    job.attempts += 1;
    if blank && job.attempts < 5 {
        job.posed = Some(Instant::now());
        job.capturing = false;
        thumbnails.job = Some(job);
        return;
    }
    commands.entity(job.root).try_despawn();
    camera.is_active = false;
    // รูปว่างไม่เก็บลงดิสก์ เผื่อครั้งหน้าถ่ายติด
    if let Some(file) = job.cache.filter(|_| !blank) {
        let picture = image.clone();
        thread::spawn(move || {
            let Ok(picture) = picture.try_into_dynamic() else {
                return;
            };
            let _ = fs::create_dir_all(file.parent().unwrap_or(Path::new("")));
            if let Err(error) = picture.save(&file) {
                warn!("cannot save thumbnail: {error}");
            }
        });
    }
    let handle = images.add(image);
    let id = egui_textures.add_image(EguiTextureHandle::Strong(handle.clone()));
    thumbnails.ready.insert(job.path, (handle, id));
}