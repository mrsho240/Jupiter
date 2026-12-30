//! สีทีมของผู้เล่น 12 คน

use crate::game_files::GameFiles;
use crate::textures::{game_image, solid_color};
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy_wc3::Wc3TextureBindings;

/// ชื่อและสีโดยประมาณ ใช้วาดปุ่ม และใช้แทนเมื่อยังไม่ได้เลือกโฟลเดอร์เกม
pub const TEAMS: [(&str, [u8; 3]); 12] = [
    ("Red", [255, 3, 3]),
    ("Blue", [0, 66, 255]),
    ("Teal", [28, 230, 185]),
    ("Purple", [84, 0, 129]),
    ("Yellow", [255, 252, 0]),
    ("Orange", [254, 138, 14]),
    ("Green", [32, 192, 0]),
    ("Pink", [229, 91, 176]),
    ("Gray", [149, 150, 151]),
    ("Light blue", [126, 191, 241]),
    ("Dark green", [16, 98, 70]),
    ("Brown", [78, 42, 4]),
];

/// ทีมที่เลือกอยู่ ค้างไว้เมื่อเปลี่ยนโมเดล
#[derive(Resource, Default, Clone, Copy, PartialEq)]
pub struct Team(pub usize);

/// ใส่สีทีม (id 1) และแสงทีม (id 2)
pub fn bind(
    bindings: &mut Wc3TextureBindings,
    team: Team,
    game: Option<&GameFiles>,
    images: &mut Assets<Image>,
) {
    let [r, g, b] = TEAMS[team.0].1;
    for (id, name, fallback) in [
        (1, "TeamColor", [r, g, b, 255]),
        (2, "TeamGlow", [r / 4, g / 4, b / 4, 255]),
    ] {
        let path = format!("ReplaceableTextures\\{name}\\{name}{:02}.blp", team.0);
        let image = game_image(&path, (false, false), ImageSampler::Default, game, images)
            .unwrap_or_else(|| images.add(solid_color(fallback)));
        bindings.set_replaceable(id, image);
    }
}
