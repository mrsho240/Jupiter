//! ลองติดโมเดลเอฟเฟกต์เข้ากับตัวละคร เหมือน AddSpecialEffectTarget ในเกม

use crate::team_color::Team;
use crate::{model, textures, Library, MainModel};
use bevy::prelude::*;
use bevy_wc3::{Wc3Animation, Wc3Attachments, Wc3ModelInstance};
use std::path::PathBuf;

pub struct Effect {
    pub path: PathBuf,
    /// ชื่อจุดติดในโมเดล หรือ None เมื่อติดที่พื้นใต้ตัว
    pub point: Option<String>,
    pub error: Option<String>,
    entity: Option<Entity>,
}

#[derive(Resource, Default)]
pub struct Effects {
    /// กำลังรอให้กดเลือกเอฟเฟกต์จากรายชื่อ
    pub picking: bool,
    pub items: Vec<Effect>,
    removed: Vec<Entity>,
}

impl Effects {
    pub fn add(&mut self, path: PathBuf, points: &[String]) {
        self.picking = false;
        let origin = points.iter().find(|point| game_name(point) == "origin");
        self.items.push(Effect {
            path,
            point: origin.cloned(),
            error: None,
            entity: None,
        });
    }

    pub fn remove(&mut self, index: usize) {
        let effect = self.items.remove(index);
        self.removed.extend(effect.entity);
    }

    pub fn move_to(&mut self, index: usize, point: Option<String>) {
        let effect = &mut self.items[index];
        effect.point = point;
        self.removed.extend(effect.entity.take());
    }

    /// เปลี่ยนตัวละครแล้ว (ของที่ติดอยู่ถูกลบไปพร้อมตัวละคร)
    pub fn clear(&mut self) {
        *self = default();
    }
}

/// "Hand Right Ref" ในโมเดล คือ "hand right" ในโค้ดของแมพ
pub fn game_name(point: &str) -> String {
    let name = point.trim().to_lowercase();
    let name = name.strip_suffix("ref").unwrap_or(&name);
    name.trim_matches([' ', '-', '_']).to_string()
}

/// โมเดลเอฟเฟกต์ที่ติดอยู่กับตัวละคร
#[derive(Component)]
pub struct EffectModel;

pub fn sync(
    mut commands: Commands,
    mut effects: ResMut<Effects>,
    character: Query<(Entity, &Wc3Attachments), With<MainModel>>,
    library: Res<Library>,
    team: Res<Team>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    if effects.removed.is_empty() && effects.items.iter().all(|e| e.entity.is_some()) {
        return;
    }
    for entity in effects.removed.drain(..) {
        commands.entity(entity).try_despawn();
    }
    let Ok((root, points)) = character.single() else {
        return; // ตัวละครยังโหลดไม่เสร็จ
    };
    for effect in &mut effects.items {
        if effect.entity.is_some() || effect.error.is_some() {
            continue;
        }
        let summary = match model::load(&effect.path) {
            Ok(summary) => summary,
            Err(error) => {
                effect.error = Some(error.to_string());
                continue;
            }
        };
        let bound = textures::bind(
            &effect.path,
            &summary,
            *team,
            library.game.as_ref(),
            &assets,
            &mut images,
        );
        let handle = assets.load(effect.path.clone());
        let point = effect.point.as_ref().and_then(|name| points.by_name(name));
        let entity = match point {
            Some(point) => point.spawn_model(&mut commands, handle),
            None => commands
                .spawn((Wc3ModelInstance::new(handle), ChildOf(root)))
                .id(),
        };
        commands
            .entity(entity)
            .insert((bound.bindings, EffectModel));
        effect.entity = Some(entity);
    }
}

/// ให้เอฟเฟกต์หยุดและเลื่อนเวลาไปพร้อมกับตัวละคร
pub fn follow_character(
    character: Query<&Wc3Animation, (With<MainModel>, Without<EffectModel>)>,
    mut effects: Query<&mut Wc3Animation, With<EffectModel>>,
) {
    let Ok(character) = character.single() else {
        return;
    };
    for mut effect in &mut effects {
        effect.playing = character.playing;
        if !character.playing && (effect.elapsed_ms() - character.elapsed_ms()).abs() > 1.0 {
            effect.seek(character.elapsed_ms());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachment_names_match_the_ones_used_in_code() {
        assert_eq!(game_name("Hand Right Ref"), "hand right");
        assert_eq!(game_name("Origin Ref "), "origin");
        assert_eq!(game_name("Overhead - Ref"), "overhead");
        assert_eq!(game_name("Chest"), "chest");
    }
}
