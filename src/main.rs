// ตอน build --release จะไม่มีหน้าต่างดำโผล่มาด้วย
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod effects;
mod export;
mod game_files;
mod icon;
mod live;
mod model;
mod node_flags;
mod playback;
mod power;
mod tags;
mod team_color;
mod textures;
mod thumbnails;
mod ui;

use bevy::app::HierarchyPropagatePlugin;
use bevy::asset::{LoadState, UnapprovedPathMode};
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::{FileDragAndDrop, PrimaryWindow, WindowResizeConstraints};
use bevy_egui::{
    EguiGlobalSettings, EguiPlugin, EguiPreUpdateSet, EguiPrimaryContextPass, EguiUserTextures, PrimaryEguiContext,
};
use bevy_wc3::{
    Wc3BevyPlugin, Wc3ModelAsset, Wc3ModelInstance, Wc3TextureBindings,
};
use effects::Effects;
use game_files::GameFiles;
use model::{ModelFile, ModelSummary, Sort};
use tags::Tags;
use team_color::Team;
use thumbnails::Thumbnails;
use std::f32::consts::FRAC_PI_2;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::{env, fs, thread};

/// โฟลเดอร์ที่เปิดอยู่ และรายชื่อโมเดลในนั้น
#[derive(Resource)]
pub struct Library {
    pub folder: Option<PathBuf>,
    pub models: Vec<ModelFile>,
    pub sort: Sort,
    /// โฟลเดอร์ที่เปิดล่าสุด ใหม่สุดอยู่หน้า
    pub recent: Vec<PathBuf>,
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
    Models(PathBuf, Vec<ModelFile>),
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
            self.recent.retain(|old| *old != folder);
            self.recent.insert(0, folder.clone());
            self.recent.truncate(8);
            save_recent(&self.recent);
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

/// โมเดลที่กำลังดู ไม่ใช่เอฟเฟกต์ที่ติดอยู่หรือโมเดลที่กำลังถ่ายรูป
#[derive(Component)]
pub struct MainModel;

/// พื้นที่ตรงกลางที่ใช้แสดง 3D (หน่วยเดียวกับตำแหน่งเมาส์)
#[derive(Resource)]
pub struct ViewArea {
    pub rect: Rect,
    /// มีเมนูเปิดทับอยู่ อย่าเพิ่งหมุนกล้อง
    pub blocked: bool,
    pub floor: bool,
    /// สีพื้นหลังหลังโมเดล
    pub background: [u8; 3],
    /// ขอให้จัดกล้องให้พอดีโมเดล
    pub fit: bool,
}

impl Default for ViewArea {
    fn default() -> Self {
        Self {
            rect: Rect::default(),
            blocked: false,
            floor: true,
            background: load_background(),
            fit: false,
        }
    }
}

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
                        resolution: (1440, 860).into(),
                        resize_constraints: WindowResizeConstraints {
                            min_width: 960.0,
                            min_height: 600.0,
                            ..default()
                        },
                        ..default()
                    }),
                    ..default()
                }),
            Wc3BevyPlugin,
            EguiPlugin::default(),
        ))
        .init_asset_loader::<node_flags::FixedModelLoader>()
        .insert_resource(ClearColor(Color::srgb(0.055, 0.075, 0.11)))
        .insert_resource(Library {
            folder: None,
            models: Vec::new(),
            sort: Sort::Name,
            recent: load_recent(),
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
        .init_resource::<Effects>()
        .insert_resource(Tags::load())
        // ลูกทุกตัวของโมเดลที่ถ่ายรูปต้องอยู่ชั้นภาพเดียวกัน
        .add_plugins(HierarchyPropagatePlugin::<RenderLayers>::new(Update))
        .add_message::<OpenModel>()
        .add_systems(Startup, (setup, thumbnails::setup))
        .add_systems(EguiPrimaryContextPass, ui::draw)
        .add_systems(Update, (icon::set, power::update))
        .add_systems(
            PreUpdate,
            power::drop_repeated_modifiers
                .after(EguiPreUpdateSet::ProcessInput)
                .before(EguiPreUpdateSet::BeginPass),
        )
        .add_systems(
            Update,
            (
                receive_background_work,
                open_dropped,
                open_model,
                check_load_error,
                effects::sync,
                playback::apply,
                effects::follow_character,
                thumbnails::start,
                thumbnails::work,
                live::update,
                change_team.run_if(resource_changed::<Team>),
                orbit_camera,
                draw_floor,
                apply_background,
            )
                .chain(),
        )
        .run();
}

fn setup(
    mut commands: Commands,
    mut egui_settings: ResMut<EguiGlobalSettings>,
    mut gizmos: ResMut<GizmoConfigStore>,
    mut library: ResMut<Library>,
    mut open: MessageWriter<OpenModel>,
) {
    egui_settings.auto_create_primary_context = false;
    gizmos.config_mut::<DefaultGizmoConfigGroup>().0.line.width = 1.0;
    commands.spawn((
        DirectionalLight {
            illuminance: 5_000.0,
            ..default()
        },
        thumbnails::layers_with_main(),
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
    mut pictures: ResMut<Thumbnails>,
    mut egui_textures: ResMut<EguiUserTextures>,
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
                            pictures.redo(&mut egui_textures);
                            // เปิดโมเดลเดิมซ้ำ เพื่อใส่ texture ที่เพิ่งหาเจอ
                            if let Some(path) = &viewing.path {
                                open.write(OpenModel(path.clone()));
                            }
                        }
                    }
                }
            }
            // ถ้าเปลี่ยนโฟลเดอร์ไปแล้วระหว่างค้นหา ให้ทิ้งผลเก่า
            Found::Models(folder, mut models) if library.folder.as_ref() == Some(&folder) => {
                library.sort.apply(&mut models);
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
    mut effects: ResMut<Effects>,
    old: Query<Entity, With<MainModel>>,
    mut camera: Single<&mut OrbitCamera>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
) {
    let Some(OpenModel(path)) = requests.read().last() else {
        return;
    };
    for entity in &old {
        commands.entity(entity).despawn();
    }
    effects.clear();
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

    let folder = path.parent().unwrap_or(Path::new(""));
    let bound = textures::bind(
        path,
        &summary,
        *team,
        library.game.as_ref(),
        &assets,
        &mut images,
    );
    viewing.missing = bound.missing;
    let handle = assets.load(path.clone());
    commands.spawn((
        Wc3ModelInstance::new(handle.clone()),
        bound.bindings,
        MainModel,
    ));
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

/// ใช้สีพื้นหลังที่เลือก และจำไว้เมื่อเลือกเสร็จ
fn apply_background(
    area: Res<ViewArea>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut clear: ResMut<ClearColor>,
    mut saved: Local<Option<[u8; 3]>>,
) {
    let [r, g, b] = area.background;
    clear.0 = Color::srgb_u8(r, g, b);
    let last = *saved.get_or_insert(area.background);
    // รอปล่อยเมาส์ก่อน จะได้ไม่เขียนไฟล์ทุกเฟรมตอนลากเลือกสี
    if last != area.background && !buttons.pressed(MouseButton::Left) {
        *saved = Some(area.background);
        save_text(BACKGROUND, &format!("{r} {g} {b}"));
    }
}

/// พื้นหลังสว่างไหม ถ้าใช่ เส้นและตัวหนังสือที่ทับอยู่ต้องเป็นสีเข้ม
pub fn is_light([r, g, b]: [u8; 3]) -> bool {
    0.3 * f32::from(r) + 0.59 * f32::from(g) + 0.11 * f32::from(b) > 140.0
}

/// ตารางพื้นใต้โมเดล ขนาดช่องปรับตามขนาดโมเดล
fn draw_floor(area: Res<ViewArea>, viewing: Res<Viewing>, mut gizmos: Gizmos) {
    let Some(summary) = &viewing.summary else {
        return;
    };
    if !area.floor {
        return;
    }
    const HALF: i32 = 10;
    // ช่องละ 1, 2, 4, 8... หน่วย
    let cell = 2f32.powf((summary.radius / 6.0).log2().round());
    let edge = HALF as f32 * cell;
    for i in -HALF..=HALF {
        let at = i as f32 * cell;
        let line = if is_light(area.background) {
            Color::srgb(0.2, 0.15, 0.1)
        } else {
            Color::srgb(0.95, 0.78, 0.55)
        };
        let color = line.with_alpha(if i == 0 { 0.5 } else { 0.17 });
        gizmos.line(Vec3::new(at, -edge, 0.0), Vec3::new(at, edge, 0.0), color);
        gizmos.line(Vec3::new(-edge, at, 0.0), Vec3::new(edge, at, 0.0), color);
    }
}

fn orbit_camera(
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut area: ResMut<ViewArea>,
    viewing: Res<Viewing>,
    keys: Res<ButtonInput<KeyCode>>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&mut Transform, &mut OrbitCamera)>,
    mut dragging: Local<bool>,
) {
    let (mut transform, mut orbit) = camera.into_inner();
    let inside = window
        .cursor_position()
        .is_some_and(|cursor| area.rect.contains(cursor) && !area.blocked);
    // ต้องเริ่มลากจากพื้นที่ 3D เท่านั้น ลากบนรายชื่อกล้องจะไม่ขยับ
    if buttons.any_just_pressed([MouseButton::Left, MouseButton::Right]) {
        *dragging = inside;
    }
    if std::mem::take(&mut area.fit)
        && let Some(summary) = &viewing.summary
    {
        orbit.target = summary.center;
        orbit.distance = summary.radius * 3.0;
        orbit.yaw = FRAC_PI_2;
        orbit.pitch = 0.25;
    }
    let delta = motion.delta;
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let pan = buttons.pressed(MouseButton::Right) || (shift && buttons.pressed(MouseButton::Left));
    if *dragging && buttons.pressed(MouseButton::Left) && !pan {
        orbit.yaw -= delta.x * 0.005;
        orbit.pitch = (orbit.pitch + delta.y * 0.005).clamp(-FRAC_PI_2 + 0.01, FRAC_PI_2 - 0.01);
    } else if *dragging && pan {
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

pub const MODEL_FOLDER: &str = "last_folder.txt";
const GAME_FOLDER: &str = "game_folder.txt";
const RECENT_FOLDERS: &str = "recent_folders.txt";
const BACKGROUND: &str = "background.txt";
pub const DEFAULT_BACKGROUND: [u8; 3] = [24, 19, 16];

fn load_background() -> [u8; 3] {
    let read = || {
        let text = fs::read_to_string(settings_file(BACKGROUND)?).ok()?;
        let parts: Vec<u8> = text.split_whitespace().flat_map(str::parse).collect();
        parts.try_into().ok()
    };
    read().unwrap_or(DEFAULT_BACKGROUND)
}

fn save_text(name: &str, text: &str) {
    let Some(file) = settings_file(name) else {
        return;
    };
    let saved = file
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|_| fs::write(&file, text));
    if let Err(error) = saved {
        warn!("cannot save {name}: {error}");
    }
}

fn load_recent() -> Vec<PathBuf> {
    settings_file(RECENT_FOLDERS)
        .and_then(|file| fs::read_to_string(file).ok())
        .map(|text| text.lines().map(PathBuf::from).collect())
        .unwrap_or_default()
}

fn save_recent(folders: &[PathBuf]) {
    let lines: Vec<_> = folders.iter().map(|f| f.to_string_lossy()).collect();
    save_text(RECENT_FOLDERS, &lines.join("\n"));
}

pub fn settings_file(name: &str) -> Option<PathBuf> {
    let base = env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("Jupiter").join(name))
}

fn load_folder(name: &str) -> Option<PathBuf> {
    let folder = PathBuf::from(fs::read_to_string(settings_file(name)?).ok()?.trim());
    folder.is_dir().then_some(folder)
}

pub fn save_folder(name: &str, folder: &Path) {
    save_text(name, &folder.to_string_lossy());
}
