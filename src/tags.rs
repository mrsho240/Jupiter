//! รายการโปรดและแท็กของโมเดล เก็บเป็นไฟล์ข้อความ บรรทัดละโมเดล

use crate::settings_file;
use bevy::prelude::*;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

const FILE: &str = "tags.txt";

#[derive(Default, Clone, PartialEq, Debug)]
pub struct Entry {
    pub favorite: bool,
    pub tags: BTreeSet<String>,
}

#[derive(Resource, Default)]
pub struct Tags {
    entries: HashMap<PathBuf, Entry>,
    /// ตัวกรองที่เปิดอยู่
    pub only_favorites: bool,
    pub filter: Option<String>,
    /// ข้อความในช่องเพิ่มแท็ก
    pub typing: String,
}

impl Tags {
    pub fn load() -> Self {
        let text = settings_file(FILE)
            .and_then(|file| fs::read_to_string(file).ok())
            .unwrap_or_default();
        Self {
            entries: parse(&text),
            ..default()
        }
    }

    pub fn get(&self, path: &Path) -> Option<&Entry> {
        self.entries.get(path)
    }

    pub fn is_favorite(&self, path: &Path) -> bool {
        self.get(path).is_some_and(|entry| entry.favorite)
    }

    pub fn toggle_favorite(&mut self, path: &Path) {
        self.change(path, |entry| entry.favorite = !entry.favorite);
    }

    /// เพิ่มแท็กจากช่องพิมพ์
    pub fn add_typed(&mut self, path: &Path) {
        let tag = clean(&self.typing);
        self.typing.clear();
        if !tag.is_empty() {
            self.change(path, |entry| {
                entry.tags.insert(tag);
            });
        }
    }

    pub fn remove_tag(&mut self, path: &Path, tag: &str) {
        self.change(path, |entry| {
            entry.tags.remove(tag);
        });
        if self.filter.as_deref() == Some(tag) && !self.all().contains(tag) {
            self.filter = None; // ไม่เหลือโมเดลที่ใช้แท็กนี้แล้ว
        }
    }

    pub fn all(&self) -> BTreeSet<String> {
        self.entries
            .values()
            .flat_map(|entry| entry.tags.iter().cloned())
            .collect()
    }

    /// ผ่านตัวกรองที่เปิดอยู่หรือไม่
    pub fn shows(&self, path: &Path) -> bool {
        let entry = self.get(path);
        (!self.only_favorites || entry.is_some_and(|entry| entry.favorite))
            && self
                .filter
                .as_ref()
                .is_none_or(|tag| entry.is_some_and(|entry| entry.tags.contains(tag)))
    }

    fn change(&mut self, path: &Path, edit: impl FnOnce(&mut Entry)) {
        let entry = self.entries.entry(path.to_path_buf()).or_default();
        edit(entry);
        if *entry == Entry::default() {
            self.entries.remove(path);
        }
        self.save();
    }

    fn save(&self) {
        let Some(file) = settings_file(FILE) else {
            return;
        };
        // เขียนไฟล์ใหม่ให้เสร็จก่อนค่อยสลับ แท็กจะได้ไม่หายถ้าโปรแกรมปิดกลางคัน
        let temporary = file.with_extension("new");
        let saved = file
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|_| fs::write(&temporary, format(&self.entries)))
            .and_then(|_| fs::rename(&temporary, &file));
        if let Err(error) = saved {
            error!("cannot save tags: {error}");
        }
    }
}

/// ตัดอักขระที่ใช้คั่นในไฟล์
fn clean(tag: &str) -> String {
    tag.replace(['\t', '\n', '\r', ','], " ").trim().to_string()
}

fn format(entries: &HashMap<PathBuf, Entry>) -> String {
    let mut lines: Vec<String> = entries
        .iter()
        .map(|(path, entry)| {
            let star = if entry.favorite { "*" } else { "" };
            let tags: Vec<&str> = entry.tags.iter().map(String::as_str).collect();
            format!("{star}\t{}\t{}\n", tags.join(","), path.display())
        })
        .collect();
    lines.sort();
    lines.concat()
}

fn parse(text: &str) -> HashMap<PathBuf, Entry> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let entry = Entry {
                favorite: parts.next()? == "*",
                tags: parts
                    .next()?
                    .split(',')
                    .map(clean)
                    .filter(|tag| !tag.is_empty())
                    .collect(),
            };
            Some((PathBuf::from(parts.next()?), entry))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_tags_can_be_read_back() {
        let mut entries = HashMap::new();
        entries.insert(
            PathBuf::from("D:\\โมเดล\\Hero, v2.mdx"),
            Entry {
                favorite: true,
                tags: ["ทีม 1".to_string(), "boss".to_string()].into(),
            },
        );
        entries.insert(
            PathBuf::from("D:\\fx.mdx"),
            Entry {
                favorite: false,
                tags: ["ระเบิด".to_string()].into(),
            },
        );
        assert_eq!(parse(&format(&entries)), entries);
        assert_eq!(clean(" a,b\t"), "a b");
        assert!(parse("broken line\n\n*\tx").is_empty());
    }
}
