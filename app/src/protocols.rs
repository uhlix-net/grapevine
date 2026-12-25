//! The chat services ("protocols") the app connects to, in one table, and which of them the
//! person has turned on.
//!
//! Adding a service later: a new `Source` variant (combined.rs), its row in `ALL` below, and
//! its own module that does the connecting (as signal.rs does for Signal). The top bar's status
//! chips, the Options dialog, the chat list and the badges all read this table.
//!
//! A service that is turned off is stopped and hidden with all of its chats, but its pairing
//! and data stay on this computer, so turning it back on carries on where it was. Only "Start
//! over" in Options forgets them.

use std::path::Path;

use eframe::egui::Color32;

use crate::combined::Source;

/// How a service's mark next to its chats looks (neutral marks, never a company's logo).
#[derive(Clone, Copy, PartialEq)]
pub enum BadgeShape {
    RoundedSquare,
    Circle,
}

pub struct Protocol {
    pub source: Source,
    /// Its word in the settings file (never changes once released).
    pub id: &'static str,
    pub name: &'static str,
    /// What it is, for the Options dialog.
    pub about: &'static str,
    pub letter: &'static str,
    pub badge: Color32,
    pub shape: BadgeShape,
    /// What "Start over" forgets, said plainly before it's done.
    pub reset_detail: &'static str,
}

/// Every service the app knows, in the order they're shown.
pub const ALL: &[Protocol] = &[
    Protocol {
        source: Source::Messages,
        id: "google-messages",
        name: "Google Messages",
        about: "Text messages (SMS and RCS) from your Android phone, through Google Messages for web.",
        letter: "M",
        badge: Color32::from_rgb(0, 137, 123),
        shape: BadgeShape::RoundedSquare,
        reset_detail: "Signs this computer out of Google Messages and forgets the pairing with your phone. \
            You'll scan a new code to use it again. Your texts stay on your phone.",
    },
    Protocol {
        source: Source::Signal,
        id: "signal",
        name: "Signal",
        about: "Signal chats, with this computer as a linked device of your phone (like Signal Desktop).",
        letter: "S",
        badge: Color32::from_rgb(110, 72, 230),
        shape: BadgeShape::Circle,
        reset_detail: "Unlinks this computer from your phone and deletes the Signal messages kept on this \
            computer. You'll scan a new code to link again. Your phone keeps its own messages.",
    },
];

/// The table row of a service.
pub fn info(source: Source) -> &'static Protocol {
    ALL.iter().find(|p| p.source == source).expect("every source has a row in protocols::ALL")
}

/// Which services are turned on: all of them, except those the person turned off.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Enabled {
    off: Vec<Source>,
}

impl Enabled {
    pub fn none() -> Self {
        Self { off: ALL.iter().map(|p| p.source).collect() }
    }

    pub fn is_on(&self, source: Source) -> bool {
        !self.off.contains(&source)
    }

    pub fn set(&mut self, source: Source, on: bool) {
        self.off.retain(|s| *s != source);
        if !on {
            self.off.push(source);
        }
    }

    /// Reads "off <id>" lines; anything else (and unknown services) is ignored, so a missing
    /// or damaged file turns everything on.
    pub fn parse(text: &str) -> Self {
        let mut e = Self::default();
        for line in text.lines() {
            if let Some(id) = line.trim().strip_prefix("off ") {
                if let Some(p) = ALL.iter().find(|p| p.id == id.trim()) {
                    e.set(p.source, false);
                }
            }
        }
        e
    }

    pub fn to_text(&self) -> String {
        ALL.iter().filter(|p| !self.is_on(p.source)).map(|p| format!("off {}\n", p.id)).collect()
    }

    pub fn load_from(path: &Path) -> Self {
        std::fs::read_to_string(path).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) {
        let _ = std::fs::write(path, self.to_text());
    }
}

/// Check before starting either service. An existing or migrated profile may
/// be signed in even when its chat list is empty or the network is down.
pub fn first_run(dir: &Path) -> bool {
    match std::fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_none(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Where the choice is kept.
pub fn settings_file() -> std::path::PathBuf {
    crate::app_folder().join("protocols.txt")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_profiles_only() {
        let dir = std::env::temp_dir().join(format!("gv-onboarding-{}", std::process::id()));
        assert!(first_run(&dir));
        std::fs::create_dir(&dir).unwrap();
        assert!(first_run(&dir));
        let file = dir.join("protocols.txt");
        let mut enabled = Enabled::none();
        enabled.save_to(&file);
        assert!(!first_run(&dir));
        assert!(ALL.iter().all(|p| !Enabled::load_from(&file).is_on(p.source)));
        enabled.set(Source::Signal, true);
        enabled.save_to(&file);
        let saved = Enabled::load_from(&file);
        assert!(saved.is_on(Source::Signal) && !saved.is_on(Source::Messages));
        std::fs::remove_file(file).unwrap();
        std::fs::create_dir(dir.join("WebView2")).unwrap();
        assert!(!first_run(&dir));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn choices_round_trip() {
        assert!(Enabled::parse("").is_on(Source::Signal));
        let mut e = Enabled::default();
        e.set(Source::Signal, false);
        assert!(!e.is_on(Source::Signal) && e.is_on(Source::Messages));
        let back = Enabled::parse(&e.to_text());
        assert_eq!(back, e);
        e.set(Source::Signal, true);
        assert_eq!(e.to_text(), "");
        // Unknown services and stray lines change nothing.
        assert_eq!(Enabled::parse("off telegram\nhello\noff signal\n").to_text(), "off signal\n");
        for p in ALL {
            assert_eq!(info(p.source).id, p.id);
        }
    }
}
