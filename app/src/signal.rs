//! Signal, connected as a linked device of the person's phone (the way Signal Desktop is),
//! using the presage library. It runs on its own thread with its own small async runtime;
//! the window reads `State` and sends `Command`s.
//!
//! Everything is kept in an encrypted database under %LOCALAPPDATA%\Grapevine\Signal. Its key
//! is protected by Windows DPAPI or the Linux desktop keyring.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use futures::{channel::oneshot, future, pin_mut, StreamExt};
use presage::libsignal_service::proto::receipt_message;
use presage::libsignal_service::configuration::SignalServers;
use presage::libsignal_service::content::{Content, ContentBody, DataMessage, GroupContextV2};
use presage::libsignal_service::proto::data_message::{Quote, Reaction};
use presage::libsignal_service::proto::Preview;
use presage::libsignal_service::sender::AttachmentSpec;
use presage::libsignal_service::proto::sync_message::{Content as SyncContent, Read as ReadMark, Sent};
use presage::libsignal_service::protocol::{Aci, ServiceId};
use presage::manager::Registered;
use presage::model::identity::OnNewIdentity;
use presage::model::messages::Received;
use presage::proto::{EditMessage, SyncMessage};
use presage::store::{ContentExt, ContentsStore, MessagesQueryParams, StateStore, Thread};
use presage::Manager;
use presage_store_sqlite::SqliteStore;
use tokio::sync::mpsc;

type Mgr = Manager<SqliteStore, Registered>;

#[cfg(target_os = "linux")]
const DEVICE_NAME: &str = "Grapevine (Linux)";
#[cfg(windows)]
const DEVICE_NAME: &str = "Grapevine (Windows)";
#[cfg(target_os = "macos")]
const DEVICE_NAME: &str = "Grapevine (Mac)";

/// Where Signal stands, as the window shows it.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Link {
    /// Opening the database.
    #[default]
    Starting,
    /// Not linked to a phone yet.
    NotLinked,
    /// Asking the servers for a linking code.
    Requesting,
    /// Showing this linking address as a QR code for the phone to scan.
    Scan(String),
    /// Scanned; finishing the link.
    Finishing,
    /// Linked and receiving.
    Ready,
    /// Something went wrong; the text says what.
    Failed(String),
    /// Not started (screenshot checks).
    Off,
    /// Turned off in Options: not running, but still linked.
    Disabled,
}

#[derive(Clone, Debug, Default)]
pub struct Chat {
    /// "c:<service id>" for a person, "g:<hex>" for a group.
    pub key: String,
    pub name: String,
    pub snippet: String,
    pub time_ms: u64,
    pub unread: u32,
    pub group: bool,
    /// Archived on this computer: kept out of the main list until a new message arrives.
    pub archived: bool,
    /// Muted on this computer: no taskbar flash and not counted in the window title.
    pub muted: bool,
}

/// How far a message this account sent has got, in order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Status {
    /// Not this account's message, or nothing is known.
    #[default]
    None,
    Sending,
    Sent,
    Delivered,
    Read,
}

/// Who a message has reached and who has read it, from Signal's receipts.
#[derive(Default)]
struct Reached {
    delivered: HashSet<uuid_type::Uuid>,
    read: HashSet<uuid_type::Uuid>,
}

/// Notes a delivery or read receipt against the messages (by their sent time) it names.
/// A read (or viewed) message was delivered too, whichever receipt arrives first.
fn note_receipt(seen: &mut HashMap<u64, Reached>, from: uuid_type::Uuid, body: &ContentBody) {
    let ContentBody::ReceiptMessage(r) = body else { return };
    let read = matches!(r.r#type(), receipt_message::Type::Read | receipt_message::Type::Viewed);
    for target in &r.timestamp {
        let reached = seen.entry(*target).or_default();
        reached.delivered.insert(from);
        if read {
            reached.read.insert(from);
        }
    }
}

/// A sent message's status from the receipts for any of its `times` (an edit has its own), and
/// for a group (`others` members besides this account) how many that is.
fn status_of(seen: &HashMap<u64, Reached>, times: &[u64], group: bool, others: usize) -> (Status, String) {
    let mut delivered: HashSet<uuid_type::Uuid> = HashSet::new();
    let mut read: HashSet<uuid_type::Uuid> = HashSet::new();
    for reached in times.iter().filter_map(|t| seen.get(t)) {
        delivered.extend(&reached.delivered);
        read.extend(&reached.read);
    }
    let (status, word, n) = if !read.is_empty() {
        (Status::Read, "Read", read.len())
    } else if !delivered.is_empty() {
        (Status::Delivered, "Delivered", delivered.len())
    } else {
        return (Status::Sent, "Sent".into());
    };
    let note = if group { format!("{word} by {n} of {}", others.max(n)) } else { word.into() };
    (status, note)
}

/// The receipts for messages sent to a chat since `oldest`. Signal keeps each one in the chat
/// of the person who sent it, so a group's are found in its members' own chats.
async fn receipts(manager: &Mgr, thread: &Thread, me: &uuid_type::Uuid, oldest: u64) -> (HashMap<u64, Reached>, usize) {
    let people: Vec<ServiceId> = match thread {
        Thread::Contact(id) => vec![*id],
        Thread::Group(key) => manager.store().group(*key).await.ok().flatten().map(|g| {
            g.members.iter().map(|m| ServiceId::Aci(m.aci)).filter(|id| id.raw_uuid() != *me).collect()
        }).unwrap_or_default(),
    };
    let mut seen = HashMap::new();
    // A recipient's clock may be a little behind this account's.
    let since = oldest.saturating_sub(24 * 60 * 60 * 1000);
    for id in &people {
        let params = MessagesQueryParams::from(since..).limit(2000);
        let Ok(iter) = manager.store().messages(&Thread::Contact(*id), params).await else { continue };
        for c in iter.flatten() {
            let from = c.metadata.sender.raw_uuid();
            if from != *me {
                note_receipt(&mut seen, from, &c.body);
            }
        }
    }
    (seen, people.len())
}

#[derive(Clone, Debug, Default)]
pub struct Message {
    pub photos: Vec<crate::photo::Photo>,
    /// Attachments that aren't photos.
    pub files: Vec<crate::files::FileRef>,
    pub attachment_only: bool,
    pub editable: bool,
    pub edited: bool,
    pub time_ms: u64,
    pub outgoing: bool,
    /// For this account's messages: how far it got, and the words for that.
    pub status: Status,
    pub status_note: String,
    /// Who wrote it (groups only; empty otherwise).
    pub sender: String,
    pub text: String,
    /// Emoji reactions to it, with how many people chose each, in the order they came.
    pub reactions: Vec<(String, u32)>,
    /// This account's own reaction to it, if any.
    pub mine: Option<String>,
    /// Who wrote it (their Signal id), needed to react to it.
    pub author: String,
    /// The message this one replies to: (who wrote it, its text).
    pub quote: Option<(String, String)>,
    /// The link preview the message came with (from the sender's app; its picture isn't fetched).
    pub link: Option<LinkInfo>,
}

/// A link preview as a Signal message carries it.
#[derive(Clone, Debug, Default)]
pub struct LinkInfo {
    pub url: String,
    pub title: String,
    pub description: String,
}

/// The message a reply quotes.
#[derive(Clone, Debug)]
pub struct QuoteRef {
    /// When it was sent (Signal's id for a message).
    pub target_ms: u64,
    /// Who wrote it (their Signal id).
    pub author: String,
    pub text: String,
}

#[derive(Default)]
pub struct State {
    pub link: Link,
    pub chats: Vec<Chat>,
    /// The chat whose messages are in `messages`.
    pub open: Option<String>,
    pub messages: Vec<Message>,
    /// A short note for the person (a message that couldn't be sent, a lost connection).
    pub notice: Option<String>,
    /// Counts every incoming message, so the window can flash when one arrives.
    pub incoming: u64,
    /// Fetching messages that arrived while the app was closed.
    pub catching_up: bool,
    /// People who can be messaged: (chat key, name, number).
    pub contacts: Vec<(String, String, String)>,
    pub photo_result: Option<(u64, bool)>,
    /// A group this window asked for, now made: its chat key.
    pub created_group: Option<String>,
}

pub enum Command {
    /// Start linking to a phone (shows a QR code).
    Link,
    /// Show this chat's messages (None closes it) and mark it read.
    Open(Option<String>),
    /// Send text or an image with an optional caption and quote.
    /// The person has seen this chat up to the message sent at `up_to`: tell their other devices.
    MarkRead { key: String, up_to: u64 },
    /// Download a chat's file and open it.
    SaveFile(crate::files::FileRef),
    Send { key: String, text: String, photo: Option<(u64, Arc<crate::photo::ClipboardImage>)>, quote: Option<QuoteRef>, preview: Option<Arc<crate::linkpreview::Card>> },
    Edit { key: String, target_ms: u64, text: String },
    /// React to a message with an emoji (`remove` takes this account's reaction back).
    React { key: String, author: String, target_ms: u64, emoji: String, remove: bool },
    /// Delete this chat's messages from this computer.
    Delete { key: String },
    /// Archive (or unarchive) a chat on this computer.
    Archive { key: String, on: bool },
    /// Mute (or unmute) a chat on this computer.
    Mute { key: String, on: bool },
    /// Mark a chat unread (or read) on this computer.
    MarkUnread { key: String, on: bool },
    /// Create a Signal group with these people ("c:<id>" keys) and open it.
    CreateGroup { name: String, members: Vec<String> },
    /// Unlink this computer from the phone and forget everything.
    Unlink,
}

/// What this computer remembers about chats besides the messages themselves:
/// which chats were seen, archived and muted, and unread counts.
struct Saved {
    dir: PathBuf,
    seen: HashSet<String>,
    archived: HashSet<String>,
    muted: HashSet<String>,
    unread: HashMap<String, u32>,
    /// How far into each chat the other devices have been told it's read (this run only).
    told: HashMap<String, u64>,
    /// Groups made here, and when: listed before anything has been said in them.
    created: HashMap<String, u64>,
}

impl Saved {
    fn load(dir: &Path) -> Self {
        let mut s = Saved {
            dir: dir.to_owned(),
            seen: load_seen(&dir.join("threads.txt")),
            archived: HashSet::new(),
            muted: HashSet::new(),
            unread: HashMap::new(),
            told: HashMap::new(),
            created: HashMap::new(),
        };
        if let Ok(text) = std::fs::read_to_string(dir.join("chat-settings.txt")) {
            for line in text.lines() {
                let mut parts = line.split(' ');
                let (Some(kind), Some(key)) = (parts.next(), parts.next()) else { continue };
                if thread_from_key(key).is_none() {
                    continue;
                }
                match kind {
                    "archived" => {
                        s.archived.insert(key.to_owned());
                    }
                    "muted" => {
                        s.muted.insert(key.to_owned());
                    }
                    "created" => {
                        if let Some(at) = parts.next().and_then(|n| n.parse().ok()) {
                            s.created.insert(key.to_owned(), at);
                        }
                    }
                    "unread" => {
                        let n = parts.next().and_then(|n| n.parse().ok()).unwrap_or(1u32);
                        if n > 0 {
                            s.unread.insert(key.to_owned(), n);
                        }
                    }
                    _ => {}
                }
            }
        }
        s
    }

    fn save(&self) {
        let mut lines: Vec<String> = Vec::new();
        lines.extend(self.archived.iter().map(|k| format!("archived {k}")));
        lines.extend(self.muted.iter().map(|k| format!("muted {k}")));
        lines.extend(self.unread.iter().filter(|(_, n)| **n > 0).map(|(k, n)| format!("unread {k} {n}")));
        lines.extend(self.created.iter().map(|(k, at)| format!("created {k} {at}")));
        lines.sort_unstable();
        let _ = std::fs::write(self.dir.join("chat-settings.txt"), lines.join("\n"));
    }

    /// Counts a message. Only other people's are ever unread; one of this account's own (sent
    /// from any of its devices) means the chat was read there. Returns whether to save.
    fn note_message(&mut self, key: &str, outgoing: bool, edited: bool, open: bool) -> bool {
        if outgoing {
            return !edited && self.unread.remove(key).is_some();
        }
        let mut changed = false;
        if edited || !open {
            *self.unread.entry(key.to_owned()).or_default() += 1;
            changed = true;
        }
        // A new message brings an archived chat back (unless it's muted).
        if !self.muted.contains(key) && self.archived.remove(key) {
            changed = true;
        }
        changed
    }

    /// Lowers a chat's unread count to at most `left`.
    fn keep_unread(&mut self, key: &str, left: usize) -> bool {
        let Some(n) = self.unread.get(key).copied() else { return false };
        let left = n.min(u32::try_from(left).unwrap_or(u32::MAX));
        if left == 0 {
            self.unread.remove(key);
        } else {
            self.unread.insert(key.to_owned(), left);
        }
        left != n
    }

    fn save_seen(&self) {
        save_seen(&self.dir.join("threads.txt"), &self.seen);
    }
}

pub struct SignalHandle {
    pub state: Arc<Mutex<State>>,
    tx: Option<mpsc::UnboundedSender<Command>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl SignalHandle {
    pub fn start(dir: PathBuf, ctx: egui::Context) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, rx) = mpsc::unbounded_channel();
        let ui = Ui { state: state.clone(), ctx };
        let spawned = std::thread::Builder::new()
            .name("signal".into())
            // Signal's encryption code needs far more stack than Windows' 1 MB default.
            .stack_size(32 << 20)
            .spawn(move || {
                // A failure deep inside the Signal libraries must never take the Messages
                // window down with it: catch it here and show it instead.
                let ui_after = ui.clone();
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                        Ok(rt) => rt,
                        Err(e) => return ui.set_link(Link::Failed(e.to_string())),
                    };
                    let local = tokio::task::LocalSet::new();
                    local.block_on(&rt, worker(dir, ui, rx));
                }));
                if outcome.is_err() {
                    ui_after.set_link(Link::Failed(
                        "Signal stopped unexpectedly. Messages still works; restart the app to try Signal again.".into(),
                    ));
                }
            });
        let thread = match spawned {
            Ok(t) => Some(t),
            Err(e) => {
                state.lock().unwrap_or_else(|e| e.into_inner()).link = Link::Failed(e.to_string());
                None
            }
        };
        Self { state, tx: Some(tx), thread }
    }

    /// Not running: `Link::Off` for screenshot checks (nothing is read or written),
    /// `Link::Disabled` when turned off in Options, `Link::Starting` while restarting.
    pub fn idle(link: Link) -> Self {
        Self { state: Arc::new(Mutex::new(State { link, ..Default::default() })), tx: None, thread: None }
    }

    /// For screenshot checks: Signal stays off and nothing is read or written.
    pub fn off() -> Self {
        Self::idle(Link::Off)
    }

    /// Asks the worker to stop: it finishes what it's doing, closes the database and ends.
    /// The pairing and messages stay on this computer.
    pub fn stop(&mut self) {
        self.tx = None;
    }

    /// The worker has ended (or never ran), so its database is free to open again.
    pub fn finished(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// The current state (still readable even if the Signal thread failed mid-update).
    pub fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn send(&self, cmd: Command) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(cmd);
        }
    }
}

/// The worker's way to update the window.
#[derive(Clone)]
struct Ui {
    state: Arc<Mutex<State>>,
    ctx: egui::Context,
}

impl Ui {
    fn update(&self, f: impl FnOnce(&mut State)) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut s);
        drop(s);
        self.ctx.request_repaint();
    }
    fn set_link(&self, link: Link) {
        self.update(|s| s.link = link);
    }
    fn notice(&self, text: impl Into<String>) {
        let text = text.into();
        self.update(|s| s.notice = Some(text));
    }
}

async fn worker(dir: PathBuf, ui: Ui, mut rx: mpsc::UnboundedReceiver<Command>) {
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return ui.set_link(Link::Failed(format!("Couldn't create the Signal folder: {e}")));
    }
    let pass = match secret::passphrase(&dir) {
        Ok(p) => p,
        Err(e) => return ui.set_link(Link::Failed(format!("Couldn't unlock the Signal database key: {e}"))),
    };
    let db = dir.join("signal.db3");
    let store = match SqliteStore::open_with_passphrase(&db.to_string_lossy(), Some(&pass), OnNewIdentity::Trust).await {
        Ok(s) => s,
        Err(e) => return ui.set_link(Link::Failed(format!("Couldn't open the Signal database: {e}"))),
    };

    let mut last_error: Option<String> = None;
    loop {
        let manager = match Manager::load_registered(store.clone()).await {
            Ok(m) => m,
            Err(_) => {
                ui.set_link(match last_error.take() {
                    Some(e) => Link::Failed(e),
                    None => Link::NotLinked,
                });
                // Wait until the person asks to link.
                loop {
                    match rx.recv().await {
                        Some(Command::Link) => break,
                        Some(_) => {}
                        None => return,
                    }
                }
                ui.update(|s| {
                    s.link = Link::Requesting;
                    s.notice = None;
                });
                // Linking waits on the phone; stop at once if the window turns Signal off (or
                // starts it over) meanwhile. Nothing is kept until linking finishes.
                let linking = link(store.clone(), &ui);
                pin_mut!(linking);
                let result = loop {
                    tokio::select! {
                        r = &mut linking => break Some(r),
                        cmd = rx.recv() => if cmd.is_none() { break None },
                    }
                };
                match result {
                    None => return,
                    Some(Ok(m)) => m,
                    Some(Err(e)) => {
                        last_error = Some(format!("Linking didn't finish: {e}"));
                        continue;
                    }
                }
            }
        };
        ui.set_link(Link::Ready);
        match run(manager, &ui, &mut rx, &dir).await {
            Ended::WindowClosed => return,
            Ended::Unlinked => {
                ui.update(|s| {
                    s.chats.clear();
                    s.messages.clear();
                    s.open = None;
                    s.notice = None;
                });
            }
        }
    }
}

async fn link(store: SqliteStore, ui: &Ui) -> Result<Mgr, String> {
    let (tx, rx) = oneshot::channel();
    let show = async {
        if let Ok(url) = rx.await {
            ui.set_link(Link::Scan(ToString::to_string(&url)));
        }
    };
    let (result, _) =
        future::join(Manager::link_secondary_device(store, SignalServers::Production, DEVICE_NAME.into(), tx), show).await;
    ui.set_link(Link::Finishing);
    result.map_err(|e| e.to_string())
}

enum Ended {
    WindowClosed,
    Unlinked,
}

/// Linked: receive messages, keep the chat list current and carry out the window's commands.
async fn run(manager: Mgr, ui: &Ui, rx: &mut mpsc::UnboundedReceiver<Command>, dir: &Path) -> Ended {
    let me = manager.registration_data().service_ids.aci;
    let mut saved = Saved::load(dir);
    let mut open: Option<String> = None;
    let dirty = Rc::new(Cell::new(true));
    // A receipt arrived: the open chat is read again on the next tick, once for a burst.
    let mut receipts_changed = false;
    let names = Rc::new(RefCell::new(Names::default()));

    // Fetch contacts and groups from Signal's storage service (where the phone keeps them),
    // which also says who is in the phone's address book.
    {
        let m = manager.clone();
        let d = dirty.clone();
        tokio::task::spawn_local(async move {
            let _ = m.sync_from_storage_service().await;
            d.set(true);
        });
    }

    let mut sender = manager.clone();
    let mut tick = tokio::time::interval(Duration::from_millis(700));
    let mut retry_wait = Duration::from_secs(2);

    loop {
        let mut receiver = manager.clone();
        ui.update(|s| s.catching_up = true);
        let stream = match receiver.receive_messages().await {
            Ok(stream) => {
                retry_wait = Duration::from_secs(2);
                ui.update(|s| {
                    if s.notice.as_deref().is_some_and(|n| n.starts_with("Signal connection")) {
                        s.notice = None;
                    }
                });
                Some(stream)
            }
            Err(e) => {
                ui.update(|s| {
                    s.catching_up = false;
                    s.notice = Some(format!("Signal connection problem, retrying: {e}"));
                });
                None
            }
        };

        if let Some(stream) = stream {
            pin_mut!(stream);
            loop {
                tokio::select! {
                    item = stream.next() => match item {
                        Some(Received::Content(content)) => {
                            // Read on another of this account's devices: not unread here either.
                            if let ContentBody::SynchronizeMessage(sync) = &content.body {
                                if content.metadata.sender.raw_uuid() == me && !sync.read.is_empty() {
                                    if apply_reads(manager.store(), &sync.read, &me, &mut saved).await {
                                        saved.save();
                                        dirty.set(true);
                                    }
                                    continue;
                                }
                            }
                            if matches!(content.body, ContentBody::ReceiptMessage(_)) {
                                receipts_changed = true;
                                continue;
                            }
                            let Ok(thread) = Thread::try_from(&*content) else { continue };
                            let Some((_, outgoing)) = text_of(&content, &me) else {
                                // A reaction: show it on the open chat's message.
                                if reaction_of(&content).is_some() {
                                    let key = key_of(&thread);
                                    if open.as_deref() == Some(key.as_str()) {
                                        load_messages(&manager, &key, &me, &names, ui).await;
                                    }
                                }
                                continue;
                            };
                            let key = key_of(&thread);
                            if saved.seen.insert(key.clone()) {
                                saved.save_seen();
                            }
                            let edited = edit_of(&content).is_some();
                            let is_open = open.as_deref() == Some(key.as_str());
                            if saved.note_message(&key, outgoing, edited, is_open) {
                                saved.save();
                            }
                            if !outgoing && !saved.muted.contains(&key) {
                                ui.update(|s| s.incoming += 1);
                            }
                            if open.as_deref() == Some(key.as_str()) {
                                load_messages(&manager, &key, &me, &names, ui).await;
                            }
                            dirty.set(true);
                        }
                        Some(Received::QueueEmpty) => {
                            ui.update(|s| s.catching_up = false);
                            dirty.set(true);
                        }
                        Some(Received::DecryptionError(_)) => {}
                        None => break, // connection closed; reconnect below
                    },
                    cmd = rx.recv() => match cmd {
                        None => return Ended::WindowClosed,
                        Some(cmd) => {
                            if handle(cmd, &manager, &mut sender, &mut open, &mut saved, &me, &names, ui, &dirty).await {
                                return Ended::Unlinked;
                            }
                        }
                    },
                    _ = tick.tick() => {
                        if std::mem::take(&mut receipts_changed) {
                            if let Some(key) = open.clone() {
                                load_messages(&manager, &key, &me, &names, ui).await;
                            }
                        }
                        if dirty.replace(false) {
                            refresh_chats(&manager, &saved, &names, ui).await;
                        }
                    }
                }
            }
        }

        // Disconnected: keep serving the window while waiting to reconnect.
        ui.update(|s| s.catching_up = false);
        let wake = tokio::time::sleep(retry_wait);
        pin_mut!(wake);
        retry_wait = (retry_wait * 2).min(Duration::from_secs(60));
        loop {
            tokio::select! {
                _ = &mut wake => break,
                cmd = rx.recv() => match cmd {
                    None => return Ended::WindowClosed,
                    Some(cmd) => {
                        if handle(cmd, &manager, &mut sender, &mut open, &mut saved, &me, &names, ui, &dirty).await {
                            return Ended::Unlinked;
                        }
                    }
                },
                _ = tick.tick() => {
                    if dirty.replace(false) {
                        refresh_chats(&manager, &saved, &names, ui).await;
                    }
                }
            }
        }
    }
}

/// Carries out one window command. Returns true when this computer was unlinked.
#[allow(clippy::too_many_arguments)]
async fn handle(
    cmd: Command,
    manager: &Mgr,
    sender: &mut Mgr,
    open: &mut Option<String>,
    saved: &mut Saved,
    me: &uuid_type::Uuid,
    names: &Rc<RefCell<Names>>,
    ui: &Ui,
    dirty: &Rc<Cell<bool>>,
) -> bool {
    match cmd {
        Command::Link => {}
        Command::Open(key) => {
            *open = key.clone();
            match key {
                Some(key) => {
                    let was_unread = saved.unread.remove(&key).is_some();
                    if was_unread {
                        saved.save();
                    }
                    ui.update(|s| s.notice = None);
                    load_messages(manager, &key, me, names, ui).await;
                    // An edit of an older message can be what was unread: tell the others again.
                    if was_unread {
                        saved.told.remove(&key);
                        tell_read(sender, &key, u64::MAX, me, saved).await;
                    }
                }
                None => ui.update(|s| {
                    s.open = None;
                    s.messages.clear();
                }),
            }
            dirty.set(true);
        }
        Command::MarkRead { key, up_to } => tell_read(sender, &key, up_to, me, saved).await,
        Command::SaveFile(file) => {
            let manager = manager.clone();
            let ctx = ui.ctx.clone();
            tokio::task::spawn_local(async move {
                use crate::files::State;
                let download = manager.get_attachment(&file.pointer);
                let saved = match tokio::time::timeout(Duration::from_secs(300), download).await {
                    Ok(Ok(bytes)) if bytes.len() <= crate::files::LIMIT => crate::files::save(&file.name, &bytes).ok(),
                    _ => None,
                };
                match saved {
                    Some(path) => {
                        crate::shell::open_download(&path);
                        file.set(State::Saved(path));
                    }
                    None => file.set(State::Failed),
                }
                ctx.request_repaint();
            });
        }
        Command::Send { key, text, photo, quote, preview } => {
            let unquotable = quote.as_ref().is_some_and(|q| uuid_type::Uuid::parse_str(&q.author).is_err());
            let token = photo.as_ref().map(|(id, _)| *id);
            let result = send_message(sender, &key, text, quote, preview, photo.map(|(_, image)| image)).await;
            if let Some(id) = token {
                ui.update(|s| s.photo_result = Some((id, result.is_ok())));
            }
            match result {
                Err(e) => ui.notice(format!("Couldn't send: {e}")),
                Ok(()) if unquotable => ui.notice("Sent without the quote: Signal couldn't name who wrote that message."),
                Ok(()) => {}
            }
            if open.as_deref() == Some(key.as_str()) {
                load_messages(manager, &key, me, names, ui).await;
            }
            dirty.set(true);
        }
        Command::Edit { key, target_ms, text } => {
            match send_edit(sender, &key, target_ms, text, me).await {
                Ok(()) => {
                    if open.as_deref() == Some(key.as_str()) {
                        load_messages(manager, &key, me, names, ui).await;
                    }
                    dirty.set(true);
                }
                Err(e) => ui.notice(format!("Couldn't edit message — {e}")),
            }
        }
        Command::React { key, author, target_ms, emoji, remove } => {
            let ts = now_ms();
            let msg = DataMessage {
                reaction: Some(Reaction {
                    emoji: Some(emoji),
                    remove: Some(remove),
                    target_author_aci: Some(author),
                    target_sent_timestamp: Some(target_ms),
                    ..Default::default()
                }),
                timestamp: Some(ts),
                ..Default::default()
            };
            if let Err(e) = send_data(sender, &key, msg, ts).await {
                ui.notice(format!("Couldn't send the reaction: {e}"));
            }
            if open.as_deref() == Some(key.as_str()) {
                load_messages(manager, &key, me, names, ui).await;
            }
        }
        Command::Delete { key } => {
            if let Some(thread) = thread_from_key(&key) {
                let mut store = manager.store().clone();
                if let Err(e) = store.clear_thread(&thread).await {
                    ui.notice(format!("Couldn't delete the chat: {e}"));
                }
            }
            if saved.seen.remove(&key) {
                saved.save_seen();
            }
            saved.unread.remove(&key);
            saved.archived.remove(&key);
            saved.muted.remove(&key);
            saved.created.remove(&key);
            saved.save();
            if open.as_deref() == Some(key.as_str()) {
                *open = None;
                ui.update(|s| {
                    s.open = None;
                    s.messages.clear();
                });
            }
            dirty.set(true);
        }
        Command::Archive { key, on } => {
            if on {
                saved.archived.insert(key);
            } else {
                saved.archived.remove(&key);
            }
            saved.save();
            dirty.set(true);
        }
        Command::Mute { key, on } => {
            if on {
                saved.muted.insert(key);
            } else {
                saved.muted.remove(&key);
            }
            saved.save();
            dirty.set(true);
        }
        Command::MarkUnread { key, on } => {
            if on {
                let n = saved.unread.entry(key).or_default();
                *n = (*n).max(1);
            } else {
                saved.unread.remove(&key);
                tell_read(sender, &key, u64::MAX, me, saved).await;
            }
            saved.save();
            dirty.set(true);
        }
        Command::CreateGroup { name, members } => {
            let Some(acis) = group_members(&members) else {
                ui.notice("A Signal group can only have Signal contacts.");
                return false;
            };
            match sender.create_group(name.trim(), &acis).await {
                Ok((master_key, invited)) => {
                    let key = key_of(&Thread::Group(master_key));
                    let ts = now_ms();
                    // The first group message tells everyone about the group. Invited people
                    // aren't members yet, so theirs goes to them directly.
                    let notice = DataMessage {
                        timestamp: Some(ts),
                        group_v2: Some(GroupContextV2 { master_key: Some(master_key.to_vec()), revision: Some(0), ..Default::default() }),
                        ..Default::default()
                    };
                    let mut failed = send_data(sender, &key, notice.clone(), ts).await.err();
                    for aci in &invited {
                        if let Err(e) = sender.send_message(ServiceId::Aci(*aci), notice.clone(), ts).await {
                            failed = Some(e.to_string());
                        }
                    }
                    saved.created.insert(key.clone(), ts);
                    saved.save();
                    *open = Some(key.clone());
                    ui.update(|s| {
                        s.open = Some(key.clone());
                        s.messages.clear();
                        s.created_group = Some(key.clone());
                    });
                    load_messages(manager, &key, me, names, ui).await;
                    if let Some(e) = failed {
                        ui.notice(format!("The group was created, but not everyone could be told yet — {e}"));
                    } else if !invited.is_empty() {
                        ui.notice(format!("Group created. {} invited; they join when they accept.", people(invited.len())));
                    }
                    dirty.set(true);
                }
                Err(e) => ui.notice(format!("Couldn't create the group — {e}")),
            }
        }
        Command::Unlink => {
            let _ = manager.unlink_self().await;
            let mut store = manager.store().clone();
            let _ = store.clear_registration().await;
            let _ = store.clear_contents().await;
            // Starting over: this computer's own chat settings go too.
            saved.seen.clear();
            saved.archived.clear();
            saved.muted.clear();
            saved.unread.clear();
            saved.created.clear();
            saved.save();
            saved.save_seen();
            return true;
        }
    }
    false
}

/// The account ids behind "c:<id>" chat keys; None if any is not a Signal person.
fn group_members(keys: &[String]) -> Option<Vec<Aci>> {
    let acis: Option<Vec<Aci>> = keys
        .iter()
        .map(|k| match thread_from_key(k) {
            Some(Thread::Contact(ServiceId::Aci(aci))) => Some(aci),
            _ => None,
        })
        .collect();
    acis.filter(|a| !a.is_empty())
}

fn people(n: usize) -> String {
    if n == 1 { "1 person was".into() } else { format!("{n} people were") }
}

/// Another device read these: each of those chats has at most the newer messages unread.
async fn apply_reads(store: &SqliteStore, reads: &[ReadMark], me: &uuid_type::Uuid, saved: &mut Saved) -> bool {
    let mut newest: HashMap<String, (Thread, u64)> = HashMap::new();
    for read in reads {
        let (Some(sender), Some(ts)) = (read.parse_sender_aci(), read.timestamp) else { continue };
        let sender = ServiceId::Aci(sender);
        let Ok(Some(thread)) = store.thread_for_sender_and_timestamp(&sender, ts).await else { continue };
        let entry = newest.entry(key_of(&thread)).or_insert((thread, ts));
        entry.1 = entry.1.max(ts);
    }
    let mut changed = false;
    for (key, (thread, ts)) in newest {
        if !saved.unread.contains_key(&key) { continue; }
        let Ok(later) = store.messages(&thread, MessagesQueryParams::from(ts + 1..)).await else { continue };
        let left = later
            .flatten()
            .filter(|c| edit_of(c).is_none() && text_of(c, me).is_some_and(|(_, mine)| !mine))
            .count();
        changed |= saved.keep_unread(&key, left);
    }
    changed
}

/// Sends the other devices a "read" for the messages of this chat they haven't been told about.
async fn tell_read(manager: &mut Mgr, key: &str, up_to: u64, me: &uuid_type::Uuid, saved: &mut Saved) {
    let Some(thread) = thread_from_key(key) else { return };
    let after = saved.told.get(key).copied().unwrap_or(0);
    if up_to <= after { return; }
    let params = MessagesQueryParams::from(after + 1..).limit(200);
    let Ok(found) = manager.store().messages(&thread, params).await else { return };
    let mut read: Vec<ReadMark> = found
        .flatten()
        .filter(|c| c.timestamp() <= up_to && text_of(c, me).is_some_and(|(_, mine)| !mine))
        .map(|c| ReadMark {
            sender_aci: Some(c.metadata.sender.raw_uuid().to_string()),
            timestamp: Some(c.timestamp()),
            ..Default::default()
        })
        .collect();
    read.sort_by_key(|r| std::cmp::Reverse(r.timestamp));
    read.truncate(50);
    let Some(last) = read.first().and_then(|r| r.timestamp) else { return };
    // A failure is tried again the next time the chat is seen.
    if manager.send_read_sync(read).await.is_ok() {
        saved.told.insert(key.to_owned(), last);
    }
}

/// presage's uuid type, named once here.
mod uuid_type {
    pub use presage::libsignal_service::prelude::Uuid;
}

/// Contact names and phone numbers, looked up once per refresh.
#[derive(Default)]
struct Names {
    by_uuid: HashMap<uuid_type::Uuid, String>,
}

impl Names {
    async fn reload(&mut self, manager: &Mgr) {
        self.by_uuid.clear();
        if let Ok(contacts) = manager.store().contacts().await {
            for c in contacts.flatten() {
                let name = if !c.name.trim().is_empty() {
                    c.name.trim().to_owned()
                } else if let Some(p) = &c.phone_number {
                    p.to_string()
                } else {
                    String::new()
                };
                if !name.is_empty() {
                    self.by_uuid.insert(c.uuid, name);
                }
            }
        }
    }

    /// A person's name: their contact name, else the name on their Signal profile.
    async fn person(&mut self, manager: &Mgr, id: &ServiceId) -> String {
        let uuid = id.raw_uuid();
        if let Some(n) = self.by_uuid.get(&uuid) {
            return n.clone();
        }
        let store = manager.store();
        if let Ok(Some(key)) = store.profile_key(id).await {
            if let Ok(Some(profile)) = store.profile(uuid, key).await {
                if let Some(name) = profile.name {
                    let full = match name.family_name {
                        Some(f) if !f.is_empty() => format!("{} {}", name.given_name, f),
                        _ => name.given_name,
                    };
                    if !full.trim().is_empty() {
                        self.by_uuid.insert(uuid, full.clone());
                        return full;
                    }
                }
            }
        }
        String::new()
    }
}

async fn refresh_chats(manager: &Mgr, saved: &Saved, names: &Rc<RefCell<Names>>, ui: &Ui) {
    let store = manager.store();
    let me = manager.registration_data().service_ids.aci;
    let mut names = names.borrow_mut();
    names.reload(manager).await;

    let mut threads: Vec<Thread> = Vec::new();
    let mut keys: HashSet<String> = HashSet::new();
    let mut push = |t: Thread, threads: &mut Vec<Thread>| {
        if keys.insert(key_of(&t)) {
            threads.push(t);
        }
    };
    let mut group_titles: HashMap<[u8; 32], String> = HashMap::new();
    if let Ok(groups) = store.groups().await {
        for (k, g) in groups.flatten() {
            group_titles.insert(k, g.title);
            push(Thread::Group(k), &mut threads);
        }
    }
    // Only people in the phone's address book are offered for a new chat; Signal also keeps
    // records of group members, message requests and the like.
    let saved_people: HashSet<uuid_type::Uuid> =
        store.address_book().await.unwrap_or_default().into_iter().collect();
    let contacts: Vec<(String, String, String)> = match store.contacts().await {
        Ok(all) => all.flatten().filter(|c| c.uuid != me && saved_people.contains(&c.uuid)).filter_map(|c| {
            let number = c.phone_number.as_ref().map(ToString::to_string).unwrap_or_default();
            let name = Some(c.name.trim()).filter(|n| !n.is_empty()).unwrap_or(&number).to_owned();
            (!name.is_empty()).then(|| (key_of(&Thread::Contact(ServiceId::Aci(Aci::from(c.uuid)))), name, number))
        }).collect(),
        Err(_) => Vec::new(),
    };
    ui.update(|s| s.contacts = contacts);
    let contact_ids: Vec<uuid_type::Uuid> = names.by_uuid.keys().copied().collect();
    for uuid in contact_ids {
        push(Thread::Contact(ServiceId::Aci(Aci::from(uuid))), &mut threads);
    }
    for key in &saved.seen {
        if let Some(t) = thread_from_key(key) {
            push(t, &mut threads);
        }
    }

    let mut chats = Vec::new();
    for thread in threads {
        let params = MessagesQueryParams::from(..).limit(30);
        let Ok(messages) = store.messages(&thread, params).await else { continue };
        let last = messages.flatten().find_map(|c| text_of(&c, &me).map(|(t, out)| (t, out, activity_ms(&c))));
        let key = key_of(&thread);
        let (text, outgoing, time_ms) = match (last, saved.created.get(&key)) {
            (Some(last), _) => last,
            (None, Some(&made)) => ("Group created".to_owned(), false, made),
            (None, None) => continue,
        };
        let (name, group) = match &thread {
            Thread::Group(k) => {
                let t = group_titles.get(k).cloned().unwrap_or_default();
                (if t.trim().is_empty() { "Signal group".to_owned() } else { t }, true)
            }
            Thread::Contact(id) => {
                let n = names.person(manager, id).await;
                (if n.is_empty() { "Signal contact".to_owned() } else { n }, false)
            }
        };
        let snippet = if outgoing { format!("You: {text}") } else { text };
        chats.push(Chat {
            unread: saved.unread.get(&key).copied().unwrap_or(0),
            archived: saved.archived.contains(&key),
            muted: saved.muted.contains(&key),
            key,
            name,
            snippet,
            time_ms,
            group,
        });
    }
    chats.sort_by(|a, b| b.time_ms.cmp(&a.time_ms));
    ui.update(|s| s.chats = chats);
}

async fn load_messages(manager: &Mgr, key: &str, me: &uuid_type::Uuid, names: &Rc<RefCell<Names>>, ui: &Ui) {
    let Some(thread) = thread_from_key(key) else { return };
    let group = matches!(thread, Thread::Group(_));
    let params = MessagesQueryParams::from(..).limit(300);
    let Ok(iter) = manager.store().messages(&thread, params).await else { return };
    let contents: Vec<Content> = iter.flatten().collect();
    // Reactions, oldest first: each person has at most one per message; a removal clears it.
    let mut reacts: HashMap<u64, Vec<(uuid_type::Uuid, String)>> = HashMap::new();
    for c in contents.iter().rev() {
        let Some(r) = reaction_of(c) else { continue };
        let Some(target) = r.target_sent_timestamp else { continue };
        let who = c.metadata.sender.raw_uuid();
        let list = reacts.entry(target).or_default();
        list.retain(|(u, _)| *u != who);
        if !r.remove.unwrap_or(false) {
            if let Some(e) = r.emoji.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
                list.push((who, e.to_owned()));
            }
        }
    }
    // SQLite stores revisions as separate events. Keep the original position and identity.
    let mut revisions = HashMap::new();
    for c in &contents {
        if let Some(target) = edit_of(c).and_then(|edit| edit.target_sent_timestamp) {
            revisions.entry((c.metadata.sender.raw_uuid(), target)).or_insert(c);
        }
    }
    let mut pending = Vec::new();
    let mut remaining = 32;
    let previous: Vec<_> = {
        let s = ui.state.lock().unwrap_or_else(|e| e.into_inner());
        s.messages.iter().flat_map(|m| m.photos.iter().cloned()).collect()
    };
    let previous_files: Vec<_> = {
        let s = ui.state.lock().unwrap_or_else(|e| e.into_inner());
        s.messages.iter().flat_map(|m| m.files.iter().cloned()).collect()
    };
    let oldest = contents.iter().filter(|c| text_of(c, me).is_some_and(|(_, out)| out)).map(|c| c.timestamp()).min();
    let (seen, others) = match oldest {
        Some(oldest) => receipts(manager, &thread, me, oldest).await,
        None => Default::default(),
    };
    let mut out = Vec::with_capacity(contents.len());
    let mut names = names.borrow_mut();
    for c in &contents {
        if edit_of(c).is_some() { continue; }
        let Some((mut text, outgoing)) = text_of(c, me) else { continue };
        let revision = revisions.get(&(c.metadata.sender.raw_uuid(), c.timestamp())).copied();
        if let Some(body) = revision.and_then(edit_of).and_then(|e| e.data_message.as_ref()).and_then(data_text) {
            text = body;
        }
        let editable = outgoing && original_data(c).is_some_and(editable_text);
        let sender = if group && !outgoing {
            Some(names.person(manager, &c.metadata.sender).await).filter(|n| !n.is_empty())
                .unwrap_or_else(|| "Unknown member".to_owned())
        } else {
            String::new()
        };
        let time_ms = c.timestamp();
        let mut reactions: Vec<(String, u32)> = Vec::new();
        let mut mine = None;
        for (who, e) in reacts.get(&time_ms).map(Vec::as_slice).unwrap_or_default() {
            if who == me {
                mine = Some(e.clone());
            }
            match reactions.iter_mut().find(|(x, _)| x == e) {
                Some((_, n)) => *n += 1,
                None => reactions.push((e.clone(), 1)),
            }
        }
        let author = if outgoing { me.to_string() } else { c.metadata.sender.service_id_string() };
        let quote = match quote_of(c) {
            Some(q) => {
                let who_id = q
                    .author_aci
                    .as_deref()
                    .and_then(|s| uuid_type::Uuid::parse_str(s).ok())
                    .or_else(|| q.author_aci_binary.as_deref().and_then(|b| uuid_type::Uuid::from_slice(b).ok()));
                let who = match who_id {
                    Some(u) if u == *me => "You".to_owned(),
                    Some(u) => names.person(manager, &ServiceId::Aci(Aci::from(u))).await,
                    None => String::new(),
                };
                let text = match q.text.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                    Some(t) => t.to_owned(),
                    None if !q.attachments.is_empty() => "[Attachment]".to_owned(),
                    None => "Message".to_owned(),
                };
                Some((who, text))
            }
            None => None,
        };
        let link = link_of(revision.unwrap_or(c));
        let mut photos = Vec::new();
        let mut attachment_only = false;
        let mut files = Vec::new();
        if let Some(dm) = original_data(c).filter(|dm| !dm.is_view_once.unwrap_or(false)) {
            // Contents are newest first. Reserve the budget for recent photos.
            for a in dm.attachments.iter().filter(|a| is_photo(a)).take(remaining) {
                let digest = a.digest.as_deref().unwrap_or_default();
                let known = previous.iter().find(|p| p.key.as_ref() == digest).cloned().or_else(|| crate::photo::recent(digest));
                let photo = known.unwrap_or_else(|| {
                    let photo = crate::photo::Photo::new(digest);
                    pending.push((photo.clone(), a.clone()));
                    photo
                });
                photos.push(photo);
            }
            remaining -= photos.len();
            for a in dm.attachments.iter().filter(|a| is_file(a)) {
                let file = crate::files::FileRef::new(a);
                // Keep what was already downloaded when the chat is read again.
                let old = previous_files.iter().find(|f| f.pointer.digest == a.digest);
                files.push(old.cloned().unwrap_or(file));
            }
            attachment_only = !dm.attachments.is_empty() && photos.len() + files.len() == dm.attachments.len()
                && dm.body.as_deref().unwrap_or_default().trim().is_empty();
        }
        let (status, status_note) = if outgoing {
            let edit_time = revision.map_or(time_ms, |r| r.timestamp());
            status_of(&seen, &[time_ms, edit_time], group, others)
        } else {
            Default::default()
        };
        out.push(Message { photos, files, attachment_only, editable, edited: revision.is_some(), time_ms, outgoing, status, status_note, sender, text, reactions, mine, author, quote, link });
    }
    let key = key.to_owned();
    ui.update(|s| {
        s.open = Some(key);
        out.reverse();
        s.messages = out;
    });
    if !pending.is_empty() {
        let manager = manager.clone();
        let ctx = ui.ctx.clone();
        tokio::task::spawn_local(async move {
            for (photo, pointer) in pending {
                if !photo.active() { continue; }
                let download = manager.get_attachment(&pointer);
                let Ok(Ok(bytes)) = tokio::time::timeout(Duration::from_secs(25), download).await else { continue };
                if !photo.active() || bytes.len() > 16 << 20 { continue; }
                if let Ok(Some((img, bytes))) = tokio::task::spawn_blocking(move || crate::photo::decode(&bytes).map(|img| (img, bytes))).await {
                    photo.keep(bytes);
                    photo.show(&ctx, img);
                }
            }
        });
    }
}

/// Anything to save: not a photo (shown in the chat) or the rest of a long message's text.
fn is_file(a: &presage::libsignal_service::proto::AttachmentPointer) -> bool {
    !matches!(
        a.content_type.as_deref(),
        Some("image/jpeg" | "image/jpg" | "image/png" | "image/webp" | "text/x-signal-plain")
    )
}

fn is_photo(a: &presage::libsignal_service::proto::AttachmentPointer) -> bool {
    matches!(a.content_type.as_deref(), Some("image/jpeg" | "image/jpg" | "image/png" | "image/webp"))
        && a.size.is_some_and(|n| n > 0 && n <= 16 << 20)
        && a.digest.as_ref().is_some_and(|d| d.len() == 32)
        && a.key.as_ref().is_some_and(|k| k.len() == 64)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

async fn send_message(
    manager: &mut Mgr,
    key: &str,
    text: String,
    quote: Option<QuoteRef>,
    card: Option<Arc<crate::linkpreview::Card>>,
    photo: Option<Arc<crate::photo::ClipboardImage>>,
) -> Result<(), String> {
    let ts = now_ms();
    let quote = quote.and_then(|q| {
        // Quotes name their author by account id (ACI); a message known only by phone-number
        // identity (PNI) goes as a plain message.
        let uuid = uuid_type::Uuid::parse_str(&q.author).ok()?;
        Some(Quote {
            id: Some(q.target_ms),
            author_aci: Some(uuid.to_string()),
            author_aci_binary: Some(uuid.as_bytes().to_vec()),
            text: Some(q.text),
            r#type: Some(0),
            ..Default::default()
        })
    });
    // The link's preview goes with the message, as Signal's own apps send it (the phone doesn't
    // fetch previews for messages it receives). Its picture is uploaded like an attachment; if
    // that fails the preview goes without it.
    let mut preview = Vec::new();
    if let Some(c) = card.filter(|c| text.contains(c.url.as_str())) {
        let mut image = None;
        if let (Some(file), Some(img)) = (&c.image_file, &c.image) {
            let spec = AttachmentSpec {
                content_type: "image/jpeg".into(),
                length: file.len(),
                file_name: None,
                preview: None,
                voice_note: None,
                borderless: None,
                width: Some(img.resolution()[0] as u32),
                height: Some(img.resolution()[1] as u32),
                caption: None,
                blur_hash: None,
            };
            image = manager.upload_attachment(spec, file.clone()).await.ok().and_then(Result::ok);
        }
        preview.push(Preview {
            url: Some(c.url.clone()),
            title: Some(c.title.clone()).filter(|t| !t.is_empty()),
            description: Some(c.description.clone()).filter(|d| !d.is_empty()),
            image,
            date: None,
        });
    }
    let mut attachments = Vec::new();
    if let Some(photo) = photo {
        let spec = AttachmentSpec {
            content_type: "image/png".into(),
            length: photo.png.len(),
            file_name: Some("clipboard.png".into()),
            width: Some(photo.width),
            height: Some(photo.height),
            preview: None, voice_note: None, borderless: None, caption: None, blur_hash: None,
        };
        // Never send the caption alone if uploading the picture fails.
        let pointer = manager.upload_attachment(spec, photo.png.clone()).await
            .map_err(|_| "Signal image upload failed")?
            .map_err(|_| "Signal rejected the image")?;
        attachments.push(pointer);
    }
    let msg = DataMessage {
        body: (!text.is_empty()).then_some(text), attachments, timestamp: Some(ts), quote, preview, ..Default::default()
    };
    send_data(manager, key, msg, ts).await
}

/// The link preview a message came with, if any.
fn link_of(c: &Content) -> Option<LinkInfo> {
    let dm = match &c.body {
        ContentBody::DataMessage(dm) => dm,
        ContentBody::EditMessage(EditMessage { data_message: Some(dm), .. }) => dm,
        ContentBody::SynchronizeMessage(SyncMessage {
            content: Some(SyncContent::Sent(Sent { message: Some(dm), .. })),
            ..
        }) => dm,
        _ => return None,
    };
    let p = dm.preview.iter().find(|p| p.url.as_deref().is_some_and(|u| u.starts_with("http")))?;
    Some(LinkInfo {
        url: p.url.clone().unwrap_or_default(),
        title: p.title.clone().unwrap_or_default(),
        description: p.description.clone().unwrap_or_default(),
    })
}

/// Sends a message (text or reaction) to a person or a group.
fn edit_of(c: &Content) -> Option<&EditMessage> {
    match &c.body {
        ContentBody::EditMessage(edit) => Some(edit),
        ContentBody::SynchronizeMessage(SyncMessage {
            content: Some(SyncContent::Sent(sent)), ..
        }) => sent.edit_message.as_ref(),
        _ => None,
    }
}

fn original_data(c: &Content) -> Option<&DataMessage> {
    match &c.body {
        ContentBody::DataMessage(dm) => Some(dm),
        ContentBody::SynchronizeMessage(SyncMessage {
            content: Some(SyncContent::Sent(sent)), ..
        }) => sent.message.as_ref(),
        _ => None,
    }
}

fn activity_ms(c: &Content) -> u64 {
    edit_of(c).and_then(|e| e.data_message.as_ref()?.timestamp).unwrap_or_else(|| c.timestamp())
}

fn editable_text(dm: &DataMessage) -> bool {
    dm.body.as_ref().is_some_and(|b| !b.trim().is_empty()) && dm.attachments.is_empty()
        && dm.sticker.is_none() && dm.reaction.is_none() && !dm.is_view_once.unwrap_or(false)
}

async fn send_edit(manager: &mut Mgr, key: &str, target: u64, text: String, me: &uuid_type::Uuid) -> Result<(), String> {
    let thread = thread_from_key(key).ok_or("Unknown conversation")?;
    let original = manager.store().message(&thread, target).await.map_err(|e| e.to_string())?
        .ok_or("Original message unavailable")?;
    let dm = original_data(&original).filter(|dm| editable_text(dm)).ok_or("Only text messages can be edited")?;
    if original.metadata.sender.raw_uuid() != *me || original.timestamp() != target || text.trim().is_empty() {
        return Err("Choose one of your own sent messages".into());
    }
    let ts = now_ms();
    let mut data = DataMessage {
        body: Some(text), timestamp: Some(ts), quote: dm.quote.clone(),
        expire_timer: dm.expire_timer, expire_timer_version: dm.expire_timer_version, ..Default::default()
    };
    if let Thread::Group(k) = &thread {
        let revision = manager.store().group(*k).await.map_err(|e| e.to_string())?.ok_or("Group unavailable")?.revision;
        data.group_v2 = Some(GroupContextV2 { master_key: Some(k.to_vec()), revision: Some(revision), ..Default::default() });
    }
    let edit = ContentBody::EditMessage(EditMessage { target_sent_timestamp: Some(target), data_message: Some(data) });
    match thread {
        Thread::Contact(id) => manager.send_message(id, edit, ts).await,
        Thread::Group(k) => manager.send_message_to_group(&k, edit, ts).await,
    }.map(|_| ()).map_err(|e| e.to_string())
}

async fn send_data(manager: &mut Mgr, key: &str, mut msg: DataMessage, ts: u64) -> Result<(), String> {
    match thread_from_key(key) {
        Some(Thread::Contact(id)) => manager.send_message(id, msg, ts).await.map(|_| ()).map_err(|e| e.to_string()),
        Some(Thread::Group(k)) => {
            let revision = manager.store().group(k).await.ok().flatten().map(|g| g.revision).unwrap_or(0);
            msg.group_v2 =
                Some(GroupContextV2 { master_key: Some(k.to_vec()), revision: Some(revision), ..Default::default() });
            manager.send_message_to_group(&k, msg, ts).await.map(|_| ()).map_err(|e| e.to_string())
        }
        None => Err("unknown chat".into()),
    }
}

/// The readable text of a message and whether this account sent it; None for things that
/// aren't chat messages (receipts, typing, calls, reactions...).
fn text_of(c: &Content, me: &uuid_type::Uuid) -> Option<(String, bool)> {
    let mine = c.metadata.sender.raw_uuid() == *me;
    if let Some(edit) = edit_of(c) {
        return data_text(edit.data_message.as_ref()?).map(|t| (format!("{t} (edited)"), mine));
    }
    match &c.body {
        ContentBody::DataMessage(dm) => data_text(dm).map(|t| (t, mine)),
        ContentBody::SynchronizeMessage(SyncMessage {
            content: Some(SyncContent::Sent(Sent { message: Some(dm), .. })),
            ..
        }) => data_text(dm).map(|t| (t, true)),
        _ => None,
    }
}

/// The emoji reaction a message carries, if it is one (sent from here, the phone, or others).
fn reaction_of(c: &Content) -> Option<&Reaction> {
    match &c.body {
        ContentBody::DataMessage(dm) => dm.reaction.as_ref(),
        ContentBody::SynchronizeMessage(SyncMessage {
            content: Some(SyncContent::Sent(Sent { message: Some(dm), .. })),
            ..
        }) => dm.reaction.as_ref(),
        _ => None,
    }
}

/// The message a message replies to, if it's a reply.
fn quote_of(c: &Content) -> Option<&Quote> {
    match &c.body {
        ContentBody::DataMessage(dm) => dm.quote.as_ref(),
        ContentBody::EditMessage(EditMessage { data_message: Some(dm), .. }) => dm.quote.as_ref(),
        ContentBody::SynchronizeMessage(SyncMessage {
            content: Some(SyncContent::Sent(Sent { message: Some(dm), .. })),
            ..
        }) => dm.quote.as_ref(),
        _ => None,
    }
}

fn data_text(dm: &DataMessage) -> Option<String> {
    if dm.reaction.is_some() {
        return None;
    }
    if let Some(body) = dm.body.as_deref().filter(|b| !b.trim().is_empty()) {
        return Some(body.to_owned());
    }
    if let [a] = dm.attachments.as_slice() {
        if is_file(a) && a.file_name.as_deref().is_some_and(|n| !n.trim().is_empty()) {
            return Some(format!("📎 {}", crate::files::name_of(a)));
        }
    }
    if !dm.attachments.is_empty() {
        return Some(if dm.attachments.len() == 1 { "[Attachment]".into() } else { format!("[{} attachments]", dm.attachments.len()) });
    }
    if dm.sticker.is_some() {
        return Some("[Sticker]".into());
    }
    None
}

fn key_of(thread: &Thread) -> String {
    match thread {
        Thread::Contact(id) => format!("c:{}", id.service_id_string()),
        Thread::Group(k) => {
            let mut s = String::with_capacity(66);
            s.push_str("g:");
            for b in k {
                s.push_str(&format!("{b:02x}"));
            }
            s
        }
    }
}

fn thread_from_key(key: &str) -> Option<Thread> {
    if let Some(id) = key.strip_prefix("c:") {
        return ServiceId::parse_from_service_id_string(id).map(Thread::Contact);
    }
    let hex = key.strip_prefix("g:")?;
    if hex.len() != 64 {
        return None;
    }
    let mut k = [0u8; 32];
    for (i, b) in k.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(Thread::Group(k))
}

/// Chats seen in this app (including people who aren't in the contact list), one per line.
fn load_seen(path: &Path) -> HashSet<String> {
    std::fs::read_to_string(path)
        .map(|s| s.lines().filter(|l| thread_from_key(l).is_some()).map(str::to_owned).collect())
        .unwrap_or_default()
}

fn save_seen(path: &Path, seen: &HashSet<String>) {
    let mut lines: Vec<&str> = seen.iter().map(String::as_str).collect();
    lines.sort_unstable();
    let _ = std::fs::write(path, lines.join("\n"));
}

/// The database key, kept in a file that only this Windows user can decrypt (DPAPI).
#[cfg(windows)]
mod secret {
    use std::path::Path;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        BCryptGenRandom, CryptProtectData, CryptUnprotectData, BCRYPT_USE_SYSTEM_PREFERRED_RNG, CRYPT_INTEGER_BLOB,
    };

    pub fn passphrase(dir: &Path) -> Result<String, String> {
        let file = dir.join("key.bin");
        if let Ok(sealed) = std::fs::read(&file) {
            let plain = unprotect(&sealed)?;
            return String::from_utf8(plain).map_err(|e| e.to_string());
        }
        let mut raw = [0u8; 32];
        // SAFETY: the buffer is valid for its length; no algorithm handle is needed with
        // the system-preferred generator.
        let status = unsafe {
            BCryptGenRandom(std::ptr::null_mut(), raw.as_mut_ptr(), raw.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG)
        };
        if status != 0 {
            return Err(format!("random generator error {status:#x}"));
        }
        let pass: String = raw.iter().map(|b| format!("{b:02x}")).collect();
        let sealed = protect(pass.as_bytes())?;
        std::fs::write(&file, sealed).map_err(|e| e.to_string())?;
        Ok(pass)
    }

    fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
        crypt(data, true)
    }

    fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
        crypt(data, false)
    }

    fn crypt(data: &[u8], seal: bool) -> Result<Vec<u8>, String> {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: input points at `data` for the call; Windows allocates output, which is
        // copied and then released with LocalFree.
        let ok = unsafe {
            if seal {
                CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut output)
            } else {
                CryptUnprotectData(
                    &input,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    &mut output,
                )
            }
        };
        if ok == 0 || output.pbData.is_null() {
            return Err("Windows data protection refused".into());
        }
        // SAFETY: Windows returned cbData valid bytes at pbData.
        let out = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
        unsafe {
            LocalFree(output.pbData as _);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receipt(read: bool, targets: &[u64]) -> ContentBody {
        let kind = if read { receipt_message::Type::Read } else { receipt_message::Type::Delivery };
        ContentBody::ReceiptMessage(presage::libsignal_service::proto::ReceiptMessage {
            r#type: Some(kind.into()),
            timestamp: targets.to_vec(),
        })
    }

    #[test]
    fn receipts_give_sent_messages_their_status() {
        let (ann, bob) = (uuid_type::Uuid::from_u128(1), uuid_type::Uuid::from_u128(2));
        let mut seen = HashMap::new();
        // Read arrives before delivery for message 20; 30 only reaches; 10 has nothing.
        note_receipt(&mut seen, ann, &receipt(true, &[20]));
        note_receipt(&mut seen, ann, &receipt(false, &[20, 30]));
        assert_eq!(status_of(&seen, &[10], false, 1), (Status::Sent, "Sent".into()));
        assert_eq!(status_of(&seen, &[20], false, 1), (Status::Read, "Read".into()));
        assert_eq!(status_of(&seen, &[30], false, 1), (Status::Delivered, "Delivered".into()));
        // An edited message counts receipts for the original and for the edit.
        assert_eq!(status_of(&seen, &[10, 30], false, 1).0, Status::Delivered);
        // Groups say how many.
        note_receipt(&mut seen, bob, &receipt(false, &[20]));
        assert_eq!(status_of(&seen, &[20], true, 3), (Status::Read, "Read by 1 of 3".into()));
        assert_eq!(status_of(&seen, &[30], true, 3), (Status::Delivered, "Delivered by 1 of 3".into()));
    }

    #[test]
    fn photo_requires_supported_type_size_and_credentials() {
        let mut a = presage::libsignal_service::proto::AttachmentPointer {
            content_type: Some("image/jpeg".into()), size: Some(12000),
            digest: Some(vec![1; 32]), key: Some(vec![2; 64]), ..Default::default()
        };
        assert!(is_photo(&a));
        a.size = Some(u32::MAX);
        assert!(!is_photo(&a));
        a.size = Some(100);
        a.content_type = Some("application/pdf".into());
        assert!(!is_photo(&a));
    }

    #[test]
    fn only_saved_people_are_in_the_address_book() {
        use presage::libsignal_service::proto::{contact_record::Name, ContactRecord};
        use presage::model::contacts::in_address_book;
        // A profile name (what people call themselves) doesn't make them a saved contact.
        let mut record = ContactRecord { given_name: "Profile".into(), e164: "+15550100".into(), ..Default::default() };
        assert!(!in_address_book(&record));
        record.system_given_name = "Saved".into();
        assert!(in_address_book(&record));
        record.hidden = true;
        assert!(!in_address_book(&record));
        record.hidden = false;
        record.system_given_name.clear();
        record.nickname = Some(Name { given: "Nick".into(), family: String::new() });
        assert!(in_address_book(&record));
    }

    #[test]
    fn address_book_is_stored_and_cleared() {
        let dir = std::env::temp_dir().join(format!("grapevine-book-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("signal.db3");
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let mut store = SqliteStore::open_with_passphrase(&db.to_string_lossy(), Some("test"), OnNewIdentity::Trust)
                .await.unwrap();
            let person = uuid_type::Uuid::from_u128(7);
            assert!(store.address_book().await.unwrap().is_empty());
            store.set_in_address_book(person, true).await.unwrap();
            store.set_in_address_book(person, true).await.unwrap();
            assert_eq!(store.address_book().await.unwrap(), [person]);
            store.set_in_address_book(person, false).await.unwrap();
            assert!(store.address_book().await.unwrap().is_empty());
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_plain_text_is_editable() {
        let mut msg = DataMessage::default();
        assert!(!editable_text(&msg));
        msg.body = Some("sent".into());
        assert!(editable_text(&msg));
        msg.attachments.push(Default::default());
        assert!(!editable_text(&msg));
        msg.attachments.clear();
        msg.reaction = Some(Default::default());
        assert!(!editable_text(&msg));
    }

    #[test]
    fn a_read_on_another_device_clears_the_count() {
        use presage::libsignal_service::content::Metadata;
        let dir = std::env::temp_dir().join(format!("grapevine-read-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let db = dir.join("signal.db3");
            let mut store = SqliteStore::open_with_passphrase(&db.to_string_lossy(), Some("test"), OnNewIdentity::Trust)
                .await.unwrap();
            let me = uuid_type::Uuid::from_u128(1);
            let friend = uuid_type::Uuid::from_u128(2);
            let id = ServiceId::Aci(Aci::from(friend));
            let thread = Thread::Contact(id);
            for ts in [1000u64, 2000] {
                let at = chrono::DateTime::from_timestamp_millis(ts as i64).unwrap();
                let content = Content {
                    metadata: Metadata {
                        sender: id, sender_device: 1u32.try_into().unwrap(), destination: ServiceId::Aci(Aci::from(me)),
                        server_guid: None, client_timestamp: at, server_timestamp: at, needs_receipt: false,
                        unidentified_sender: false, was_plaintext: false, pni_verified: None,
                    },
                    body: ContentBody::DataMessage(DataMessage { body: Some("hi".into()), timestamp: Some(ts), ..Default::default() }),
                };
                store.save_message(&thread, content).await.unwrap();
            }
            let mut saved = Saved::load(&dir);
            let key = key_of(&thread);
            saved.unread.insert(key.clone(), 2);
            let read = |ts| ReadMark { sender_aci: Some(friend.to_string()), timestamp: Some(ts), ..Default::default() };
            assert!(apply_reads(&store, &[read(1000)], &me, &mut saved).await);
            assert_eq!(saved.unread.get(&key), Some(&1));
            assert!(apply_reads(&store, &[read(2000)], &me, &mut saved).await);
            assert_eq!(saved.unread.get(&key), None);
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_incoming_messages_are_unread() {
        let mut s = Saved::load(&std::env::temp_dir().join("grapevine-unread-none"));
        s.note_message("a", false, false, false);
        s.note_message("a", false, false, false);
        assert_eq!(s.unread.get("a"), Some(&2));
        // An edit of one's own message from another device adds nothing and leaves the count.
        s.note_message("a", true, true, false);
        assert_eq!(s.unread.get("a"), Some(&2));
        assert!(s.keep_unread("a", 1));
        assert_eq!(s.unread.get("a"), Some(&1));
        // Replying from another device means the chat was read there.
        s.note_message("a", true, false, false);
        assert_eq!(s.unread.get("a"), None);
        s.note_message("a", false, false, true);
        assert_eq!(s.unread.get("a"), None);
        s.note_message("b", true, false, false);
        assert_eq!(s.unread.get("b"), None);
    }

    #[test]
    fn signal_groups_take_only_signal_people() {
        let id = "c:6a1f3c2e-8b4d-4e6a-9a51-2f7b0c9d1e23".to_owned();
        assert_eq!(group_members(std::slice::from_ref(&id)).map(|a| a.len()), Some(1));
        // A Google chat id, a Signal group, or nobody.
        assert!(group_members(&[id.clone(), "17".to_owned()]).is_none());
        assert!(group_members(&[id, format!("g:{}", "ab".repeat(32))]).is_none());
        assert!(group_members(&[]).is_none());
    }

    #[test]
    fn group_keys_round_trip() {
        let t = Thread::Group([7u8; 32]);
        let k = key_of(&t);
        assert_eq!(thread_from_key(&k), Some(t));
        assert!(thread_from_key("g:zz").is_none());
        assert!(thread_from_key("x:1").is_none());
    }

    #[test]
    fn chat_settings_round_trip() {
        let dir = std::env::temp_dir().join(format!("grapevine-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let g = key_of(&Thread::Group([3u8; 32]));
        let mut s = Saved::load(&dir);
        s.archived.insert(g.clone());
        s.muted.insert(g.clone());
        s.unread.insert(g.clone(), 4);
        s.save();
        let back = Saved::load(&dir);
        assert!(back.archived.contains(&g) && back.muted.contains(&g));
        assert_eq!(back.unread.get(&g), Some(&4));
        let _ = std::fs::remove_file(dir.join("chat-settings.txt"));
    }
}
// Keep the passphrase in the desktop Secret Service. Only a random lookup ID
// lives alongside the encrypted database. Never replace an inaccessible key.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) mod secret {
    use std::io::{Read, Write};
    use std::path::Path;
    #[cfg(target_os = "linux")]
    use std::process::{Command, Stdio};

    fn random() -> std::io::Result<String> {
        let mut bytes = [0; 32];
        std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
        Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }

    fn valid(value: &str) -> bool {
        value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
    }

    #[cfg(target_os = "linux")]
    fn tool(action: &str, id: &str) -> Command {
        let mut cmd = Command::new("/usr/bin/secret-tool");
        cmd.arg(action);
        if action == "store" {
            cmd.arg("--label=Grapevine Signal database");
        }
        cmd.args(["application", "grapevine", "database", id]);
        cmd
    }

    #[cfg(target_os = "linux")]
    fn lookup(id: &str) -> std::io::Result<Option<String>> {
        let result = tool("lookup", id).output()?;
        Ok(result.status.success().then(|| String::from_utf8_lossy(&result.stdout).trim().to_owned()))
    }

    #[cfg(target_os = "linux")]
    fn store(id: &str, pass: &str) -> std::io::Result<()> {
        let mut child = tool("store", id).stdin(Stdio::piped()).spawn()?;
        let written = child.stdin.take().unwrap().write_all(pass.as_bytes());
        if !child.wait()?.success() {
            return Err(std::io::Error::other("Could not store Signal key"));
        }
        written
    }

    #[cfg(target_os = "macos")]
    const SERVICE: &str = "net.uhlix.grapevine";

    #[cfg(target_os = "macos")]
    fn lookup(id: &str) -> std::io::Result<Option<String>> {
        Ok(security_framework::passwords::get_generic_password(SERVICE, id)
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok()))
    }

    #[cfg(target_os = "macos")]
    fn store(id: &str, pass: &str) -> std::io::Result<()> {
        security_framework::passwords::set_generic_password(SERVICE, id, pass.as_bytes())
            .map_err(|_| std::io::Error::other("Could not store Signal key"))
    }

    pub fn passphrase(dir: &Path) -> Result<String, String> {
        unlock(dir).map_err(|err| format!("{err}. Unlock your desktop keyring and retry."))
    }

    fn unlock(dir: &Path) -> std::io::Result<String> {
        use std::io::Error;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        if dir == crate::data_dir(true).join("signal") {
            return random();
        }
        let path = dir.join("key-id");
        if path.try_exists()? {
            let id = std::fs::read_to_string(path)?;
            if !valid(&id) {
                return Err(Error::other("Invalid Signal key identifier"));
            }
            if let Some(pass) = lookup(&id)?.filter(|pass| valid(pass)) {
                return Ok(pass);
            }
            return Err(Error::other("Signal key unavailable"));
        }
        if dir.join("signal.db3").try_exists()? {
            return Err(Error::other("Missing Signal key identifier"));
        }
        let id = random()?;
        let pass = random()?;
        store(&id, &pass)?;
        std::fs::File::create_new(path)?.write_all(id.as_bytes())?;
        Ok(pass)
    }

    pub fn forget(dir: &Path) {
        if let Ok(id) = std::fs::read_to_string(dir.join("key-id")) {
            if valid(&id) {
                #[cfg(target_os = "macos")]
                let _ = security_framework::passwords::delete_generic_password(SERVICE, &id);
                #[cfg(target_os = "linux")]
                let _ = tool("clear", &id).spawn().map(|mut child| {
                    std::thread::spawn(move || child.wait());
                });
            }
        }
    }

    #[test]
    fn missing_key_never_replaces_existing_database() {
        let dir = std::env::temp_dir().join(random().unwrap());
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("signal.db3"), b"existing").unwrap();
        assert!(unlock(&dir).is_err());
        assert!(!dir.join("key-id").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
