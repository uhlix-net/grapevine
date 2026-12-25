//! In-memory thumbnails. Dropping a conversation releases its textures.
use std::sync::{Arc, OnceLock};
use eframe::egui;
use base64::{Engine, engine::general_purpose::STANDARD};

#[derive(Clone)]
pub struct Photo {
    pub key: Arc<[u8]>,
    texture: Arc<OnceLock<egui::TextureHandle>>,
}

impl std::fmt::Debug for Photo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Photo")
    }
}

impl PartialEq for Photo {
    fn eq(&self, other: &Self) -> bool { self.key == other.key }
}

impl Photo {
    pub fn new(key: &[u8]) -> Self {
        Self { key: key.into(), texture: Arc::default() }
    }

    pub fn texture(&self) -> Option<&egui::TextureHandle> { self.texture.get() }

    pub fn active(&self) -> bool { Arc::strong_count(&self.texture) > 1 }

    pub fn show(&self, ctx: &egui::Context, image: egui::ColorImage) {
        self.texture.get_or_init(|| ctx.load_texture("chat-photo", image, egui::TextureOptions::LINEAR));
        ctx.request_repaint();
    }
}

pub fn decode(bytes: &[u8]) -> Option<egui::ColorImage> {
    use image::ImageDecoder;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 << 20);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    if decoder.total_bytes() > 96 << 20 { return None; }
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(decoder).ok()?.thumbnail(480, 480);
    img.apply_orientation(orientation);
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize], img.to_rgba8().as_raw(),
    ))
}

// Reuse existing textures on every new conversation report.
pub fn google(ctx: &egui::Context, conv: &mut crate::combined::GoogleConv, old: Option<&crate::combined::GoogleConv>) {
    let mut pending = Vec::new();
    let old = old.filter(|c| c.id == conv.id);
    for photo in conv.items.iter_mut().rev().flat_map(|m| &mut m.photos) {
        if let Some(prev) = old.into_iter().flat_map(|c| &c.items).flat_map(|m| &m.photos).find(|p| p.key == photo.key) {
            *photo = prev.clone();
        } else {
            pending.push(photo.clone());
        }
    }
    if pending.is_empty() { return; }
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        for photo in pending {
            if !photo.active() { continue; }
            if let Some(img) = STANDARD.decode(&photo.key).ok().and_then(|b| decode(&b)) {
                photo.show(&ctx, img);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_photos_keep_caption_and_message_key() {
        let report = "c1|1|m\x1f0\x1fAnn\x1fHello\x1f9:45 AM\x1fPhoto\x1f\x1fkey\x1fYQ==\x1fYg==";
        let chat = crate::combined::parse_google_messages(report).unwrap();
        let item = &chat.items[0];
        assert_eq!(item.text, "Hello");
        assert_eq!(item.key, "key");
        assert_eq!(item.photos.len(), 2);
        assert_eq!(item.photos[1].key.as_ref(), b"Yg==");
    }

    #[test]
    fn thumbnail_keeps_aspect_and_rejects_invalid_data() {
        assert!(decode(b"not a photo").is_none());
        let mut file = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(1200, 600).write_to(&mut file, image::ImageFormat::Jpeg).unwrap();
        assert_eq!(decode(file.get_ref()).unwrap().resolution(), [480, 240]);
    }
}
