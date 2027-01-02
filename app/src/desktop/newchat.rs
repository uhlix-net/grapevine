//! "New chat": choose a service, then one of its contacts.

use super::*;

/// A person who can be messaged: (chat key, name, number). Google's have no key.
pub type Contact = (String, String, String);

pub(super) enum Picker {
    Platform,
    /// `group` is set while a group is being put together. Its people all come from this one
    /// service: leaving the service's list drops them.
    Contacts { source: Source, query: String, asked: Instant, opened: Instant, starting: bool, group: Option<Group> },
}

#[derive(Default)]
pub(super) struct Group {
    name: String,
    members: Vec<Contact>,
    /// When Google's page was asked to make it.
    asked: Option<Instant>,
}

/// Fewest people, besides this account, that make a group.
const GROUP_MIN: usize = 2;

/// The name to find on Google's page: none for a number that was typed in.
fn page_name(person: &Contact) -> &str {
    if person.1 == person.2 { "" } else { &person.1 }
}

/// Adds the person, or takes them out again.
fn toggle(members: &mut Vec<Contact>, person: Contact) {
    match members.iter().position(|m| *m == person) {
        Some(i) => {
            members.remove(i);
        }
        None => members.push(person),
    }
}

/// "ok|<chat id>|<1 when named>" or "fail|<why>" from Google's page.
pub fn parse_group_result(body: &str) -> Result<(String, bool), String> {
    let (state, rest) = body.split_once('|').unwrap_or((body, ""));
    if state != "ok" {
        return Err(rest.chars().take(200).collect());
    }
    let (id, named) = rest.split_once('|').unwrap_or((rest, ""));
    if !crate::combined::safe_id(id) {
        return Err("the group didn't open".into());
    }
    Ok((id.to_owned(), named == "1"))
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

    /// Opens a Google chat that was just made on the page.
    fn open_new_google_chat(&mut self, id: String, name: String) {
        self.picker = None;
        self.new_chat_id = Some((id.clone(), name));
        self.view = View::GoogleChat(id);
        self.web_requested = false;
        self.compose.clear();
        self.google_notice = None;
        self.google_opened = Some(Instant::now());
        self.focus_compose = true;
    }

    fn open_new_signal_chat(&mut self, key: String) {
        self.picker = None;
        self.web_requested = false;
        self.view = View::SignalChat(key.clone());
        self.compose.clear();
        self.reply_to = None;
        self.signal.send(Command::Open(Some(key)));
        self.focus_compose = true;
    }

    /// What became of a group that was asked for.
    fn group_results(&mut self) {
        let made = self.signal.lock().created_group.take();
        if let Some(key) = made {
            self.open_new_signal_chat(key);
        }
        let google = self.shared.lock().unwrap().new_group.take();
        let waiting = match &self.picker {
            Some(Picker::Contacts { source: Source::Messages, group: Some(g), .. }) => g.asked,
            _ => None,
        };
        let Some(asked) = waiting else { return };
        let google = google.or_else(|| {
            (asked.elapsed() > Duration::from_secs(45)).then(|| Err("the page didn't answer".to_owned()))
        });
        match google {
            Some(Ok((id, named))) => {
                let wanted = match &self.picker {
                    Some(Picker::Contacts { group: Some(g), .. }) => g.name.trim().to_owned(),
                    _ => String::new(),
                };
                let name = if named && !wanted.is_empty() { wanted.clone() } else { "New group".to_owned() };
                self.open_new_google_chat(id, name);
                if !named && !wanted.is_empty() {
                    self.notice("Group created without the name: Google only names RCS group chats.");
                }
            }
            Some(Err(why)) => {
                // Left on the page as it stands, so nothing chosen there is lost.
                self.picker = None;
                self.show_web();
                self.notice(format!("The group couldn't be created from here ({why}). Finish it on Google's page."));
            }
            None => {}
        }
    }

    pub(super) fn picker_dialog(&mut self, ctx: &egui::Context) {
        self.group_results();
        // What the page said about a chat being started.
        let started = self.shared.lock().unwrap().new_chat.take();
        if let (Some(id), true) = (&started, self.picker_uses_page()) {
            if id.is_empty() {
                self.google_page_instead();
                self.notice("That chat couldn't be started from here. Choose the person on Google's page.");
            } else {
                let name = self.picked_name.clone().unwrap_or_default();
                self.open_new_google_chat(id.clone(), name);
            }
        }
        let Some(mut picker) = self.picker.take() else { return };
        let (mut cancel, mut back, mut page) = (false, false, false);
        let (mut new_group, mut create) = (false, false);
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
                Picker::Contacts { source, query, starting, group, .. } => {
                    let google = *source == Source::Messages;
                    ui.heading(match (group.is_some(), google) {
                        (true, true) => "New Google Messages group",
                        (true, false) => "New Signal group",
                        (false, true) => "New text message",
                        (false, false) => "New Signal message",
                    });
                    ui.add_space(6.0);
                    let busy = *starting || group.as_ref().is_some_and(|g| g.asked.is_some());
                    if let Some(g) = group.as_mut() {
                        ui.add_enabled(!busy, egui::TextEdit::singleline(&mut g.name).desired_width(f32::INFINITY)
                            .char_limit(if google { 100 } else { 32 })
                            .hint_text(if google { "Group name (RCS groups only)" } else { "Group name" }));
                        ui.add_space(4.0);
                        let mut drop = None;
                        ui.horizontal_wrapped(|ui| {
                            for (i, m) in g.members.iter().enumerate() {
                                if ui.add_enabled(!busy, egui::Button::new(format!("{}  ✕", m.1)))
                                    .on_hover_text("Remove from the group")
                                    .clicked()
                                {
                                    drop = Some(i);
                                }
                            }
                        });
                        if let Some(i) = drop {
                            g.members.remove(i);
                        }
                        ui.add_space(4.0);
                    }
                    let search = ui.add(egui::TextEdit::singleline(query).desired_width(f32::INFINITY)
                        .hint_text(if google { "Name or phone number" } else { "Search contacts" }));
                    // The name box keeps the keyboard once it has it.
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
                    egui::ScrollArea::vertical().max_height(if group.is_some() { 240.0 } else { 320.0 })
                        .auto_shrink([false, true]).show(ui, |ui| {
                        if busy {
                            ui.label(if group.is_some() { "Creating the group…" } else { "Opening the chat…" });
                            return;
                        }
                        if google && is_number(query) {
                            let label = if group.is_some() { "Add" } else { "Message" };
                            if ui.button(format!("{label} {}", query.trim())).clicked() {
                                chose = Some((String::new(), String::new(), query.trim().to_owned()));
                            }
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
                            let mut text = if c.2.is_empty() || c.2 == c.1 { c.1.clone() } else { format!("{}   {}", c.1, c.2) };
                            if group.as_ref().is_some_and(|g| g.members.contains(c)) {
                                text = format!("✔ {text}");
                            }
                            if ui.add(egui::Button::new(text).frame(false).min_size(egui::vec2(360.0, 28.0))).clicked() {
                                chose = Some((*c).clone());
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        back = ui.button("Back").clicked();
                        cancel = ui.button("Cancel").clicked();
                        if let Some(g) = group.as_ref() {
                            // Signal groups always have a name.
                            let ready = !busy && g.members.len() >= GROUP_MIN && (google || !g.name.trim().is_empty());
                            let why = if google { "Choose at least 2 people" } else { "Name the group and choose at least 2 people" };
                            create = ui.add_enabled(ready, egui::Button::new("Create group"))
                                .on_disabled_hover_text(why)
                                .clicked();
                        } else {
                            new_group = ui.button("New group").clicked();
                            if google {
                                page = ui.button("Open Google's page").clicked();
                            }
                        }
                    });
                }
            }
        });
        cancel |= modal.should_close();

        if let Picker::Contacts { source: Source::Messages, query, asked, opened, starting, group } = &mut picker {
            if !*starting && group.as_ref().is_none_or(|g| g.asked.is_none()) && asked.elapsed() > Duration::from_millis(600) {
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
        } else if new_group {
            if let Some(Picker::Contacts { group, query, .. }) = &mut self.picker {
                *group = Some(Group::default());
                query.clear();
            }
        } else if create {
            let mut signal = None;
            let mut script = None;
            if let Some(Picker::Contacts { source, group: Some(g), .. }) = &mut self.picker {
                if *source == Source::Signal {
                    signal = Some((g.name.trim().to_owned(), g.members.iter().map(|m| m.0.clone()).collect()));
                } else {
                    g.asked = Some(Instant::now());
                    let people: Vec<String> = g.members.iter()
                        .map(|m| format!("[{},{}]", js_string(page_name(m)), js_string(&m.2)))
                        .collect();
                    script = Some(format!(
                        "window.__smsDeskStartGroup&&window.__smsDeskStartGroup([{}],{})",
                        people.join(","), js_string(g.name.trim())
                    ));
                }
            }
            if let Some((name, members)) = signal {
                self.picker = None;
                self.signal.send(Command::CreateGroup { name, members });
                self.notice("Creating the group…");
            }
            if let Some(script) = script {
                self.shared.lock().unwrap().new_group = None;
                self.script(script);
            }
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
                group: None,
            });
        } else if let Some((key, name, number)) = chose {
            if let Some(Picker::Contacts { group: Some(g), query, .. }) = &mut self.picker {
                // A typed number has no name; the list shows it by its number.
                let shown = if name.is_empty() { number.clone() } else { name };
                toggle(&mut g.members, (key, shown, number));
                query.clear();
            } else if key.is_empty() {
                self.picked_name = Some(if name.is_empty() { number.clone() } else { name.clone() });
                if let Some(Picker::Contacts { starting, .. }) = &mut self.picker {
                    *starting = true;
                }
                self.script(format!(
                    "window.__smsDeskStartChat&&window.__smsDeskStartChat({},{})",
                    js_string(&name), js_string(&number)
                ));
            } else {
                self.open_new_signal_chat(key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_people_are_picked_and_dropped() {
        let ann = (String::new(), "Ann".to_owned(), "555".to_owned());
        assert_eq!(page_name(&ann), "Ann");
        assert_eq!(page_name(&(String::new(), "555".to_owned(), "555".to_owned())), "");
        let mut members = Vec::new();
        toggle(&mut members, ann.clone());
        assert_eq!(members.len(), 1);
        toggle(&mut members, ann);
        assert!(members.is_empty());
    }

    #[test]
    fn google_group_results() {
        assert_eq!(parse_group_result("ok|17|1"), Ok(("17".to_owned(), true)));
        assert_eq!(parse_group_result("ok|17|0"), Ok(("17".to_owned(), false)));
        assert!(parse_group_result("ok||1").is_err());
        assert_eq!(parse_group_result("fail|no button"), Err("no button".to_owned()));
    }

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
