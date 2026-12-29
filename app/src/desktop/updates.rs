//! The update prompt and Settings' Updates tab (the work itself is in `update.rs`).

use super::*;
use crate::update::{State, RELEASES_PAGE, VERSION};

#[derive(Clone, Copy, PartialEq)]
enum Choice {
    None,
    Check,
    Install,
    Page,
    Later,
}

/// Where an install has got to; `Choice::None` while it's running.
fn progress(ui: &mut egui::Ui, state: &State) {
    match state {
        State::Downloading(r, percent) => {
            ui.label(format!("Downloading Grapevine {}…", r.version));
            ui.add(egui::ProgressBar::new(f32::from(*percent) / 100.0).show_percentage());
        }
        State::Installing(_) => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Installing. Your system may ask for permission.");
            });
        }
        State::Restart => {
            ui.label("Restarting Grapevine…");
        }
        _ => {}
    }
}

fn failure(ui: &mut egui::Ui, why: &str) {
    ui.add(egui::Label::new(egui::RichText::new(why).color(RED)).wrap());
}

impl DeskApp {
    /// The startup prompt is up (it waits its turn behind setup and Settings).
    pub(super) fn update_prompt_showing(&self) -> bool {
        self.update_prompt
            && matches!(self.setup, None | Some(Setup::Later))
            && self.settings_tab.is_none()
            && matches!(
                self.updater.state(),
                State::Available(_) | State::Downloading(..) | State::Installing(_) | State::InstallFailed(..) | State::Restart
            )
    }

    pub(super) fn update_dialog(&mut self, ctx: &egui::Context) {
        if !self.update_prompt_showing() {
            return;
        }
        let pal = self.palette(ctx);
        let state = self.updater.state();
        let mut choice = Choice::None;
        egui::Modal::new(egui::Id::unique("update"))
            .frame(egui::Frame::new().fill(pal.panel).stroke(egui::Stroke::new(1.0, theme::line(pal))).corner_radius(16).inner_margin(24))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(egui::RichText::new("Update available").family(bold()).size(20.0).color(ui.visuals().strong_text_color()));
                ui.add_space(8.0);
                match &state {
                    State::Available(r) => {
                        ui.label(format!("Grapevine {} is available. You have {VERSION}.", r.version));
                        ui.label("Updating restarts Grapevine; an unsent message is not kept.");
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if primary_button(ui, pal, true, "Update and restart").clicked() {
                                choice = Choice::Install;
                            }
                            if ui.button("Later").clicked() {
                                choice = Choice::Later;
                            }
                        });
                    }
                    State::InstallFailed(_, why) => {
                        failure(ui, why);
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if primary_button(ui, pal, true, "Try again").clicked() {
                                choice = Choice::Install;
                            }
                            if ui.button("Open download page").clicked() {
                                choice = Choice::Page;
                            }
                            if ui.button("Later").clicked() {
                                choice = Choice::Later;
                            }
                        });
                    }
                    busy => progress(ui, busy),
                }
            });
        self.update_choice(choice);
    }

    pub(super) fn updates_panel(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let state = self.updater.state();
        // This tab already offers the update, so the prompt needn't.
        if matches!(state, State::Available(_)) {
            self.update_prompt = false;
        }
        let mut choice = Choice::None;
        ui.add_space(8.0);
        ui.label(egui::RichText::new(format!("You have version {VERSION} (build {}).", include_str!("../build_number").trim())).size(13.0).weak());
        ui.add_space(10.0);
        let headline = |ui: &mut egui::Ui, text: String| {
            ui.label(egui::RichText::new(text).family(bold()).size(16.0).color(ui.visuals().strong_text_color()));
        };
        match &state {
            State::NotChecked => headline(ui, "Not checked for updates yet.".into()),
            State::Checking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Checking for updates…");
                });
            }
            State::Current(latest) => {
                headline(ui, "You're on the latest version.".into());
                ui.label(format!("The latest release is {latest}."));
            }
            State::Available(r) => {
                headline(ui, "You're not on the latest version.".into());
                ui.label(format!("Grapevine {} is available.", r.version));
            }
            State::CheckFailed(why) => {
                headline(ui, "Couldn't check for updates.".into());
                failure(ui, why);
            }
            State::InstallFailed(r, why) => {
                headline(ui, format!("Grapevine {} wasn't installed.", r.version));
                failure(ui, why);
            }
            busy => progress(ui, busy),
        }
        ui.add_space(14.0);
        let busy = matches!(state, State::Checking | State::Downloading(..) | State::Installing(_) | State::Restart);
        ui.horizontal(|ui| {
            if matches!(state, State::Available(_) | State::InstallFailed(..)) {
                if primary_button(ui, pal, true, "Update and restart").clicked() {
                    choice = Choice::Install;
                }
                if ui.button("Open download page").clicked() {
                    choice = Choice::Page;
                }
            }
            if ui.add_enabled(!busy, egui::Button::new("Check for updates")).clicked() {
                choice = Choice::Check;
            }
        });
        self.update_choice(choice);
    }

    fn update_choice(&mut self, choice: Choice) {
        match choice {
            Choice::None => {}
            Choice::Check => self.updater.check(),
            Choice::Install => {
                if let State::Available(r) | State::InstallFailed(r, _) = self.updater.state() {
                    // Progress stays in view if Settings is closed meanwhile.
                    self.update_prompt = true;
                    self.updater.install(r);
                }
            }
            Choice::Page => shell::open_in_browser(RELEASES_PAGE),
            Choice::Later => self.update_prompt = false,
        }
    }

    /// Once an update is in place: stop the services and close, so the new version can start.
    pub(super) fn close_for_update(&mut self, ctx: &egui::Context) -> bool {
        if self.updater.state() != State::Restart {
            return false;
        }
        if !self.closing {
            self.closing = true;
            self.stop_signal(false);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        true
    }
}
