//! แก้ท่าทางของโมเดล MDX
//!
//! bevy-wc3 0.2.0 อ่านบิต 0x2 ของกระดูกเป็น "ไม่หมุนตามกระดูกแม่" และ 0x4 เป็น
//! "ไม่ย่อขยายตามกระดูกแม่" แต่โมเดลจริงใช้สลับกัน (กระดูก Biped จาก 3ds Max ติด 0x2 ทุกชิ้น)
//! ถ้าไม่สลับ แขนขาจะบิดเพราะไม่หมุนตามตัว เราจึงสลับสองบิตนี้ก่อนส่งให้ไลบรารี

use bevy::asset::io::{Reader, VecReader};
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use bevy_wc3::{ModelError, Wc3ModelAsset, Wc3ModelLoader};

/// ใช้แทนตัวโหลดเดิมของ bevy-wc3
#[derive(Default, TypePath)]
pub struct FixedModelLoader(Wc3ModelLoader);

impl AssetLoader for FixedModelLoader {
    type Asset = Wc3ModelAsset;
    type Settings = ();
    type Error = ModelError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        settings: &(),
        context: &mut LoadContext<'_>,
    ) -> Result<Wc3ModelAsset, ModelError> {
        let mut bytes = Vec::new();
        // ถ้าอ่านไม่ครบ ตัวโหลดเดิมจะแจ้งว่าไฟล์เสียเอง
        if let Err(error) = reader.read_to_end(&mut bytes).await {
            warn!("cannot read model: {error}");
        }
        swap_inherit_flags(&mut bytes);
        self.0
            .load(&mut VecReader::new(bytes), settings, context)
            .await
    }

    fn extensions(&self) -> &[&str] {
        self.0.extensions()
    }
}

fn read_u32(bytes: &[u8], at: usize) -> Option<usize> {
    let raw = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(raw.try_into().ok()?) as usize)
}

/// สลับบิต 0x2 กับ 0x4 ของทุก node ในไฟล์ MDX (ไฟล์ MDL เขียนเป็นชื่ออยู่แล้ว ไม่ต้องแก้)
fn swap_inherit_flags(bytes: &mut [u8]) {
    if !bytes.starts_with(b"MDLX") {
        return;
    }
    let mut at = 4;
    while let Some(size) = read_u32(bytes, at + 4) {
        let tag = [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]];
        let start = at + 8;
        let end = start.saturating_add(size).min(bytes.len());
        // (ระยะจากต้น record ถึง node, ข้อมูลต่อท้ายที่ไม่ได้นับในขนาด)
        let layout = match &tag {
            b"HELP" => Some((0, 0)),
            b"BONE" => Some((0, 8)),
            b"LITE" | b"ATCH" | b"PREM" | b"PRE2" | b"RIBB" => Some((4, 0)),
            _ => None,
        };
        if let Some((node, extra)) = layout {
            let mut record = start;
            while record < end {
                let Some(record_size) = read_u32(bytes, record).filter(|size| *size >= 96) else {
                    break;
                };
                // node = ขนาด 4 + ชื่อ 80 + object id 4 + parent id 4 แล้วตามด้วย flags
                if let Some(flags) = bytes[..end].get_mut(record + node + 92) {
                    *flags = (*flags & !0b110) | ((*flags & 0b010) << 1) | ((*flags & 0b100) >> 1);
                }
                record = record.saturating_add(record_size + extra);
            }
        }
        at = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(flags: u32) -> Vec<u8> {
        let mut node = vec![0; 96];
        node[0..4].copy_from_slice(&96u32.to_le_bytes());
        node[92..96].copy_from_slice(&flags.to_le_bytes());
        node
    }

    #[test]
    fn swaps_only_inherit_bits_of_every_bone() {
        let mut bytes = b"MDLXBONE".to_vec();
        bytes.extend(208u32.to_le_bytes());
        for flags in [0x102, 0x10d] {
            bytes.extend(node(flags));
            bytes.extend([0; 8]);
        }
        swap_inherit_flags(&mut bytes);
        assert_eq!(read_u32(&bytes, 12 + 92), Some(0x104));
        assert_eq!(read_u32(&bytes, 12 + 104 + 92), Some(0x10b));
    }

    #[test]
    fn broken_files_do_not_panic() {
        for length in 0..40 {
            let mut bytes = b"MDLXBONE\xff\xff\xff\xffaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_vec();
            bytes.truncate(length);
            swap_inherit_flags(&mut bytes);
        }
    }
}
