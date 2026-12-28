//! อ่านข้อมูลจากไฟล์โมเดล และหาไฟล์โมเดล/texture ในโฟลเดอร์

use bevy::math::Vec3;
use std::cmp::Reverse;
use std::collections::HashSet;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use wc3::model::materials::LayerFilterMode;
use wc3::model::mdl::Read as _;
use wc3::model::{visit_model, DynamicModel, Model, ModelVersion};

pub struct ModelSummary {
    pub name: String,
    pub polygons: usize,
    pub geosets: Vec<GeosetInfo>,
    /// จำนวนส่วนประกอบอื่น ๆ (ชื่อ, จำนวน) สำหรับแสดงผล
    pub counts: Vec<(&'static str, usize)>,
    /// เวอร์ชันของไฟล์ (800 = เกมรุ่นเก่า, 900 ขึ้นไป = Reforged)
    pub version: u32,
    pub uses_team_color: bool,
    pub vertices: usize,
    pub center: Vec3,
    pub radius: f32,
    /// เรียงตามในไฟล์ ลำดับจึงตรงกับที่ SetUnitAnimationByIndex ใช้
    pub animations: Vec<AnimationInfo>,
    pub textures: Vec<TextureRef>,
    /// จุดที่ติดเอฟเฟกต์ได้ เช่น "Hand Right Ref"
    pub attachments: Vec<String>,
    /// ไฟล์โมเดลอื่นที่โมเดลนี้เรียกใช้
    pub other_models: Vec<String>,
}

pub struct GeosetInfo {
    pub vertices: usize,
    pub polygons: usize,
    pub material: u32,
}

pub struct AnimationInfo {
    pub name: String,
    pub seconds: f64,
    /// เล่นวนเอง (ท่าอย่าง Death มักเล่นครั้งเดียว)
    pub looping: bool,
}

/// texture ที่โมเดลเรียกใช้
pub struct TextureRef {
    pub index: usize,
    /// path ที่เขียนไว้ในโมเดล
    pub path: String,
    /// ให้ภาพวนซ้ำแนวนอน/แนวตั้งเมื่อเกินขอบ
    pub wrap_width: bool,
    pub wrap_height: bool,
    /// ใช้เป็นพื้นผิวทึบ (ไม่ใช่เอฟเฟกต์โปร่งแสง)
    pub solid: bool,
}

pub fn load(path: &Path) -> Result<ModelSummary, Box<dyn Error>> {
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
    let vertices: Vec<Vec3> = model
        .geosets()
        .iter()
        .flat_map(|geoset| geoset.vertices().to_vec())
        .map(Vec3::from_array)
        .collect();
    let (center, radius) = framing(&vertices);
    let solid: HashSet<u32> = model
        .materials()
        .iter()
        .flat_map(|material| material.layers.iter())
        .filter(|layer| {
            matches!(
                layer.filter_mode,
                LayerFilterMode::None | LayerFilterMode::Transparent
            )
        })
        .filter_map(|layer| layer.texture_id.value().copied())
        .collect();
    let is_team = |id: u32| id == 1 || id == 2;
    let geosets: Vec<GeosetInfo> = model
        .geosets()
        .iter()
        .map(|g| GeosetInfo {
            vertices: g.vertices().len(),
            polygons: g.face_indices().len() / 3,
            material: g.material_id,
        })
        .collect();
    ModelSummary {
        name: model
            .model_info()
            .map(|info| info.name.text().to_string())
            .unwrap_or_default(),
        polygons: geosets.iter().map(|g| g.polygons).sum(),
        counts: vec![
            ("Nodes", model.nodes().len()),
            ("Materials", model.materials().len()),
            (
                "Particle emitters",
                model.particle_emitters().len() + model.particle_emitters2().len(),
            ),
            ("Ribbon emitters", model.ribbon_emitters().len()),
            ("Collision shapes", model.collision_shapes().len()),
            ("Cameras", model.cameras().len()),
        ],
        geosets,
        version: model.version(),
        uses_team_color: model.textures().iter().any(|t| is_team(t.replaceable_id))
            || model
                .particle_emitters2()
                .iter()
                .any(|e| is_team(e.replaceable_id)),
        vertices: vertices.len(),
        center,
        radius,
        animations: model
            .sequences()
            .iter()
            .map(|s| AnimationInfo {
                name: s.name.text().to_string(),
                seconds: f64::from(s.interval[1].saturating_sub(s.interval[0])) / 1000.0,
                looping: !s.flags.non_looping(),
            })
            .collect(),
        attachments: model
            .attachments()
            .iter()
            .map(|a| a.node.name.text().to_string())
            .collect(),
        other_models: model
            .attachments()
            .iter()
            .map(|a| a.path.text().to_string())
            .chain(
                model
                    .particle_emitters()
                    .iter()
                    .map(|e| e.path.text().to_string()),
            )
            .filter(|path| !path.is_empty())
            .collect(),
        textures: model
            .textures()
            .iter()
            .enumerate()
            .filter(|(_, t)| t.replaceable_id == 0)
            .map(|(index, t)| TextureRef {
                index,
                path: t.path.text().to_string(),
                wrap_width: t.flags.wrap_width(),
                wrap_height: t.flags.wrap_height(),
                solid: solid.contains(&(index as u32)),
            })
            .filter(|t| !t.path.is_empty())
            .collect(),
    }
}

/// จุดกลางและขนาดสำหรับตั้งกล้อง
///
/// ใช้ค่ากลางและตัด 5% ที่อยู่ไกลสุดออก แผ่นเอฟเฟกต์ใหญ่ ๆ จะได้ไม่ทำให้กล้องเล็งพลาดตัวละคร
fn framing(vertices: &[Vec3]) -> (Vec3, f32) {
    if vertices.is_empty() {
        return (Vec3::ZERO, 100.0);
    }
    // เอฟเฟกต์แผ่นเดียวมีจุดแค่ไม่กี่จุด ใช้ค่ากลางไม่ได้ ต้องใช้กรอบทั้งหมด
    if vertices.len() < 200 {
        let min = vertices.iter().copied().reduce(Vec3::min).unwrap();
        let max = vertices.iter().copied().reduce(Vec3::max).unwrap();
        return ((min + max) * 0.5, ((max - min).length() * 0.5).max(1.0));
    }
    let median = |axis: usize| {
        let mut values: Vec<f32> = vertices.iter().map(|v| v[axis]).collect();
        values.sort_by(f32::total_cmp);
        values[values.len() / 2]
    };
    let center = Vec3::new(median(0), median(1), median(2));
    let mut distances: Vec<f32> = vertices.iter().map(|v| v.distance(center)).collect();
    distances.sort_by(f32::total_cmp);
    let radius = distances[(distances.len() - 1) * 95 / 100];
    (center, radius.max(1.0))
}

/// หา texture ข้างโมเดล: ลอง path เต็มก่อน แล้วค่อยลองแค่ชื่อไฟล์
pub fn find_texture(folder: &Path, name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    let file_name = name.rsplit('/').next()?.to_string();
    for candidate in [name, file_name] {
        for ext in ["blp", "dds", "png", "tga"] {
            let path = folder.join(Path::new(&candidate).with_extension(ext));
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

/// เกมรุ่นเก่าอ่านได้แค่ .blp กับ .tga
pub fn works_in_game(texture: &Path) -> bool {
    texture
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("blp") || e.eq_ignore_ascii_case("tga"))
}

/// ตรวจเรื่องที่มักเป็นปัญหาตอนเอาโมเดลไปใช้ในแมพ (texture ที่หายแสดงแยกต่างหาก)
pub fn problems(summary: &ModelSummary, folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    if summary.version > 800 {
        found.push(format!(
            "Reforged file format (version {}): will not open in 1.26 to 1.28",
            summary.version
        ));
    }
    for name in ["Stand", "Death"] {
        let has = summary.animations.iter().any(|a| {
            a.name
                .split(|c: char| !c.is_alphabetic())
                .next()
                .is_some_and(|first| first.eq_ignore_ascii_case(name))
        });
        if !has {
            found.push(match name {
                "Stand" => "No \"Stand\" animation: a unit may freeze or play the wrong one".into(),
                _ => "No \"Death\" animation: a unit or effect may vanish suddenly".into(),
            });
        }
    }
    if summary.vertices > HEAVY {
        found.push(format!(
            "{} vertices is heavy: avoid many copies on screen",
            summary.vertices
        ));
    }
    for texture in &summary.textures {
        if let Some(file) = find_texture(folder, &texture.path)
            && !works_in_game(&file)
        {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            found.push(format!("{name}: the game only reads .blp and .tga"));
        }
    }
    found
}

/// เกณฑ์คร่าว ๆ ฮีโร่ดั้งเดิมของเกมมักมีไม่กี่พัน vertex
const HEAVY: usize = 10_000;

pub fn is_model(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mdx") || e.eq_ignore_ascii_case("mdl"))
}

/// หาโมเดลทั้งหมดในโฟลเดอร์ รวมโฟลเดอร์ย่อย
pub fn find_models(root: &Path) -> Vec<ModelFile> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        // โฟลเดอร์ที่ไม่มีสิทธิ์อ่านให้ข้ามไป
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(path),
                Ok(_) if is_model(&path) => {
                    let details = entry.metadata().ok();
                    found.push(ModelFile {
                        size: details.as_ref().map_or(0, |d| d.len()),
                        modified: details
                            .and_then(|d| d.modified().ok())
                            .unwrap_or(SystemTime::UNIX_EPOCH),
                        path,
                    });
                }
                _ => {}
            }
        }
    }
    found
}

pub struct ModelFile {
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Sort {
    Name,
    Folder,
    Newest,
    Largest,
}

impl Sort {
    pub const ALL: [(Self, &str); 4] = [
        (Self::Name, "Name A-Z"),
        (Self::Folder, "Folder"),
        (Self::Newest, "Newest first"),
        (Self::Largest, "Largest first"),
    ];

    pub fn apply(self, models: &mut [ModelFile]) {
        let name = |m: &ModelFile| {
            let name = m.path.file_name().unwrap_or_default();
            name.to_string_lossy().to_lowercase()
        };
        // เรียงตามที่อยู่ก่อน ตัวที่เท่ากันจะได้อยู่ลำดับเดิมเสมอ
        models.sort_by_cached_key(|m| m.path.to_string_lossy().to_lowercase());
        match self {
            Self::Name => models.sort_by_cached_key(name),
            Self::Folder => {}
            Self::Newest => models.sort_by_key(|m| Reverse(m.modified)),
            Self::Largest => models.sort_by_key(|m| Reverse(m.size)),
        }
    }
}
