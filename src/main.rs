// ตอน build --release จะไม่มีหน้าต่างดำโผล่มาด้วย
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod export;
mod game_files;
mod model;
mod node_flags;
mod playback;
mod team_color;
mod ui;

use bevy::asset::{LoadState, RenderAssetUsages, UnapprovedPathMode};
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{
    ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor,
};
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::{FileDragAndDrop, PrimaryWindow};
use bevy_egui::{EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass, PrimaryEguiContext};
use bevy_wc3::{
    Wc3BevyPlugin, Wc3ModelAsset, Wc3ModelInstance, Wc3TextureBindings,
    Wc3TextureSlot,
};
use game_files::{GameFiles, Pixels};
use model::{ModelSummary, TextureRef};
use team_color::Team;
use std::f32::consts::FRAC_PI_2;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::{env, fs, thread};

/// โฟลเดอร์ที่เปิดอยู่ และรายชื่อโมเดลในนั้น
#[derive(Resource)]
pub struct Library {
    pub folder: Option<PathBuf>,
    pub models: Vec<PathBuf>,
    pub scanning: bool,
    pub choosing: bool,
    pub search: String,
    /// ไฟล์เกม สำหรับ texture ที่มากับ Warcraft III
    pub game: Option<GameFiles>,
    pub game_error: Option<String>,
    sender: Sender<Found>,
    receiver: Mutex<Receiver<Found>>,
}

/// ผลจากงานที่ทำอยู่เบื้องหลัง (หน้าต่างจะได้ไม่ค้าง)
enum Found {
    Chosen(Pick, Option<PathBuf>),
    Models(PathBuf, Vec<PathBuf>),
}

/// กำลังเลือกโฟลเดอร์อะไร
#[derive(Clone)]
pub enum Pick {
    Models,
    Game,
    /// ที่เก็บไฟล์สำหรับ import ของโมเดลนี้
    Export(PathBuf),
}

impl Library {
    pub fn choose_folder(&mut self, pick: Pick) {
        if self.choosing {
            return;
        }
        self.choosing = true;
        let sender = self.sender.clone();
        let (title, start) = match &pick {
            Pick::Models => ("Choose a model folder", self.folder.clone()),
            Pick::Game => (
                "Choose the Warcraft III folder (with war3.mpq)",
                self.game.as_ref().map(|game| game.folder.clone()),
            ),
            Pick::Export(model) => (
                "Choose where to save the import folder",
                model.parent().map(Path::to_path_buf),
            ),
        };
        thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new().set_title(title);
            if let Some(start) = start {
                dialog = dialog.set_directory(start);
            }
            let _ = sender.send(Found::Chosen(pick, dialog.pick_folder()));
        });
    }

    fn open_game(&mut self, folder: &Path) {
        match GameFiles::open(folder) {
            Ok(game) => {
                self.game = Some(game);
                self.game_error = None;
            }
            Err(error) => self.game_error = Some(error),
        }
    }

    pub fn open_folder(&mut self, folder: PathBuf) {
        self.scanning = true;
        if self.folder.as_ref() != Some(&folder) {
            self.models.clear();
            self.folder = Some(folder.clone());
        }
        let sender = self.sender.clone();
        thread::spawn(move || {
            let models = model::find_models(&folder);
            let _ = sender.send(Found::Models(folder, models));
        });
    }
}

/// โมเดลที่กำลังดูอยู่
#[derive(Resource, Default)]
pub struct Viewing {
    pub path: Option<PathBuf>,
    pub summary: Option<ModelSummary>,
    pub missing: Vec<String>,
    pub error: Option<String>,
    pub problems: Vec<String>,
    /// ผลของการเตรียมไฟล์ import ครั้งล่าสุด
    pub export: Option<Result<export::Report, String>>,
    handle: Option<Handle<Wc3ModelAsset>>,
}

/// พื้นที่ตรงกลางที่ใช้แสดง 3D (หน่วยเดียวกับตำแหน่งเมาส์)
#[derive(Resource, Default)]
pub struct ViewArea(pub Rect);

#[derive(Message)]
pub struct OpenModel(pub PathBuf);

#[derive(Component)]
pub struct OrbitCamera {
    target: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
    min_distance: f32,
}

fn main() {
    let (sender, receiver) = channel();
    App::new()
        .add_plugins((
            DefaultPlugins
                .set(AssetPlugin {
                    // ให้เปิดไฟล์จากโฟลเดอร์ไหนก็ได้ในเครื่อง
                    unapproved_path_mode: UnapprovedPathMode::Allow,
                    ..default()
                })
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Jupiter".into(),
                        ..default()
                    }),
                    ..default()
                }),
            Wc3BevyPlugin,
            EguiPlugin::default(),
        ))
        .init_asset_loader::<node_flags::FixedModelLoader>()
        .insert_resource(ClearColor(Color::srgb(0.13, 0.14, 0.17)))
        .insert_resource(Library {
            folder: None,
            models: Vec::new(),
            scanning: false,
            choosing: false,
            search: String::new(),
            game: None,
            game_error: None,
            sender,
            receiver: Mutex::new(receiver),
        })
        .init_resource::<Viewing>()
        .init_resource::<ViewArea>()
        .init_resource::<playback::Playback>()
        .init_resource::<Team>()
        .add_message::<OpenModel>()
        .add_systems(Startup, setup)
        .add_systems(EguiPrimaryContextPass, ui::draw)
        .add_systems(
            Update,
            (
                receive_background_work,
                open_dropped,
                open_model,
                check_load_error,
                playback::apply,
                change_team.run_if(resource_changed::<Team>),
                orbit_camera,
            )
                .chain(),
        )
        .run();
}

fn setup(
    mut commands: Commands,
    mut egui_settings: ResMut<EguiGlobalSettings>,
    mut library: ResMut<Library>,
    mut open: MessageWriter<OpenModel>,
) {
    egui_settings.auto_create_primary_context = false;
    commands.spawn((
        DirectionalLight {
            illuminance: 5_000.0,
            ..default()
        },
        Transform::from_xyz(1.0, -1.0, 2.0).looking_at(Vec3::ZERO, Vec3::Z),
    ));
    // กล้อง 3D วาดเฉพาะพื้นที่ตรงกลาง
    commands.spawn((
        Camera3d::default(),
        Tonemapping::None,
        Msaa::Sample4,
        OrbitCamera {
            target: Vec3::ZERO,
            distance: 300.0,
            yaw: FRAC_PI_2,
            pitch: 0.25,
            min_distance: 10.0,
        },
    ));
    // กล้องสำหรับปุ่มและรายชื่อ วาดทับทั้งหน้าต่าง
    commands.spawn((
        PrimaryEguiContext,
        Camera2d,
        RenderLayers::none(),
        Msaa::Sample4,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
            ..default()
        },
    ));

    if let Some(folder) = load_folder(GAME_FOLDER) {
        library.open_game(&folder);
    }
    // เปิดจาก command line หรือเปิดโฟลเดอร์ล่าสุดให้
    if let Some(arg) = env::args_os().nth(1) {
        let path = std::path::absolute(&arg).unwrap_or_else(|_| arg.into());
        open_path(path, &mut library, &mut open);
    } else if let Some(folder) = load_folder(MODEL_FOLDER) {
        library.open_folder(folder);
    }
}

/// ถ้าเป็นโฟลเดอร์ให้ค้นหาโมเดล ถ้าเป็นไฟล์ให้เปิดดูเลย
fn open_path(path: PathBuf, library: &mut Library, open: &mut MessageWriter<OpenModel>) {
    if path.is_dir() {
        save_folder(MODEL_FOLDER, &path);
        library.open_folder(path);
        return;
    }
    let already_listed = library
        .folder
        .as_ref()
        .is_some_and(|folder| path.starts_with(folder));
    if !already_listed && let Some(folder) = path.parent() {
        library.open_folder(folder.to_path_buf());
    }
    open.write(OpenModel(path));
}

fn receive_background_work(
    mut library: ResMut<Library>,
    mut viewing: ResMut<Viewing>,
    mut open: MessageWriter<OpenModel>,
) {
    let found: Vec<Found> = library.receiver.lock().unwrap().try_iter().collect();
    for item in found {
        match item {
            Found::Chosen(pick, folder) => {
                library.choosing = false;
                let Some(folder) = folder else { continue };
                match pick {
                    Pick::Export(model) => {
                        viewing.export =
                            Some(export::prepare(&model, &folder, library.game.as_ref()));
                    }
                    Pick::Models => {
                        save_folder(MODEL_FOLDER, &folder);
                        library.open_folder(folder);
                    }
                    Pick::Game => {
                        library.open_game(&folder);
                        if library.game_error.is_none() {
                            save_folder(GAME_FOLDER, &folder);
                            // เปิดโมเดลเดิมซ้ำ เพื่อใส่ texture ที่เพิ่งหาเจอ
                            if let Some(path) = &viewing.path {
                                open.write(OpenModel(path.clone()));
                            }
                        }
                    }
                }
            }
            // ถ้าเปลี่ยนโฟลเดอร์ไปแล้วระหว่างค้นหา ให้ทิ้งผลเก่า
            Found::Models(folder, models) if library.folder.as_ref() == Some(&folder) => {
                library.models = models;
                library.scanning = false;
            }
            Found::Models(..) => {}
        }
    }
}

fn open_dropped(
    mut drops: MessageReader<FileDragAndDrop>,
    mut library: ResMut<Library>,
    mut open: MessageWriter<OpenModel>,
) {
    for drop in drops.read() {
        if let FileDragAndDrop::DroppedFile { path_buf, .. } = drop {
            open_path(path_buf.clone(), &mut library, &mut open);
        }
    }
}

fn open_model(
    mut commands: Commands,
    mut requests: MessageReader<OpenModel>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut viewing: ResMut<Viewing>,
    library: Res<Library>,
    team: Res<Team>,
    old: Query<Entity, With<Wc3ModelInstance>>,
    mut camera: Single<&mut OrbitCamera>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
) {
    let Some(OpenModel(path)) = requests.read().last() else {
        return;
    };
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    window.title = format!("Jupiter - {name}");
    *viewing = Viewing {
        path: Some(path.clone()),
        ..default()
    };
    let summary = match model::load(path) {
        Ok(summary) => summary,
        Err(error) => {
            viewing.error = Some(error.to_string());
            return;
        }
    };

    let game_texture = |name: &str| library.game.as_ref()?.texture(name);

    let mut bindings = Wc3TextureBindings::default();
    team_color::bind(&mut bindings, *team, library.game.as_ref(), &mut images);
    let folder = path.parent().unwrap_or(Path::new(""));
    for texture in &summary.textures {
        let sampler = sampler(texture);
        let slot = Wc3TextureSlot::Bitmap(texture.index);
        match model::find_texture(folder, &texture.path) {
            Some(file) => {
                let image = assets
                    .load_builder()
                    .with_settings(move |settings: &mut ImageLoaderSettings| {
                        settings.sampler = sampler.clone();
                    })
                    .load(file);
                bindings.set_slot(slot, image);
            }
            None => {
                let mut image = match game_texture(&texture.path) {
                    Some(pixels) => to_image(pixels),
                    None => {
                        viewing.missing.push(texture.path.clone());
                        // เอฟเฟกต์ที่หาภาพไม่เจอให้มองไม่เห็น ดีกว่าเป็นแผ่นขาวบัง
                        solid_color(if texture.solid { [255; 4] } else { [0; 4] })
                    }
                };
                image.sampler = sampler;
                bindings.set_slot(slot, images.add(image));
            }
        }
    }

    let handle = assets.load(path.clone());
    commands.spawn((Wc3ModelInstance::new(handle.clone()), bindings));
    viewing.handle = Some(handle);

    // จัดกล้องให้พอดีกับโมเดลใหม่ แต่คงมุมที่หมุนไว้
    camera.target = summary.center;
    camera.distance = summary.radius * 3.0;
    camera.min_distance = summary.radius * 0.1;
    viewing.problems = model::problems(&summary, folder);
    viewing.summary = Some(summary);
}

fn change_team(
    team: Res<Team>,
    library: Res<Library>,
    mut images: ResMut<Assets<Image>>,
    mut models: Query<&mut Wc3TextureBindings>,
) {
    for mut bindings in &mut models {
        team_color::bind(&mut bindings, *team, library.game.as_ref(), &mut images);
    }
}

fn check_load_error(assets: Res<AssetServer>, mut viewing: ResMut<Viewing>) {
    if viewing.error.is_some() {
        return;
    }
    let Some(handle) = &viewing.handle else {
        return;
    };
    if let LoadState::Failed(error) = assets.load_state(handle) {
        viewing.error = Some(error.to_string());
    }
}

/// วิธีอ่านภาพเมื่อตำแหน่งเกินขอบ: วนซ้ำหรือยืดขอบ ตามที่โมเดลกำหนด
fn sampler(texture: &TextureRef) -> ImageSampler {
    let mode = |wrap| {
        if wrap {
            ImageAddressMode::Repeat
        } else {
            ImageAddressMode::ClampToEdge
        }
    };
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: mode(texture.wrap_width),
        address_mode_v: mode(texture.wrap_height),
        ..ImageSamplerDescriptor::linear()
    })
}

fn solid_color(rgba: [u8; 4]) -> Image {
    to_image(Pixels {
        width: 1,
        height: 1,
        rgba: rgba.to_vec(),
    })
}

fn to_image(pixels: Pixels) -> Image {
    Image::new(
        Extent3d {
            width: pixels.width,
            height: pixels.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels.rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

fn orbit_camera(
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    area: Res<ViewArea>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&mut Transform, &mut OrbitCamera)>,
    mut dragging: Local<bool>,
) {
    let (mut transform, mut orbit) = camera.into_inner();
    let inside = window
        .cursor_position()
        .is_some_and(|cursor| area.0.contains(cursor));
    // ต้องเริ่มลากจากพื้นที่ 3D เท่านั้น ลากบนรายชื่อกล้องจะไม่ขยับ
    if buttons.any_just_pressed([MouseButton::Left, MouseButton::Right]) {
        *dragging = inside;
    }
    let delta = motion.delta;
    if *dragging && buttons.pressed(MouseButton::Left) {
        orbit.yaw -= delta.x * 0.005;
        orbit.pitch = (orbit.pitch + delta.y * 0.005).clamp(-FRAC_PI_2 + 0.01, FRAC_PI_2 - 0.01);
    } else if *dragging && buttons.pressed(MouseButton::Right) {
        let scale = orbit.distance * 0.0015;
        orbit.target += transform.rotation * Vec3::new(-delta.x * scale, delta.y * scale, 0.0);
    }
    if inside {
        let wheel = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 100.0,
        };
        orbit.distance = (orbit.distance * (-wheel * 0.15).exp())
            .clamp(orbit.min_distance, orbit.min_distance * 500.0);
    }
    let (sin_yaw, cos_yaw) = orbit.yaw.sin_cos();
    let (sin_pitch, cos_pitch) = orbit.pitch.sin_cos();
    let offset = Vec3::new(sin_yaw * cos_pitch, -cos_yaw * cos_pitch, sin_pitch);
    transform.translation = orbit.target + offset * orbit.distance;
    transform.look_at(orbit.target, Vec3::Z);
}

// ---------- จำโฟลเดอร์ที่เลือกไว้ ----------

const MODEL_FOLDER: &str = "last_folder.txt";
const GAME_FOLDER: &str = "game_folder.txt";

fn settings_file(name: &str) -> Option<PathBuf> {
    let base = env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("Jupiter").join(name))
}

fn load_folder(name: &str) -> Option<PathBuf> {
    let folder = PathBuf::from(fs::read_to_string(settings_file(name)?).ok()?.trim());
    folder.is_dir().then_some(folder)
}

fn save_folder(name: &str, folder: &Path) {
    let Some(file) = settings_file(name) else {
        return;
    };
    let saved = file
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|_| fs::write(&file, folder.to_string_lossy().as_bytes()));
    if let Err(error) = saved {
        warn!("cannot save folder: {error}");
    }
}