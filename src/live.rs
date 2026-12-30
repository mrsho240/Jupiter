//! เล่น animation สดในการ์ดที่เมาส์ชี้อยู่ ทีละตัวเท่านั้น เครื่องจะได้ไม่หนัก

use crate::model::{self, ModelSummary};
use crate::team_color::Team;
use crate::thumbnails::{
    layer, place, stand, view, ThumbnailModel, Thumbnails, BACKGROUND, SIZE, SLOTS,
};
use crate::{textures, Library};
use bevy::app::Propagate;
use bevy::asset::LoadState;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::tasks::{block_on, poll_once, AsyncComputeTaskPool, Task};
use bevy_egui::egui::TextureId;
use bevy_egui::{EguiTextureHandle, EguiUserTextures};
use bevy_wc3::{Wc3Animation, Wc3ModelInstance, Wc3NodeCamera};
use std::path::{Path, PathBuf};

/// ช่องถัดจากช่องที่ใช้ทำรูปนิ่ง
const SLOT: usize = SLOTS;
/// ต้องชี้ค้างแป๊บหนึ่งก่อน ลากเมาส์ผ่านเฉย ๆ จะได้ไม่โหลดทุกตัว
const DELAY_MS: u128 = 150;
/// รอให้โมเดลขึ้นครบทุกส่วนก่อนสลับจากรูปนิ่ง
const SETTLE_MS: u128 = 250;

pub struct Live {
    /// หน้าจอใส่ให้ทุกเฟรมที่เมาส์ชี้การ์ดอยู่
    pub hovered: Option<PathBuf>,
    path: Option<PathBuf>,
    texture: TextureId,
    since: Instant,
    stage: Stage,
}

enum Stage {
    Waiting,
    Reading(Task<Option<ModelSummary>>),
    Loading {
        root: Entity,
        textures: Vec<Handle<Image>>,
        sequence: usize,
    },
    Playing {
        root: Entity,
    },
    Failed,
}

#[derive(Component)]
pub struct LiveCamera;

impl Live {
    pub fn new(
        commands: &mut Commands,
        images: &mut Assets<Image>,
        egui_textures: &mut EguiUserTextures,
    ) -> Self {
        let target = images.add(Image::new_target_texture(
            SIZE,
            SIZE,
            TextureFormat::Rgba8UnormSrgb,
            None,
        ));
        commands.spawn((
            Camera3d::default(),
            Tonemapping::None,
            Msaa::Sample4,
            Camera {
                order: -1 - SLOT as isize,
                is_active: false,
                clear_color: ClearColorConfig::Custom(BACKGROUND),
                ..default()
            },
            RenderTarget::Image(target.clone().into()),
            layer(SLOT),
            LiveCamera,
        ));
        Self {
            hovered: None,
            path: None,
            texture: egui_textures.add_image(EguiTextureHandle::Strong(target)),
            since: Instant::now(),
            stage: Stage::Waiting,
        }
    }

    pub fn active(&self) -> bool {
        self.path.is_some()
    }

    /// ภาพสดของโมเดลนี้ ถ้าพร้อมแล้ว
    pub fn picture(&self, path: &Path) -> Option<TextureId> {
        let ready = matches!(self.stage, Stage::Playing { .. })
            && self.since.elapsed().as_millis() > SETTLE_MS;
        (ready && self.path.as_deref() == Some(path)).then_some(self.texture)
    }
}

pub fn update(
    mut commands: Commands,
    mut thumbnails: ResMut<Thumbnails>,
    camera: Single<(Entity, &mut Camera, &mut Transform), With<LiveCamera>>,
    mut animations: Query<&mut Wc3Animation, With<ThumbnailModel>>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    library: Res<Library>,
    team: Res<Team>,
) {
    let live = &mut thumbnails.live;
    let (camera_entity, mut camera, mut transform) = camera.into_inner();
    let hovered = live.hovered.take();
    if hovered != live.path {
        if let Stage::Loading { root, .. } | Stage::Playing { root } = live.stage {
            commands.entity(root).try_despawn();
        }
        camera.is_active = false;
        live.path = hovered;
        live.since = Instant::now();
        live.stage = Stage::Waiting;
    }
    let Some(path) = &live.path else {
        return;
    };
    match &mut live.stage {
        Stage::Waiting => {
            if live.since.elapsed().as_millis() > DELAY_MS {
                let file = path.clone();
                let task =
                    AsyncComputeTaskPool::get().spawn(async move { model::load(&file).ok() });
                live.stage = Stage::Reading(task);
            }
        }
        Stage::Reading(task) => {
            let Some(result) = block_on(poll_once(task)) else {
                return;
            };
            let Some(summary) = result else {
                live.stage = Stage::Failed;
                return;
            };
            let bound = textures::bind(
                path,
                &summary,
                *team,
                library.game.as_ref(),
                &assets,
                &mut images,
            );
            let root = commands
                .spawn((
                    Wc3ModelInstance::new(assets.load(path.clone())),
                    bound.bindings,
                    Transform::from_translation(place(SLOT)),
                    Propagate(layer(SLOT)),
                    Wc3NodeCamera(camera_entity),
                    ThumbnailModel,
                ))
                .id();
            *transform = view(&summary, SLOT);
            camera.is_active = true;
            live.stage = Stage::Loading {
                root,
                textures: bound.loading,
                sequence: stand(&summary),
            };
        }
        Stage::Loading {
            root,
            textures,
            sequence,
        } => {
            let loaded = textures.iter().all(|texture| {
                matches!(
                    assets.load_state(texture),
                    LoadState::Loaded | LoadState::Failed(_)
                )
            });
            if loaded && let Ok(mut animation) = animations.get_mut(*root) {
                animation.play_immediately(*sequence);
                live.since = Instant::now();
                live.stage = Stage::Playing { root: *root };
            }
        }
        Stage::Playing { root } => {
            // ท่าที่เล่นครั้งเดียว ให้เริ่มใหม่ไปเรื่อย ๆ
            let Ok(mut animation) = animations.get_mut(*root) else {
                return;
            };
            let current = animation.sequence();
            let Some(sequence) = animation.sequences().get(current) else {
                return;
            };
            let length = f64::from(sequence.interval[1].saturating_sub(sequence.interval[0]));
            if sequence.flags.non_looping() && animation.elapsed_ms() > length + 400.0 {
                animation.play_immediately(current);
            }
        }
        Stage::Failed => {}
    }
}
