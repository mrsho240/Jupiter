//! เตรียม texture ทั้งหมดของโมเดลหนึ่งตัว

use crate::game_files::{GameFiles, Pixels};
use crate::model::{self, ModelSummary, TextureRef};
use crate::team_color::{self, Team};
use bevy::asset::RenderAssetUsages;
use bevy::image::{
    ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor,
};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy_wc3::{Wc3TextureBindings, Wc3TextureSlot};
use std::path::Path;

pub struct Bound {
    pub bindings: Wc3TextureBindings,
    /// ภาพที่ยังโหลดจากดิสก์อยู่
    pub loading: Vec<Handle<Image>>,
    pub missing: Vec<String>,
}

pub fn bind(
    path: &Path,
    summary: &ModelSummary,
    team: Team,
    game: Option<&GameFiles>,
    assets: &AssetServer,
    images: &mut Assets<Image>,
) -> Bound {
    let mut bound = Bound {
        bindings: Wc3TextureBindings::default(),
        loading: Vec::new(),
        missing: Vec::new(),
    };
    team_color::bind(&mut bound.bindings, team, game, images);
    let folder = path.parent().unwrap_or(Path::new(""));
    for texture in &summary.textures {
        let sampler = sampler(texture);
        let image = if let Some(file) = model::find_texture(folder, &texture.path) {
            let image = assets
                .load_builder()
                .with_settings(move |settings: &mut ImageLoaderSettings| {
                    settings.sampler = sampler.clone();
                })
                .load(file);
            bound.loading.push(image.clone());
            image
        } else {
            let wrap = (texture.wrap_width, texture.wrap_height);
            game_image(&texture.path, wrap, sampler, game, images).unwrap_or_else(|| {
                bound.missing.push(texture.path.clone());
                // เอฟเฟกต์ที่หาภาพไม่เจอให้มองไม่เห็น ดีกว่าเป็นแผ่นขาวบัง
                images.add(solid_color(if texture.solid { [255; 4] } else { [0; 4] }))
            })
        };
        bound
            .bindings
            .set_slot(Wc3TextureSlot::Bitmap(texture.index), image);
    }
    bound
}

/// ภาพจากไฟล์เกม ถอดครั้งเดียวแล้วใช้ร่วมกันทุกโมเดล
pub fn game_image(
    name: &str,
    (wrap_width, wrap_height): (bool, bool),
    sampler: ImageSampler,
    game: Option<&GameFiles>,
    images: &mut Assets<Image>,
) -> Option<Handle<Image>> {
    let game = game?;
    let key = (name.to_lowercase(), wrap_width, wrap_height);
    let mut known = game.images.lock().unwrap();
    known
        .entry(key)
        .or_insert_with(|| {
            let mut image = to_image(game.texture(name)?);
            image.sampler = sampler;
            Some(images.add(image))
        })
        .clone()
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

pub fn solid_color(rgba: [u8; 4]) -> Image {
    to_image(Pixels {
        width: 1,
        height: 1,
        rgba: rgba.to_vec(),
    })
}

pub fn to_image(pixels: Pixels) -> Image {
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
