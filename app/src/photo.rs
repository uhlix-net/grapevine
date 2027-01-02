//! In-memory thumbnails. Dropping a conversation releases its textures.
use std::sync::{Arc, Mutex, OnceLock};
use eframe::egui;
use base64::{Engine, engine::general_purpose::STANDARD};

#[derive(Clone)]
pub struct Photo {
    pub key: Arc<[u8]>,
    texture: Arc<OnceLock<egui::TextureHandle>>,
    /// The downloaded file, when the app has it, for the full-size view.
    original: Arc<OnceLock<Arc<[u8]>>>,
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
        Self { key: key.into(), texture: Arc::default(), original: Arc::default() }
    }

    pub fn texture(&self) -> Option<&egui::TextureHandle> { self.texture.get() }

    pub fn original(&self) -> Option<Arc<[u8]>> { self.original.get().cloned() }

    pub fn keep(&self, bytes: Vec<u8>) {
        self.original.get_or_init(|| bytes.into());
    }

    pub fn active(&self) -> bool { Arc::strong_count(&self.texture) > 1 }

    pub fn show(&self, ctx: &egui::Context, image: egui::ColorImage) {
        self.texture.get_or_init(|| ctx.load_texture("chat-photo", image, egui::TextureOptions::LINEAR));
        remember(self);
        ctx.request_repaint();
    }
}

/// Pictures already loaded, so a chat opened again has them at once: without them it is first
/// laid out short and then grows under the reader as each one arrives.
static RECENT: Mutex<Vec<Photo>> = Mutex::new(Vec::new());
const RECENT_PICTURES: usize = 64;
const RECENT_BYTES: usize = 64 << 20;

fn remember(photo: &Photo) {
    let mut recent = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    recent.retain(|p| p.key != photo.key);
    recent.push(photo.clone());
    let size = |p: &Photo| p.original.get().map_or(0, |b| b.len());
    while recent.len() > RECENT_PICTURES || recent.len() > 1 && recent.iter().map(size).sum::<usize>() > RECENT_BYTES {
        recent.remove(0);
    }
}

/// A picture loaded earlier.
pub fn recent(key: &[u8]) -> Option<Photo> {
    RECENT.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|p| p.key.as_ref() == key).cloned()
}

/// A chat thumbnail.
pub fn decode(bytes: &[u8]) -> Option<egui::ColorImage> {
    decode_within(bytes, 480, true)
}

/// The whole picture, shrunk only when a side is longer than `max` (the largest texture).
pub fn decode_full(bytes: &[u8], max: u32) -> Option<egui::ColorImage> {
    decode_within(bytes, max, false)
}

fn decode_within(bytes: &[u8], max: u32, thumbnail: bool) -> Option<egui::ColorImage> {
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
    let mut img = image::DynamicImage::from_decoder(decoder).ok()?;
    if thumbnail || img.width() > max || img.height() > max {
        img = img.thumbnail(max, max);
    }
    img.apply_orientation(orientation);
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize], img.to_rgba8().as_raw(),
    ))
}

/// A picture shown large over the window: the thumbnail until the full one is ready.
pub struct Viewer {
    photo: Photo,
    full: Arc<OnceLock<egui::TextureHandle>>,
    /// Matches the page's answer to this viewer.
    pub token: u64,
}

impl Viewer {
    pub fn open(ctx: &egui::Context, photo: Photo, token: u64) -> Self {
        let viewer = Self { photo, full: Arc::default(), token };
        if let Some(bytes) = viewer.photo.original() {
            viewer.load(ctx, move || Some(bytes.to_vec()));
        }
        viewer
    }

    pub fn load(&self, ctx: &egui::Context, bytes: impl FnOnce() -> Option<Vec<u8>> + Send + 'static) {
        let (ctx, full) = (ctx.clone(), self.full.clone());
        std::thread::spawn(move || {
            let max = ctx.input(|i| i.max_texture_side).min(4096) as u32;
            if let Some(img) = bytes().and_then(|b| decode_full(&b, max)) {
                full.get_or_init(|| ctx.load_texture("full-photo", img, egui::TextureOptions::LINEAR));
                ctx.request_repaint();
            }
        });
    }

    /// Draws it; false once closed (a click or Escape).
    pub fn show(&self, ctx: &egui::Context) -> bool {
        let Some(texture) = self.full.get().or_else(|| self.photo.texture()) else { return false };
        let mut clicked = false;
        let modal = egui::Modal::new(egui::Id::unique("photo-viewer"))
            .backdrop_color(egui::Color32::from_black_alpha(220))
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let room = ctx.content_rect().size() * 0.94;
                let size = texture.resolution_vec2();
                let scale = (room.x / size.x).min(room.y / size.y).min(1.0);
                let image = egui::Image::new((texture.id(), size * scale)).sense(egui::Sense::click());
                clicked = ui.add(image).on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
            });
        !clicked && !modal.should_close()
    }
}

// Reuse existing textures on every new conversation report.
pub fn google(ctx: &egui::Context, conv: &mut crate::combined::GoogleConv, old: Option<&crate::combined::GoogleConv>) {
    let mut pending = Vec::new();
    let old = old.filter(|c| c.id == conv.id);
    for photo in conv.items.iter_mut().rev().flat_map(|m| &mut m.photos) {
        if let Some(prev) = old.into_iter().flat_map(|c| &c.items).flat_map(|m| &m.photos).find(|p| p.key == photo.key) {
            *photo = prev.clone();
        } else if let Some(loaded) = recent(&photo.key) {
            *photo = loaded;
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
    fn a_loaded_picture_is_kept_for_the_next_opening() {
        let ctx = egui::Context::default();
        let photo = Photo::new(b"kept-picture");
        assert!(recent(b"kept-picture").is_none());
        photo.show(&ctx, egui::ColorImage::new([2, 2], vec![egui::Color32::RED; 4]));
        assert!(recent(b"kept-picture").is_some_and(|p| p.texture().is_some()));
    }

    #[test]
    fn full_view_keeps_size_and_only_shrinks_oversized() {
        let file = ClipboardImage::encode(&egui::ColorImage::new([1000, 600], vec![egui::Color32::RED; 600_000])).unwrap();
        assert_eq!(decode_full(&file.png, 4096).unwrap().resolution(), [1000, 600]);
        assert_eq!(decode_full(&file.png, 500).unwrap().resolution(), [500, 300]);
        assert_eq!(decode(&file.png).unwrap().resolution(), [480, 288]);
    }

    #[test]
    fn google_photos_keep_caption_and_message_key() {
        let report = "c1|1|m\x1f0\x1fAnn\x1fHello\x1f9:45 AM\x1fPhoto\x1f\x1fkey\x1f\x1fYQ==\x1fYg==";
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

/// A pasted picture stays local until the user chooses Send. Preserve transparency
/// and encode the original pixels, independently of the small composer preview.
pub struct ClipboardImage {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl ClipboardImage {
    pub fn encode(image: &egui::ColorImage) -> Result<Self, &'static str> {
        let [w, h] = image.resolution();
        if w == 0 || h == 0 || w > 8192 || h > 8192 || w * h > 16_777_216 {
            return Err("Image too large or empty. Paste a smaller image (up to 16 megapixels).");
        }
        let (width, height) = (w as u32, h as u32);
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_compression(png::Compression::Fast);
            let mut writer = encoder.write_header().map_err(|_| "Could not create the PNG.")?;
            let rgba: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
            writer.write_image_data(&rgba).map_err(|_| "Could not encode this image.")?;
            writer.finish().map_err(|_| "Could not finish this image.")?;
        }
        if png.len() > 16 << 20 {
            return Err("PNG exceeds 16 MiB. Paste a smaller image.");
        }
        Ok(Self { png, width, height })
    }

    pub fn google_script(&self, id: &str, caption: &str, reply: Option<(&str, usize, &str)>, token: u64) -> String {
        let payload = serde_json::json!([id, caption, STANDARD.encode(&self.png), reply, token, cfg!(any(windows, target_os = "macos"))]);
        format!("if(location.origin==='https://messages.google.com') window.__smsDeskPhoto(...{payload})")
    }
}

#[cfg(test)]
mod clipboard_tests {
    use super::*;

    #[test]
    fn clipboard_png_preserves_pixels_and_transparency() {
        let image = egui::ColorImage::from_rgba_unmultiplied([2, 1], &[255,0,0,128, 1,2,3,255]);
        let photo = ClipboardImage::encode(&image).unwrap();
        assert_eq!((photo.width, photo.height), (2,1));
        let pixels = image::load_from_memory(&photo.png).unwrap().to_rgba8();
        assert_eq!(pixels.as_raw(), &[255,0,0,128, 1,2,3,255]);
    }

    #[test]
    fn oversized_clipboard_rejected() {
        assert!(ClipboardImage::encode(&egui::ColorImage::new([8193, 1], vec![egui::Color32::BLACK; 8193])).is_err());
    }
}
