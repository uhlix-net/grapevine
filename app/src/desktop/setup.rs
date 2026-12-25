//! First-run setup uses the same service switches and pairing views as Settings.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Setup {
    Choose,
    Pairing(Source),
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

impl DeskApp {
    pub(super) fn check_setup(&mut self) {
        let Some(Setup::Pairing(source)) = self.setup else { return };
        let ready = match source {
            Source::Messages => {
                let s = self.shared.lock().unwrap();
                google_ready(&s.url, !s.google_chats.is_empty())
            }
            Source::Signal => self.signal.lock().link == Link::Ready,
        };
        if ready {
            self.qr = None;
            self.go_home();
            self.setup = Some(Setup::Connected(source));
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
                    ui.label(egui::RichText::new("Welcome to Grapevine").family(bold()).size(23.0));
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
            self.set_protocol(source, true);
            self.setup = Some(Setup::Pairing(source));
            match source {
                Source::Messages => self.show_web(),
                Source::Signal => self.view = View::SignalSetup,
            }
        } else if done || modal.should_close() {
            self.setup = None;
        }
    }

    pub(super) fn pairing_guide(&mut self, ui: &mut egui::Ui, source: Source) {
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
            // Only an initially disabled service can enter the guide. Turning it
            // back off cancels an unfinished link without erasing saved data.
            self.set_protocol(source, false);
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
    fn google_setup_waits_for_the_inbox() {
        assert!(!google_ready(crate::HOME_URL, false));
        assert!(!google_ready("https://messages.google.com/web/welcome?next=/conversations", false));
        assert!(!google_ready("https://accounts.google.com/signin", false));
        assert!(google_ready("https://messages.google.com/web/conversations", false));
        assert!(google_ready("https://messages.google.com/web/conversations/42", false));
        assert!(google_ready("", true));
    }
}
