//! อ่าน texture ที่มากับตัวเกมจากไฟล์ .mpq (Warcraft III 1.29 ลงไป)

use bevy::prelude::{Handle, Image};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use wc3::blp::BlpRef;
use wc3::mpq::Archive;

/// ไฟล์ที่มาก่อนทับไฟล์ที่มาทีหลัง เหมือนที่เกมทำ
const ORDER: [&str; 5] = [
    "war3patch.mpq",
    "war3xlocal.mpq",
    "war3x.mpq",
    "war3local.mpq",
    "war3.mpq",
];

pub struct GameFiles {
    pub folder: PathBuf,
    archives: Mutex<Vec<Archive<BufReader<File>>>>,
    /// ภาพที่ถอดแล้ว โมเดลหลายตัวใช้ภาพเดียวกันจะได้ไม่ต้องถอดซ้ำ
    pub images: Mutex<HashMap<(String, bool, bool), Option<Handle<Image>>>>,
}

/// ภาพ RGBA ที่ถอดแล้ว
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl GameFiles {
    pub fn open(folder: &Path) -> Result<Self, String> {
        let mut found: Vec<(usize, PathBuf)> = fs::read_dir(folder)
            .map_err(|error| error.to_string())?
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                let order = ORDER.iter().position(|known| *known == name)?;
                Some((order, entry.path()))
            })
            .collect();
        found.sort();
        if found.is_empty() {
            return Err("No war3.mpq in this folder. Choose the folder that has \
                        war3.mpq and War3x.mpq (game version 1.29 or older)."
                .into());
        }
        let mut archives = Vec::new();
        for (_, path) in found {
            let archive = File::open(&path)
                .map_err(|error| error.to_string())
                .and_then(|file| {
                    Archive::open(BufReader::new(file)).map_err(|error| error.to_string())
                })
                .map_err(|error| format!("Cannot open {}: {error}", path.display()))?;
            archives.push(archive);
        }
        Ok(Self {
            folder: folder.to_path_buf(),
            archives: Mutex::new(archives),
            images: Mutex::default(),
        })
    }

    pub fn count(&self) -> usize {
        self.archives.lock().unwrap().len()
    }

    /// หาและถอด texture ถ้าไม่มีหรือไฟล์เสียจะได้ None
    pub fn texture(&self, name: &str) -> Option<Pixels> {
        // บางโมเดลเขียนนามสกุล .tga แต่ในเกมเก็บเป็น .blp
        let stem = match name.rsplit_once('.') {
            Some((stem, extension)) if !extension.contains(['\\', '/']) => stem,
            _ => name,
        };
        let name = format!("{}.blp", stem.replace('/', "\\"));
        let mut archives = self.archives.lock().unwrap();
        let bytes = archives
            .iter_mut()
            .find_map(|archive| archive.read_file(&name).ok())?;
        let image = BlpRef::read(&bytes).ok()?.decode_mip(0).ok()?;
        Some(Pixels {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
        })
    }
}
