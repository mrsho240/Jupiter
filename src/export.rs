//! เตรียมไฟล์สำหรับ import เข้า World Editor
//!
//! คัดลอกโมเดลกับ texture ที่ต้องใช้ไปไว้โฟลเดอร์เดียว แล้วแก้ path ในโมเดล*ฉบับสำเนา*
//! ให้เป็น war3mapImported\ชื่อไฟล์ ซึ่งเป็น path ที่ World Editor ตั้งให้เองตอน import

use crate::game_files::GameFiles;
use crate::model;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const PREFIX: &str = "war3mapImported\\";
/// ความยาว path สูงสุดในไฟล์ MDX (ต้องเหลือที่ให้ตัวปิดท้าย 1 ไบต์)
const MAX_PATH: usize = 259;

pub struct Report {
    pub folder: PathBuf,
    pub files: usize,
    pub bytes: u64,
    /// เรื่องที่ผู้ใช้ต้องทำหรือควรรู้
    pub notes: Vec<String>,
}

pub fn prepare(
    model_path: &Path,
    destination: &Path,
    game: Option<&GameFiles>,
) -> Result<Report, String> {
    let stem = model_path
        .file_stem()
        .ok_or("This model has no file name")?
        .to_string_lossy();
    let folder = destination.join(format!("{stem} import"));
    let source_folder = model_path.parent().unwrap_or(Path::new(""));
    // กันไว้ไม่ให้เขียนทับโฟลเดอร์ต้นฉบับ
    if folder == source_folder {
        return Err("Choose a different folder: this one holds the original model".into());
    }
    let fail = |error: io::Error| format!("Cannot write to {}: {error}", folder.display());
    fs::create_dir_all(&folder).map_err(fail)?;

    let mut report = Report {
        folder: folder.clone(),
        files: 0,
        bytes: 0,
        notes: Vec::new(),
    };
    let mut names = Names::default();
    let mut lines = Vec::new();
    let mut models = vec![model_path.to_path_buf()];
    models.extend(find_portrait(model_path));

    for path in &models {
        let summary = model::load(path).map_err(|error| error.to_string())?;
        let mut bytes = fs::read(path).map_err(|error| error.to_string())?;
        let is_mdx = bytes.starts_with(b"MDLX");
        for texture in &summary.textures {
            let Some(file) = model::find_texture(source_folder, &texture.path) else {
                if game.and_then(|game| game.texture(&texture.path)).is_none() {
                    report.note(match game {
                        Some(_) => format!("Missing texture: {}", texture.path),
                        None => format!(
                            "Not found: {} (fine if it comes from the game; set \"Game folder\" to check)",
                            texture.path
                        ),
                    });
                }
                continue;
            };
            let (name, is_new) = names.assign(&file);
            if is_new {
                report.bytes += fs::copy(&file, folder.join(&name)).map_err(fail)?;
                report.files += 1;
                lines.push(format!("{name}  ->  {PREFIX}{name}"));
                if !model::works_in_game(&file) {
                    report.note(format!("Convert {name} to .blp or .tga: the game cannot read it"));
                }
            }
            let new_path = format!("{PREFIX}{name}");
            if is_mdx {
                if !set_texture_path(&mut bytes, texture.index, &new_path) {
                    report.note(format!("Set the path of {name} to {}", texture.path));
                }
            } else {
                report.note(format!(
                    "In World Editor, set the path of {name} to {} (.mdl files are not changed)",
                    texture.path
                ));
            }
        }
        for other in &summary.other_models {
            report.note(format!(
                "Uses another model: {other} (import it at that path too, unless it comes with the game)"
            ));
        }
        let (name, _) = names.assign(path);
        fs::write(folder.join(&name), &bytes).map_err(fail)?;
        report.files += 1;
        report.bytes += bytes.len() as u64;
        lines.insert(0, format!("{name}  ->  {PREFIX}{name}"));
    }

    let mut text = String::from(
        "How to import\r\n\
         1. World Editor > Import Manager (F12) > Import File, and choose every file here except this one.\r\n\
         2. Check that the paths match the list below. The editor uses them by default.\r\n\
         3. Save the map, then pick the model in the Object Editor.\r\n\r\nFiles\r\n",
    );
    for line in &lines {
        text += &format!("  {line}\r\n");
    }
    if !report.notes.is_empty() {
        text += "\r\nCheck these\r\n";
        for note in &report.notes {
            text += &format!("  - {note}\r\n");
        }
    }
    fs::write(folder.join("READ ME FIRST.txt"), text).map_err(fail)?;
    Ok(report)
}

impl Report {
    fn note(&mut self, note: String) {
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }
}

/// ตั้งชื่อไฟล์ปลายทาง ไฟล์คนละตัวที่ชื่อซ้ำกันจะได้เลขต่อท้าย
#[derive(Default)]
struct Names {
    by_source: HashMap<PathBuf, String>,
}

impl Names {
    /// คืนชื่อไฟล์ และบอกว่าเพิ่งเจอไฟล์นี้ครั้งแรกหรือไม่
    fn assign(&mut self, source: &Path) -> (String, bool) {
        // Windows ไม่แยกตัวพิมพ์เล็กใหญ่ ไฟล์เดียวกันอาจถูกเรียกสองแบบ
        let key = fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
        if let Some(name) = self.by_source.get(&key) {
            return (name.clone(), false);
        }
        let original = key.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let path = Path::new(&original);
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let extension = path.extension().unwrap_or_default().to_string_lossy();
        let mut name = original.clone();
        let mut number = 2;
        while self.by_source.values().any(|used| used.eq_ignore_ascii_case(&name)) {
            name = format!("{stem}_{number}.{extension}");
            number += 1;
        }
        self.by_source.insert(key, name.clone());
        (name, true)
    }
}

/// โมเดลหน้าฮีโร่ (ชื่อ_Portrait.mdx) ที่อยู่ข้างกัน
fn find_portrait(model_path: &Path) -> Option<PathBuf> {
    let stem = model_path.file_stem()?.to_string_lossy();
    let wanted = format!("{stem}_portrait").to_lowercase();
    fs::read_dir(model_path.parent()?)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            model::is_model(path)
                && path
                    .file_stem()
                    .is_some_and(|stem| stem.to_string_lossy().to_lowercase() == wanted)
        })
}

/// แก้ path ของ texture ตัวที่ index ตรงในไบต์ของ MDX โดยไม่แตะส่วนอื่นของไฟล์
fn set_texture_path(bytes: &mut [u8], index: usize, path: &str) -> bool {
    /// replaceable id 4 + path 260 + flags 4
    const RECORD: usize = 268;
    if path.len() > MAX_PATH {
        return false;
    }
    let mut at = 4;
    while let Some(header) = bytes.get(at..at + 8) {
        let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let start = at + 8;
        if &header[..4] == b"TEXS" {
            let field = start + index * RECORD + 4;
            if (index + 1) * RECORD > size {
                return false;
            }
            let Some(field) = bytes.get_mut(field..field + 260) else {
                return false;
            };
            field.fill(0);
            field[..path.len()].copy_from_slice(path.as_bytes());
            return true;
        }
        at = start.saturating_add(size);
        if at > bytes.len() {
            break;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use wc3::model::materials::Texture;
    use wc3::model::mdx::Write as _;
    use wc3::model::{Model, V800};

    fn write_model(path: &Path, textures: &[&str]) {
        let mut model = Model::<V800>::new();
        let textures: Vec<Texture> = textures.iter().map(|t| Texture::new(t).unwrap()).collect();
        model.set_textures(&textures);
        fs::write(path, model.encode_mdx().unwrap()).unwrap();
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("jupiter-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("source/sub")).unwrap();
        folder
    }

    #[test]
    fn copies_files_and_points_the_copy_at_imported_paths() {
        let root = folder("export");
        let source = root.join("source");
        let hero = source.join("Hero.mdx");
        write_model(&hero, &["Body.blp", "sub\\Body.blp", "Body.blp", "Textures\\gutz.blp"]);
        write_model(&source.join("Hero_Portrait.mdx"), &["Body.blp"]);
        fs::write(source.join("Body.blp"), b"one").unwrap();
        fs::write(source.join("sub/Body.blp"), b"two").unwrap();
        let original = fs::read(&hero).unwrap();

        let report = prepare(&hero, &root, None).unwrap();
        assert_eq!(fs::read(&hero).unwrap(), original, "the original must not change");
        assert_eq!(report.files, 4);
        assert_eq!(report.notes.len(), 1);
        let copy = model::load(&report.folder.join("Hero.mdx")).unwrap();
        let paths: Vec<&str> = copy.textures.iter().map(|t| t.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "war3mapImported\\Body.blp",
                "war3mapImported\\Body_2.blp",
                "war3mapImported\\Body.blp",
                "Textures\\gutz.blp",
            ]
        );
        assert_eq!(fs::read(report.folder.join("Body_2.blp")).unwrap(), b"two");
        let portrait = model::load(&report.folder.join("Hero_Portrait.mdx")).unwrap();
        assert_eq!(portrait.textures[0].path, "war3mapImported\\Body.blp");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn broken_files_do_not_panic() {
        for length in 0..60 {
            let mut bytes = b"MDLXTEXS\xff\xff\xff\xff".to_vec();
            bytes.resize(length.max(4), 1);
            set_texture_path(&mut bytes, 0, "a.blp");
        }
    }
}
