//! Files sent in a Signal chat: saved to the Downloads folder when clicked, then opened.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use presage::libsignal_service::proto::AttachmentPointer;

/// The largest file the app downloads.
pub const LIMIT: usize = 100 << 20;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Idle,
    Getting,
    Saved(PathBuf),
    Failed,
}

#[derive(Clone, Debug)]
pub struct FileRef {
    /// The sender's name for it, made safe to use as a file name.
    pub name: String,
    pub size: u32,
    pub pointer: Arc<AttachmentPointer>,
    pub state: Arc<Mutex<State>>,
}

impl FileRef {
    pub fn new(a: &AttachmentPointer) -> Self {
        Self {
            name: name_of(a),
            size: a.size.unwrap_or_default(),
            pointer: Arc::new(a.clone()),
            state: Arc::default(),
        }
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    pub fn set(&self, state: State) {
        *self.state.lock().unwrap() = state;
    }

    /// Its kind and size, as "HTML · 12 KB".
    pub fn about(&self) -> String {
        let kind = extension(&self.name).map_or_else(|| "File".to_owned(), |e| e.to_uppercase());
        match self.size {
            0 => kind,
            n if n < 1024 => format!("{kind} · {n} bytes"),
            n if n < 1 << 20 => format!("{kind} · {} KB", n / 1024),
            n => format!("{kind} · {:.1} MB", f64::from(n) / f64::from(1 << 20)),
        }
    }
}

fn extension(name: &str) -> Option<String> {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase())
}

/// The attachment's own file name, or one made from its type.
pub fn name_of(a: &AttachmentPointer) -> String {
    let given = safe_name(a.file_name.as_deref().unwrap_or_default());
    if !given.is_empty() {
        return given;
    }
    let kind = a.content_type.as_deref().unwrap_or_default();
    let (stem, ext) = match kind.split(';').next().unwrap_or_default() {
        "text/html" => ("page", "html"),
        "application/pdf" => ("document", "pdf"),
        "text/plain" => ("note", "txt"),
        "video/mp4" => ("video", "mp4"),
        "audio/aac" => ("voice-message", "aac"),
        "audio/mp4" => ("voice-message", "m4a"),
        "audio/mpeg" => ("audio", "mp3"),
        "image/gif" => ("picture", "gif"),
        "image/jpeg" => ("picture", "jpg"),
        "image/png" => ("picture", "png"),
        _ => return "attachment".to_owned(),
    };
    format!("{stem}.{ext}")
}

/// No folders, control or text-direction characters, or names Windows keeps for devices.
fn safe_name(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'))
        .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    let mut name = name.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_owned();
    if name.chars().count() > 100 {
        let ext = extension(&name).filter(|e| e.len() <= 10);
        name = name.chars().take(80).collect();
        if let Some(ext) = ext {
            name = format!("{name}.{ext}");
        }
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    if device { format!("_{name}") } else { name }
}

/// Documents and media are opened; anything that could be a program is only shown in its folder.
pub fn opens(path: &Path) -> bool {
    const OPEN: &[&str] = &[
        "html", "htm", "pdf", "txt", "md", "csv", "json", "png", "jpg", "jpeg", "gif", "webp", "bmp",
        "mp3", "m4a", "aac", "ogg", "wav", "mp4", "mov", "webm", "docx", "xlsx", "pptx", "odt", "ods", "odp",
    ];
    extension(&path.to_string_lossy()).is_some_and(|e| OPEN.contains(&e.as_str()))
}

fn downloads() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    Some(PathBuf::from(home).join("Downloads"))
}

/// Saves a download without replacing a file that's there.
pub fn save(name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let dir = downloads().ok_or_else(|| std::io::Error::other("no home folder"))?;
    std::fs::create_dir_all(&dir)?;
    save_in(&dir, name, bytes)
}

fn save_in(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) => (stem, format!(".{ext}")),
        None => (name, String::new()),
    };
    for n in 1..1000 {
        let path = dir.join(if n == 1 { name.to_owned() } else { format!("{stem} ({n}){ext}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(bytes)?;
                drop(file);
                mark_downloaded(&path);
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("too many files with that name"))
}

/// Tells the system the file came from someone else, as a browser does.
fn mark_downloaded(path: &Path) {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        let _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("/usr/bin/xattr")
            .args(["-w", "com.apple.quarantine", "0081;00000000;Grapevine;"])
            .arg(path)
            .status();
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe() {
        assert_eq!(safe_name("../../.bashrc"), "_.._.bashrc");
        assert_eq!(safe_name("a\\b:c?.html"), "a_b_c_.html");
        assert_eq!(safe_name("invoice\u{202e}fdp.exe"), "invoicefdp.exe");
        assert_eq!(safe_name("con.txt"), "_con.txt");
        assert_eq!(safe_name(" . "), "");
        assert_eq!(safe_name(&format!("{}.html", "x".repeat(300))).len(), 85);
        let a = AttachmentPointer { content_type: Some("text/html; charset=utf-8".into()), ..Default::default() };
        assert_eq!(name_of(&a), "page.html");
    }

    #[test]
    fn only_documents_and_media_are_opened() {
        assert!(opens(Path::new("a/Report.HTML")) && opens(Path::new("a.pdf")));
        for name in ["a.exe", "a.bat", "a.js", "a.desktop", "a.command", "a.html.exe", "attachment"] {
            assert!(!opens(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn saving_keeps_what_is_there() {
        let dir = std::env::temp_dir().join(format!("grapevine-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = save_in(&dir, "a.html", b"one").unwrap();
        let second = save_in(&dir, "a.html", b"two").unwrap();
        assert_eq!(second.file_name().unwrap(), "a (2).html");
        assert_eq!(std::fs::read(first).unwrap(), b"one");
        let _ = std::fs::remove_dir_all(dir);
    }
}
