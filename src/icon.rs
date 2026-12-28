//! ไอคอนบนแถบชื่อหน้าต่างและทาสก์บาร์ (ไอคอนของไฟล์ .exe ใส่ใน build.rs)

use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::NonSendMarker;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy::winit::WINIT_WINDOWS;

pub fn set(
    window: Single<Entity, With<PrimaryWindow>>,
    mut done: Local<bool>,
    _main_thread: NonSendMarker,
) {
    if *done {
        return;
    }
    WINIT_WINDOWS.with_borrow(|windows| {
        let Some(window) = windows.get_window(*window) else {
            return; // หน้าต่างยังสร้างไม่เสร็จ
        };
        *done = true;
        let Some(icon) = load() else {
            warn!("cannot read the window icon");
            return;
        };
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowExtWindows;
            window.set_taskbar_icon(Some(icon.clone()));
        }
        window.set_window_icon(Some(icon));
    });
}

fn load() -> Option<winit::window::Icon> {
    let image = Image::from_buffer(
        include_bytes!("../assets/icon.png"),
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::Default,
        RenderAssetUsages::default(),
    )
    .ok()?;
    let (width, height) = (image.width(), image.height());
    winit::window::Icon::from_rgba(image.data?, width, height).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_can_be_read() {
        assert!(super::load().is_some());
    }
}
