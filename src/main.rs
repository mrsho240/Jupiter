#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use bevy::asset::RenderAssetUsages;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::FileDragAndDrop;
use bevy_wc3::{
    Wc3Animation, Wc3BevyPlugin, Wc3ModelInstance, Wc3TextureBindings, Wc3TextureSlot,
};
use std::error::Error;
use std::f32::consts::FRAC_PI_2;
use std::path::{Path, PathBuf};
use std::{env, fs, process};
use wc3::model::mdl::Read as _;
use wc3::model::{visit_model, DynamicModel, Model, ModelVersion};

// ---------- ข้อมูลที่อ่านจากไฟล์โมเดล ----------

#[derive(Default)]
struct ModelSummary {
    vertices: usize,
    center: Vec3,
    radius: f32,
    animations: Vec<String>,
    /// (ลำดับ texture, path ในโมเดล)
    textures: Vec<(usize, String)>,
}

fn load(path: &Path) -> Result<ModelSummary, Box<dyn Error>> {
    let bytes = fs::read(path)?;
    let model = if bytes.starts_with(b"MDLX") {
        DynamicModel::decode_mdx(&bytes, 800)?
    } else {
        let source = std::str::from_utf8(&bytes)?;
        DynamicModel::decode_mdl(source).map_err(|e| e.diagnostic(source).to_string())?
    };
    Ok(visit_model!(&model, |typed| summarize(typed)))
}

fn summarize<V: ModelVersion>(model: &Model<V>) -> ModelSummary {
    // หาขนาดจริงจาก vertex เพราะค่าที่เขียนไว้ในไฟล์บางโมเดลเพี้ยน
    let (mut min, mut max, mut vertices) = (Vec3::MAX, Vec3::MIN, 0);
    for geoset in model.geosets().iter() {
        for v in geoset.vertices().iter() {
            let v = Vec3::new(v[0], v[1], v[2]);
            min = min.min(v);
            max = max.max(v);
            vertices += 1;
        }
    }
    if vertices == 0 {
        (min, max) = (Vec3::splat(-50.0), Vec3::splat(50.0));
    }
    ModelSummary {
        vertices,
        center: (min + max) * 0.5,
        radius: ((max - min).length() * 0.5).max(1.0),
        animations: model
            .sequences()
            .iter()
            .map(|s| s.name.text().to_string())
            .collect(),
        textures: model
            .textures()
            .iter()
            .enumerate()
            .filter(|(_, t)| t.replaceable_id == 0)
            .map(|(i, t)| (i, t.path.text().to_string()))
            .filter(|(_, p)| !p.is_empty())
            .collect(),
    }
}

/// หา texture ข้างโมเดล: ลอง path เต็มก่อน แล้วค่อยลองแค่ชื่อไฟล์
fn find_texture(folder: &Path, name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    let file_name = name.rsplit('/').next()?.to_string();
    for candidate in [name, file_name] {
        for ext in ["blp", "dds", "png", "tga"] {
            let relative = Path::new(&candidate).with_extension(ext);
            if folder.join(&relative).is_file() {
                return Some(relative);
            }
        }
    }
    None
}


#[derive(Resource)]
struct Opened {
    file_name: String,
    folder: PathBuf,
    result: Result<ModelSummary, String>,
}

#[derive(Component)]
struct OrbitCamera {
    target: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
    min_distance: f32,
}

#[derive(Component)]
struct AnimationButton(usize);

const NORMAL: Color = Color::srgba(1.0, 1.0, 1.0, 0.06);
const HOVERED: Color = Color::srgba(1.0, 1.0, 1.0, 0.2);
const PLAYING: Color = Color::srgb(0.15, 0.45, 0.8);

fn main() {
    let opened = env::args_os().nth(1).map(|arg| {
        let path = std::path::absolute(&arg).unwrap_or_else(|_| PathBuf::from(&arg));
        Opened {
            file_name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            folder: path.parent().map(Path::to_path_buf).unwrap_or_default(),
            result: load(&path).map_err(|e| e.to_string()),
        }
    });
    let title = match &opened {
        Some(o) => format!("Jupiter - {}", o.file_name),
        None => "Jupiter".into(),
    };
    let folder = opened
        .as_ref()
        .map(|o| o.folder.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".into());

    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(AssetPlugin {
                file_path: folder,
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title,
                    ..default()
                }),
                ..default()
            }),
        Wc3BevyPlugin,
    ))
    .insert_resource(ClearColor(Color::srgb(0.13, 0.14, 0.17)))
    .add_systems(Startup, setup)
    .add_systems(
        Update,
        (
            open_dropped_file,
            orbit_camera,
            change_animation,
            color_buttons,
        ),
    );
    if let Some(opened) = opened {
        app.insert_resource(opened);
    }
    app.run();
}

fn setup(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    opened: Option<Res<Opened>>,
) {
    let Some(opened) = opened else {
        commands.spawn(Camera2d);
        message(&mut commands, "Drag a .mdx or .mdl file here");
        return;
    };
    let model = match &opened.result {
        Ok(model) => model,
        Err(error) => {
            commands.spawn(Camera2d);
            message(
                &mut commands,
                &format!(
                    "Cannot open {}\n{error}\n\nDrag another .mdx or .mdl file here",
                    opened.file_name
                ),
            );
            return;
        }
    };

    // texture: 1 = team color, 2 = team glow (ของจริงอยู่ในไฟล์เกม เลยใช้สีแดงแทน)
    let mut bindings = Wc3TextureBindings::default();
    bindings.set_replaceable(1, images.add(solid_color([255, 3, 3, 255])));
    bindings.set_replaceable(2, images.add(solid_color([60, 0, 0, 255])));
    let mut missing = Vec::new();
    for (index, name) in &model.textures {
        match find_texture(&opened.folder, name) {
            Some(file) => {
                bindings.set_slot(Wc3TextureSlot::Bitmap(*index), assets.load(file));
            }
            None => missing.push(name.as_str()),
        }
    }

    commands.spawn((
        Wc3ModelInstance::new(assets.load(opened.file_name.clone())),
        bindings,
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 5_000.0,
            ..default()
        },
        Transform::from_xyz(1.0, -1.0, 2.0).looking_at(Vec3::ZERO, Vec3::Z),
    ));
    commands.spawn((
        Camera3d::default(),
        Tonemapping::None,
        Msaa::Sample4,
        Transform::default(),
        OrbitCamera {
            target: model.center,
            distance: model.radius * 3.0,
            yaw: FRAC_PI_2, // โมเดล WC3 หันหน้าไปทาง +X
            pitch: 0.25,
            min_distance: model.radius * 0.1,
        },
    ));

    // รายชื่อ animation ด้านซ้าย กดได้
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            left: px(10),
            top: px(10),
            max_height: percent(95),
            flex_direction: FlexDirection::Column,
            flex_wrap: FlexWrap::Wrap,
            row_gap: px(2),
            column_gap: px(4),
            ..default()
        })
        .with_children(|list| {
            for (index, name) in model.animations.iter().enumerate() {
                list.spawn((
                    Button,
                    AnimationButton(index),
                    Node {
                        width: px(150),
                        padding: UiRect::axes(px(8), px(1)),
                        ..default()
                    },
                    BackgroundColor(NORMAL),
                ))
                .with_child((Text::new(name), TextFont::from_font_size(13.0)));
            }
        });

    // วิธีใช้และข้อมูลด้านขวา
    let mut info = format!(
        "{}\n{} vertices, {} animations\n\n\
         Left drag: rotate\nRight drag: move\nScroll: zoom\n\
         Click a name or Up/Down: change animation\nDrop a file: open another model",
        opened.file_name,
        model.vertices,
        model.animations.len()
    );
    if !missing.is_empty() {
        info += &format!(
            "\n\nMissing textures ({}):\n{}\n\nPut these files in the same folder\nas the model, then open it again.",
            missing.len(),
            missing.join("\n")
        );
    }
    commands.spawn((
        Text::new(info),
        TextFont::from_font_size(13.0),
        Node {
            position_type: PositionType::Absolute,
            right: px(10),
            top: px(10),
            max_width: px(330),
            ..default()
        },
    ));
}

fn message(commands: &mut Commands, text: &str) {
    commands
        .spawn(Node {
            width: percent(100),
            height: percent(100),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_child((
            Text::new(text),
            TextFont::from_font_size(26.0),
            TextLayout::justify(Justify::Center),
        ));
}

fn solid_color(rgba: [u8; 4]) -> Image {
    Image::new_fill(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

/// ลากไฟล์มาวาง: เปิดโปรแกรมใหม่ด้วยไฟล์นั้น แล้วปิดหน้าต่างเดิม
fn open_dropped_file(mut drops: MessageReader<FileDragAndDrop>, mut exit: MessageWriter<AppExit>) {
    for drop in drops.read() {
        if let FileDragAndDrop::DroppedFile { path_buf, .. } = drop {
            let started = env::current_exe()
                .and_then(|exe| process::Command::new(exe).arg(path_buf).spawn());
            match started {
                Ok(_) => {
                    exit.write(AppExit::Success);
                }
                Err(e) => error!("cannot open dropped file: {e}"),
            }
            return;
        }
    }
}

fn orbit_camera(
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut cameras: Query<(&mut Transform, &mut OrbitCamera)>,
) {
    let Ok((mut transform, mut orbit)) = cameras.single_mut() else {
        return;
    };
    let delta = motion.delta;
    if buttons.pressed(MouseButton::Left) {
        orbit.yaw -= delta.x * 0.005;
        orbit.pitch = (orbit.pitch + delta.y * 0.005).clamp(-FRAC_PI_2 + 0.01, FRAC_PI_2 - 0.01);
    } else if buttons.pressed(MouseButton::Right) {
        let scale = orbit.distance * 0.0015;
        orbit.target += transform.rotation * Vec3::new(-delta.x * scale, delta.y * scale, 0.0);
    }
    let wheel = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 100.0,
    };
    orbit.distance = (orbit.distance * (-wheel * 0.15).exp())
        .clamp(orbit.min_distance, orbit.min_distance * 500.0);
    let (sin_yaw, cos_yaw) = orbit.yaw.sin_cos();
    let (sin_pitch, cos_pitch) = orbit.pitch.sin_cos();
    let offset = Vec3::new(sin_yaw * cos_pitch, -cos_yaw * cos_pitch, sin_pitch);
    transform.translation = orbit.target + offset * orbit.distance;
    transform.look_at(orbit.target, Vec3::Z);
}

fn change_animation(
    keys: Res<ButtonInput<KeyCode>>,
    clicked: Query<(&Interaction, &AnimationButton), Changed<Interaction>>,
    mut animations: Query<&mut Wc3Animation>,
) {
    for mut animation in &mut animations {
        let count = animation.sequences().len();
        if count == 0 {
            continue;
        }
        let current = animation.sequence();
        if keys.just_pressed(KeyCode::ArrowDown) {
            animation.play((current + 1) % count);
        } else if keys.just_pressed(KeyCode::ArrowUp) {
            animation.play((current + count - 1) % count);
        }
        for (interaction, button) in &clicked {
            if *interaction == Interaction::Pressed {
                animation.play(button.0);
            }
        }
    }
}

fn color_buttons(
    animations: Query<&Wc3Animation>,
    mut buttons: Query<(&Interaction, &AnimationButton, &mut BackgroundColor)>,
) {
    let playing = animations.iter().next().map(|a| a.sequence());
    for (interaction, button, mut color) in &mut buttons {
        color.0 = if playing == Some(button.0) {
            PLAYING
        } else if *interaction == Interaction::Hovered {
            HOVERED
        } else {
            NORMAL
        };
    }
}