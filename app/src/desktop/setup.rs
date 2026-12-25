//! Get Started uses the same service switches and pairing views as Settings.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Setup {
    Checking,
    Choose,
    Later,
    Pairing { source: Source, was_on: bool },
    Connected(Source),
}

// The initial /web/ redirect and sign-in pages can report a provisional connected
// status. Wait for Google's inbox, including the empty conversation list.
fn google_ready(url: &str, has_chats: bool) -> bool {
    has_chats || url.split(['?', '#']).next().is_some_and(|path| {
        path == "https://messages.google.com/web/conversations"
            || path.starts_with("https://messages.google.com/web/conversations/")
    })
}

const STARTUP_WAIT: Duration = Duration::from_secs(4);

fn startup_stage(google: Option<bool>, signal: &Link, elapsed: Duration) -> Option<Setup> {
    if google == Some(true) || *signal == Link::Ready {
        return None;
    }
    if elapsed < STARTUP_WAIT && (google.is_none() || *signal == Link::Starting) {
        return Some(Setup::Checking);
    }
    Some(Setup::Choose)
}

impl DeskApp {
    // None means still loading. An enabled service or a saved preference alone
    // does not establish that this computer has ever been paired.
    pub(super) fn google_pairing(&self) -> Option<bool> {
        if !self.is_on(Source::Messages) || self.webview_error.is_some() {
            return Some(false);
        }
        let s = self.shared.lock().unwrap();
        if google_ready(&s.url, s.inbox_present || !s.google_chats.is_empty()) {
            Some(true)
        } else if s.loaded_once && !s.loading && !s.connected && !crate::page_looks_connected(&s.url) {
            Some(false)
        } else {
            None
        }
    }

    pub(super) fn check_setup(&mut self) {
        let Some(stage) = self.setup else { return };
        let google = self.google_pairing();
        let signal = self.signal.lock().link.clone();
        match stage {
            Setup::Checking => {
                let elapsed = self.started.elapsed();
                self.setup = startup_stage(google, &signal, elapsed);
                if self.setup == Some(Setup::Checking) {
                    self.ctx.request_repaint_after(STARTUP_WAIT.saturating_sub(elapsed));
                }
            }
            Setup::Choose | Setup::Later => {
                // A slow connection may finish after the bounded startup check.
                if google == Some(true) || signal == Link::Ready || self.view != View::Home {
                    self.setup = None;
                }
            }
            Setup::Pairing { source, .. } => {
                let ready = match source {
                    Source::Messages => google == Some(true),
                    Source::Signal => signal == Link::Ready,
                };
                if ready {
                    self.qr = None;
                    self.go_home();
                    self.setup = Some(Setup::Connected(source));
                }
            }
            Setup::Connected(_) => {}
        }
    }

    pub(super) fn setup_dialog(&mut self, ctx: &egui::Context) {
        let Some(stage @ (Setup::Choose | Setup::Connected(_))) = self.setup else { return };
        let pal = self.palette(ctx);
        let mut choice = None;
        let mut done = false;
        let modal = egui::Modal::new(egui::Id::unique("setup"))
            .frame(egui::Frame::new().fill(pal.panel).corner_radius(18).inner_margin(24))
            .show(ctx, |ui| {
                ui.set_width(418.0);
                ui.vertical_centered(|ui| {
                    draw_logo(ui, 56.0);
                    ui.add_space(8.0);
                    if let Setup::Connected(source) = stage {
                        ui.heading(format!("{} is connected", protocols::info(source).name));
                        ui.add_space(8.0);
                        ui.label(match source {
                            Source::Signal => "New Signal messages will appear in your chat list.",
                            Source::Messages => "Your Google Messages chats will appear in the list.",
                        });
                        ui.add_space(16.0);
                        done = primary_button(ui, pal, true, "Go to chats").clicked();
                        return;
                    }
                    ui.label(egui::RichText::new("Get started with Grapevine").family(bold()).size(23.0));
                    ui.add_space(4.0);
                    ui.label("No chats are set up yet. Choose a messaging app to connect.");
                    ui.add_space(14.0);
                    for p in protocols::ALL {
                        let button = egui::Button::new(egui::RichText::new(p.name).family(bold()).size(15.0))
                            .fill(pal.list).stroke(egui::Stroke::new(1.0, theme::line(pal))).corner_radius(12);
                        let response = ui.add_sized([ui.available_width(), 54.0], button);
                        let center = response.rect.left_center() + egui::vec2(30.0, 0.0);
                        draw_badge(ui.painter(), center, 16.0, p.source);
                        if response.on_hover_text(p.about).clicked() {
                            choice = Some(p.source);
                        }
                        ui.add_space(5.0);
                    }
                    ui.label(egui::RichText::new("You can add another app later in Settings.").weak());
                    ui.add_space(8.0);
                    done = ui.button("Set up later").clicked();
                });
            });
        if let Some(source) = choice {
            self.start_pairing(source);
        } else if done || modal.should_close() {
            self.setup = (stage == Setup::Choose).then_some(Setup::Later);
        }
    }

    /// Turns the service on and walks the person through connecting it.
    pub(super) fn start_pairing(&mut self, source: Source) {
        let was_on = self.is_on(source);
        self.set_protocol(source, true);
        self.setup = Some(Setup::Pairing { source, was_on });
        match source {
            Source::Messages => self.show_web(),
            Source::Signal => self.view = View::SignalSetup,
        }
    }

    pub(super) fn pairing_guide(&mut self, ui: &mut egui::Ui, source: Source, was_on: bool) {
        let p = protocols::info(source);
        ui.add_space(22.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
            draw_badge(ui.painter(), r.center(), 17.0, source);
            ui.heading(p.name);
        });
        ui.add_space(14.0);
        let steps = match source {
            Source::Messages => [
                ("On your Android phone", "Open Google Messages. Tap your profile picture, then Device pairing."),
                ("On this computer", "Sign in on the right with the same Google Account you use on your phone."),
                ("Confirm on your phone", "When prompted, tap the emoji that matches the one on this computer."),
            ],
            Source::Signal => [
                ("On this computer", "Select Show the linking code to display your QR code."),
                ("On your phone", "Open Signal settings, then Linked devices. Tap + or Link New Device."),
                ("Link this computer", "Scan the code with your phone and confirm the link in Signal."),
            ],
        };
        for (i, (title, detail)) in steps.iter().enumerate() {
            ui.label(egui::RichText::new(format!("{}.  {title}", i+1)).family(bold()).size(15.0));
            ui.add(egui::Label::new(*detail).wrap());
            ui.add_space(16.0);
        }
        ui.separator();
        ui.add_space(8.0);
        if ui.button("Back to messaging apps").clicked() {
            // Restore the original switch. Cancel a pending QR request without
            // forgetting data if Signal was already enabled before setup.
            if was_on && source == Source::Signal
                && matches!(self.signal.lock().link, Link::Requesting | Link::Scan(_)) {
                self.stop_signal(false);
            }
            self.set_protocol(source, was_on);
            self.qr = None;
            self.go_home();
            self.setup = Some(Setup::Choose);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpaired_profiles_get_the_chooser_on_every_start() {
        for signal in [Link::Disabled, Link::NotLinked, Link::Failed("locked".into())] {
            assert_eq!(startup_stage(Some(false), &signal, Duration::ZERO), Some(Setup::Choose));
        }
    }

    #[test]
    fn a_paired_service_needs_no_chat_history() {
        assert_eq!(startup_stage(Some(true), &Link::Starting, Duration::ZERO), None);
        assert_eq!(startup_stage(None, &Link::Ready, Duration::ZERO), None);
        assert_eq!(startup_stage(Some(false), &Link::Ready, STARTUP_WAIT), None);
    }

    #[test]
    fn loading_is_bounded() {
        assert_eq!(startup_stage(None, &Link::NotLinked, Duration::ZERO), Some(Setup::Checking));
        assert_eq!(startup_stage(Some(false), &Link::Starting, Duration::ZERO), Some(Setup::Checking));
        assert_eq!(startup_stage(None, &Link::Starting, STARTUP_WAIT), Some(Setup::Choose));
    }

    #[test]
    fn google_setup_waits_for_the_inbox() {
        assert!(!google_ready(crate::HOME_URL, false));
        assert!(!google_ready("https://messages.google.com/web/welcome?next=/conversations", false));
        assert!(!google_ready("https://accounts.google.com/signin", false));
        assert!(google_ready("https://messages.google.com/web/conversations", false));
        assert!(google_ready("https://messages.google.com/web/conversations/42", false));
        assert!(google_ready("", true));
    }
}
