//! "New chat": choose a service, then one of its contacts.

use super::*;

/// A person who can be messaged: (chat key, name, number). Google's have no key.
pub type Contact = (String, String, String);

pub(super) enum Picker {
    Platform,
    Contacts { source: Source, query: String, asked: Instant, opened: Instant, starting: bool },
}

/// Contacts whose name or number contains `needle`, by name.
pub fn matching<'a>(contacts: &'a [Contact], needle: &str) -> Vec<&'a Contact> {
    let needle = needle.trim().to_lowercase();
    let mut found: Vec<_> = contacts
        .iter()
        .filter(|(_, name, number)| name.to_lowercase().contains(&needle) || number.contains(&needle))
        .collect();
    found.sort_by_key(|c| c.1.to_lowercase());
    found
}

/// Whether what was typed is a phone number to message directly.
pub fn is_number(text: &str) -> bool {
    let text = text.trim();
    text.chars().filter(char::is_ascii_digit).count() >= 3
        && text.chars().all(|c| c.is_ascii_digit() || "+-(). ".contains(c))
}

/// Google's page answers with "name\x1fnumber" records.
pub fn parse_contacts(body: &str) -> Vec<Contact> {
    body.split('\x1e')
        .filter_map(|r| {
            let (name, number) = r.split_once('\x1f')?;
            (!name.is_empty()).then(|| (String::new(), name.to_owned(), number.to_owned()))
        })
        .collect()
}

impl DeskApp {
    pub(super) fn open_picker(&mut self) {
        self.picker = Some(Picker::Platform);
        if let Some(wv) = &self.webview {
            let _ = wv.focus_parent();
        }
    }

    /// Whether the picker needs Google's page running (out of sight).
    pub(super) fn picker_uses_page(&self) -> bool {
        matches!(&self.picker, Some(Picker::Contacts { source: Source::Messages, .. }))
    }

    fn script(&self, js: String) {
        if let Some(wv) = &self.webview {
            let _ = wv.evaluate_script(&js);
        }
    }

    fn close_picker(&mut self) {
        if self.picker_uses_page() {
            self.script("window.__smsDeskLeaveNew&&window.__smsDeskLeaveNew()".into());
        }
        self.picker = None;
    }

    /// Google's own new-chat screen: for groups, or when contacts can't be read here.
    fn google_page_instead(&mut self) {
        self.picker = None;
        self.new_google_chat();
    }

    pub(super) fn picker_dialog(&mut self, ctx: &egui::Context) {
        // What the page said about a chat being started.
        let started = self.shared.lock().unwrap().new_chat.take();
        if let (Some(id), true) = (&started, self.picker_uses_page()) {
            if id.is_empty() {
                self.google_page_instead();
                self.notice("That chat couldn't be started from here. Choose the person on Google's page.");
            } else {
                let name = self.picked_name.clone().unwrap_or_default();
                self.picker = None;
                self.new_chat_id = Some((id.clone(), name));
                self.view = View::GoogleChat(id.clone());
                self.web_requested = false;
                self.compose.clear();
                self.google_notice = None;
                self.google_opened = Some(Instant::now());
                self.focus_compose = true;
            }
        }
        let Some(mut picker) = self.picker.take() else { return };
        let (mut cancel, mut back, mut page) = (false, false, false);
        let mut chose_source = None;
        let mut chose: Option<Contact> = None;
        let signal_ready = self.signal.lock().link == Link::Ready;
        let google_ready = self.sample_chats || (self.webview.is_some() && self.messages_connected());
        let modal = egui::Modal::new(egui::Id::unique("new-chat")).show(ctx, |ui| {
            ui.set_width(380.0);
            match &mut picker {
                Picker::Platform => {
                    ui.heading("New chat");
                    ui.add_space(8.0);
                    for (source, label, ready) in [
                        (Source::Signal, "Signal", signal_ready),
                        (Source::Messages, "Google Messages", google_ready),
                    ] {
                        if !self.is_on(source) {
                            continue;
                        }
                        // Room on the left for the service's badge.
                        let text = if ready { format!("         {label}") } else { format!("         {label} (not connected)") };
                        let button = egui::Button::new(egui::RichText::new(text).size(14.0))
                            .min_size(egui::vec2(380.0, 36.0));
                        let response = ui.add_enabled(ready, button);
                        let centre = egui::pos2(response.rect.left() + 20.0, response.rect.center().y);
                        draw_badge(ui.painter(), centre, 11.0, source);
                        if response.clicked() {
                            chose_source = Some(source);
                        }
                    }
                    ui.add_space(6.0);
                    cancel = ui.button("Cancel").clicked();
                }
                Picker::Contacts { source, query, starting, .. } => {
                    let google = *source == Source::Messages;
                    ui.heading(if google { "New text message" } else { "New Signal message" });
                    ui.add_space(6.0);
                    let search = ui.add(egui::TextEdit::singleline(query).desired_width(f32::INFINITY)
                        .hint_text(if google { "Name or phone number" } else { "Search contacts" }));
                    if search.gained_focus() || ui.memory(|m| m.focused().is_none()) {
                        search.request_focus();
                    }
                    let contacts = if google {
                        self.shared.lock().unwrap().contacts.clone()
                    } else {
                        self.signal.lock().contacts.clone()
                    };
                    // Google's page does its own searching.
                    let shown = matching(&contacts, if google { "" } else { query });
                    egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                        if *starting {
                            ui.label("Opening the chat…");
                            return;
                        }
                        if google && is_number(query)
                            && ui.button(format!("Message {}", query.trim())).clicked()
                        {
                            chose = Some((String::new(), String::new(), query.trim().to_owned()));
                        }
                        if shown.is_empty() {
                            ui.label(egui::RichText::new(if google {
                                "Looking for contacts…"
                            } else if contacts.is_empty() {
                                "No contacts from your phone's address book yet. They may still be syncing."
                            } else {
                                "No matching contacts."
                            }).weak());
                        }
                        for c in &shown {
                            let text = if c.2.is_empty() || c.2 == c.1 { c.1.clone() } else { format!("{}   {}", c.1, c.2) };
                            if ui.add(egui::Button::new(text).frame(false).min_size(egui::vec2(360.0, 28.0))).clicked() {
                                chose = Some((*c).clone());
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        back = ui.button("Back").clicked();
                        cancel = ui.button("Cancel").clicked();
                        if google {
                            page = ui.button("Open Google's page").on_hover_text("For group chats").clicked();
                        }
                    });
                }
            }
        });
        cancel |= modal.should_close();

        if let Picker::Contacts { source: Source::Messages, query, asked, opened, starting } = &mut picker {
            if !*starting && asked.elapsed() > Duration::from_millis(600) {
                *asked = Instant::now();
                self.script(format!("window.__smsDeskContacts&&window.__smsDeskContacts({})", js_string(query)));
            }
            // Nothing readable: Google's own screen, and a note of its layout for fixing this.
            if !self.sample_chats && query.is_empty() && opened.elapsed() > Duration::from_secs(8)
                && self.shared.lock().unwrap().contacts.is_empty()
            {
                self.script("window.__smsDeskDump&&window.__smsDeskDump()".into());
                page = true;
                self.notice("Contacts couldn't be read from Google's page, so its own screen is showing.");
            }
            ctx.request_repaint_after(Duration::from_millis(600));
        }
        self.picker = Some(picker);

        if page {
            self.google_page_instead();
        } else if cancel {
            self.close_picker();
        } else if back {
            self.close_picker();
            self.picker = Some(Picker::Platform);
        } else if let Some(source) = chose_source {
            if !self.sample_chats {
                self.shared.lock().unwrap().contacts.clear();
            }
            self.picker = Some(Picker::Contacts {
                source,
                query: String::new(),
                asked: Instant::now() - Duration::from_secs(1),
                opened: Instant::now(),
                starting: false,
            });
        } else if let Some((key, name, number)) = chose {
            if key.is_empty() {
                self.picked_name = Some(if name.is_empty() { number.clone() } else { name.clone() });
                if let Some(Picker::Contacts { starting, .. }) = &mut self.picker {
                    *starting = true;
                }
                self.script(format!(
                    "window.__smsDeskStartChat&&window.__smsDeskStartChat({},{})",
                    js_string(&name), js_string(&number)
                ));
            } else {
                self.picker = None;
                self.leave_google_archive("");
                self.web_requested = false;
                self.view = View::SignalChat(key.clone());
                self.compose.clear();
                self.reply_to = None;
                self.signal.send(Command::Open(Some(key)));
                self.focus_compose = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contacts_are_searched_by_name_or_number() {
        let c = |n: &str, p: &str| (String::new(), n.to_owned(), p.to_owned());
        let all = vec![c("zoe", "+15550001"), c("Ann", "+15550002")];
        assert_eq!(matching(&all, "").iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), ["Ann", "zoe"]);
        assert_eq!(matching(&all, "AN").len(), 1);
        assert_eq!(matching(&all, "0001")[0].1, "zoe");
        assert!(is_number("+1 (555) 000-1") && !is_number("Ann 555") && !is_number("12"));
        assert_eq!(parse_contacts("Ann\x1f555\x1e\x1fx\x1eBob\x1f").len(), 2);
    }
}
