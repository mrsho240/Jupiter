//! อ่านข้อมูลจากไฟล์โมเดล และหาไฟล์โมเดล/texture ในโฟลเดอร์

use bevy::math::Vec3;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use wc3::model::mdl::Read as _;
use wc3::model::{visit_model, DynamicModel, Model, ModelVersion};

pub struct ModelSummary {
    pub vertices: usize,
    pub center: Vec3,
    pub radius: f32,
    pub animations: Vec<String>,
    /// (ลำดับ texture, path ในโมเดล)
    pub textures: Vec<(usize, String)>,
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

pub fn is_model(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mdx") || e.eq_ignore_ascii_case("mdl"))
}

/// หาโมเดลทั้งหมดในโฟลเดอร์ รวมโฟลเดอร์ย่อย
pub fn find_models(root: &Path) -> Vec<PathBuf> {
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
                Ok(_) if is_model(&path) => found.push(path),
                _ => {}
            }
        }
    }
    found.sort_by_cached_key(|p| p.to_string_lossy().to_lowercase());
    found
}
