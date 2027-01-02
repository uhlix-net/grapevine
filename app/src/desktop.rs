//! Shared native desktop UI for Google Messages and Signal.

mod newchat;
mod setup;
mod updates;
use newchat::Picker;
use setup::Setup;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, FontFamily, FontId, Pos2, Rect, Sense, Vec2};
#[cfg(target_os = "linux")]
use crate::linux::{self as capture, WebView, PageLoadEvent};
#[cfg(windows)]
use crate::cdp;
#[cfg(any(windows, target_os = "macos"))]
use crate::capture;
#[cfg(any(windows, target_os = "macos"))]
use wry::dpi::{PhysicalPosition, PhysicalSize};
#[cfg(any(windows, target_os = "macos"))]
use wry::{NewWindowResponse, PageLoadEvent, PermissionKind, PermissionResponse, WebContext, WebView, WebViewBuilder};

use crate::combined::{self, ChatFilter, GoogleChat, GoogleConv, GoogleItem, Row, Source};
use crate::files::{FileRef, State as FileState};
use crate::linkpreview::{self, Card, Previews, Shown};
use crate::protocols::{self, BadgeShape, Enabled};
use crate::signal::{self, Command, Link, QuoteRef, SignalHandle};
use crate::theme::{self, Palette};
use crate::{parse_unread, shell, Args, SettingsTab, APP_NAME, STATUS_SCRIPT, ZOOM_STEPS};

const GREEN: Color32 = Color32::from_rgb(30, 142, 62);
const AMBER: Color32 = Color32::from_rgb(242, 153, 0);
const RED: Color32 = Color32::from_rgb(217, 48, 37);

pub(crate) static BOLD_FONT: AtomicBool = AtomicBool::new(false);

/// The emoji picker's choices, by group.
const EMOJI: &[(&str, &str)] = &[
    ("Smileys", "😀 😃 😄 😁 😆 😅 😂 🤣 😊 😇 🙂 🙃 😉 😌 😍 🥰 😘 😗 😋 😛 😜 🤪 😝 🤗 🤭 🤫 🤔 🤐 😐 😑 😶 😏 😒 🙄 😬 😴 😷 🤒 🤕 🤢 🥵 🥶 😵 🤯 🥳 😎 🤓 😕 😟 🙁 😮 😯 😲 😳 🥺 😦 😧 😨 😰 😥 😢 😭 😱 😖 😣 😞 😓 😩 😫 🥱 😤 😡 😠 🤬 😈 💀 💩 🤡 👻 👽 🤖"),
    ("People", "👍 👎 👌 🤌 ✌️ 🤞 🤟 🤘 🤙 👈 👉 👆 👇 ☝️ ✋ 🤚 🖐️ 🖖 👋 👏 🙌 👐 🤲 🤝 🙏 💪 🦾 👀 👁️ 🧠 🫶 🙋 🙆 🙅 🤷 🤦 🙇 💃 🕺 👶 🧒 👦 👧 🧑 👨 👩 🧓 👴 👵"),
    ("Hearts", "❤️ 🧡 💛 💚 💙 💜 🖤 🤍 🤎 💔 ❣️ 💕 💞 💓 💗 💖 💘 💝 💯 ✨ ⭐ 🌟 💫 🔥 💥 💢 💦 💨 🎉 🎊 ✅ ❌ ❓ ❗ ⚠️ 💤"),
    ("Nature", "🐶 🐱 🐭 🐹 🐰 🦊 🐻 🐼 🐨 🐯 🦁 🐮 🐷 🐸 🐵 🐔 🐧 🐦 🦆 🦉 🐴 🦄 🐝 🦋 🐢 🐍 🐙 🐬 🐳 🐟 🌸 🌹 🌻 🌼 🌷 🌱 🌲 🌳 🌴 🍀 🍁 🌈 ☀️ 🌤️ ⛅ 🌧️ ⛈️ ❄️ ☃️ 🌙"),
    ("Food", "🍎 🍊 🍋 🍌 🍉 🍇 🍓 🍒 🍑 🥭 🍍 🥥 🥑 🍅 🥕 🌽 🌶️ 🥦 🍞 🧀 🥚 🥓 🍔 🍟 🍕 🌭 🌮 🌯 🥗 🍝 🍜 🍣 🍱 🍩 🍪 🎂 🍰 🧁 🍫 🍬 🍿 ☕ 🍵 🥤 🍺 🍻 🥂 🍷 🍸"),
    ("Activities", "⚽ 🏀 🏈 ⚾ 🎾 🏐 🏓 🎳 ⛳ 🎣 🎿 🏂 🏋️ 🚴 🏊 🎮 🎲 🧩 🎯 🎨 🎬 🎤 🎧 🎸 🎹 🎁 🎈 🏆 🥇 🚗 🚕 🚌 🚲 ✈️ 🚀 🚢 🏠 🏖️ 🏔️ 🗽 🗺️ ⏰ 📱 💻 📷 📞 💡 💰 💳 📅 📌 ✏️ 📚 🔑 🛒"),
];

/// One tap reactions on a Signal message.
const QUICK_REACTIONS: &[&str] = &["❤️", "👍", "👎", "😂", "😮", "😢", "🙏"];
/// The ones Google Messages offers.
const GOOGLE_REACTIONS: &[&str] = &["👍", "❤️", "😂", "😮", "😢", "😡"];

#[cfg(any(windows, target_os = "macos"))]
fn web_bounds(px: [i32; 4]) -> wry::Rect {
    wry::Rect {
        position: PhysicalPosition::new(px[0], px[1]).into(),
        size: PhysicalSize::new(px[2] as u32, px[3] as u32).into(),
    }
}

#[cfg(target_os = "linux")]
fn web_bounds(px: [i32; 4]) -> [i32; 4] { px }

/// A real left click at a point of the web view (in its own points). It goes straight to the
/// view, which works while the page is out of sight.
#[cfg(target_os = "macos")]
fn mac_click(webview: &WebView, x: f64, y: f64) {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
    use objc2_foundation::{NSPoint, NSProcessInfo};
    use wry::WebViewExtMacOS;
    let view = webview.webview();
    let Some(window) = view.window() else { return };
    let y = if view.isFlipped() { y } else { view.bounds().size.height - y };
    let at = view.convertPoint_toView(NSPoint::new(x, y), None);
    for (kind, pressure) in [(NSEventType::LeftMouseDown, 1.0), (NSEventType::LeftMouseUp, 0.0)] {
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, at, NSEventModifierFlags::empty(), NSProcessInfo::processInfo().systemUptime(),
            window.windowNumber(), None, 0, 1, pressure,
        );
        let Some(event) = event else { return };
        if kind == NSEventType::LeftMouseDown {
            view.mouseDown(&event);
        } else {
            view.mouseUp(&event);
        }
    }
}

/// A chat-menu action being run on Google's page.
struct PageAction {
    key: String,
    act: &'static str,
    started: Instant,
    /// Where the person was, to return there once Google's question is answered.
    back: View,
    asking: bool,
    /// Google's question, while the app is asking it.
    prompt: Option<combined::GooglePrompt>,
}

fn bold() -> FontFamily {
    if BOLD_FONT.load(Ordering::Relaxed) {
        FontFamily::Name("bold".into())
    } else {
        FontFamily::Proportional
    }
}

/// State the web view's callbacks share with the window.
#[derive(Default)]
struct Shared {
    loading: bool,
    loaded_once: bool,
    loaded_at: Option<Instant>,
    /// How many times a page finished loading (the page forgets the app's settings each time).
    loads: u32,
    page_title: String,
    url: String,
    /// The page reports its conversation list is showing (signed in and paired).
    connected: bool,
    inbox_present: bool,
    /// How many reports the page has sent (for the screenshot check's log).
    reports: u32,
    /// The conversations the page lists.
    google_chats: Vec<GoogleChat>,
    edited_chats: std::collections::HashSet<String>,
    /// Messages is active on another computer (the page offers "Use here").
    elsewhere: bool,
    /// The open Messages chat got a message (it's marked read at once, so no unread count shows it).
    new_in_open: bool,
    /// How the last chat-menu action on the page went: (worked, action, menu text or reason).
    action_result: Option<(String, String, String)>,
    /// A question that action raised, for the app to ask.
    action_prompt: Option<combined::GooglePrompt>,
    /// Why the last Google reaction wasn't added.
    react_failed: Option<String>,
    /// Google's archived chats, as last read from the page.
    google_archived: Option<Vec<GoogleChat>>,
    /// Why the last reading failed.
    archive_why: String,
    /// How unarchiving an archived chat went: (state, its inbox id or the reason).
    archive_opened: Option<(String, String)>,
    /// Contacts listed on Google's new-chat screen.
    contacts: Vec<newchat::Contact>,
    /// A chat started there: its ID, or empty when it couldn't be.
    new_chat: Option<String>,
    /// Where the page wants a real click to start it.
    new_chat_click: Option<(f64, f64)>,
    /// How starting a Google group went: its chat id and whether the name was taken, or why not.
    new_group: Option<Result<(String, bool), String>>,
    /// Whether the last reading of them worked, until the app has seen it.
    archive_result: Option<bool>,
    /// The page has hidden its own chat list (or has none to hide) since it last loaded.
    list_ready: bool,
    /// When the page last started loading.
    load_started: Option<Instant>,
    /// The conversation open on the page, as last reported (with when it arrived).
    google_conv: Option<(GoogleConv, Instant)>,
    /// How the last text sent through the page went: (worked, reason when it didn't).
    send_result: Option<(bool, String)>,
    /// Where the page asks for a real click (CSS pixels), while sending.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    click_at: Option<(f64, f64)>,
    photo_result: Option<(u64, bool, String)>,
    /// A full-size picture the page sent back: (viewer token, base64).
    full_photo: Option<(u64, String)>,
    /// Real typing couldn't be used for the last text: send it the old way (`true` when the
    /// page's Reply is already open for it).
    send_fallback: Option<bool>,
}

/// The longest the page stays out of sight while it hides its list, so it never stays blank.
const LIST_READY_WAIT: Duration = Duration::from_secs(4);

/// An entry of a chat's options menu.
#[derive(Clone, Copy)]
enum RowAction {
    /// Run this entry of the conversation's own menu on the Google Messages page.
    Google(&'static str),
    /// Press Unarchive on the chat's row in Google's archived list.
    GoogleUnarchive,
    /// Show the chat in Google Messages' own page.
    GooglePage,
    SignalDelete,
    SignalArchive(bool),
    SignalMute(bool),
    SignalUnread(bool),
}

/// What was done to a message bubble.
enum BubbleAction {
    React(String),
    Reply,
    Edit,
    /// Download a file and open it.
    Save(FileRef),
}

/// The message a reply being written quotes.
#[derive(Clone)]
struct Reply {
    /// The chat it belongs to.
    view: View,
    who: String,
    text: String,
    /// Signal: the message's time and author (Signal's way of naming a message).
    target_ms: u64,
    author: String,
    /// Google: the page's name for the message, and how many messages come after it.
    key: String,
    from_end: usize,
}

/// What the right side shows.
#[derive(Clone, PartialEq)]
enum View {
    /// The Google Messages page itself: signing in and pairing, "Full Messages page", starting
    /// a new chat, or a chat the app couldn't read.
    Web,
    /// Signed in with no chat picked yet.
    Home,
    /// A Google Messages chat, drawn natively (read from the page, which stays out of sight).
    GoogleChat(String),
    /// A Signal chat, drawn natively.
    SignalChat(String),
    /// Connecting (or disconnecting) Signal.
    SignalSetup,
}

struct ImageDraft {
    chat: View,
    file: Arc<crate::photo::ClipboardImage>,
    thumbnail: egui::TextureHandle,
    sending: Option<(u64, Instant)>,
}

struct DeskApp {
    shared: Arc<Mutex<Shared>>,
    #[cfg(any(windows, target_os = "macos"))]
    web_context: WebContext,
    sample_chats: bool,
    webview: Option<WebView>,
    webview_error: Option<String>,
    last_bounds: Option<[i32; 4]>,
    /// Where the page is: 0 hidden, 1 showing in the main area, 2 running out of sight.
    web_mode: u8,
    zoom_index: usize,
    unread: u32,
    window_title: String,
    was_focused: bool,
    /// When "Use here" was last pressed.
    use_here_asked: Option<Instant>,
    /// A message arrived while the window was away, and whether the taskbar is blinking for it.
    new_while_away: bool,
    blinking: bool,
    /// The newest incoming message of each chat already reported as read.
    read_told: std::collections::HashMap<String, u64>,
    signal: SignalHandle,
    signal_incoming: u64,
    view: View,
    filter: String,
    chat_filter: ChatFilter,
    compact: bool,
    /// How large the interface is drawn, in percent.
    ui_scale: u16,
    compose: String,
    image_draft: Option<ImageDraft>,
    photo_token: u64,
    focus_compose: bool,
    confirm_unlink: bool,
    /// What the page was last told about hiding its own list: (hide, page load number).
    hide_sent: Option<(bool, u32)>,
    /// The person asked to see Google's full page, its own chat list included.
    page_list_shown: bool,
    /// Settings > Display: offer archived chats at the end of the list.
    show_archived_chats: bool,
    /// That section is open.
    show_archived: bool,
    /// Google's archived chats are wanted, are being read since then, or couldn't be.
    archive_wanted: bool,
    archive_reading: Option<Instant>,
    archive_failed: bool,
    /// The archived chat being unarchived, and whether to open it then.
    archive_chosen: Option<Row>,
    archive_then_open: bool,
    /// An archived chat that was clicked: asking before it is unarchived to be read.
    confirm_unarchive: Option<Row>,
    drawn: Option<(View, bool)>,
    google_action: Option<PageAction>,
    picker: Option<Picker>,
    /// The name of the person just chosen, and the Google chat started with them.
    picked_name: Option<String>,
    new_chat_id: Option<(String, String)>,
    /// Recently shown chats' messages, drawn while a chat is being read again.
    signal_seen: Vec<(String, Vec<signal::Message>)>,
    google_seen: Vec<combined::GoogleConv>,
    /// A short note at the top of the list (how a chat action went), with when it was set.
    list_notice: Option<(String, Instant)>,
    /// A Signal chat waiting for "Delete" to be confirmed: (key, name).
    editing: Option<(String, u64, String, String)>,
    confirm_delete: Option<(String, String)>,
    /// `--sample-chats`: open the first row's menu once, so the check picture shows it.
    open_sample_menu: bool,
    /// The chosen colour theme (an index into theme::THEMES).
    theme: usize,
    // Reassert native decorations after startup, activation and OS appearance changes.
    frame_theme: Option<(bool, bool, Option<egui::Theme>)>,
    /// The page's light/dark setting last sent to the web view.
    web_theme_sent: Option<bool>,
    qr: Option<(String, egui::TextureHandle)>,
    /// `--signal-link-check`: wait for Signal's linking code before taking the picture.
    link_check: bool,
    /// The person asked to see Google's page (new chat, a menu action, the status button), so
    /// it isn't swapped for the app's own screen once signed in.
    web_requested: bool,
    /// When the open Google chat was picked.
    google_opened: Option<Instant>,
    /// A note under the Google chat's message box (a text that couldn't be sent).
    google_notice: Option<String>,
    /// A text handed to the page that hasn't been confirmed yet, and when.
    google_sending: Option<(String, Instant)>,
    /// The text being sent, the old way (page script events): (as sent, without opening Reply).
    google_fallback: Option<(String, String)>,
    /// `--sample-google`: the made-up Google chat counts as readable.
    sample_google: bool,
    /// Which chat services are turned on (Settings).
    enabled: Enabled,
    setup: Option<Setup>,
    settings_tab: Option<SettingsTab>,
    updater: crate::update::Updater,
    /// The update prompt may show (until "Later", or the Updates tab takes over).
    update_prompt: bool,
    /// Closing to let an installed update start.
    closing: bool,
    /// A service whose "Start over" is waiting to be confirmed.
    confirm_reset: Option<Source>,
    /// A Signal worker that was asked to stop, and whether its data is forgotten once it has.
    signal_stopping: Option<(SignalHandle, bool)>,
    /// The message the reply being written quotes.
    reply_to: Option<Reply>,
    /// A Google reply handed to the page: kept so a refusal can say why.
    google_replying: bool,
    /// Link previews fetched in this run.
    previews: Previews,
    /// The picture open large, if any.
    viewer: Option<crate::photo::Viewer>,
    viewer_token: u64,
    /// The link in the message box and since when it's been there (its preview is fetched once
    /// it's been left alone a moment, so half-typed links aren't).
    compose_link: Option<(String, Instant)>,
    /// A link whose preview was closed in the message box (it's sent without one).
    link_dismissed: Option<String>,
    ctx: egui::Context,
    // --screenshot support
    screenshot: Option<PathBuf>,
    start_url: String,
    frames: u32,
    started: Instant,
}

impl DeskApp {
    fn new(ctx: &egui::Context, args: Args) -> Self {
        let Args { screenshot, start_url, sample_chats, signal_link_check, theme: theme_arg, ui_scale: scale_arg, sample_elsewhere, show_archived: show_archived_arg, sample_google, show_photo, settings_tab, show_setup, show_new_chat, show_contacts } =
            args;
        let sample_google = sample_google && sample_chats;
        let sample_elsewhere = sample_elsewhere && sample_chats;
        let show_archived_arg = show_archived_arg && sample_chats;
        // Inspect the profile before a service creates files. Screenshot checks never change it.
        let fresh = !sample_chats && settings_tab.is_none() && start_url == crate::HOME_URL
            && if screenshot.is_some() { show_setup && !signal_link_check } else { protocols::first_run(&crate::app_folder()) };
        let enabled = if fresh {
            let off = Enabled::none();
            if screenshot.is_none() {
                // Start only the service the user selects on a new profile.
                let _ = std::fs::create_dir_all(crate::app_folder());
                off.save_to(&protocols::settings_file());
            }
            off
        } else if screenshot.is_some() {
            Enabled::default()
        } else {
            Enabled::load_from(&protocols::settings_file())
        };
        // Checks use the theme they're given (or System) and never change the saved choice.
        let theme_choice = match theme_arg.as_deref().and_then(theme::index_of) {
            Some(i) => i,
            None if screenshot.is_some() => theme::SYSTEM,
            None => theme::load(),
        };
        // egui normally forwards the preference, but X11 maps SystemDefault to
        // dark even when the resolved application palette is light.
        ctx.options_mut(|o| o.sync_window_theme = false);
        theme::apply(ctx, theme_choice);
        // Settings > Display is the one place the size is chosen (not Ctrl with + and -).
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let ui_scale = scale_arg.unwrap_or_else(|| if screenshot.is_some() { 100 } else { theme::load_scale() });
        theme::scale(ctx, ui_scale);
        let link_check = signal_link_check && screenshot.is_some() && !sample_chats;
        // Checks use a throwaway Signal folder (nothing is linked or sent there); the made-up
        // sample list doesn't start Signal at all.
        let signal = if sample_chats {
            SignalHandle::off()
        } else if !enabled.is_on(Source::Signal) {
            SignalHandle::idle(Link::Disabled)
        } else if screenshot.is_some() && !link_check {
            SignalHandle::off()
        } else if link_check {
            SignalHandle::start(crate::data_dir(true).join("signal"), ctx.clone())
        } else {
            SignalHandle::start(signal_dir(), ctx.clone())
        };
        let shared =
            Arc::new(Mutex::new(Shared { loading: true, load_started: Some(Instant::now()), ..Default::default() }));
        let setup = if fresh {
            Some(Setup::Choose)
        } else if screenshot.is_none() && !sample_chats && settings_tab.is_none() && start_url == crate::HOME_URL {
            Some(Setup::Checking)
        } else {
            None
        };
        let updater = crate::update::Updater::new(ctx);
        // Checks and samples stay offline.
        if screenshot.is_none() && !sample_chats && settings_tab.is_none() {
            crate::update::tidy();
            updater.check();
        }
        let mut view = if setup.is_none() && enabled.is_on(Source::Messages) { View::Web } else { View::Home };
        // Checks never go online for previews.
        let previews = Previews::new(ctx, screenshot.is_some());
        let mut compose = String::new();
        if sample_chats {
            view = fill_samples(ctx, &shared, &signal, sample_google, &previews);
            shared.lock().unwrap().elsewhere = sample_elsewhere;
            if show_archived_arg {
                shared.lock().unwrap().google_archived = Some(vec![GoogleChat {
                    id: "sample-archived".into(), name: "Old landlord".into(),
                    snippet: "Thanks for the keys".into(), time: "Dec 3".into(), unread: false,
                }]);
            }
            if show_photo {
                let photo = crate::photo::Photo::new(b"sample-large");
                photo.show(ctx, sample_picture([145, 195, 235], [250, 197, 135], [60, 105, 78]));
                ctx.data_mut(|d| d.insert_temp(open_photo_id(), photo));
            }
            if sample_google {
                // The sample Google chat shows a link being written, with its preview.
                compose = format!("Here's the parking info: {SAMPLE_LINK_2}");
            }
        }
        let mut picker = (sample_chats && show_new_chat).then_some(Picker::Platform);
        if sample_chats && show_contacts {
            let people = [("Alex Rivera", "+1 555 0101"), ("Dentist office", "+1 555 0142"), ("Jordan", "+1 555 0177")];
            let list: Vec<newchat::Contact> = people.iter().map(|(n, p)| (format!("c:{n}"), (*n).into(), (*p).into())).collect();
            signal.lock().contacts = list.clone();
            shared.lock().unwrap().contacts = list.into_iter().map(|(_, n, p)| (String::new(), n, p)).collect();
            picker = Some(Picker::Contacts {
                source: if sample_google { Source::Messages } else { Source::Signal },
                query: String::new(), asked: Instant::now(), opened: Instant::now(), starting: false,
                                group: None,
            });
        }
        if link_check {
            // Only ever in the throwaway check folder: linking first clears that folder's
            // Signal registration.
            signal.send(Command::Link);
            view = View::SignalSetup;
        }
        Self {
            shared,
            #[cfg(any(windows, target_os = "macos"))]
            web_context: WebContext::new(Some(crate::data_dir(screenshot.is_some()))),
            sample_chats,
            webview: None,
            webview_error: None,
            last_bounds: None,
            web_mode: 0,
            zoom_index: 4,
            unread: 0,
            window_title: APP_NAME.to_owned(),
            was_focused: false,
            use_here_asked: None,
            new_while_away: false,
            blinking: false,
            read_told: Default::default(),
            signal,
            signal_incoming: 0,
            view,
            filter: String::new(),
            chat_filter: ChatFilter::All,
            compact: screenshot.is_none() && theme::compact(),
            ui_scale,
            compose,
            image_draft: None,
            photo_token: 0,
            focus_compose: false,
            confirm_unlink: false,
            hide_sent: None,
            page_list_shown: false,
            show_archived_chats: if sample_chats { show_archived_arg } else { theme::load_show_archived() },
            show_archived: show_archived_arg,
            archive_wanted: false,
            archive_reading: None,
            archive_failed: false,
            archive_chosen: None,
            archive_then_open: false,
            confirm_unarchive: None,
            drawn: None,
            google_action: None,
            picker,
            picked_name: None,
            new_chat_id: None,
            signal_seen: Vec::new(),
            google_seen: Vec::new(),
            list_notice: None,
            editing: None,
            confirm_delete: None,
            open_sample_menu: sample_chats && !sample_google,
            theme: theme_choice,
            frame_theme: None,
            web_theme_sent: None,
            qr: None,
            link_check,
            web_requested: false,
            google_opened: sample_google.then(Instant::now),
            google_notice: None,
            google_sending: None,
            google_fallback: None,
            sample_google,
            enabled,
            setup,
            settings_tab,
            updater,
            update_prompt: true,
            closing: false,
            confirm_reset: None,
            signal_stopping: None,
            // The sample Signal chat shows a reply being written, for the check picture.
            reply_to: (sample_chats && !sample_google).then(|| Reply {
                view: View::SignalChat("c:sample-1".into()),
                who: "Alex Rivera".into(),
                text: "Great. Are we still on for Saturday?".into(),
                target_ms: 0,
                author: String::new(),
                key: String::new(),
                from_end: 0,
            }),
            google_replying: false,
            previews,
            viewer: None,
            viewer_token: 0,
            compose_link: None,
            link_dismissed: None,
            ctx: ctx.clone(),
            screenshot,
            start_url,
            frames: 0,
            started: Instant::now(),
        }
    }

    fn create_webview(&mut self, frame: &eframe::Frame, ctx: &egui::Context, px: [i32; 4]) {
        let dark = self.palette(ctx).dark;
        #[cfg(any(windows, target_os = "macos"))]
        let bg = if dark { (32, 33, 36, 255) } else { (255, 255, 255, 255) };

        let s_load = self.shared.clone();
        let c_load = ctx.clone();
        let s_title = self.shared.clone();
        let s_ipc = self.shared.clone();
        let c_ipc = ctx.clone();
        let c_title = ctx.clone();

        let start_url = self.start_url.clone();
        let ipc = move |body: &str| {
            if let Some(rest) = body.strip_prefix("status|") {
                let (flag, url) = rest.split_once('|').unwrap_or((rest, ""));
                if let Ok(mut s) = s_ipc.lock() {
                    s.inbox_present = flag == "2";
                    s.connected = s.inbox_present || flag == "1";
                    s.reports += 1;
                    s.loading = false;
                    s.loaded_once = true;
                    if !url.is_empty() {
                        s.url = url.to_owned();
                    }
                }
                c_ipc.request_repaint();
            } else if let Some(flag) = body.strip_prefix("elsewhere|") {
                s_ipc.lock().unwrap().elsewhere = flag == "1";
                c_ipc.request_repaint();
            } else if let Some(rest) = body.strip_prefix("contacts|") {
                if let Ok(mut s) = s_ipc.lock() {
                    s.contacts = newchat::parse_contacts(rest);
                }
                c_ipc.request_repaint();
            } else if let Some(at) = body.strip_prefix("newclick|") {
                if let Some((Ok(x), Ok(y))) = at.split_once(',').map(|(x, y)| (x.parse(), y.parse())) {
                    s_ipc.lock().unwrap().new_chat_click = Some((x, y));
                    c_ipc.request_repaint();
                }
            } else if let Some(rest) = body.strip_prefix("newchat|") {
                if let Ok(mut s) = s_ipc.lock() {
                    s.new_chat = Some(rest.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect());
                }
                c_ipc.request_repaint();
            } else if let Some(rest) = body.strip_prefix("group|") {
                if let Ok(mut s) = s_ipc.lock() {
                    s.new_group = Some(newchat::parse_group_result(rest));
                }
                c_ipc.request_repaint();
            } else if let Some(rest) = body.strip_prefix("archiveopen|") {
                let (state, detail) = rest.split_once('|').unwrap_or((rest, ""));
                if let Ok(mut s) = s_ipc.lock() {
                    s.archive_opened = Some((state.to_owned(), detail.chars().take(120).collect()));
                }
                c_ipc.request_repaint();
            } else if let Some(layout) = body.strip_prefix("archivelayout|") {
                let _ = std::fs::write(crate::app_folder().join("archive-layout.txt"), layout);
            } else if let Some(layout) = body.strip_prefix("dump|") {
                // Tag, class and attribute names only: no names, numbers or messages.
                let _ = std::fs::write(crate::app_folder().join("newchat-layout.txt"), layout);
            } else if let Some(rest) = body.strip_prefix("chats|") {
                if let Ok(mut s) = s_ipc.lock() {
                    // The new-chat screen lists no conversations; keep the ones known.
                    let empty_elsewhere = rest.is_empty() && s.url.contains("/conversations/new");
                    if !empty_elsewhere {
                        s.google_chats = combined::parse_google_report(rest);
                    }
                }
                c_ipc.request_repaint();
            } else if let Some(rest) = body.strip_prefix("msgs|") {
                if let Some(mut conv) = combined::parse_google_messages(rest) {
                    if let Ok(mut s) = s_ipc.lock() {
                        if s.google_conv.as_ref().is_some_and(|(prev, _)| combined::has_edit(prev, &conv)) {
                            s.edited_chats.insert(conv.id.clone());
                        }
                        if s.google_conv.as_ref().is_some_and(|(prev, _)| combined::has_new_incoming(prev, &conv)) {
                            s.new_in_open = true;
                        }
                        crate::photo::google(&c_ipc, &mut conv, s.google_conv.as_ref().map(|(c, _)| c));
                        s.google_conv = Some((conv, Instant::now()));
                    }
                }
                c_ipc.request_repaint();
            } else if let Some(rest) = body.strip_prefix("photo|") {
                let mut fields = rest.splitn(3, '|');
                if let Some(token) = fields.next().and_then(|s| s.parse::<u64>().ok()) {
                    let ok = fields.next() == Some("ok");
                    let why = fields.next().unwrap_or_default().chars().take(200).collect();
                    s_ipc.lock().unwrap().photo_result = Some((token, ok, why));
                    c_ipc.request_repaint();
                }
            } else if let Some(rest) = body.strip_prefix("full|") {
                if let Some((token, data)) = rest.split_once('|') {
                    if let (Ok(token), true, Ok(mut s)) = (token.parse(), data.len() <= 8 << 20, s_ipc.lock()) {
                        s.full_photo = Some((token, data.to_owned()));
                    }
                    c_ipc.request_repaint();
                }
            } else if let Some(_at) = body.strip_prefix("click|") {
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                if let Some((x, y)) = _at.split_once(',') {
                    if let (Ok(x), Ok(y), Ok(mut s)) = (x.parse(), y.parse(), s_ipc.lock()) {
                        s.click_at = Some((x, y));
                    }
                    c_ipc.request_repaint();
                }
            } else if let Some(rest) = body.strip_prefix("send|") {
                let (flag, why) = rest.split_once('|').unwrap_or((rest, ""));
                if let Ok(mut s) = s_ipc.lock() {
                    s.send_result = Some((flag == "ok", why.chars().take(300).collect()));
                }
                c_ipc.request_repaint();
            } else if body.starts_with("listready|") {
                if let Ok(mut s) = s_ipc.lock() {
                    s.list_ready = true;
                }
                c_ipc.request_repaint();
            } else if let Some(rest) = body.strip_prefix("archivelist|") {
                let (state, rows) = rest.split_once('|').unwrap_or((rest, ""));
                if let Ok(mut s) = s_ipc.lock() {
                    s.archive_why = if state == "ok" { String::new() } else { rows.chars().take(80).collect() };
                    if state == "ok" {
                        s.google_archived = Some(combined::parse_google_report(rows));
                    }
                    s.archive_result = Some(state == "ok");
                }
                c_ipc.request_repaint();
            } else if let Some(why) = body.strip_prefix("react|fail|") {
                if let Ok(mut s) = s_ipc.lock() {
                    s.react_failed = Some(why.chars().take(160).collect());
                }
                c_ipc.request_repaint();
            } else if let Some(layout) = body.strip_prefix("dialoglayout|") {
                let _ = std::fs::write(crate::app_folder().join("dialog-layout.txt"), layout);
            } else if let Some(rest) = body.strip_prefix("dialog|") {
                if let Ok(mut s) = s_ipc.lock() {
                    s.action_prompt = combined::parse_google_prompt(rest);
                }
                c_ipc.request_repaint();
            } else if let Some(rest) = body.strip_prefix("action|") {
                let mut parts = rest.splitn(3, '|');
                let state = parts.next().unwrap_or("").to_owned();
                let act = parts.next().unwrap_or("").to_owned();
                let text: String = parts.next().unwrap_or("").chars().take(120).collect();
                if let Ok(mut s) = s_ipc.lock() {
                    s.action_result = Some((state, act, text));
                }
                c_ipc.request_repaint();
            }
        };
        let load = move |event, url: String| {
            if let Ok(mut s) = s_load.lock() {
                match event {
                    PageLoadEvent::Started => {
                        s.loading = true;
                        s.inbox_present = false;
                        // A fresh page: keep it out of sight until its list is hidden again.
                        s.list_ready = false;
                        s.load_started = Some(Instant::now());
                    }
                    PageLoadEvent::Finished => {
                        s.loading = false;
                        s.loaded_once = true;
                        s.loaded_at = Some(Instant::now());
                        s.loads += 1;
                    }
                }
                s.url = url;
            }
            c_load.request_repaint();
        };
        let title_changed = move |title: String| {
            if let Ok(mut s) = s_title.lock() {
                s.page_title = title;
            }
            c_title.request_repaint();
        };
        #[cfg(target_os = "linux")]
        let result = WebView::new(frame, px, crate::data_dir(self.screenshot.is_some()), &start_url,
            dark, &format!("window.__grapevineLinuxClick = true;\n{STATUS_SCRIPT}"), ipc, load, title_changed);
        #[cfg(any(windows, target_os = "macos"))]
        let result = {
            #[cfg(windows)]
            use wry::WebViewBuilderExtWindows;
            let builder = WebViewBuilder::new_with_web_context(&mut self.web_context)
                .with_url(start_url)
                .with_bounds(web_bounds(px))
                // Shown once the page has hidden its own chat list (see `page_ready`).
                .with_visible(false)
                .with_background_color(bg)
                .with_focused(false)
                .with_clipboard(true)
                .with_devtools(false)
                // A tiny watcher inside the page reports whether the conversation list is showing
                // and which conversations it lists; Google Messages switches screens without
                // reloading, so the address alone can't be trusted.
                .with_initialization_script(if cfg!(target_os = "macos") {
                    format!("window.__grapevineNativeClick = true;\n{STATUS_SCRIPT}")
                } else {
                    STATUS_SCRIPT.to_owned()
                })
                .with_ipc_handler(move |req| ipc(req.body()))
                .with_on_page_load_handler(load)
                .with_document_title_changed_handler(title_changed)
                // Links in conversations open in the person's normal browser, not inside the app.
                .with_new_window_req_handler(|url, _features| {
                    shell::open_in_browser(&url);
                    NewWindowResponse::Deny
                })
                // Desktop notifications for new messages; nothing else is pre-approved.
                .with_permission_handler(|kind| match kind {
                    PermissionKind::Notifications | PermissionKind::Autoplay => PermissionResponse::Allow,
                    _ => PermissionResponse::Default,
                });

            // The page spends most of its time out of sight now (its chats are drawn by the
            // app), so keep its timers and updates at full speed while it's hidden. wry's own
            // default switches are kept alongside.
            #[cfg(windows)]
            let builder = builder.with_additional_browser_args(
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion,IntensiveWakeUpThrottling \
                 --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows",
            );
            // The same for WebKit (macOS 14 and later). Google expects a Safari browser, and a
            // check run must not touch the person's pairing.
            #[cfg(target_os = "macos")]
            let builder = builder
                .with_background_throttling(wry::BackgroundThrottlingPolicy::Disabled)
                .with_user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15")
                .with_incognito(self.screenshot.is_some());

            builder.build_as_child(frame)
        };
        match result {
            Ok(webview) => {
                self.web_mode = 0;
                #[cfg(windows)]
                if self.screenshot.is_some() {
                    // The check run says whether real typing's channel answers.
                    use wry::WebViewExtWindows;
                    cdp::plumbing_check(&webview.webview());
                }
                self.webview = Some(webview);
            }
            Err(err) => self.webview_error = Some(err.to_string()),
        }
    }

    fn zoom(&self) -> f64 {
        ZOOM_STEPS[self.zoom_index]
    }

    fn set_zoom(&mut self, index: usize) {
        self.zoom_index = index.min(ZOOM_STEPS.len() - 1);
        if let Some(wv) = &self.webview {
            let _ = wv.zoom(self.zoom());
        }
    }

    fn messages_connected(&self) -> bool {
        let s = self.shared.lock().unwrap();
        s.connected || s.url.contains("/conversations") || !s.google_chats.is_empty()
    }

    /// The Google conversation the page has open, if any.
    fn open_google_id(&self) -> Option<String> {
        let s = self.shared.lock().unwrap();
        let rest = s.url.split("/conversations/").nth(1)?;
        let id: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
        (!id.is_empty() && id != "new").then_some(id)
    }

    /// Shows Google's page itself (the person asked for it, or it needs to be seen).
    fn show_web(&mut self) {
        self.web_requested = true;
        if self.view != View::Web {
            self.view = View::Web;
            self.signal.send(Command::Open(None));
        }
    }

    /// Back to the signed-in start screen (or the page, while not signed in).
    fn go_home(&mut self) {
        self.web_requested = false;
        self.view = View::Home;
        self.signal.send(Command::Open(None));
    }

    fn is_on(&self, source: Source) -> bool {
        self.enabled.is_on(source)
    }

    /// Turns a chat service on or off. Off stops it and hides it with its chats; its pairing
    /// and data stay on this computer, so turning it back on carries on where it was.
    fn set_protocol(&mut self, source: Source, on: bool) {
        if self.is_on(source) == on {
            return;
        }
        self.enabled.set(source, on);
        if self.screenshot.is_none() {
            self.enabled.save_to(&protocols::settings_file());
        }
        match source {
            // Google's page is made again on the next frame when it's turned back on; its
            // sign-in stays in the web engine's folder.
            Source::Messages => self.drop_webview(),
            Source::Signal => {
                if on {
                    self.start_signal();
                } else {
                    self.stop_signal(false);
                }
            }
        }
        if self.reply_to.as_ref().is_some_and(|r| !self.view_allowed(&r.view)) {
            self.reply_to = None;
        }
        self.fix_view();
    }

    /// Forgets a service's sign-in or link so it can be set up again from scratch.
    fn reset_protocol(&mut self, source: Source) {
        self.reply_to = None;
        match source {
            Source::Messages => {
                if let Some(wv) = &self.webview {
                    let _ = wv.clear_all_browsing_data();
                    #[cfg(any(windows, target_os = "macos"))]
                    let _ = wv.load_url(crate::HOME_URL);
                }
                self.fresh_shared();
                self.page_list_shown = false;
                self.web_requested = false;
                self.view = View::Web;
                self.notice("Google Messages was reset. Pair your phone again to see your texts.");
            }
            Source::Signal => {
                if self.signal.lock().link == Link::Ready {
                    // Unlinks from the phone and clears the messages kept here.
                    self.signal.send(Command::Unlink);
                } else {
                    // Not linked (or broken): stop it, then its folder is cleared and it starts fresh.
                    self.stop_signal(true);
                }
                self.view = View::SignalSetup;
                self.notice("Signal was reset. Link it to your phone again to see your chats.");
            }
        }
    }

    fn fresh_shared(&self) {
        *self.shared.lock().unwrap() = Shared { loading: true, load_started: Some(Instant::now()), ..Default::default() };
    }

    fn drop_webview(&mut self) {
        if let Some(wv) = self.webview.take() {
            let _ = wv.focus_parent();
        }
        self.web_mode = 0;
        self.webview_error = None;
        self.last_bounds = None;
        self.hide_sent = None;
        self.web_theme_sent = None;
        self.google_sending = None;
        self.fresh_shared();
    }

    fn start_signal(&mut self) {
        // A worker still stopping keeps the database open; the next one starts once it ends.
        self.signal = if self.signal_stopping.is_some() || self.screenshot.is_some() {
            SignalHandle::idle(Link::Starting)
        } else {
            SignalHandle::start(signal_dir(), self.ctx.clone())
        };
    }

    fn stop_signal(&mut self, forget: bool) {
        let shown = if forget && self.is_on(Source::Signal) { Link::Starting } else { Link::Disabled };
        let mut old = std::mem::replace(&mut self.signal, SignalHandle::idle(shown));
        old.stop();
        match &mut self.signal_stopping {
            // Already stopping one: the new handle had no worker, so only the flag carries over.
            Some((_, f)) => *f |= forget,
            None => self.signal_stopping = Some((old, forget)),
        }
    }

    /// Once a stopped Signal worker has ended: clear its folder when starting over, and start
    /// a new one when Signal is on.
    fn poll_signal(&mut self) {
        let Some((old, forget)) = &self.signal_stopping else { return };
        if !old.finished() {
            self.ctx.request_repaint_after(Duration::from_millis(200));
            return;
        }
        let forget = *forget;
        self.signal_stopping = None;
        if forget && self.screenshot.is_none() {
            forget_signal_folder();
        }
        if self.is_on(Source::Signal) {
            self.start_signal();
        } else {
            self.signal = SignalHandle::idle(Link::Disabled);
        }
    }

    fn view_allowed(&self, view: &View) -> bool {
        match view {
            View::Web | View::GoogleChat(_) => self.is_on(Source::Messages),
            View::SignalChat(_) | View::SignalSetup => self.is_on(Source::Signal),
            View::Home => true,
        }
    }

    /// A screen that belongs to a service that's turned off goes back to the start screen.
    fn fix_view(&mut self) {
        if !self.view_allowed(&self.view) {
            self.view = View::Home;
            self.web_requested = false;
            self.page_list_shown = false;
        }
    }

    /// A service's light colour and words for the sidebar and Settings.
    fn status(&self, source: Source, blue: Color32) -> (Color32, String) {
        if !self.is_on(source) {
            return (Color32::GRAY, "off".to_owned());
        }
        match source {
            Source::Messages => {
                let (loading, loaded_once) = {
                    let s = self.shared.lock().unwrap();
                    (s.loading, s.loaded_once)
                };
                let connected = self.messages_connected();
                if self.webview_error.is_some() {
                    (RED, "web engine not available".to_owned())
                } else if loading && !loaded_once && !connected {
                    (Color32::GRAY, "connecting…".to_owned())
                } else if loading && !connected {
                    (Color32::GRAY, "loading…".to_owned())
                } else if !connected {
                    (AMBER, "sign in or pair your phone".to_owned())
                } else if self.unread > 0 {
                    (blue, format!("{} unread", self.unread))
                } else {
                    (GREEN, "connected".to_owned())
                }
            }
            Source::Signal => {
                let s = self.signal.lock();
                let unread: u32 = s.chats.iter().filter(|c| !c.muted).map(|c| c.unread).sum();
                match &s.link {
                    Link::Starting => (Color32::GRAY, "starting…".to_owned()),
                    Link::NotLinked => (AMBER, "not connected".to_owned()),
                    Link::Requesting | Link::Scan(_) | Link::Finishing => (AMBER, "linking…".to_owned()),
                    Link::Ready if s.catching_up => (Color32::GRAY, "catching up…".to_owned()),
                    Link::Ready if unread > 0 => (blue, format!("{unread} unread")),
                    Link::Ready => (GREEN, "connected".to_owned()),
                    Link::Failed(_) => (RED, "problem".to_owned()),
                    Link::Off => (Color32::GRAY, "off during checks".to_owned()),
                    Link::Disabled => (Color32::GRAY, "off".to_owned()),
                }
            }
        }
    }

    /// Where a service's status chip leads: its sign-in or connection screen.
    fn open_protocol(&mut self, source: Source) {
        match source {
            Source::Messages => {
                self.page_list_shown = true;
                self.show_web();
            }
            Source::Signal => {
                self.view = View::SignalSetup;
                self.signal.send(Command::Open(None));
            }
        }
    }

    fn open_row(&mut self, row: &Row) {
        if row.source == Source::Messages && row.key.starts_with(combined::ARCHIVED) {
            // Google's web app doesn't show a chat while it is archived.
            self.confirm_unarchive = Some(row.clone());
            return;
        }
        if self.reply_to.as_ref().is_some_and(|r| {
            r.view
                != match row.source {
                    Source::Messages => View::GoogleChat(row.key.clone()),
                    Source::Signal => View::SignalChat(row.key.clone()),
                }
        }) {
            self.reply_to = None;
        }
        match row.source {
            Source::Messages => {
                self.page_list_shown = false;
                self.web_requested = false;
                self.shared.lock().unwrap().edited_chats.remove(&row.key);
                if self.view != View::GoogleChat(row.key.clone()) {
                    self.compose.clear();
                    self.google_notice = None;
                    self.google_sending = None;
                }
                self.view = View::GoogleChat(row.key.clone());
                self.google_opened = Some(Instant::now());
                self.focus_compose = true;
                self.signal.send(Command::Open(None));
                if combined::safe_id(&row.key) {
                    if let Some(wv) = &self.webview {
                        // Open it on the page (out of sight), which then reports its messages:
                        // click the conversation there (instant), or go to its address.
                        let id = &row.key;
                        let js = format!(
                            "(()=>{{const want='{id}';\
                             const a=[...document.querySelectorAll('a[href*=\"/conversations/\"]')].find(e=>{{\
                             const m=(e.getAttribute('href')||'').match(/\\/conversations\\/([A-Za-z0-9_-]+)/);return m&&m[1]===want;}});\
                             if(a)a.click();else if(!location.pathname.endsWith('/'+want))location.href='https://messages.google.com/web/conversations/'+want;setTimeout(()=>window.__smsDeskRefresh?.(want),120);}})()"
                        );
                        let _ = wv.evaluate_script(&js);
                        // Typing goes to the app's own message box, not the page.
                        let _ = wv.focus_parent();
                    }
                }
            }
            Source::Signal => {
                // Clicking the open chat again also clears an unread mark set from its menu.
                let same = self.view == View::SignalChat(row.key.clone());
                self.web_requested = false;
                if !same {
                    self.view = View::SignalChat(row.key.clone());
                    self.compose.clear();
                }
                if !same || row.unread > 0 {
                    self.signal.send(Command::Open(Some(row.key.clone())));
                }
                self.focus_compose = true;
            }
        }
    }

    fn palette(&self, ctx: &egui::Context) -> &'static Palette {
        theme::palette(self.theme, ctx.theme() == egui::Theme::Dark)
    }

    fn set_theme(&mut self, ctx: &egui::Context, choice: usize) {
        self.theme = choice;
        theme::apply(ctx, choice);
        if self.screenshot.is_none() {
            theme::save(choice);
        }
    }

    /// Settings > Display: the theme, the interface size and the spacing.
    fn display_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        egui::Grid::new("display-settings").num_columns(2).spacing(egui::vec2(18.0, 12.0)).show(ui, |ui| {
            ui.label("Theme");
            let mut choice = self.theme;
            egui::ComboBox::from_id_salt("theme-picker")
                .selected_text(theme::THEMES[self.theme].name)
                .width(220.0)
                .height(360.0)
                .show_ui(ui, |ui| {
                    let system_dark = ui.ctx().theme() == egui::Theme::Dark;
                    for (i, t) in theme::THEMES.iter().enumerate() {
                        let p = theme::palette(i, system_dark);
                        let label = if i == theme::SYSTEM { "System (light or dark)" } else { t.name };
                        ui.horizontal(|ui| {
                            // Two swatches: the list colour and the accent.
                            let (r, _) = ui.allocate_exact_size(egui::vec2(26.0, 14.0), Sense::hover());
                            let (left, right) = r.split_left_right_at_fraction(0.5);
                            ui.painter().rect_filled(left, 0.0, p.list);
                            ui.painter().rect_filled(right, 0.0, p.accent);
                            ui.painter().rect_stroke(
                                r,
                                3.0,
                                ui.visuals().widgets.noninteractive.bg_stroke,
                                egui::StrokeKind::Inside,
                            );
                            ui.selectable_value(&mut choice, i, label);
                        });
                    }
                });
            if choice != self.theme {
                self.set_theme(ui.ctx(), choice);
            }
            ui.end_row();

            ui.label("UI scaling");
            let mut percent = self.ui_scale;
            egui::ComboBox::from_id_salt("scale-picker")
                .selected_text(format!("{percent}%"))
                .width(220.0)
                .show_ui(ui, |ui| {
                    for p in theme::SCALES {
                        ui.selectable_value(&mut percent, p, format!("{p}%"));
                    }
                });
            if percent != self.ui_scale {
                self.ui_scale = percent;
                theme::scale(ui.ctx(), percent);
                if self.screenshot.is_none() {
                    theme::save_scale(percent);
                }
            }
            ui.end_row();
        });
        ui.add_space(12.0);
        if ui.checkbox(&mut self.compact, "Compact spacing").changed() && self.screenshot.is_none() {
            theme::save_compact(self.compact);
        }
        if ui.checkbox(&mut self.show_archived_chats, "Show archived chats in the chat list").changed() {
            self.show_archived = false;
            self.archive_wanted = false;
            if self.screenshot.is_none() {
                theme::save_show_archived(self.show_archived_chats);
            }
        }
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Google Messages' own page has its own zoom buttons.").size(12.0).weak());
    }

    /// Ask the Google Messages page to be light or dark to match (it follows this when its
    /// own theme setting is "System default").
    fn sync_web_theme(&mut self, ctx: &egui::Context) {
        let dark = self.palette(ctx).dark;
        if self.web_theme_sent != Some(dark) {
            if let Some(_wv) = &self.webview {
                #[cfg(target_os = "linux")]
                _wv.set_dark(dark);
                #[cfg(windows)]
                use wry::WebViewExtWindows;
                #[cfg(windows)]
                let _ = _wv.set_theme(if dark { wry::Theme::Dark } else { wry::Theme::Light });
                self.web_theme_sent = Some(dark);
            }
        }
    }

    fn notice(&mut self, text: impl Into<String>) {
        self.list_notice = Some((text.into(), Instant::now()));
    }

    /// Google's "Start chat" lives in the page's own list, which the app hides.
    fn new_google_chat(&mut self) {
        self.show_web();
        if let Some(wv) = &self.webview {
            let _ = wv.evaluate_script(
                "(()=>{const a=document.querySelector('a[href*=\"/conversations/new\"]');\
                 if(a)a.click();else location.href='https://messages.google.com/web/conversations/new';})()",
            );
            let _ = wv.focus();
        }
    }

    fn row_action(&mut self, row: &Row, action: RowAction) {
        let key = row.key.clone();
        match action {
            RowAction::GooglePage => {
                self.open_row(row);
                self.show_web();
            }
            RowAction::GoogleUnarchive => self.unarchive(row, false),
            RowAction::Google(act) => {
                if act == "read" {
                    let mut s = self.shared.lock().unwrap();
                    if s.edited_chats.remove(&key) && !s.google_chats.iter().any(|c| c.id == key && c.unread) {
                        return;
                    }
                }
                if !combined::safe_id(&key) {
                    return;
                }
                let Some(wv) = &self.webview else { return };
                self.shared.lock().unwrap().new_chat_click = None;
                let _ = wv.evaluate_script(&format!("window.__smsDeskAction&&window.__smsDeskAction('{key}','{act}')"));
                // The page works out of sight; it is shown only if Google asks a question.
                self.google_action = Some(PageAction {
                    key, act, started: Instant::now(), back: self.view.clone(), asking: false, prompt: None,
                });
                self.notice(format!("{}…", google_action_words(act)));
            }
            RowAction::SignalDelete => self.confirm_delete = Some((key, row.name.clone())),
            RowAction::SignalArchive(on) => {
                self.signal.send(Command::Archive { key, on });
                self.notice(if on && !self.show_archived_chats {
                    "Archived on this computer. To see it, turn on archived chats in Settings > Display."
                } else if on {
                    "Archived on this computer. It comes back when a new message arrives."
                } else {
                    "Moved back to the chat list."
                });
            }
            RowAction::SignalMute(on) => {
                self.signal.send(Command::Mute { key, on });
                self.notice(if on { "Muted on this computer." } else { "Unmuted on this computer." });
            }
            RowAction::SignalUnread(on) => self.signal.send(Command::MarkUnread { key, on }),
        }
    }

    fn page_action_report(&mut self, state: &str, text: &str) {
        let Some(mut action) = self.google_action.take() else { return };
        let removes = matches!(action.act, "archive" | "block" | "trash");
        let was_open = action.back == View::GoogleChat(action.key.clone());
        // Only steer the view if the person hasn't gone somewhere else meanwhile.
        let here = self.view == View::Web || self.view == action.back;
        let open_now = self.view == View::GoogleChat(action.key.clone());
        match state {
            "ask" => {
                action.asking = true;
                action.prompt = None;
                self.google_action = Some(action);
                self.show_web();
                self.notice("Answer Google's question on its page.");
            }
            "cancelled" => self.notice("Cancelled."),
            // Google's question was answered: the chat went ("done") or stayed ("kept").
            "done" | "kept" => {
                if self.view == View::Web {
                    self.web_requested = false;
                    if state == "done" && removes && was_open {
                        self.go_home();
                    } else {
                        self.view = action.back;
                    }
                } else if state == "kept" {
                    self.notice("Google Messages still lists that chat. Check it in Google's page.");
                } else {
                    if removes && open_now {
                        self.go_home();
                    }
                    self.notice(format!("Google Messages: {text}."));
                }
            }
            "ok" => {
                if action.act == "archive" && self.show_archived {
                    self.archive_wanted = true;
                }
                if removes && open_now {
                    self.go_home();
                }
                self.notice(format!("Google Messages: {text}."));
            }
            _ if here => {
                // Don't leave the person stuck: show Google's own list so its menu can be used.
                self.page_list_shown = true;
                self.show_web();
                self.notice(format!(
                    "That couldn't be confirmed ({text}). Google's own chat list is showing now; check this chat there."
                ));
            }
            _ => self.notice(format!("Google Messages couldn't confirm that ({text}).")),
        }
    }

    /// Asks what Google's page is asking, and passes the answer back to it.
    fn google_question(&mut self, ctx: &egui::Context) {
        let Some(action) = self.google_action.as_mut() else { return };
        let Some(prompt) = action.prompt.as_mut() else { return };
        let mut choice = None;
        let modal = egui::Modal::new(egui::Id::unique("google-question")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading(if prompt.title.is_empty() { "Google Messages asks" } else { &prompt.title });
            if !prompt.text.is_empty() {
                ui.label(&prompt.text);
            }
            for (label, on) in &mut prompt.checks {
                ui.checkbox(on, label.as_str());
            }
            ui.horizontal(|ui| {
                for (i, label) in prompt.buttons.iter().enumerate() {
                    if ui.button(label).clicked() {
                        choice = Some(i as i32);
                    }
                }
            });
        });
        if choice.is_none() && modal.should_close() {
            choice = Some(-1);
        }
        let Some(choice) = choice else { return };
        let checked: Vec<&str> = prompt.checks.iter().map(|(_, on)| if *on { "true" } else { "false" }).collect();
        let script = format!("window.__smsDeskAnswer&&window.__smsDeskAnswer({choice},[{}])", checked.join(","));
        action.prompt = None;
        action.asking = false;
        action.started = Instant::now();
        self.shared.lock().unwrap().new_chat_click = None;
        if let Some(wv) = &self.webview {
            let _ = wv.evaluate_script(&script);
        }
    }

    /// Has the page open its archived list and unarchive one chat there.
    fn unarchive(&mut self, row: &Row, then_open: bool) {
        if self.archive_reading.is_some() {
            self.notice("Still reading Google's archived chats. Try again in a moment.");
            return;
        }
        let Some(wv) = &self.webview else { return };
        let _ = wv.evaluate_script(&format!(
            "window.__smsDeskUnarchive&&window.__smsDeskUnarchive({},{})",
            js_string(&row.name), js_string(&row.time_label)
        ));
        self.archive_chosen = Some(row.clone());
        self.archive_then_open = then_open;
        self.archive_reading = Some(Instant::now());
        self.notice("Unarchiving…");
    }

    fn archived_chosen(&mut self, state: &str, detail: &str) {
        self.archive_reading = None;
        let Some(mut row) = self.archive_chosen.take() else { return };
        if state != "unarchived" {
            self.notice(format!("Google's archived chats: {detail}."));
            return;
        }
        if let Some(chats) = &mut self.shared.lock().unwrap().google_archived {
            chats.retain(|c| c.name != row.name || c.time != row.time_label);
        }
        if self.archive_then_open && combined::safe_id(detail) {
            self.list_notice = None;
            row.key = detail.to_owned();
            row.archived = false;
            self.open_row(&row);
        } else {
            self.notice("Moved back to the chat list.");
        }
    }

    /// Reads Google's archived chats when wanted (the page, out of sight, opens its own list
    /// and reports it), and takes the answers about one of them.
    fn sync_archive(&mut self, ctx: &egui::Context) {
        let (result, opened) = {
            let mut s = self.shared.lock().unwrap();
            (s.archive_result.take(), s.archive_opened.take())
        };
        if let Some(started) = self.archive_reading {
            if let Some((state, detail)) = opened {
                self.archived_chosen(&state, &detail);
            } else if result.is_some() || started.elapsed() > Duration::from_secs(30) {
                self.archive_reading = None;
                if self.archive_chosen.is_some() {
                    self.archived_chosen("fail", "no answer from the page");
                    return;
                }
                self.archive_failed = result != Some(true);
                if result.is_none() {
                    self.shared.lock().unwrap().archive_why = "no answer from the page".into();
                }
            } else {
                ctx.request_repaint_after(Duration::from_secs(1));
            }
            return;
        }
        // Not while the page is doing something else for the person.
        let free = self.view != View::Web && self.google_action.is_none() && self.google_sending.is_none()
            && self.picker.is_none() && !self.messages_elsewhere();
        if self.archive_wanted && free && self.messages_connected() {
            if let Some(wv) = &self.webview {
                self.archive_wanted = false;
                self.archive_failed = false;
                self.archive_reading = Some(Instant::now());
                let _ = wv.evaluate_script("window.__smsDeskArchived&&window.__smsDeskArchived()");
                ctx.request_repaint();
            }
        }
    }

    fn rows(&self) -> Vec<Row> {
        // A service that's turned off keeps its chats out of the list.
        let mut archived = Vec::new();
        let google = if self.is_on(Source::Messages) {
            let s = self.shared.lock().unwrap();
            archived = s.google_archived.clone().unwrap_or_default();
            let mut chats = s.google_chats.clone();
            for chat in &mut chats {
                chat.unread |= s.edited_chats.contains(&chat.id);
            }
            chats
        } else { Vec::new() };
        let sig = if self.is_on(Source::Signal) { self.signal.lock().chats.clone() } else { Vec::new() };
        let now = chrono::Local::now();
        let mut rows = combined::merge(&google, &sig, now);
        rows.extend(combined::archived_rows(&archived, &google, now));
        rows
    }

    fn sidebar_footer(&mut self, ui: &mut egui::Ui) {
        let blue = ui.visuals().hyperlink_color;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding.x = 6.0;
            if ui.button("⚙  Settings").clicked() {
                self.settings_tab = Some(SettingsTab::MessagingApps);
                self.confirm_reset = None;
            }
            let dark = self.palette(ui.ctx()).dark;
            let (rect, toggle) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
            let center = rect.center();
            let p = ui.painter();
            let ink = if toggle.hovered() { blue } else { ui.visuals().weak_text_color() };
            if dark {
                p.circle_stroke(center, 4.0, egui::Stroke::new(1.5, ink));
                for i in 0..8 {
                    let d = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                    p.line_segment([center + d * 6.0, center + d * 9.0], egui::Stroke::new(1.5, ink));
                }
            } else {
                p.circle_filled(center, 8.0, ink);
                p.circle_filled(center + egui::vec2(3.5, -3.0), 7.0, self.palette(ui.ctx()).list);
            }
            if toggle.on_hover_text(if dark { "Use light theme" } else { "Use dark theme" }).clicked() {
                self.set_theme(ui.ctx(), if dark { theme::LIGHT } else { theme::DARK });
            }
            let labels_fit = ui.available_width() >= 205.0;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for p in protocols::ALL {
                    if self.is_on(p.source) {
                        let (color, status) = self.status(p.source, blue);
                        let label = if labels_fit { p.name.split_whitespace().last().unwrap_or(p.name) } else { "" };
                        if status_item(ui, p.source, color, label)
                            .on_hover_text(format!("{} · {status}", p.name))
                            .clicked()
                        {
                            self.open_protocol(p.source);
                        }
                    }
                }
            });
        });
    }

    // The embedded browser is the only view where page controls are relevant.
    fn web_toolbar(&mut self, ui: &mut egui::Ui) {
        let connected = self.setup.is_none() && self.messages_connected();
        ui.horizontal_centered(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ghost = |s: &str| egui::Button::new(egui::RichText::new(s).size(13.0)).frame(false);
                let enabled = self.webview.is_some();
                // Zoom: one rounded group of − 100% +.
                egui::Frame::new()
                    .fill(ui.visuals().widgets.inactive.weak_bg_fill)
                    .corner_radius(14)
                    .inner_margin(egui::Margin::symmetric(2, 0))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let small = |s: &str| {
                            egui::Button::new(egui::RichText::new(s).size(15.0))
                                .frame(false)
                                .corner_radius(12)
                                .min_size(egui::vec2(28.0, 28.0))
                        };
                        if ui.add_enabled(enabled, small("+")).on_hover_text("Make the Messages page bigger").clicked() {
                            self.set_zoom(self.zoom_index + 1);
                        }
                        ui.add_sized(
                            egui::vec2(44.0, 28.0),
                            egui::Label::new(egui::RichText::new(format!("{:.0}%", self.zoom() * 100.0)).size(12.0).weak()),
                        );
                        if ui.add_enabled(enabled, small("−")).on_hover_text("Make the Messages page smaller").clicked() {
                            self.set_zoom(self.zoom_index.saturating_sub(1));
                        }
                    });
                ui.add_space(4.0);
                if ui
                    .add_enabled(self.webview.is_some(), ghost("⟳  Reload"))
                    .on_hover_text("Reload Google Messages")
                    .clicked()
                {
                    if let Some(wv) = &self.webview {
                        let _ = wv.reload();
                    }
                }
                if connected && !self.page_list_shown && ui.add(ghost("Full Messages page")).clicked() {
                    self.page_list_shown = true;
                }
                if connected && ui.add(ghost("Back to chats")).clicked() {
                    self.page_list_shown = false;
                    self.web_requested = false;
                    match self.open_google_id() {
                        Some(id) => {
                            self.view = View::GoogleChat(id);
                            self.google_opened = Some(Instant::now());
                            self.focus_compose = true;
                        }
                        None => self.go_home(),
                    }
                }
            });
        });
    }

    fn chat_filters(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        use ChatFilter::{All, Service, Unread};
        if let Service(source) = self.chat_filter {
            if !self.is_on(source) {
                self.chat_filter = All;
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().button_padding.x = 10.0;
            for (kind, label) in [
                (All, "All"), (Unread, "Unread"), (Service(Source::Signal), "Signal"),
                (Service(Source::Messages), "Messages"),
            ] {
                if matches!(kind, Service(source) if !self.is_on(source)) {
                    continue;
                }
                let active = self.chat_filter == kind;
                let color = if active { pal.accent } else { ui.visuals().weak_text_color() };
                let mut button = egui::Button::new(egui::RichText::new(label).family(bold()).size(12.5).color(color))
                    .frame_when_inactive(active).corner_radius(14);
                if active {
                    button = button.fill(theme::selected_row(pal));
                }
                if ui.add(button).clicked() {
                    self.chat_filter = kind;
                }
            }
        });
    }

    fn messages_elsewhere(&self) -> bool {
        self.is_on(Source::Messages) && self.shared.lock().unwrap().elsewhere
    }

    fn use_messages_here(&self) {
        if let Some(wv) = &self.webview {
            let _ = wv.evaluate_script("window.__smsDeskUseHere&&window.__smsDeskUseHere()");
        }
    }

    /// Says why Messages chats aren't updating, with a button to move them to this computer.
    fn elsewhere_banner(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        if !self.messages_elsewhere() {
            self.use_here_asked = None;
            return;
        }
        egui::Frame::new()
            .fill(theme::selected_row(pal))
            .stroke(egui::Stroke::new(1.0, pal.accent))
            .corner_radius(10)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new("Google Messages is active on another computer, so its chats here aren't updating.").size(12.5));
                if primary_button(ui, pal, true, "Use here").clicked() {
                    self.use_messages_here();
                    self.use_here_asked = Some(Instant::now());
                }
            });
        ui.add_space(6.0);
        // If Google ignores the app's click, show its page so the person can press the button.
        if let Some(asked) = self.use_here_asked {
            let wait = Duration::from_secs(4);
            if asked.elapsed() >= wait {
                self.use_here_asked = None;
                self.show_web();
            } else {
                ui.ctx().request_repaint_after(wait - asked.elapsed());
            }
        }
    }

    fn chat_list(&mut self, ui: &mut egui::Ui) {
        let rows = self.rows();
        let messages_connected = self.messages_connected();
        let link = self.signal.lock().link.clone();
        let open_google = match &self.view {
            View::Web => self.open_google_id(),
            View::GoogleChat(id) => Some(id.clone()),
            _ => None,
        };

        let pal = self.palette(ui.ctx());
        // As tall as a chat's header, so the line under it carries straight across.
        let (top, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), HEADER_HEIGHT), Sense::hover());
        ui.scope_builder(egui::UiBuilder::new().max_rect(top), |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(5.0);
                draw_logo(ui, 28.0);
                ui.label(egui::RichText::new("Grapevine").family(bold()).size(20.0).color(ui.visuals().strong_text_color()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let any = protocols::ALL.iter().any(|p| self.is_on(p.source));
                    if any && primary_button(ui, pal, true, "+  New chat").on_hover_text("Start a new chat").clicked() {
                        self.open_picker();
                    }
                });
            });
        });
        // As wide as the search box below it.
        let line = ui.visuals().widgets.noninteractive.bg_stroke;
        ui.painter().hline(top.x_range(), top.max.y, line);
        ui.add_space(8.0);
        search_field(ui, &mut self.filter);
        ui.add_space(4.0);
        self.chat_filters(ui, pal);
        ui.add_space(6.0);
        self.elsewhere_banner(ui, pal);

        // Asking before a Signal chat is deleted.
        if let Some((key, name)) = self.confirm_delete.clone() {
            egui::Frame::new()
                .fill(ui.visuals().extreme_bg_color)
                .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                .corner_radius(6)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.add(egui::Label::new(format!("Delete the Signal chat with {name} from this computer?")).wrap());
                    ui.label(egui::RichText::new("Your phone keeps its own copy.").small().weak());
                    ui.horizontal(|ui| {
                        if ui.button(egui::RichText::new("Delete").color(RED)).clicked() {
                            self.confirm_delete = None;
                            if self.view == View::SignalChat(key.clone()) {
                                self.go_home();
                            }
                            self.signal.send(Command::Delete { key: key.clone() });
                            self.notice("Deleted from this computer.");
                        }
                        if ui.button("Cancel").clicked() {
                            self.confirm_delete = None;
                        }
                    });
                });
            ui.add_space(6.0);
        }
        if let Some(row) = self.confirm_unarchive.clone() {
            egui::Frame::new()
                .fill(ui.visuals().extreme_bg_color)
                .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                .corner_radius(6)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.add(egui::Label::new(format!("Unarchive the chat with {} to read it?", row.name)).wrap());
                    ui.label(egui::RichText::new("Google Messages doesn't show archived chats on the web.").small().weak());
                    ui.horizontal(|ui| {
                        if ui.button("Unarchive").clicked() {
                            self.confirm_unarchive = None;
                            self.unarchive(&row, true);
                        }
                        if ui.button("Cancel").clicked() {
                            self.confirm_unarchive = None;
                        }
                    });
                });
            ui.add_space(6.0);
        }
        // How the last chat action went.
        if let Some((text, at)) = &self.list_notice {
            let left = Duration::from_secs(9).saturating_sub(at.elapsed());
            if left.is_zero() {
                self.list_notice = None;
            } else {
                ui.add(egui::Label::new(egui::RichText::new(text).small()).wrap());
                ui.add_space(4.0);
                ui.ctx().request_repaint_after(left);
            }
        }

        let needle = self.filter.trim().to_lowercase();
        let filter = self.chat_filter;
        let matches = |row: &Row| filter.matches(row, &needle);
        let offer_archived = self.show_archived_chats;
        let archived_count = if offer_archived { rows.iter().filter(|r| r.archived && matches(r)).count() } else { 0 };
        let google_archive = offer_archived && filter != ChatFilter::Service(Source::Signal)
            && self.is_on(Source::Messages) && (messages_connected || self.sample_chats);
        let (archive_loaded, archive_busy, archive_failed) = (
            self.shared.lock().unwrap().google_archived.is_some(),
            self.archive_wanted || self.archive_reading.is_some(),
            self.archive_failed,
        );
        let row_height = if self.compact { 54.0 } else { 68.0 };
        let open_menu = std::mem::take(&mut self.open_sample_menu);
        let mut clicked: Option<Row> = None;
        let mut action: Option<(Row, RowAction)> = None;
        let mut read_archive = false;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let mut shown = 0;
            let show_archived = self.show_archived;
            let mut first = true;
            let mut draw = |ui: &mut egui::Ui, row: &Row| {
                let selected = match (&self.view, row.source) {
                    (View::SignalChat(k), Source::Signal) => *k == row.key,
                    (View::Web | View::GoogleChat(_), Source::Messages) => open_google.as_deref() == Some(row.key.as_str()),
                    _ => false,
                };
                let opens_menu = open_menu && first;
                if opens_menu {
                    egui::Popup::open_id(ui.ctx(), row_menu_id(row));
                }
                first = false;
                // Rows out of sight only keep their space (every row is the same height).
                let place = Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), row_height));
                if !opens_menu && !ui.is_rect_visible(place) {
                    ui.allocate_space(place.size());
                    return;
                }
                let (was_clicked, act) = chat_row(ui, row, selected, pal, row_height);
                if was_clicked {
                    clicked = Some(row.clone());
                }
                if let Some(a) = act {
                    action = Some((row.clone(), a));
                }
            };
            for row in rows.iter().filter(|r| !r.archived && matches(r)) {
                shown += 1;
                draw(ui, row);
            }
            if offer_archived && (archived_count > 0 || google_archive) {
                ui.add_space(8.0);
                let label = format!("{}  Archived chats", if show_archived { "▼" } else { "▶" });
                let label = egui::RichText::new(label).size(12.5).color(ui.visuals().weak_text_color());
                if ui.add(egui::Button::new(label).frame(false)).clicked() {
                    self.show_archived = !show_archived;
                    read_archive = !show_archived && google_archive;
                }
                if show_archived {
                    for row in rows.iter().filter(|r| r.archived && matches(r)) {
                        shown += 1;
                        draw(ui, row);
                    }
                    if google_archive && archive_busy {
                        hint(ui, "Reading Google's archived chats…");
                    } else if google_archive && archive_failed {
                        let why = self.shared.lock().unwrap().archive_why.clone();
                        let text = format!("Google's archived chats couldn't be read ({why}).");
                        read_archive = hint_button(ui, &text, "Retry");
                    } else if google_archive && !archive_loaded {
                        read_archive = hint_button(ui, "Google's archived chats haven't been read yet.", "Read now");
                    } else if archived_count == 0 {
                        hint(ui, "No archived chats.");
                    }
                }
            }

            ui.add_space(10.0);
            if shown == 0 && archived_count == 0 && (!needle.is_empty() || filter != ChatFilter::All) {
                hint(ui, if filter == ChatFilter::Unread && needle.is_empty() { "No unread chats." } else { "No matching chats." });
            }
            if protocols::ALL.iter().all(|p| !self.is_on(p.source)) {
                if hint_button(ui, "Every chat service is turned off.", "Open Settings") {
                    self.settings_tab = Some(SettingsTab::MessagingApps);
                }
            }
            if self.setup != Some(Setup::Later) && !messages_connected && self.webview_error.is_none() && self.is_on(Source::Messages) {
                hint(ui, "Sign in to Google Messages on the right and your texts appear here.");
            }
            match link {
                Link::NotLinked | Link::Failed(_) if self.is_on(Source::Signal) => {
                    if hint_button(ui, "Signal isn't connected yet.", "Connect Signal") {
                        self.view = View::SignalSetup;
                        self.signal.send(Command::Open(None));
                    }
                }
                Link::Requesting | Link::Scan(_) | Link::Finishing => {
                    if hint_button(ui, "Signal is being linked.", "Show the code") {
                        self.view = View::SignalSetup;
                    }
                }
                _ => {}
            }
        });
        if read_archive {
            self.archive_wanted = true;
        }
        if let Some(row) = clicked {
            self.open_row(&row);
        }
        if let Some((row, act)) = action {
            self.row_action(&row, act);
        }
    }

    /// The three parts of a chat screen: header, messages and the message box (which grows
    /// with what's typed, up to a few lines).
    fn chat_areas(&self, rect: Rect, notice: Option<&str>) -> (Rect, Rect, Rect) {
        // A long note (one that says what was tried) takes two lines.
        let notice_h = match notice {
            None => 0.0,
            Some(n) if n.chars().count() > (rect.width() / 6.5) as usize => 34.0,
            Some(_) => 18.0,
        };
        let header = Rect::from_min_size(rect.min, egui::vec2(rect.width(), HEADER_HEIGHT));
        let typed_lines = self.compose.split('\n').map(|l| 1 + l.chars().count() / 70).sum::<usize>().clamp(1, 5);
        let compose_h = 78.0
            + (typed_lines as f32 - 1.0) * 19.0
            + notice_h
            + if self.reply_to.is_some() { 54.0 } else { 0.0 }
            + if self.image_draft.is_some() || self.compose_card().is_some() { 84.0 } else { 0.0 };
        let compose = Rect::from_min_max(egui::pos2(rect.min.x, rect.max.y - compose_h), rect.max);
        let body = Rect::from_min_max(egui::pos2(rect.min.x, header.max.y), egui::pos2(rect.max.x, compose.min.y));
        // Keep the conversation readable even on a maximized desktop.
        let inset = ((rect.width() - 840.0) * 0.5).max(0.0);
        (header, body.shrink2(egui::vec2(inset, 0.0)), compose.shrink2(egui::vec2(inset, 0.0)))
    }

    /// The preview shown above the message box: the box's first link's, while it's being
    /// fetched or once it's ready (not when it failed or was closed).
    fn compose_card(&self) -> Option<(String, Shown)> {
        if self.image_draft.is_some() { return None; }
        let url = linkpreview::first_url(&self.compose)?;
        if self.link_dismissed.as_deref() == Some(url.as_str()) {
            return None;
        }
        match self.previews.get(&url)? {
            Shown::Failed => None,
            shown => Some((url, shown)),
        }
    }

    /// The preview to send with a message (Signal sends it along; Google makes its own).
    fn preview_to_send(&self, text: &str) -> Option<Arc<Card>> {
        let url = linkpreview::first_url(text)?;
        if self.link_dismissed.as_deref() == Some(url.as_str()) {
            return None;
        }
        match self.previews.get(&url)? {
            Shown::Ready(card, _) => Some(card),
            _ => None,
        }
    }

    /// Starts fetching the preview of the link in the message box once it's been left alone
    /// for a moment (or pasted whole), so half-typed links aren't fetched.
    fn watch_compose_link(&mut self, ctx: &egui::Context, pasted: bool) {
        let Some(url) = linkpreview::first_url(&self.compose) else {
            self.compose_link = None;
            self.link_dismissed = None;
            return;
        };
        if self.compose_link.as_ref().map(|(u, _)| u) != Some(&url) {
            self.compose_link = Some((url.clone(), Instant::now()));
        }
        let since = self.compose_link.as_ref().map_or(Duration::ZERO, |(_, t)| t.elapsed());
        let pause = Duration::from_millis(700);
        if pasted || since >= pause || self.screenshot.is_some() {
            self.previews.request(&url);
        } else {
            ctx.request_repaint_after(pause - since);
        }
    }

    /// The message box: emoji button, the text and a round send button in one rounded bar.
    /// Enter sends, Shift+Enter starts a new line. Returns the text to send.
    fn composer(
        &mut self,
        ui: &mut egui::Ui,
        area: Rect,
        pal: &Palette,
        ready: bool,
        hint: &str,
        notice: Option<&str>,
    ) -> Option<String> {
        let line = ui.visuals().widgets.noninteractive.bg_stroke;
        let mut out = None;
        let ready = ready && !self.image_draft.as_ref().is_some_and(|d| d.sending.is_some());
        let id = egui::Id::unique("chat-compose");
        let mut just_pasted = false;
        let unobstructed = self.settings_tab.is_none() && self.editing.is_none() && self.viewer.is_none()
            && self.setup.is_none() && !self.update_prompt_showing();
        let unclaimed = ui.memory(|m| m.focused().is_none());
        let paste = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::PasteImage(_) | egui::Event::Paste(_))));
        // Restore focus before TextEdit processes the first input frame, including
        // a paste immediately after switching back from the clipboard source.
        if ready && unobstructed && (self.focus_compose || (unclaimed && paste)) {
            ui.memory_mut(|m| m.request_focus(id));
            self.focus_compose = false;
        }
        let has_focus = ui.memory(|m| m.has_focus(id));
        let opening_google = matches!(self.view, View::GoogleChat(_)) && self.focus_compose
            && self.image_draft.is_none() && self.google_sending.is_none() && unclaimed;
        if paste && unobstructed && ((ready && has_focus) || opening_google) {
            let image = ui.input_mut(|i| take_pasted_image(&mut i.events, clipboard_picture));
            if let Some(img) = image {
                just_pasted = true;
                match crate::photo::ClipboardImage::encode(&img) {
                    Ok(file) => {
                        if let Some(small) = crate::photo::decode(&file.png) {
                            self.image_draft = Some(ImageDraft {
                                chat: self.view.clone(), file: Arc::new(file), sending: None,
                                thumbnail: ui.ctx().load_texture("clipboard", small, egui::TextureOptions::LINEAR),
                            });
                        } else {
                            self.notice("Could not preview this image.");
                        }
                    }
                    Err(reason) => self.notice(reason),
                }
                ui.ctx().request_repaint();
            }
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(area.shrink2(egui::vec2(22.0, 12.0))), |ui| {
            if let Some(n) = notice {
                ui.label(egui::RichText::new(n).small().color(RED));
            }
            // The message being replied to, above the box; × or Escape cancels the reply.
            if let Some(r) = self.reply_to.clone() {
                let cancel_key =
                    self.settings_tab.is_none() && self.viewer.is_none() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                let mut cancel = cancel_key;
                let v = ui.visuals().clone();
                let resp = egui::Frame::new()
                    .fill(pal.list)
                    .stroke(line)
                    .corner_radius(12)
                    .inner_margin(egui::Margin { left: 16, right: 6, top: 6, bottom: 6 })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            let text_w = ui.available_width() - 34.0;
                            ui.vertical(|ui| {
                                ui.set_width(text_w);
                                ui.label(
                                    egui::RichText::new(format!("Replying to {}", r.who))
                                        .size(12.0)
                                        .family(bold())
                                        .color(pal.accent),
                                );
                                ui.add(
                                    egui::Label::new(egui::RichText::new(r.text.replace('\n', " ")).size(12.5).color(v.weak_text_color()))
                                        .truncate(),
                                );
                            });
                            let x = egui::Button::new(egui::RichText::new("×").size(13.0))
                                .frame(false)
                                .corner_radius(13)
                                .min_size(egui::vec2(26.0, 26.0));
                            if ui.add(x).on_hover_text("Cancel the reply (Esc)").clicked() {
                                cancel = true;
                            }
                        });
                    })
                    .response;
                let bar = Rect::from_min_size(resp.rect.min + egui::vec2(6.0, 7.0), egui::vec2(3.0, resp.rect.height() - 14.0));
                ui.painter().rect_filled(bar, 2.0, pal.accent);
                if cancel {
                    self.reply_to = None;
                }
                ui.add_space(6.0);
            }
            if let Some(draft) = &self.image_draft {
                let mut remove = false;
                ui.horizontal(|ui| {
                    let size = draft.thumbnail.resolution_vec2();
                    let scale = (110.0 / size.x).min(70.0 / size.y).min(1.0);
                    ui.set_min_height(72.0);
                    ui.add(egui::Image::new((draft.thumbnail.id(), size * scale)).corner_radius(8));
                    ui.vertical(|ui| {
                        ui.strong(if draft.sending.is_some() { "Sending image…" } else { "Clipboard image" });
                        ui.weak(format!("{} × {} · PNG", draft.file.width, draft.file.height));
                    });
                    if draft.sending.is_none() && ui.button("Remove").clicked() { remove = true; }
                });
                if remove {
                    self.image_draft = None;
                    self.focus_compose = true;
                }
                ui.add_space(6.0);
            }
            // The preview of the link being written; × sends the message without it.
            if let Some((url, shown)) = self.compose_card() {
                if compose_preview(ui, pal, &url, &shown) {
                    self.link_dismissed = Some(url);
                }
                ui.add_space(6.0);
            }
            let enter = has_focus && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            let mut send = enter;
            let can_send = ready && (!self.compose.trim().is_empty() || self.image_draft.is_some());
            let v = ui.visuals().clone();
            egui::Frame::new()
                .fill(v.extreme_bg_color)
                .stroke(if has_focus { egui::Stroke::new(1.5, pal.accent) } else { line })
                .corner_radius(16)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let actions_w = 68.0 + 2.0 * ui.spacing().item_spacing.x;
                        // Keep the insertion point visible even on an empty field.
                        ui.visuals_mut().text_cursor.blink = false;
                        ui.visuals_mut().text_cursor.stroke = egui::Stroke::new(2.0, v.text_color());
                        let edit = egui::TextEdit::multiline(&mut self.compose)
                            .id(id)
                            .frame(egui::Frame::NONE)
                            .margin(egui::Margin::symmetric(2, 8))
                            .hint_text(if has_focus { "" } else if self.image_draft.is_some() { "Add a caption (optional)" } else { hint })
                            .desired_rows(1)
                            .desired_width((ui.available_width() - actions_w).max(40.0))
                            .interactive(ready);
                        let resp = ui.add(edit);
                        if ready && resp.gained_focus() {
                            ui.ctx().request_repaint();
                        }
                        // Right-click: cut, copy, paste and select all (Ctrl+X/C/V/A work too).
                        if ready {
                            let n = self.compose.chars().count();
                            resp.context_menu(|ui| edit_menu(ui, id, n));
                        }
                        // Emoji picker: opens above the box and stays open for picking several.
                        let (face, emoji_btn) = ui.allocate_exact_size(Vec2::splat(34.0), if ready { Sense::click() } else { Sense::hover() });
                        let c = face.center();
                        let ink = if emoji_btn.hovered() && ready { pal.accent } else { v.weak_text_color() };
                        let p = ui.painter();
                        p.circle_stroke(c, 9.0, egui::Stroke::new(1.5, ink));
                        for x in [-3.0, 3.0] {
                            p.circle_filled(c + egui::vec2(x, -2.0), 1.1, ink);
                        }
                        let smile = (-4..=4).map(|i| {
                            let x = i as f32;
                            c + egui::vec2(x, 4.0 - x * x * 0.14)
                        }).collect();
                        p.add(egui::Shape::line(smile, egui::Stroke::new(1.4, ink)));
                        let emoji_btn = emoji_btn.on_hover_text("Emoji");
                        let mut picked: Option<&str> = None;
                        egui::Popup::menu(&emoji_btn)
                            .id(egui::Id::unique("chat-emoji-picker"))
                            .align(egui::RectAlign::TOP_START)
                            .align_alternatives(&[egui::RectAlign::TOP_END])
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| picked = emoji_picker(ui));
                        if let Some(e) = picked {
                            insert_at_cursor(ui.ctx(), id, &mut self.compose, e);
                        }
                        if send_button(ui, pal, can_send).on_hover_text("Send (Enter)").clicked() {
                            send = true;
                            resp.request_focus();
                        }
                    });
                });
            let pasted = has_focus && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))));
            if self.image_draft.is_none() { self.watch_compose_link(ui.ctx(), pasted); }
            if send && ready && !just_pasted && (!self.compose.trim().is_empty() || self.image_draft.is_some()) {
                if self.sample_chats && self.image_draft.is_some() {
                    self.notice("Sample chats cannot send images.");
                    return;
                }
                out = Some(self.compose.trim().to_owned());
                if let Some(draft) = &mut self.image_draft {
                    self.photo_token += 1;
                    draft.sending = Some((self.photo_token, Instant::now()));
                    ui.ctx().request_repaint_after(Duration::from_secs(45));
                } else {
                    self.compose.clear();
                }
            }
        });
        out
    }

    fn signal_chat(&mut self, ui: &mut egui::Ui, key: &str) {
        if self.reply_to.as_ref().is_some_and(|r| r.view != View::SignalChat(key.to_owned())) {
            self.reply_to = None;
        }
        let rect = ui.available_rect_before_wrap();
        let pal = self.palette(ui.ctx());
        let (name, group, mut messages, notice, ready, loaded) = {
            let s = self.signal.lock();
            let chat = s.chats.iter().find(|c| c.key == key);
            let contact = s.contacts.iter().find(|c| c.0 == key);
            (
                chat.map(|c| c.name.clone()).or_else(|| contact.map(|c| c.1.clone()))
                    .unwrap_or_else(|| "Signal chat".to_owned()),
                chat.is_some_and(|c| c.group),
                if s.open.as_deref() == Some(key) { s.messages.clone() } else { Vec::new() },
                s.notice.clone(),
                s.link == Link::Ready,
                s.open.as_deref() == Some(key),
            )
        };
        if loaded {
            self.signal_seen.retain(|(k, _)| k != key);
            self.signal_seen.push((key.to_owned(), messages.clone()));
            if self.signal_seen.len() > 8 {
                self.signal_seen.remove(0);
            }
        } else if let Some((_, seen)) = self.signal_seen.iter().find(|(k, _)| k == key) {
            messages = seen.clone();
        }
        let (header, body, compose) = self.chat_areas(rect, notice.as_deref());
        let what = match (group, ready) {
            (true, true) => "Signal group · end-to-end encrypted",
            (false, true) => "Signal · end-to-end encrypted",
            (true, false) => "Signal group · not connected",
            (false, false) => "Signal · not connected",
        };
        chat_header(ui, header, pal, &name, group, Source::Signal, what);

        // Messages, newest at the bottom.
        ui.scope_builder(egui::UiBuilder::new().max_rect(body.shrink2(egui::vec2(22.0, 8.0))), |ui| {
            let chat = egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .id_salt(("signal-messages", key))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = if self.compact { 1.0 } else { 3.0 };
                    ui.add_space(6.0);
                    if messages.is_empty() {
                        let text = if !loaded {
                            "Loading…"
                        } else {
                            "No messages here yet. This app shows Signal messages from after it was linked; older ones stay on your phone."
                        };
                        hint(ui, text);
                    }
                    let now = chrono::Local::now();
                    let previews = self.previews.clone();
                    for (i, m) in messages.iter().enumerate() {
                        let mut time = if messages.get(i+1).is_some_and(|next| combined::within_minute(m.time_ms, next.time_ms)) {
                            String::new()
                        } else {
                            combined::time_label(m.time_ms as i64, now)
                        };
                        if m.edited {
                            time = format!("Edited  {time}");
                        }
                        // With the time, and wherever the next message's status differs.
                        let mark = (m.status != signal::Status::None
                            && (!time.is_empty() || messages.get(i+1).is_none_or(|n| !n.outgoing || n.status != m.status)))
                            .then_some(m.status);
                        let place = egui::Id::unique(("s-bubble", self.compact, m.time_ms, &m.author, &m.sender, &m.text, &m.reactions, photo_layout(m), m.files.len(), &time, mark));
                        match culled(ui, place, |ui| bubble(ui, m, pal, &time, mark, if ready { QUICK_REACTIONS } else { &[] }, ready, &previews)) {
                            Some(BubbleAction::Edit) => {
                                self.editing = Some((key.to_owned(), m.time_ms, m.text.clone(), m.text.clone()));
                            }
                            Some(BubbleAction::React(emoji)) => {
                                // Picking the reaction already chosen takes it back, as in Signal.
                                let remove = m.mine.as_deref() == Some(emoji.as_str());
                                self.signal.send(Command::React {
                                    key: key.to_owned(),
                                    author: m.author.clone(),
                                    target_ms: m.time_ms,
                                    emoji,
                                    remove,
                                });
                            }
                            Some(BubbleAction::Save(file)) => {
                                if ready {
                                    file.set(FileState::Getting);
                                    self.signal.send(Command::SaveFile(file));
                                } else {
                                    file.set(FileState::Failed);
                                }
                            }
                            Some(BubbleAction::Reply) => {
                                let who = if m.outgoing {
                                    "You".to_owned()
                                } else if !m.sender.is_empty() {
                                    m.sender.clone()
                                } else {
                                    name.clone()
                                };
                                self.reply_to = Some(Reply {
                                    view: View::SignalChat(key.to_owned()),
                                    who,
                                    text: m.text.clone(),
                                    target_ms: m.time_ms,
                                    author: m.author.clone(),
                                    key: String::new(),
                                    from_end: 0,
                                });
                                self.focus_compose = true;
                            }
                            None => {}
                        }
                        if !time.is_empty() { ui.add_space(if self.compact { 3.0 } else { 8.0 }); }
                    }
                });
            keep_bottom(ui, &chat);
        });
        let hint_text = if ready { "Write a Signal message" } else { "Signal isn't connected" };
        if let Some(text) = self.composer(ui, compose, pal, ready, hint_text, notice.as_deref()) {
            let photo = self.image_draft.as_ref().map(|d| (self.photo_token, d.file.clone()));
            let reply = if photo.is_some() { self.reply_to.clone() } else { self.reply_to.take() };
            let quote = reply.map(|r| QuoteRef { target_ms: r.target_ms, author: r.author, text: r.text });
            let preview = if photo.is_some() { None } else { self.preview_to_send(&text) };
            self.signal.send(Command::Send { key: key.to_owned(), text, photo, quote, preview });
        }
    }

    /// A Google Messages chat in the same chat screen as Signal's. The page (out of sight)
    /// reports the open conversation's messages, and texts are sent through its own box.
    fn google_chat(&mut self, ui: &mut egui::Ui, id: &str) {
        if self.reply_to.as_ref().is_some_and(|r| r.view != View::GoogleChat(id.to_owned())) {
            self.reply_to = None;
        }
        let rect = ui.available_rect_before_wrap();
        let pal = self.palette(ui.ctx());
        let connected = self.messages_connected();
        let page_id = self.open_google_id();
        let (name, conv) = {
            let s = self.shared.lock().unwrap();
            let name = s.google_chats.iter().chain(s.google_archived.iter().flatten())
                .find(|c| c.id == id).map(|c| c.name.clone());
            let conv = s
                .google_conv
                .as_ref()
                .map(|(c, _)| c.clone())
                .filter(|c| c.id == id && (self.sample_google || page_id.as_deref() == Some(id)));
            let picked = self.new_chat_id.as_ref().filter(|n| n.0 == id).map(|n| n.1.clone());
            (name.or(picked).unwrap_or_else(|| "Text messages".to_owned()), conv)
        };
        // Only what the page is showing now counts for sending; an earlier reading is for display.
        let readable = conv.as_ref().is_some_and(|c| c.found);
        let has_messages = |c: &combined::GoogleConv| c.items.iter().any(|i| !i.divider);
        let shown = match &conv {
            Some(c) if has_messages(c) => {
                self.google_seen.retain(|s| s.id != c.id);
                self.google_seen.push(c.clone());
                if self.google_seen.len() > 8 {
                    self.google_seen.remove(0);
                }
                conv.clone()
            }
            _ => self.google_seen.iter().find(|s| s.id == id).cloned().or_else(|| conv.clone()),
        };
        let fresh = self.new_chat_id.as_ref().is_some_and(|n| n.0 == id) && page_id.as_deref() == Some(id);
        let ready = connected && (readable || fresh);
        let group = conv.as_ref().is_some_and(|c| c.items.iter().any(|i| !i.outgoing && !i.sender.is_empty()));

        // A text handed to the page shows as "Sending…" until the page lists it.
        if let (Some((text, at)), Some(c)) = (&self.google_sending, &conv) {
            let listed = c.items.iter().rev().take(6).any(|i| i.outgoing && i.text.trim() == text.trim());
            if listed || at.elapsed() > Duration::from_secs(30) {
                self.google_sending = None;
            }
        }
        let notice = self.google_notice.clone();
        let (header, body, compose) = self.chat_areas(rect, notice.as_deref());
        let what = if group { "Google Messages group · SMS/RCS" } else { "Google Messages · SMS/RCS" };
        chat_header(ui, header, pal, &name, group, Source::Messages, what);
        let mut open_page = false;
        let previews = self.previews.clone();

        ui.scope_builder(egui::UiBuilder::new().max_rect(body.shrink2(egui::vec2(22.0, 8.0))), |ui| {
            let chat = egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .id_salt(("google-messages", id))
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    ui.spacing_mut().item_spacing.y = if self.compact { 1.0 } else { 3.0 };
                    // A slow WebKit load must never replace the native chat.
                    if fresh && !shown.as_ref().is_some_and(&has_messages) {
                        hint(ui, "No messages yet.");
                        return;
                    }
                    let elapsed = self.google_opened.map(|t| t.elapsed()).unwrap_or_default();
                    let timeout = Duration::from_secs(8);
                    if !conv.as_ref().is_some_and(|c| c.items.iter().any(|i| !i.divider)) && elapsed < timeout {
                        ui.ctx().request_repaint_after(timeout - elapsed);
                    }
                    let waiting = if elapsed >= timeout {
                        "This chat couldn't be read here. Choose \"Open in Google's page\" from the ⋮ menu beside its name in the list."
                    } else {
                        "Loading…"
                    };
                    // A quick read needs no "Loading…" flashed up first.
                    let quiet = Duration::from_millis(400);
                    if elapsed < quiet && !shown.as_ref().is_some_and(&has_messages) {
                        ui.ctx().request_repaint_after(quiet - elapsed);
                        return;
                    }
                    let Some(c) = &shown else {
                        hint(ui, waiting);
                        return;
                    };
                    if !c.items.iter().any(|i| !i.divider) {
                        hint(ui, if c.found && elapsed >= timeout { "No messages loaded." } else { waiting });
                        if ui.vertical_centered(|ui| ui.button("Retry loading history")).inner.clicked() {
                            self.google_opened = Some(Instant::now());
                            if let Some(wv) = &self.webview {
                                let _ = wv.evaluate_script(&format!("window.__smsDeskRefresh?.({})", js_string(id)));
                            }
                        }
                    } else {
                        ui.vertical_centered(|ui| {
                            let more = egui::Button::new(egui::RichText::new("Load earlier messages").size(12.0).color(pal.accent))
                                .frame(false);
                            if ui.add(more).clicked() {
                                if let Some(wv) = &self.webview {
                                    let _ = wv.evaluate_script("window.__smsDeskOlder&&window.__smsDeskOlder()");
                                }
                            }
                        });
                        ui.add_space(4.0);
                    }
                    for (i, it) in c.items.iter().enumerate() {
                        if it.divider {
                            ui.add_space(4.0);
                            ui.vertical_centered(|ui| ui.label(egui::RichText::new(&it.text).size(11.5).weak()));
                            ui.add_space(6.0);
                            continue;
                        }
                        let mut text = it.text.clone();
                        if !it.media.is_empty() && !it.photos.iter().any(|p| p.texture().is_some()) {
                            let icon = match it.media.as_str() {
                                "Photo" => "📷",
                                "Video" => "🎬",
                                "Voice message" => "🎤",
                                _ => "📎",
                            };
                            let label = format!("{icon} {}", it.media);
                            text = if text.is_empty() { label } else { format!("{label}\n{text}") };
                        }
                        let quote = (!it.quote.is_empty()).then(|| split_quote(&it.quote));
                        let m = signal::Message {
                            photos: it.photos.clone(),
                            text,
                            outgoing: it.outgoing,
                            status: it.status,
                            editable: it.outgoing && it.media.is_empty() && !it.key.is_empty(),
                            sender: if it.outgoing { String::new() } else { it.sender.clone() },
                            time_ms: i as u64,
                            // Names the message for its popup and badges, which `i` can't.
                            author: it.key.clone(),
                            reactions: it.reactions.clone(),
                            quote,
                            ..Default::default()
                        };
                        let stamp = combined::google_stamp(&c.items, i);
                        let mark = (it.outgoing && it.status != signal::Status::None).then_some(it.status);
                        let place = egui::Id::unique(("g-bubble", self.compact, id, i, &it.key, &m.text, &it.quote, stamp, &it.sender, photo_layout(&m), mark, &m.reactions));
                        let choices = if ready && !it.outgoing && !it.key.is_empty() { GOOGLE_REACTIONS } else { &[] };
                        let action = culled(ui, place, |ui| bubble(ui, &m, pal, stamp, mark, choices, ready, &previews));
                        if let Some(BubbleAction::React(emoji)) = &action {
                            if let Some(wv) = &self.webview {
                                let _ = wv.evaluate_script(&format!(
                                    "window.__smsDeskReact&&window.__smsDeskReact({},{},{})",
                                    js_string(id), js_string(&it.key), js_string(emoji)
                                ));
                            }
                        } else if matches!(action, Some(BubbleAction::Edit)) {
                            open_page = true;
                            if let Some(wv) = &self.webview {
                                let _ = wv.evaluate_script(&format!(
                                    "window.__smsDeskEdit&&window.__smsDeskEdit({},{})", js_string(id), js_string(&it.key)
                                ));
                            }
                        } else if matches!(action, Some(BubbleAction::Reply)) {
                            let who = if it.outgoing {
                                "You".to_owned()
                            } else if !it.sender.is_empty() {
                                it.sender.clone()
                            } else {
                                name.clone()
                            };
                            self.reply_to = Some(Reply {
                                view: View::GoogleChat(id.to_owned()),
                                who,
                                text: if m.text.is_empty() { "Photo".into() } else { m.text.clone() },
                                target_ms: 0,
                                author: String::new(),
                                key: it.key.clone(),
                                from_end: c.items[i + 1..].iter().filter(|x| !x.divider).count(),
                            });
                            self.focus_compose = true;
                        }
                        if !stamp.is_empty() { ui.add_space(if self.compact { 3.0 } else { 8.0 }); }
                    }
                    if let Some((text, _)) = &self.google_sending {
                        let m = signal::Message { text: text.clone(), outgoing: true, time_ms: u64::MAX, ..Default::default() };
                        bubble(ui, &m, pal, "Sending…", None, &[], false, &previews);
                    }
                });
            keep_bottom(ui, &chat);
        });

        let hint_text = if !connected {
            "Google Messages isn't connected"
        } else if !readable {
            "Opening the chat…"
        } else {
            "Write a text message"
        };
        let ready = ready && self.google_sending.is_none();
        if let Some(text) = self.composer(ui, compose, pal, ready, hint_text, notice.as_deref()) {
            if let Some(draft) = &self.image_draft {
                if let Some(wv) = &self.webview {
                    self.google_notice = None;
                    #[cfg(not(windows))]
                    {
                        let reply = self.reply_to.as_ref().map(|r| (r.key.as_str(), r.from_end, r.text.as_str()));
                        let script = draft.file.google_script(id, &text, reply, self.photo_token);
                        let _ = wv.evaluate_script(&script);
                    }
                    #[cfg(windows)]
                    {
                        use wry::WebViewExtWindows;
                        let reply = self.reply_to.as_ref().map(|r| cdp::ReplyTo {
                            key: r.key.clone(), from_end: r.from_end, snippet: r.text.clone(),
                        });
                        let shared = self.shared.clone();
                        let ctx = ui.ctx().clone();
                        let token = self.photo_token;
                        cdp::google_photo(wv.webview(), id.to_owned(), text, draft.file.clone(), reply, token, move |why| {
                            shared.lock().unwrap().photo_result = Some((token, false, why));
                            ctx.request_repaint();
                        });
                    }
                }
            } else if let Some(wv) = &self.webview {
                let reply = self.reply_to.take();
                self.google_replying = reply.is_some();
                // The old way (page script events), kept for when real typing can't be used.
                let plain = format!("window.__smsDeskSend&&window.__smsDeskSend({},{})", js_string(id), js_string(&text));
                let old = match &reply {
                    // A reply goes through the page's own Reply on that message.
                    Some(r) => format!(
                        "window.__smsDeskReply&&window.__smsDeskReply({},{},{},{},{})",
                        js_string(id),
                        js_string(&r.key),
                        r.from_end,
                        js_string(&r.text),
                        js_string(&text)
                    ),
                    None => plain.clone(),
                };
                {
                    let mut s = self.shared.lock().unwrap();
                    s.send_result = None;
                    s.send_fallback = None;
                }
                #[cfg(not(windows))]
                let _ = wv.evaluate_script(&old);
                #[cfg(windows)]
                {
                    self.google_fallback = Some((old, plain));
                    // Real typing, through the browser's own input.
                    use wry::WebViewExtWindows;
                    let shared = self.shared.clone();
                    let ctx = ui.ctx().clone();
                    let to = reply.map(|r| cdp::ReplyTo { key: r.key, from_end: r.from_end, snippet: r.text });
                    cdp::google_send(wv.webview(), id.to_owned(), text.clone(), to, move |outcome| {
                        if let Ok(mut s) = shared.lock() {
                            match outcome {
                                cdp::Outcome::Done(ok, why) => s.send_result = Some((ok, why.chars().take(300).collect())),
                                cdp::Outcome::Fallback { reply_opened } => s.send_fallback = Some(reply_opened),
                            }
                        }
                        ctx.request_repaint();
                    });
                }
                self.google_sending = Some((text, Instant::now()));
                self.google_notice = None;
            }
        }
        if open_page {
            self.show_web();
        }
    }

    /// Signed in, before a chat is picked.
    fn home(&mut self, ui: &mut egui::Ui) {
        let pal = self.palette(ui.ctx());
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.28).max(20.0));
            draw_logo(ui, 56.0);
            ui.add_space(16.0);
            let on: Vec<&str> = protocols::ALL.iter().filter(|p| self.is_on(p.source)).map(|p| p.name).collect();
            if on.is_empty() || self.setup == Some(Setup::Later) {
                ui.label(egui::RichText::new("No chats are set up yet").family(bold()).size(22.0).color(ui.visuals().strong_text_color()));
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Connect a messaging app to see your chats here.").weak());
                ui.add_space(18.0);
                if primary_button(ui, pal, true, "Set up chats").clicked() {
                    self.setup = Some(Setup::Choose);
                }
                return;
            }
            ui.label(egui::RichText::new("Pick a chat").family(bold()).size(22.0).color(ui.visuals().strong_text_color()));
            ui.add_space(6.0);
            let names = match on.as_slice() {
                [one] => format!("Your {one} chats are"),
                [rest @ .., last] => format!("Your {} and {last} chats are", rest.join(", ")),
                [] => String::new(),
            };
            ui.label(egui::RichText::new(format!("{names} in the list on the left.")).weak());
            ui.add_space(18.0);
            if protocols::ALL.iter().any(|p| self.is_on(p.source))
                && primary_button(ui, pal, true, "+  New chat").clicked()
            {
                self.open_picker();
            }
        });
    }

    fn settings_dialog(&mut self, ctx: &egui::Context, mut tab: SettingsTab) {
        let pal = self.palette(ctx);
        let mut close = false;
        let mut changes: Vec<(Source, bool)> = Vec::new();
        let mut reset: Option<Source> = None;
        let mut pair: Option<Source> = None;
        let modal = egui::Modal::new(egui::Id::unique("options-dialog"))
            .frame(
                egui::Frame::new()
                    .fill(pal.panel)
                    .stroke(egui::Stroke::new(1.0, theme::line(pal)))
                    .corner_radius(16)
                    .inner_margin(egui::Margin::same(24)),
            )
            .show(ctx, |ui| {
                ui.set_width(470.0);
                let blue = ui.visuals().hyperlink_color;
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Settings").family(bold()).size(21.0).color(ui.visuals().strong_text_color()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let x = egui::Button::new(egui::RichText::new("×").size(14.0))
                            .frame(false)
                            .corner_radius(14)
                            .min_size(egui::vec2(28.0, 28.0));
                        if ui.add(x).on_hover_text("Close").clicked() {
                            close = true;
                        }
                    });
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let width = (ui.available_width() - 12.0) / 4.0;
                    for (target, label) in [
                        (SettingsTab::MessagingApps, "Messaging Apps"),
                        (SettingsTab::Display, "Display"),
                        (SettingsTab::Updates, "Updates"),
                        (SettingsTab::About, "About"),
                    ] {
                        let active = target == tab;
                        let (fill, ink, border) = if active {
                            (pal.sent, pal.sent_text, pal.sent)
                        } else {
                            (pal.field, ui.visuals().text_color(), ui.visuals().weak_text_color())
                        };
                        let text = egui::RichText::new(label).family(bold()).size(14.0).color(ink);
                        let button = egui::Button::new(text)
                            .selected(active)
                            .fill(fill)
                            .stroke(egui::Stroke::new(1.0, border))
                            .corner_radius(egui::CornerRadius { nw: 9, ne: 9, sw: 2, se: 2 });
                        let response = ui.add_sized([width, 36.0], button);
                        if active || response.hovered() {
                            let mut edge = response.rect;
                            edge.min.y = edge.max.y - 3.0;
                            ui.painter().rect_filled(edge, 1, pal.accent);
                        }
                        if response.clicked() && !active {
                            tab = target;
                            self.settings_tab = Some(target);
                            self.confirm_reset = None;
                        }
                    }
                });
                ui.add_space(4.0);
                // Keep the tabs and Done button stationary, even on short windows.
                let height = (ctx.content_rect().height() - 210.0).clamp(120.0, 465.0);
                egui::ScrollArea::vertical()
                    .id_salt(tab)
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if tab == SettingsTab::About {
                            about_panel(ui, pal, height);
                            return;
                        }
                        if tab == SettingsTab::Updates {
                            self.updates_panel(ui, pal);
                            return;
                        }
                        if tab == SettingsTab::Display {
                            self.display_panel(ui);
                            return;
                        }
                        ui.add_space(6.0);
                        for p in protocols::ALL {
                            let mut on = self.is_on(p.source);
                            let (color, status) = self.status(p.source, blue);
                            egui::Frame::new()
                                .fill(pal.list)
                                .stroke(egui::Stroke::new(1.0, theme::line(pal)))
                                .corner_radius(12)
                                .inner_margin(egui::Margin::symmetric(16, 14))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 12.0;
                                        let (r, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), Sense::hover());
                                        draw_badge(ui.painter(), r.center(), 15.0, p.source);
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            ui.label(
                                                egui::RichText::new(p.name).family(bold()).size(15.0).color(ui.visuals().strong_text_color()),
                                            );
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 6.0;
                                                let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 14.0), Sense::hover());
                                                ui.painter().circle_filled(dot.center(), 4.0, color);
                                                ui.label(egui::RichText::new(capitalize(&status)).size(12.0).weak());
                                            });
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if toggle(ui, &mut on, pal)
                                                .on_hover_text(if on { "On: click to turn off" } else { "Off: click to turn on" })
                                                .changed()
                                            {
                                                changes.push((p.source, on));
                                            }
                                        });
                                    });
                                    ui.add_space(6.0);
                                    ui.add(egui::Label::new(egui::RichText::new(p.about).size(12.5).weak()).wrap());
                                    ui.add_space(8.0);
                                    if self.confirm_reset == Some(p.source) {
                                        egui::Frame::new()
                                            .fill(RED.gamma_multiply(0.08))
                                            .stroke(egui::Stroke::new(1.0, RED.gamma_multiply(0.5)))
                                            .corner_radius(10)
                                            .inner_margin(egui::Margin::same(12))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.label(egui::RichText::new(format!("Start {} over?", p.name)).family(bold()).size(13.5));
                                                ui.add_space(2.0);
                                                ui.add(egui::Label::new(egui::RichText::new(p.reset_detail).size(12.5)).wrap());
                                                ui.add_space(8.0);
                                                ui.horizontal(|ui| {
                                                    let go = egui::Button::new(egui::RichText::new("Start over").color(Color32::WHITE))
                                                        .fill(RED)
                                                        .corner_radius(14)
                                                        .min_size(egui::vec2(0.0, 28.0));
                                                    if ui.add(go).clicked() {
                                                        reset = Some(p.source);
                                                    }
                                                    if ui.add(egui::Button::new("Cancel").corner_radius(14).min_size(egui::vec2(0.0, 28.0))).clicked() {
                                                        self.confirm_reset = None;
                                                    }
                                                });
                                            });
                                    } else {
                                        ui.horizontal(|ui| {
                                        let connected = match p.source {
                                            Source::Messages => self.google_pairing() == Some(true),
                                            Source::Signal => self.signal.lock().link == Link::Ready,
                                        };
                                        let set_up = egui::Button::new(egui::RichText::new("Set up…").size(12.5))
                                            .corner_radius(14)
                                            .min_size(egui::vec2(0.0, 26.0));
                                        if ui.add_enabled(!connected, set_up)
                                            .on_hover_text("Show the steps to connect this service")
                                            .on_disabled_hover_text("Already connected")
                                            .clicked()
                                        {
                                            pair = Some(p.source);
                                        }
                                        let b = egui::Button::new(egui::RichText::new("Start over…").size(12.5).color(if on {
                                            RED
                                        } else {
                                            ui.visuals().weak_text_color()
                                        }))
                                        .corner_radius(14)
                                        .min_size(egui::vec2(0.0, 26.0));
                                        let tip = if on {
                                            "Forget this service's sign-in or link and set it up again"
                                        } else {
                                            "Turn it on first to start it over"
                                        };
                                        if ui.add_enabled(on, b).on_hover_text(tip).on_disabled_hover_text(tip).clicked() {
                                            self.confirm_reset = Some(p.source);
                                        }
                                        });
                                    }
                                });
                            ui.add_space(10.0);
                        }
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(
                                    "Turning off an app hides its chats but keeps it linked to this computer.",
                                )
                                .size(12.0)
                                .weak(),
                            )
                            .wrap(),
                        );
                    });
                ui.add_space(14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary_button(ui, pal, true, "Done").clicked() {
                        close = true;
                    }
                });
            });
        for (source, on) in changes {
            if !on && self.confirm_reset == Some(source) {
                self.confirm_reset = None;
            }
            self.set_protocol(source, on);
        }
        if let Some(source) = reset {
            self.confirm_reset = None;
            self.settings_tab = None;
            if self.screenshot.is_none() {
                self.reset_protocol(source);
            }
            return;
        }
        if let Some(source) = pair {
            self.confirm_reset = None;
            self.settings_tab = None;
            if self.screenshot.is_none() {
                self.start_pairing(source);
            }
            return;
        }
        if close || modal.should_close() {
            self.settings_tab = None;
            self.confirm_reset = None;
        }
    }

    fn signal_setup(&mut self, ui: &mut egui::Ui) {
        let link = self.signal.lock().link.clone();
        let chats = self.signal.lock().chats.len();
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.12).min(70.0));
            let (r, _) = ui.allocate_exact_size(egui::vec2(48.0, 48.0), Sense::hover());
            draw_badge(ui.painter(), r.center(), 22.0, Source::Signal);
            ui.add_space(10.0);
            match &link {
                Link::Starting => {
                    ui.heading("Starting Signal…");
                }
                Link::NotLinked | Link::Failed(_) => {
                    ui.heading("Connect Signal");
                    ui.add_space(6.0);
                    ui.label("This computer becomes a linked device of the Signal app on your phone,");
                    ui.label("the same way Signal Desktop works. Messages stay end-to-end encrypted.");
                    ui.add_space(14.0);
                    let restart = matches!(link, Link::Failed(_)) && self.signal.finished();
                    let label = if restart { "Retry Signal setup" } else { "Show the linking code" };
                    if ui.add(egui::Button::new(label).min_size(egui::vec2(200.0, 34.0))).clicked() {
                        if restart {
                            self.start_signal();
                        } else {
                            self.signal.send(Command::Link);
                        }
                    }
                    if let Link::Failed(e) = &link {
                        ui.add_space(12.0);
                        ui.label(egui::RichText::new(e).color(RED));
                    }
                }
                Link::Requesting => {
                    ui.heading("Getting a linking code from Signal…");
                    ui.add_space(10.0);
                    ui.spinner();
                }
                Link::Scan(url) => {
                    ui.heading("Scan this code with your phone");
                    ui.add_space(8.0);
                    if self.setup.is_none() {
                        ui.label("1. Open Signal on your phone.");
                        ui.label("2. Go to Settings, then Linked devices.");
                        ui.label("3. Tap Link new device and point the camera at this code.");
                    }
                    ui.add_space(12.0);
                    if let Some(tex) = self.qr_texture(ui.ctx(), url) {
                        let side = ui.available_height().clamp(160.0, 300.0);
                        ui.add(egui::Image::new(&tex).fit_to_exact_size(egui::vec2(side, side)));
                    } else {
                        ui.label("The code couldn't be drawn.");
                    }
                }
                Link::Finishing => {
                    ui.heading("Linked. Finishing setup…");
                    ui.add_space(6.0);
                    ui.label("Keep Signal open on your phone for a moment.");
                    ui.add_space(10.0);
                    ui.spinner();
                }
                Link::Ready => {
                    ui.heading("Signal is connected");
                    ui.add_space(6.0);
                    if chats == 0 {
                        ui.label("Your Signal chats appear in the list as new messages arrive.");
                        ui.label("Older messages from before linking stay on your phone.");
                    } else {
                        ui.label("Your Signal chats are in the list on the left, marked with the S badge.");
                    }
                    ui.add_space(30.0);
                    ui.checkbox(&mut self.confirm_unlink, "I want to disconnect Signal from this computer");
                    ui.add_space(6.0);
                    if ui.add_enabled(self.confirm_unlink, egui::Button::new("Disconnect Signal")).clicked() {
                        self.confirm_unlink = false;
                        self.signal.send(Command::Unlink);
                    }
                }
                Link::Off => {
                    ui.heading("Signal is off while the app takes a check picture");
                }
                Link::Disabled => {
                    ui.heading("Signal is turned off");
                    ui.add_space(6.0);
                    ui.label("Turn it back on in Settings; it stays linked to your phone.");
                }
            }
        });
    }

    fn qr_texture(&mut self, ctx: &egui::Context, url: &str) -> Option<egui::TextureHandle> {
        if let Some((u, tex)) = &self.qr {
            if u == url {
                return Some(tex.clone());
            }
        }
        let code = qrcode::QrCode::new(url.as_bytes()).ok()?;
        let n = code.width();
        let quiet = 4;
        let side = n + quiet * 2;
        let colors = code.to_colors();
        let mut pixels = vec![Color32::WHITE; side * side];
        for y in 0..n {
            for x in 0..n {
                if colors[y * n + x] == qrcode::Color::Dark {
                    pixels[(y + quiet) * side + x + quiet] = Color32::BLACK;
                }
            }
        }
        let image = egui::ColorImage::new([side, side], pixels);
        let tex = ctx.load_texture("signal-link-qr", image, egui::TextureOptions::NEAREST);
        self.qr = Some((url.to_owned(), tex.clone()));
        Some(tex)
    }

    fn error_page(&self, ui: &mut egui::Ui, err: &str) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.25);
            draw_logo(ui, 56.0);
            ui.add_space(12.0);
            #[cfg(target_os = "macos")]
            ui.heading("The macOS web engine couldn't start Google Messages");
            #[cfg(target_os = "linux")]
            ui.heading("WebKitGTK couldn’t start Google Messages");
            #[cfg(windows)]
            {
                ui.heading("The Windows web engine couldn't start");
                ui.add_space(6.0);
                ui.label("Google Messages uses Microsoft Edge WebView2, which comes with Windows 10 and 11.");
                ui.label("If it's missing, install the free WebView2 Runtime from Microsoft, then reopen the app.");
                ui.add_space(10.0);
                if ui.button("Get the WebView2 Runtime").clicked() {
                    shell::open_in_browser("https://developer.microsoft.com/microsoft-edge/webview2/");
                }
                ui.add_space(10.0);
            }
            ui.label(egui::RichText::new(err).small().weak());
        });
    }

    /// Whether the page may be shown: its own chat list is hidden (or it has none), the person
    /// asked for the full page, or the wait ran out.
    fn page_ready(&self, ctx: &egui::Context) -> bool {
        let s = self.shared.lock().unwrap();
        if s.list_ready || self.page_list_shown {
            return true;
        }
        match s.load_started.map(|t| t.elapsed()) {
            Some(waited) if waited < LIST_READY_WAIT => {
                ctx.request_repaint_after(LIST_READY_WAIT - waited);
                false
            }
            _ => true,
        }
    }

    /// Hide the page's own conversation list, since the app's list on the left already has it.
    /// "Full Messages page" shows it again until a chat is picked from the app's list.
    fn sync_page_list(&mut self) {
        let loads = self.shared.lock().unwrap().loads;
        let hide = !self.page_list_shown;
        if self.hide_sent != Some((hide, loads)) {
            if let Some(wv) = &self.webview {
                let _ = wv.evaluate_script(&format!("window.__smsDeskHideList&&window.__smsDeskHideList({hide})"));
                self.hide_sent = Some((hide, loads));
            }
        }
    }

    /// Opens the picture clicked in a chat and keeps it up until closed.
    fn photo_viewer(&mut self, ctx: &egui::Context) {
        if let Some(photo) = ctx.data_mut(|d| {
            let photo = d.get_temp::<crate::photo::Photo>(open_photo_id());
            d.remove::<crate::photo::Photo>(open_photo_id());
            photo
        }) {
            self.viewer_token += 1;
            // Keys mustn't reach the message box while the picture covers it.
            ctx.memory_mut(|m| if let Some(id) = m.focused() { m.surrender_focus(id) });
            // Google's pictures arrive as thumbnails: ask the page for the larger one.
            if matches!(self.view, View::GoogleChat(_)) {
                if let (Some(wv), Ok(key)) = (&self.webview, std::str::from_utf8(&photo.key)) {
                    let args = serde_json::json!([key, self.viewer_token]);
                    let _ = wv.evaluate_script(&format!("window.__smsDeskFullPhoto&&window.__smsDeskFullPhoto(...{args})"));
                }
            }
            self.viewer = Some(crate::photo::Viewer::open(ctx, photo, self.viewer_token));
        }
        let full = self.shared.lock().unwrap().full_photo.take();
        let Some(viewer) = &self.viewer else { return };
        if let Some((_, data)) = full.filter(|f| f.0 == viewer.token) {
            use base64::Engine;
            viewer.load(ctx, move || base64::engine::general_purpose::STANDARD.decode(data).ok());
        }
        if !viewer.show(ctx) {
            self.viewer = None;
            self.focus_compose = true;
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        // Google Messages changes pages without a full reload (e.g. after pairing), so read
        // the live address each time the window redraws (title changes trigger a redraw).
        if let Some(Ok(live)) = self.webview.as_ref().map(|wv| wv.url()) {
            if !live.is_empty() {
                self.shared.lock().unwrap().url = live;
            }
        }
        // Returning to the window: put the cursor straight back where it was.
        let focused = ctx.input(|i| i.focused);
        if focused && !self.was_focused && self.screenshot.is_none() {
            match &self.view {
                View::Web => {
                    if let Some(wv) = &self.webview {
                        let _ = wv.focus();
                    }
                }
                // Windows hands focus back to the last focused child (the hidden page);
                // take it back for the app.
                View::SignalChat(_) | View::SignalSetup | View::GoogleChat(_) | View::Home => {
                    if let Some(wv) = &self.webview {
                        let _ = wv.focus_parent();
                    }
                    self.focus_compose = matches!(self.view, View::SignalChat(_) | View::GoogleChat(_));
                }
            }
        }
        // Coming to the front brings Messages to this computer.
        if focused && !self.was_focused && self.messages_elsewhere() {
            self.use_messages_here();
        }
        self.was_focused = focused;
        // A Signal chat that's on screen is read: the account's other devices are told.
        if focused && self.screenshot.is_none() {
            if let View::SignalChat(key) = &self.view {
                let newest = {
                    let s = self.signal.lock();
                    (s.link == Link::Ready && s.open.as_ref() == Some(key))
                        .then(|| s.messages.iter().filter(|m| !m.outgoing).map(|m| m.time_ms).max())
                        .flatten()
                };
                if let Some(up_to) = newest.filter(|t| *t > self.read_told.get(key).copied().unwrap_or(0)) {
                    self.read_told.insert(key.clone(), up_to);
                    self.signal.send(Command::MarkRead { key: key.clone(), up_to });
                }
            }
        }

    }

    /// Keeps the title's unread count, and blinks the taskbar while something is unread and the
    /// window isn't in front. Runs while the window is minimized too.
    fn attention(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let (page_title, listed, elsewhere, new_in_open) = {
            let mut s = self.shared.lock().unwrap();
            let listed = s.google_chats.iter().filter(|c| c.unread).count() as u32;
            (s.page_title.clone(), listed, s.elsewhere, std::mem::take(&mut s.new_in_open))
        };
        // Only services that are on count.
        let (sig_unread, incoming): (u32, u64) = if self.is_on(Source::Signal) {
            let s = self.signal.lock();
            (s.chats.iter().filter(|c| !c.muted && !c.archived).map(|c| c.unread).sum(), s.incoming)
        } else {
            (0, 0)
        };
        // While another computer has Messages, this one's list is old: it may be read by now.
        let google_on = self.is_on(Source::Messages) && !elsewhere;
        let google_unread = if google_on { parse_unread(&page_title).max(listed) } else { 0 };
        let unread = google_unread + sig_unread;
        let front = in_front(ctx, frame);
        // A restarted Signal counts from zero again. A message in the open chat isn't counted
        // unread, but still blinks if the window is away.
        let arrived = incoming > self.signal_incoming || (google_on && new_in_open);
        if front {
            self.new_while_away = false;
        } else if arrived {
            self.new_while_away = true;
        }
        // The Dock can't be told to stop bouncing, so macOS gets one bounce for each arrival.
        if cfg!(target_os = "macos") && !front && self.screenshot.is_none() && (arrived || google_unread > self.unread) {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
        }
        self.signal_incoming = incoming;
        self.unread = google_unread;
        let blink = !front && (unread > 0 || self.new_while_away) && self.screenshot.is_none();
        if blink != self.blinking {
            self.blinking = blink;
            set_blink(ctx, frame, blink);
        }
        let title = if unread > 0 { format!("({unread}) {APP_NAME}") } else { APP_NAME.to_owned() };
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some(path) = self.screenshot.clone() else { return };
        self.frames += 1;
        ctx.request_repaint();
        let settled = {
            let s = self.shared.lock().unwrap();
            s.loaded_at.is_some_and(|t| t.elapsed() >= Duration::from_millis(2500))
        };
        let timed_out = self.started.elapsed() >= Duration::from_secs(20);
        let no_web = self.webview_error.is_some();
        let native_view = self.view != View::Web && self.frames >= 120;
        let ready = if self.link_check {
            let link = self.signal.lock().link.clone();
            // The code screen needs a frame or two after the code arrives.
            let done = matches!(link, Link::Scan(_) | Link::Failed(_));
            if done && self.qr.is_none() && matches!(link, Link::Scan(_)) {
                false
            } else {
                done || self.started.elapsed() >= Duration::from_secs(30)
            }
        } else {
            settled || timed_out || no_web || native_view
        };
        if self.frames >= 120 && ready {
            if let Ok(s) = self.shared.lock() {
                eprintln!(
                    "status at capture: connected={} reports={} chats={} url={}",
                    s.connected,
                    s.reports,
                    s.google_chats.len(),
                    s.url
                );
            }
            match self.signal.lock().link.clone() {
                // Only the kind of address, never the code itself.
                Link::Scan(url) => eprintln!("signal at capture: Scan({}:…)", url.split(':').next().unwrap_or("")),
                other => eprintln!("signal at capture: {other:?}"),
            }
            let code = match capture::save_window_png(frame, &path) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("screenshot failed: {e}");
                    1
                }
            };
            std::process::exit(code);
        }
    }
}

impl eframe::App for DeskApp {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.attention(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        #[cfg(target_os = "linux")]
        crate::linux::pump(&ctx);
        if self.close_for_update(&ctx) {
            return;
        }
        let pal = self.palette(&ctx);
        let (bar_fill, list_fill) = (pal.bar, pal.list);

        // A click anywhere egui draws (the list, the bar, a Signal chat) means typing should go
        // to the app, not the web page: Windows otherwise keeps keyboard focus in the page's
        // own child window, even while it's hidden. (Clicks inside the page never reach egui.)
        if ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(wv) = &self.webview {
                let _ = wv.focus_parent();
            }
        }

        // A Signal being turned off, back on or started over; screens of services that are off.
        self.poll_signal();
        self.fix_view();

        // How a chat-menu action on the Google page went.
        let failed = self.shared.lock().unwrap().react_failed.take();
        if let Some(why) = failed {
            self.notice(format!("Couldn't react: {why}."));
        }
        // While Google's page is what's showing, its question is answered right there.
        let prompt = self.shared.lock().unwrap().action_prompt.take();
        if let (Some(prompt), Some(action)) = (prompt, self.google_action.as_mut()) {
            action.asking = true;
            action.prompt = (self.view != View::Web).then_some(prompt);
        }
        let result = self.shared.lock().unwrap().action_result.take();
        if let Some((state, _act, text)) = result {
            self.page_action_report(&state, &text);
        }
        if let Some(a) = self.google_action.as_ref().filter(|a| !a.asking) {
            if a.started.elapsed() > Duration::from_secs(15) {
                self.page_action_report("fail", "no answer from the page");
            } else {
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
        self.sync_archive(&ctx);

        // Real typing couldn't be used: send it the old way (whose result comes back as usual).
        let fallback = self.shared.lock().unwrap().send_fallback.take();
        if let (Some(reply_opened), Some((old, plain))) = (fallback, self.google_fallback.take()) {
            if let Some(wv) = &self.webview {
                let _ = wv.evaluate_script(if reply_opened { &plain } else { &old });
            }
        }

        // Only ever click while something the person chose to send is waiting.
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            let at = self.shared.lock().unwrap().click_at.take();
            let sending = self.google_sending.is_some()
                || self.image_draft.as_ref().is_some_and(|d| d.sending.is_some());
            if let (Some((x, y)), true, Some(wv)) = (at, sending, &self.webview) {
                #[cfg(target_os = "macos")]
                mac_click(wv, x * self.zoom(), y * self.zoom());
                #[cfg(target_os = "linux")]
                wv.click(x * self.zoom(), y * self.zoom());
                let _ = wv.focus_parent();
            }
        }

        if self.picker_uses_page() || self.archive_chosen.is_some() || self.google_action.is_some() {
            let at = self.shared.lock().unwrap().new_chat_click.take();
            if let (Some((x, y)), Some(wv)) = (at, &self.webview) {
                #[cfg(target_os = "macos")]
                mac_click(wv, x * self.zoom(), y * self.zoom());
                #[cfg(windows)]
                {
                    use wry::WebViewExtWindows;
                    cdp::click(&wv.webview(), x, y);
                }
                #[cfg(target_os = "linux")]
                wv.click(x * self.zoom(), y * self.zoom());
            }
        }

        // How sending through Google's page went. On failure the text goes back in the box.
        let sent = self.shared.lock().unwrap().send_result.take();
        if sent.is_some() {
            self.google_fallback = None;
        }
        if let Some((ok, why)) = sent {
            if ok {
                // Google may normalize the outgoing text or show only a media
                // label. Do not lock out the next paste until the 30s timeout.
                self.google_sending = None;
                if matches!(self.view, View::GoogleChat(_)) { self.focus_compose = true; }
            } else {
                if let Some((text, _)) = self.google_sending.take() {
                    if self.compose.trim().is_empty() {
                        self.compose = text;
                    }
                }
                self.google_notice = Some(if why == "noreply" {
                    "Google Messages offers Reply only in RCS chats, so it wasn't sent. Your text is back in the box; \
                     send it again to send it without the quote."
                        .to_owned()
                } else if let Some(seen) = why.strip_prefix("replymissing:") {
                    // An RCS chat whose Reply control wasn't found on the page.
                    format!(
                        "Google's Reply for that message wasn't found, so it wasn't sent (buttons seen: {seen}). \
                         Your text is back in the box; send it again to send it without the quote."
                    )
                } else {
                    let why = if why.is_empty() { "no reason given".to_owned() } else { why };
                    let what = if self.google_replying { "the reply" } else { "it" };
                    format!("Couldn't send {what} through Google Messages ({why}). Your text is back in the box.")
                });
            }
            self.google_replying = false;
        }

        // Signed in: the app's own screens take over from Google's page, unless the page was
        // asked for. Signed out (or not yet): Google's page shows, for signing in.
        // The page's address says "signed in" before its status report does, so going by it
        // too keeps Google's page from flashing up on a signed-in start.
        let connected = self.messages_connected() || crate::page_looks_connected(&self.shared.lock().unwrap().url);
        let (loaded_once, loading) = {
            let s = self.shared.lock().unwrap();
            (s.loaded_once, s.loading)
        };
        if self.view == View::Web && connected && !self.web_requested && !self.page_list_shown && self.screenshot.is_none() {
            self.view = View::Home;
        }
        if matches!(self.view, View::Home | View::GoogleChat(_))
            && self.setup.is_none()
            && (self.view != View::Home || self.signal.lock().link != Link::Ready)
            && !connected
            && loaded_once
            && !loading
            && !self.sample_google
            && self.is_on(Source::Messages)
        {
            self.view = View::Web;
        }
        self.check_setup();
        // A linked Signal that was being set up: back to the chats.
        if self.view == View::SignalSetup && self.signal.lock().link == Link::Ready && self.qr.is_some() {
            self.qr = None;
        }

        ui.painter().rect_filled(ui.max_rect(), 0.0, bar_fill);
        let line = egui::Stroke::new(1.0, theme::line(pal));
        egui::Panel::left("chats")
            .resizable(true)
            .show_separator_line(false)
            .default_size(326.0)
            // A large UI scale leaves less room than the list's usual smallest width.
            .size_range({
                let widest = 540.0_f32.min(ui.available_width() * 0.45);
                302.0_f32.min(widest)..=widest
            })
            .frame(egui::Frame::new().fill(list_fill).inner_margin(egui::Margin::symmetric(10, 0)))
            .show(ui, |ui| {
                if matches!(self.setup, Some(Setup::Checking | Setup::Choose)) {
                    return;
                }
                if let Some(Setup::Pairing { source, was_on }) = self.setup {
                    self.pairing_guide(ui, source, was_on);
                    return;
                }
                egui::Panel::bottom("sidebar-footer")
                    .resizable(false)
                    .frame(egui::Frame::new().fill(list_fill).inner_margin(egui::Margin::symmetric(0, 12)))
                    .show(ui, |ui| self.sidebar_footer(ui));
                self.chat_list(ui)
            });

        if self.view == View::Web {
            egui::Panel::top("web-toolbar")
                .exact_size(48.0)
                .resizable(false)
                .frame(egui::Frame::new().fill(list_fill).inner_margin(egui::Margin::symmetric(12, 6)))
                .show(ui, |ui| self.web_toolbar(ui));
        }
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, 0.0, pal.panel);
        ui.painter().vline(rect.left(), rect.y_range(), line);
        let ppp = ctx.pixels_per_point();
        let px = [
            (rect.min.x * ppp).round() as i32,
            (rect.min.y * ppp).round() as i32,
            ((rect.width() * ppp).round() as i32).max(1),
            ((rect.height() * ppp).round() as i32).max(1),
        ];
        if !self.sample_chats && self.webview.is_none() && self.webview_error.is_none() && self.is_on(Source::Messages) {
            self.create_webview(frame, &ctx, px);
            self.last_bounds = Some(px);
        }
        let resized = self.last_bounds != Some(px);
        self.last_bounds = Some(px);
        // Where the page goes: in the main area when it's what's showing, out of sight (but
        // still running, so its open chat keeps being read and stays marked read, and chat
        // actions can work its menus) behind the app's own screens, and hidden otherwise.
        // (The page is a window of its own that would cover the Settings dialog, so it steps
        // aside while that's open.)
        let mode: u8 = match self.view {
            // The new-chat picker: the page is out of the way, running if it's being read.
            _ if self.picker.is_some() => if self.picker_uses_page() { 2 } else { 0 },
            View::Web if self.page_ready(&ctx) && self.settings_tab.is_none() && !self.update_prompt_showing()
                && !matches!(self.setup, Some(Setup::Checking | Setup::Choose | Setup::Connected(_))) => 1,
            View::GoogleChat(_) => 2,
            _ if self.google_action.is_some() || self.archive_reading.is_some() => 2,
            _ => 0,
        };
        if let Some(wv) = &self.webview {
            if mode != self.web_mode && self.web_mode == 1 {
                // Take the keyboard away from the page before it leaves.
                let _ = wv.focus_parent();
            }
            // A page being hidden stays where it is: moving it first would flash it on screen.
            if mode != 0 && (mode != self.web_mode || resized) {
                // Out of sight is off the window's left edge at the same size, so it lays out as normal.
                let place = if mode == 2 { [-(px[2] + 200), px[1], px[2], px[3]] } else { px };
                let _ = wv.set_bounds(web_bounds(place));
            }
            if mode != self.web_mode {
                #[cfg(target_os = "linux")]
                wv.set_background(mode == 2);
                let _ = wv.set_visible(mode != 0);
                #[cfg(windows)]
                if mode == 2 {
                    // Showing the off-screen WebView2 child can reclaim keyboard focus.
                    let _ = wv.focus_parent();
                }
                if mode == 1 && self.screenshot.is_none() {
                    let _ = wv.focus();
                }
            }
        }
        self.web_mode = mode;

        // Keep an image with its own conversation. A delayed send result must
        // never clear the draft of a different conversation or a later attempt.
        if self.image_draft.as_ref().is_some_and(|d| d.chat != self.view) {
            self.image_draft = None;
        }
        if let Some((token, at)) = self.image_draft.as_ref().and_then(|d| d.sending) {
            let google = matches!(self.view, View::GoogleChat(_));
            let outcome = if google {
                self.shared.lock().unwrap().photo_result.take()
            } else {
                self.signal.lock().photo_result.take().map(|(t, ok)| (t, ok, String::new()))
            };
            if let Some((_, ok, why)) = outcome.filter(|r| r.0 == token) {
                if ok {
                    self.image_draft = None;
                    self.compose.clear();
                    self.reply_to = None;
                } else {
                    if google { self.google_notice = Some(why); }
                    if let Some(d) = &mut self.image_draft { d.sending = None; }
                }
                self.focus_compose = true;
            } else if google && at.elapsed() > Duration::from_secs(45) {
                self.google_notice = Some("Send unconfirmed. Check Google's page before retrying.".into());
                if let Some(d) = &mut self.image_draft { d.sending = None; }
            }
        }
        // A chat's first layout starts at its top: lay it out again before it is drawn.
        let filled = match &self.view {
            View::SignalChat(key) => self.signal.lock().open.as_deref() == Some(key.as_str()),
            View::GoogleChat(id) => {
                let open = self.sample_google || self.open_google_id().as_deref() == Some(id.as_str());
                let s = self.shared.lock().unwrap();
                (open && s.google_conv.as_ref().is_some_and(|(c, _)| c.id == *id))
                    || self.google_seen.iter().any(|c| c.id == *id)
            }
            _ => false,
        };
        if self.drawn.as_ref() != Some(&(self.view.clone(), filled)) {
            self.drawn = Some((self.view.clone(), filled));
            ctx.request_discard("chat changed");
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| match self.view.clone() {
            View::Web => {
                if let Some(err) = self.webview_error.clone() {
                    self.error_page(ui, &err);
                } else {
                    // Shown only for the moment before the web engine paints over it.
                    ui.centered_and_justified(|ui| {
                        ui.label(egui::RichText::new("Opening Messages…").weak());
                    });
                }
            }
            View::SignalChat(key) => self.signal_chat(ui, &key),
            View::SignalSetup => self.signal_setup(ui),
            View::GoogleChat(id) => self.google_chat(ui, &id),
            View::Home if self.setup == Some(Setup::Checking) => {
                ui.centered_and_justified(|ui| ui.label("Checking messaging connections…"));
            }
            View::Home if matches!(self.setup, Some(Setup::Choose | Setup::Connected(_))) => {}
            View::Home => self.home(ui),
        });
        self.picker_dialog(&ctx);
        self.setup_dialog(&ctx);
        self.update_dialog(&ctx);
        if let Some(tab) = self.settings_tab {
            self.settings_dialog(&ctx, tab);
        }

        if let Some((key, target_ms, original, mut text)) = self.editing.take() {
            let mut save = false;
            let mut cancel = false;
            let modal = egui::Modal::new(egui::Id::unique("edit-sent")).show(&ctx, |ui| {
                ui.set_width(360.0);
                ui.heading("Edit sent message");
                ui.add(egui::TextEdit::multiline(&mut text).desired_width(f32::INFINITY));
                ui.horizontal(|ui| {
                    cancel = ui.button("Cancel").clicked();
                    let changed = !text.trim().is_empty() && text.trim() != original.trim();
                    save = ui.add_enabled(changed, egui::Button::new("Save edit")).clicked();
                });
            });
            if save {
                self.signal.send(Command::Edit { key, target_ms, text: text.trim().to_owned() });
            } else if !cancel && !modal.should_close() {
                self.editing = Some((key, target_ms, original, text));
            }
        }
        self.google_question(&ctx);
        self.photo_viewer(&ctx);
        self.sync_page_list();
        let dark = self.palette(&ctx).dark;
        let state = (dark, ctx.input(|i| i.focused), ctx.system_theme());
        if self.frame_theme != Some(state) {
            let theme = if dark { egui::SystemTheme::Dark } else { egui::SystemTheme::Light };
            ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(theme));
            self.frame_theme = Some(state);
        }
        self.sync_web_theme(&ctx);
        self.update_title(&ctx);
        self.handle_screenshot(&ctx, frame);
    }
}

/// Whether this window is the one being used.
#[cfg(windows)]
fn in_front(_ctx: &egui::Context, frame: &eframe::Frame) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GetForegroundWindow, GA_ROOT};
    let Some(hwnd) = window_of(frame) else { return true };
    let front = unsafe { GetForegroundWindow() };
    !front.is_null() && unsafe { GetAncestor(front, GA_ROOT) } == hwnd
}

#[cfg(not(windows))]
fn in_front(ctx: &egui::Context, _frame: &eframe::Frame) -> bool {
    ctx.input(|i| i.focused && i.viewport().minimized != Some(true))
}

#[cfg(windows)]
fn window_of(frame: &eframe::Frame) -> Option<windows_sys::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as _),
        _ => None,
    }
}

/// The taskbar button blinks until told to stop, or until the window comes to the front.
#[cfg(windows)]
fn set_blink(_ctx: &egui::Context, frame: &eframe::Frame, on: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FlashWindowEx, FLASHWINFO, FLASHW_STOP, FLASHW_TIMERNOFG, FLASHW_TRAY};
    let Some(hwnd) = window_of(frame) else { return };
    let info = FLASHWINFO {
        cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
        hwnd,
        dwFlags: if on { FLASHW_TRAY | FLASHW_TIMERNOFG } else { FLASHW_STOP },
        uCount: if on { u32::MAX } else { 0 },
        dwTimeout: 0,
    };
    unsafe { FlashWindowEx(&info) };
}

/// macOS bounces once per message instead (see `attention`).
#[cfg(target_os = "macos")]
fn set_blink(_ctx: &egui::Context, _frame: &eframe::Frame, _on: bool) {}

/// The taskbar entry is marked urgent.
#[cfg(target_os = "linux")]
fn set_blink(ctx: &egui::Context, _frame: &eframe::Frame, on: bool) {
    let kind = if on { egui::UserAttentionType::Critical } else { egui::UserAttentionType::Reset };
    ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(kind));
}

fn row_menu_id(row: &Row) -> egui::Id {
    let tag = if row.source == Source::Messages { "m" } else { "s" };
    egui::Id::unique(("row-menu", tag, row.key.as_str()))
}

/// What a Google menu entry is called, for the note while it runs.
fn google_action_words(act: &str) -> &'static str {
    match act {
        "archive" => "Archiving in Google Messages",
        "block" => "Opening Block & report in Google Messages",
        "trash" => "Opening Move to trash in Google Messages",
        "mute" => "Changing mute in Google Messages",
        "unread" => "Marking as unread in Google Messages",
        "read" => "Marking as read in Google Messages",
        _ => "Working",
    }
}

/// A chat's options menu (the ⋮ button and right-click show the same one).
fn row_menu(ui: &mut egui::Ui, row: &Row) -> Option<RowAction> {
    ui.set_min_width(180.0);
    ui.spacing_mut().item_spacing.y = 1.0;
    ui.spacing_mut().button_padding = egui::vec2(10.0, 4.0);
    let mut act = None;
    let mut item = |ui: &mut egui::Ui, label: &str, a: RowAction| {
        if ui.button(label).clicked() {
            act = Some(a);
        }
    };
    match row.source {
        // The page's menu actions only reach chats in its inbox.
        Source::Messages if row.archived => item(ui, "Unarchive", RowAction::GoogleUnarchive),
        Source::Messages => {
            item(ui, "Archive", RowAction::Google("archive"));
            item(ui, "Block & report", RowAction::Google("block"));
            item(ui, "Move to trash", RowAction::Google("trash"));
            item(ui, "Mute", RowAction::Google("mute"));
            if row.unread > 0 {
                item(ui, "Mark as read", RowAction::Google("read"));
            } else {
                item(ui, "Mark as unread", RowAction::Google("unread"));
            }
            ui.separator();
            item(ui, "Open in Google's page", RowAction::GooglePage);
        }
        Source::Signal => {
            item(ui, "Delete", RowAction::SignalDelete);
            item(ui, if row.archived { "Unarchive" } else { "Archive" }, RowAction::SignalArchive(!row.archived));
            item(ui, if row.muted { "Unmute" } else { "Mute" }, RowAction::SignalMute(!row.muted));
            if row.unread > 0 {
                item(ui, "Mark as read", RowAction::SignalUnread(false));
            } else {
                item(ui, "Mark as unread", RowAction::SignalUnread(true));
            }
            ui.separator();
            ui.label(egui::RichText::new("Signal delete, archive and mute stay on this computer").small().weak());
        }
    }
    act
}

/// One row of the chat list: protocol badge, name, time, last message, unread count, and a
/// ⋮ button (or right-click) for the chat's options. Returns (row clicked, menu choice).
fn chat_row(ui: &mut egui::Ui, row: &Row, selected: bool, pal: &Palette, row_height: f32) -> (bool, Option<RowAction>) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, row_height), Sense::hover());
    let tag = if row.source == Source::Messages { "m" } else { "s" };
    let resp = ui.interact(rect, egui::Id::unique(("row", tag, row.key.as_str())), Sense::click());
    // The options button sits on top of the row's top-right corner.
    let dots_rect = Rect::from_min_size(egui::pos2(rect.max.x - 30.0, rect.min.y + 8.0), egui::vec2(24.0, 22.0));
    let dots = ui.interact(dots_rect, egui::Id::unique(("row-dots", tag, row.key.as_str())), Sense::click());
    let menu_id = row_menu_id(row);
    let menu_open = egui::Popup::is_id_open(ui.ctx(), menu_id);

    let visuals = ui.visuals().clone();
    let p = ui.painter_at(rect);
    let hovered = ui.rect_contains_pointer(rect);
    // The badge's ring takes the colour behind the row, so it looks cut out of the picture.
    let mut ring = pal.list;
    if selected {
        let fill = theme::selected_row(pal);
        p.rect_filled(rect, 10.0, fill);
        ring = fill;
    } else if hovered || menu_open {
        p.rect_filled(rect, 10.0, visuals.widgets.hovered.weak_bg_fill);
        ring = visuals.widgets.hovered.weak_bg_fill;
    }
    let text = visuals.text_color();
    let weak = visuals.weak_text_color();
    let strong = visuals.strong_text_color();
    let accent = visuals.hyperlink_color;

    // ⋮ drawn as three dots (no font needed), only while the row is pointed at or selected.
    if dots.hovered() || menu_open {
        p.rect_filled(dots_rect, 6.0, visuals.widgets.active.weak_bg_fill);
    }
    let show_dots = dots.hovered() || menu_open || hovered || selected;
    let dot_color = if dots.hovered() || menu_open { strong } else { weak };
    if show_dots {
        for i in -1..=1 {
            p.circle_filled(dots_rect.center() + egui::vec2(0.0, i as f32 * 4.5), 1.6, dot_color);
        }
    }

    // A round picture with the chat's initials, and the service's small badge on its corner.
    let av = egui::pos2(rect.min.x + 10.0 + 21.0, rect.center().y);
    draw_avatar(&p, av, 21.0, &row.name, row.group);
    let badge_c = av + egui::vec2(15.0, 14.0);
    p.circle_filled(badge_c, 9.0, ring);
    draw_badge(&p, badge_c, 7.0, row.source);
    let name_x = av.x + 21.0 + 12.0;

    let unread = row.unread > 0;
    let right_edge = if show_dots { dots_rect.min.x - 4.0 } else { rect.max.x - 12.0 };
    let time_color = if unread && !row.muted { accent } else { weak };
    let time = p.layout_no_wrap(row.time_label.clone(), FontId::proportional(11.5), time_color);
    let mut time_pos = egui::pos2(right_edge - time.size().x, rect.center().y - 20.0);
    p.galley(time_pos, time, time_color);
    if row.muted {
        // A small bell with a slash.
        let c = egui::pos2(time_pos.x - 10.0, rect.center().y - 12.0);
        draw_muted(&p, c, weak);
        time_pos.x -= 20.0;
    }

    let name_color = if selected { accent } else if unread { strong } else { text };
    let name = one_line(&p, &row.name, FontId::new(14.5, bold()), name_color, time_pos.x - name_x - 8.0);
    p.galley(egui::pos2(name_x, rect.center().y - 22.0), name, name_color);

    let mut snippet_right = rect.max.x - 12.0;
    if unread {
        let count = row.unread.min(99).to_string();
        let fill = if row.muted { weak.gamma_multiply(0.8) } else { accent };
        let on = if visuals.dark_mode && !row.muted { Color32::from_rgb(20, 22, 30) } else { Color32::WHITE };
        let g = p.layout_no_wrap(count, FontId::new(11.0, bold()), on);
        let w = (g.size().x + 12.0).max(20.0);
        let pill = Rect::from_center_size(egui::pos2(rect.max.x - 12.0 - w / 2.0, rect.center().y + 11.0), egui::vec2(w, 20.0));
        p.rect_filled(pill, 10.0, fill);
        p.galley(pill.center() - g.size() / 2.0, g, on);
        snippet_right = pill.min.x - 8.0;
    }
    let snippet = one_line(&p, &row.snippet, FontId::proportional(12.5), if unread { text } else { weak }, snippet_right - name_x);
    p.galley(egui::pos2(name_x, rect.center().y + 2.0), snippet, weak);

    let what = match row.source {
        Source::Messages => "Google Messages (SMS/RCS). Right-click for options.",
        Source::Signal if row.group => "Signal group. Right-click for options.",
        Source::Signal => "Signal. Right-click for options.",
    };
    let dots = dots.on_hover_text("Options");
    let resp = resp.on_hover_text(what);

    let mut act = None;
    // Menus open toward the left so they stay over the list, not under the web page.
    egui::Popup::menu(&dots)
        .id(menu_id)
        .align(egui::RectAlign::BOTTOM_END)
        .align_alternatives(&[egui::RectAlign::TOP_END])
        .show(|ui| act = row_menu(ui, row));
    egui::Popup::context_menu(&resp)
        .align(egui::RectAlign::BOTTOM_END)
        .align_alternatives(&[egui::RectAlign::TOP_END, egui::RectAlign::BOTTOM_START])
        .show(|ui| {
            if let Some(a) = row_menu(ui, row) {
                act = Some(a);
            }
        });
    (resp.clicked(), act)
}

/// Text cut to one line with "…" when it doesn't fit.
fn one_line(p: &egui::Painter, text: &str, font: FontId, color: Color32, max_width: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(text.to_owned(), egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping {
        max_width: max_width.max(12.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    p.layout_job(job)
}

/// The small mark next to each chat that says which service it's on: a rounded square with
/// M for Google Messages, a circle with S for Signal (neutral marks, not the services' logos).
fn draw_badge(p: &egui::Painter, c: Pos2, r: f32, source: Source) {
    let info = protocols::info(source);
    match info.shape {
        BadgeShape::RoundedSquare => {
            p.rect_filled(Rect::from_center_size(c, Vec2::splat(r * 2.0)), r * 0.45, info.badge);
            p.text(c, egui::Align2::CENTER_CENTER, info.letter, FontId::new(r * 1.25, bold()), Color32::WHITE);
        }
        BadgeShape::Circle => {
            p.circle_filled(c, r, info.badge);
            p.text(c, egui::Align2::CENTER_CENTER, info.letter, FontId::new(r * 1.3, bold()), Color32::WHITE);
        }
    }
}

/// A chat screen's header: the chat's picture with the service's badge, its name, a line
/// saying what it is, and optionally a button on the right. Returns whether it was clicked.
#[allow(clippy::too_many_arguments)]
/// The height of a chat's header, and of the list's top beside it.
const HEADER_HEIGHT: f32 = 64.0;

fn chat_header(
    ui: &mut egui::Ui,
    header: Rect,
    pal: &Palette,
    name: &str,
    group: bool,
    source: Source,
    what: &str,
) {
    ui.painter().rect_filled(header, 0.0, pal.list);
    ui.scope_builder(egui::UiBuilder::new().max_rect(header.shrink2(egui::vec2(24.0, 0.0))), |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let (r, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), Sense::hover());
            draw_avatar(ui.painter(), r.center(), 20.0, name, group);
            let bc = r.center() + egui::vec2(14.0, 14.0);
            ui.painter().circle_filled(bc, 8.5, pal.list);
            draw_badge(ui.painter(), bc, 6.5, source);
            let width = ui.available_width().max(64.0);
            let (text, _) = ui.allocate_exact_size(egui::vec2(width, 38.0), Sense::hover());
            for (label, font, color, y) in [
                (name, FontId::new(16.0, bold()), ui.visuals().strong_text_color(), 0.0),
                (what, FontId::proportional(11.5), ui.visuals().weak_text_color(), 22.0),
            ] {
                let galley = one_line(ui.painter(), label, font, color, width);
                ui.painter().galley(text.min + egui::vec2(0.0, y), galley, color);
            }
        });
    });
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().hline(header.x_range(), header.max.y, line);
}

/// A small "reply" arrow: up from the bottom right, then curving left to an arrowhead.
fn draw_reply_arrow(p: &egui::Painter, c: Pos2, color: Color32) {
    let stroke = egui::Stroke::new(1.7, color);
    let mut path: Vec<Pos2> = vec![egui::pos2(c.x + 6.0, c.y + 6.0), egui::pos2(c.x + 6.0, c.y + 2.0)];
    // A quarter turn from pointing up to pointing left.
    for i in 1..=6 {
        let a = std::f32::consts::FRAC_PI_2 * i as f32 / 6.0;
        path.push(egui::pos2(c.x + 1.0 + 5.0 * a.cos(), c.y + 2.0 - 5.0 * a.sin()));
    }
    path.push(egui::pos2(c.x - 6.0, c.y - 3.0));
    p.add(egui::Shape::line(path, stroke));
    p.line_segment([egui::pos2(c.x - 6.0, c.y - 3.0), egui::pos2(c.x - 2.5, c.y - 6.5)], stroke);
    p.line_segment([egui::pos2(c.x - 6.0, c.y - 3.0), egui::pos2(c.x - 2.5, c.y + 0.5)], stroke);
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// An on/off switch: a rounded track with a knob, accent-coloured when on.
fn toggle(ui: &mut egui::Ui, on: &mut bool, pal: &Palette) -> egui::Response {
    let size = egui::vec2(44.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let off_fill = ui.visuals().widgets.inactive.bg_fill;
    let track = Color32::from_rgb(
        egui::lerp(off_fill.r() as f32..=pal.accent.r() as f32, t) as u8,
        egui::lerp(off_fill.g() as f32..=pal.accent.g() as f32, t) as u8,
        egui::lerp(off_fill.b() as f32..=pal.accent.b() as f32, t) as u8,
    );
    let p = ui.painter();
    p.rect_filled(rect, size.y / 2.0, track);
    if resp.hovered() {
        p.rect_stroke(rect, size.y / 2.0, egui::Stroke::new(1.0, pal.accent), egui::StrokeKind::Outside);
    }
    let x = egui::lerp((rect.left() + 12.0)..=(rect.right() - 12.0), t);
    p.circle_filled(egui::pos2(x, rect.center().y), 9.0, Color32::WHITE);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, "On"));
    resp
}

/// The page shows a quoted message as "Name: text" (or just the text); split off the name.
fn split_quote(q: &str) -> (String, String) {
    match q.split_once(": ") {
        Some((who, text)) if who.chars().count() <= 40 && !who.contains('\n') => (who.trim().to_owned(), text.trim().to_owned()),
        _ => (String::new(), q.trim().to_owned()),
    }
}

/// Text as a JavaScript string literal with every character other than plain letters, digits
/// and spaces written as a \u escape, so no text can ever break out of the script it's put in.
fn js_string(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len() * 2 + 2);
    out.push('\'');
    for u in text.encode_utf16() {
        match u8::try_from(u) {
            Ok(b) if b.is_ascii_alphanumeric() || b == b' ' => out.push(b as char),
            _ => {
                let _ = write!(out, "\\u{u:04x}");
            }
        }
    }
    out.push('\'');
    out
}

/// Calm, distinct colours for chat pictures, picked by the chat's name.
const AVATAR_COLORS: &[Color32] = &[
    Color32::from_rgb(92, 107, 192),
    Color32::from_rgb(0, 137, 123),
    Color32::from_rgb(230, 112, 40),
    Color32::from_rgb(214, 51, 108),
    Color32::from_rgb(142, 68, 173),
    Color32::from_rgb(30, 136, 229),
    Color32::from_rgb(67, 160, 71),
    Color32::from_rgb(141, 110, 99),
    Color32::from_rgb(0, 151, 167),
    Color32::from_rgb(229, 57, 53),
];

/// Up to two initials from a name; none for phone numbers and the like.
fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().next())
        .filter(|c| c.is_alphabetic())
        .take(2)
        .flat_map(|c| c.to_uppercase())
        .collect()
}

/// A chat's round picture: its initials on a colour picked from the name, or a person
/// (two for a group) when the name has no letters to show.
fn draw_avatar(p: &egui::Painter, c: Pos2, r: f32, name: &str, group: bool) {
    let hash = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    let base = AVATAR_COLORS[hash as usize % AVATAR_COLORS.len()];
    let fill = Color32::WHITE.lerp_to_gamma(base, 0.18);
    let ink = base.lerp_to_gamma(Color32::BLACK, 0.33);
    p.circle_filled(c, r, fill);
    let letters = initials(name);
    if !letters.is_empty() && !group {
        p.text(c, egui::Align2::CENTER_CENTER, letters, FontId::new(r * 0.71, bold()), ink);
        return;
    }
    let person = |head: Pos2, scale: f32, color: Color32| {
        p.circle_filled(head, r * 0.27 * scale, color);
        // Shoulders: a circle's top, kept inside the picture.
        let body_c = head + egui::vec2(0.0, r * 0.78 * scale);
        let body_r = r * 0.5 * scale;
        let pts: Vec<Pos2> = (0..40)
            .map(|i| {
                let a = std::f32::consts::TAU * i as f32 / 40.0;
                let q = body_c + egui::vec2(a.cos(), a.sin()) * body_r;
                let d = q - c;
                if d.length() > r * 0.94 { c + d.normalized() * r * 0.94 } else { q }
            })
            .collect();
        p.add(egui::Shape::convex_polygon(pts, color, egui::Stroke::NONE));
    };
    if group {
        person(c + egui::vec2(-r * 0.3, -r * 0.2), 0.8, ink.gamma_multiply(0.75));
        person(c + egui::vec2(r * 0.22, -r * 0.12), 0.9, ink);
    } else {
        person(c + egui::vec2(0.0, -r * 0.22), 1.0, ink);
    }
}

/// A small bell with a slash through it (a muted chat).
fn draw_muted(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = egui::Stroke::new(1.3, color);
    let bell = vec![
        c + egui::vec2(-4.5, 3.0),
        c + egui::vec2(-3.5, -1.5),
        c + egui::vec2(-2.0, -4.0),
        c + egui::vec2(2.0, -4.0),
        c + egui::vec2(3.5, -1.5),
        c + egui::vec2(4.5, 3.0),
    ];
    p.add(egui::Shape::closed_line(bell, s));
    p.circle_filled(c + egui::vec2(0.0, 4.8), 1.3, color);
    p.line_segment([c + egui::vec2(-5.5, -5.0), c + egui::vec2(5.5, 6.0)], s);
}

/// A filled, rounded button in the theme's strong colour, for the main action on screen.
fn primary_button(ui: &mut egui::Ui, pal: &Palette, enabled: bool, text: &str) -> egui::Response {
    let b = egui::Button::new(egui::RichText::new(text).family(bold()).size(13.0).color(pal.sent_text))
        .fill(pal.sent)
        .corner_radius(9)
        .min_size(egui::vec2(0.0, 32.0));
    ui.add_enabled(enabled, b)
}

/// A send button with a paper-plane arrow.
fn send_button(ui: &mut egui::Ui, pal: &Palette, enabled: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), if enabled { Sense::click() } else { Sense::hover() });
    let c = rect.center();
    let fill = if !enabled {
        ui.visuals().widgets.inactive.weak_bg_fill
    } else if resp.hovered() {
        pal.sent.gamma_multiply(0.85)
    } else {
        pal.sent
    };
    let on = if enabled { pal.sent_text } else { ui.visuals().weak_text_color() };
    let p = ui.painter();
    p.rect_filled(rect, 9.0, fill);
    let tip = c + egui::vec2(7.5, 0.0);
    let wing_top = c + egui::vec2(-6.5, -7.0);
    let wing_bottom = c + egui::vec2(-6.5, 7.0);
    let notch = c + egui::vec2(-3.0, 0.0);
    p.add(egui::Shape::convex_polygon(vec![tip, wing_bottom, notch], on, egui::Stroke::NONE));
    p.add(egui::Shape::convex_polygon(vec![tip, notch, wing_top], on, egui::Stroke::NONE));
    resp
}

/// The rounded search box with a magnifying glass.
fn search_field(ui: &mut egui::Ui, text: &mut String) {
    let id = egui::Id::unique("chat-search");
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::F)) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let v = ui.visuals().clone();
    egui::Frame::new()
        .fill(v.panel_fill)
        .stroke(v.widgets.noninteractive.bg_stroke)
        .corner_radius(10)
        .inner_margin(egui::Margin { left: 12, right: 10, top: 1, bottom: 1 })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().interact_size.y = 20.0;
                let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 18.0), Sense::hover());
                let s = egui::Stroke::new(1.6, v.weak_text_color());
                let c = r.center() + egui::vec2(-1.5, -1.5);
                ui.painter().circle_stroke(c, 5.0, s);
                ui.painter().line_segment([c + egui::vec2(3.7, 3.7), c + egui::vec2(7.5, 7.5)], s);
                ui.add(
                    egui::TextEdit::singleline(text)
                        .id(id)
                        .hint_text("Search chats")
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::symmetric(0, 8))
                        .desired_width(ui.available_width()),
                );
            });
        });
}

/// A clickable status in the sidebar: badge, coloured dot, words.
fn status_item(ui: &mut egui::Ui, source: Source, color: Color32, text: &str) -> egui::Response {
    // A pill: service badge, words, and a coloured light at the end.
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(12.5), ui.visuals().text_color());
    let size = egui::vec2(45.0 + galley.size().x, 28.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let v = ui.visuals();
    let p = ui.painter();
    let fill = if resp.hovered() { v.widgets.hovered.weak_bg_fill } else { v.widgets.inactive.weak_bg_fill };
    p.rect_filled(rect, 14.0, fill);
    draw_badge(p, egui::pos2(rect.min.x + 5.0 + 9.0, rect.center().y), 9.0, source);
    let tx = rect.min.x + 27.0;
    p.galley(egui::pos2(tx, rect.center().y - galley.size().y / 2.0), galley.clone(), v.text_color());
    let light = egui::pos2(rect.right() - 10.0, rect.center().y);
    p.circle_filled(light, 6.5, color.gamma_multiply(0.25));
    p.circle_filled(light, 4.0, color);
    resp
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap());
    ui.add_space(6.0);
}

fn hint_button(ui: &mut egui::Ui, text: &str, button: &str) -> bool {
    hint(ui, text);
    let clicked = ui.button(button).clicked();
    ui.add_space(6.0);
    clicked
}

/// The emoji grid; returns the one clicked.
fn emoji_picker(ui: &mut egui::Ui) -> Option<&'static str> {
    let mut picked = None;
    ui.set_width(330.0);
    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
        for (group, list) in EMOJI {
            ui.label(egui::RichText::new(*group).small().weak());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
                for e in list.split(' ').filter(|e| !e.is_empty()) {
                    let b = egui::Button::new(egui::RichText::new(e).size(20.0)).frame(false).min_size(egui::vec2(34.0, 32.0));
                    if ui.add(b).clicked() {
                        picked = Some(e);
                    }
                }
            });
            ui.add_space(4.0);
        }
    });
    picked
}

/// Puts text where the cursor is in a text box (or at the end) and moves the cursor after it.
fn insert_at_cursor(ctx: &egui::Context, id: egui::Id, text: &mut String, insert: &str) {
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    let total = text.chars().count();
    let (start, end) = match state.cursor.char_range() {
        Some(r) => {
            let (a, b) = (r.primary.index.0.min(total), r.secondary.index.0.min(total));
            (a.min(b), a.max(b))
        }
        None => (total, total),
    };
    let byte = |i: usize| text.char_indices().nth(i).map(|(b, _)| b).unwrap_or(text.len());
    let (bs, be) = (byte(start), byte(end));
    text.replace_range(bs..be, insert);
    let after = start + insert.chars().count();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(after))));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

/// Draws one item of a long list; when it's out of sight and its height is known from an
/// earlier frame at this width, only its space is kept, so long chats scroll and redraw quickly.
fn culled<R>(ui: &mut egui::Ui, key: egui::Id, draw: impl FnOnce(&mut egui::Ui) -> Option<R>) -> Option<R> {
    let width = ui.available_width();
    if let Some((w, h)) = ui.data(|d| d.get_temp::<(f32, f32)>(key)) {
        let place = Rect::from_min_size(ui.cursor().min, egui::vec2(width, h));
        if (w - width).abs() < 0.5 && !ui.is_rect_visible(place) {
            ui.allocate_space(egui::vec2(width, h));
            return None;
        }
    }
    let inner = ui.scope(draw);
    let h = inner.response.rect.height();
    ui.data_mut(|d| d.insert_temp(key, (width, h)));
    inner.inner
}

/// egui moves a list that is held at its bottom only after laying it out, so a frame in which
/// the content changed height (a picture or preview arriving) is painted at the old place,
/// showing earlier messages for a moment. Such a frame is laid out again instead.
fn keep_bottom<R>(ui: &egui::Ui, list: &egui::scroll_area::ScrollAreaOutput<R>) {
    let id = list.id.with("content-height");
    // What is hidden above: it changes with the content and with the space the list has.
    let height = list.content_size.y - list.inner_rect.height();
    let before = ui.data_mut(|d| {
        let before = d.get_temp::<f32>(id);
        d.insert_temp(id, height);
        before
    });
    let at_bottom = list.state.unclamped_offset().y >= height - 1.0;
    if at_bottom && before.is_some_and(|b| (b - height).abs() > 0.5) {
        ui.ctx().request_discard("chat changed height");
    }
}

/// Where a bubble leaves the picture that was clicked.
fn open_photo_id() -> egui::Id {
    egui::Id::unique("open-photo")
}

fn photo_layout(m: &signal::Message) -> Vec<egui::TextureId> {
    m.photos.iter().filter_map(|p| p.texture().map(|t| t.id())).collect()
}

/// One message bubble with the message it quotes (if it's a reply) and its reactions. Hovering
/// shows small buttons beside it: a smiley that offers quick reactions (`choices`, empty when
/// it can't be reacted to) and a
/// Reply arrow (`can_reply`). Returns what was picked.
fn bubble(
    ui: &mut egui::Ui,
    m: &signal::Message,
    pal: &Palette,
    time: &str,
    mark: Option<signal::Status>,
    choices: &[&str],
    can_reply: bool,
    previews: &Previews,
) -> Option<BubbleAction> {
    let can_react = !choices.is_empty();
    let max_w = (ui.available_width() * 0.72).max(140.0);
    // A file's name isn't a link to preview.
    let link = if m.attachment_only { LinkView::None } else { bubble_link(m, previews) };
    let (fill, color) = if m.outgoing {
        (pal.sent, pal.sent_text)
    } else if pal.dark {
        (pal.received, ui.visuals().text_color())
    } else {
        (pal.received, pal.ink)
    };
    // A message of only a few emoji is shown big, as Signal does.
    let jumbo = m.text.chars().count() <= 12
        && m.text.chars().any(|c| c as u32 >= 0x2000)
        && !m.text.chars().any(|c| c.is_alphanumeric() || c.is_ascii_punctuation());
    let standalone = jumbo && m.photos.is_empty() && m.files.is_empty() && m.quote.is_none();
    let (fill, color) = if standalone {
        (Color32::TRANSPARENT, ui.visuals().text_color())
    } else { (fill, color) };
    let text_size = if jumbo { 32.0 } else { 14.5 };
    // Size the bubble to its text (up to max_w), so short messages get short bubbles.
    let p = ui.painter();
    let pictures: Vec<_> = m.photos.iter().filter_map(|p| p.texture().map(|t| (p, t))).collect();
    let hide_label = m.attachment_only && pictures.len() == m.photos.len() && !(pictures.is_empty() && m.files.is_empty());
    let mut save = None;
    let natural = [
        if pictures.is_empty() { 0.0 } else { 288.0 },
        if m.files.is_empty() { 0.0 } else { 250.0 },
        // Each line of a message that has several.
        m.text
            .lines()
            .map(|l| p.layout_no_wrap(l.to_owned(), FontId::proportional(text_size), color).size().x)
            .fold(0.0f32, f32::max),
        p.layout_no_wrap(time.to_owned(), FontId::proportional(10.5), color).size().x,
        // A quoted message: its writer and (one line of) its text, inside the quote box.
        m.quote.as_ref().map_or(0.0, |(who, text)| {
            let first = text.replace('\n', " ");
            p.layout_no_wrap(who.clone(), FontId::new(11.5, bold()), color)
                .size()
                .x
                .max(p.layout_no_wrap(first, FontId::proportional(12.5), color).size().x)
                + 20.0
        }),
        // A link's preview gets room to read.
        match &link {
            LinkView::Card { .. } => 270.0,
            LinkView::Loading(_) | LinkView::Ask(_) => 200.0,
            LinkView::None => 0.0,
        },
    ]
    .into_iter()
    .fold(0.0f32, f32::max);
    let content_w = natural.ceil().clamp(20.0, max_w);
    let bubble_w = content_w + 26.0;

    // The buttons beside the bubble (drawn only while the pointer is on this message), the
    // smiley nearest the bubble.
    #[derive(Clone, Copy, PartialEq)]
    enum Tool { React, Reply, Edit }
    let mut tools = Vec::new();
    if can_react { tools.push(Tool::React); }
    if can_reply { tools.push(Tool::Reply); }
    if can_reply && m.outgoing && m.editable { tools.push(Tool::Edit); }
    if m.outgoing { tools.reverse(); }
    let tool_w = 26.0;
    let strip_w = tools.len() as f32 * (tool_w + 2.0);
    let spacing = ui.spacing().item_spacing.x;
    // Tool, position and click response.
    let tool_strip = |ui: &mut egui::Ui| -> Vec<(Tool, Rect, egui::Response)> {
        tools
            .iter()
            .map(|&tool| {
                let (r, resp) = ui.allocate_exact_size(egui::vec2(tool_w, 26.0), Sense::click());
                ui.add_space(2.0 - spacing);
                (tool, r, resp)
            })
            .collect()
    };
    // In group chats, who wrote it, above the message.
    if !m.sender.is_empty() {
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(&m.sender).size(12.0).family(bold()).color(pal.accent));
        });
    }
    let row = ui.horizontal(|ui| {
        let mut buttons = Vec::new();
        if m.outgoing {
            ui.add_space((ui.available_width() - bubble_w - strip_w - spacing).max(0.0));
            buttons = tool_strip(ui);
        }
        // Rounded, with the corner nearest the sender tucked in, like a speech bubble.
        let corners = if m.outgoing {
            egui::CornerRadius { nw: 18, ne: 18, sw: 18, se: 5 }
        } else {
            egui::CornerRadius { nw: 18, ne: 18, sw: 5, se: 18 }
        };
        // Room at the bottom for the reaction badge that overlaps the bubble's edge.
        let bottom = if standalone { 1 } else if m.reactions.is_empty() { 7 } else { 10 };
        let frame = egui::Frame::new()
            .fill(fill)
            .stroke(if m.outgoing || standalone { egui::Stroke::NONE } else { egui::Stroke::new(1.0, theme::line(pal)) })
            .corner_radius(corners)
            .inner_margin(egui::Margin { left: 13, right: 13, top: if standalone { 1 } else { 7 }, bottom })
            .show(ui, |ui| {
                ui.set_width(content_w);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if let Some((who, text)) = &m.quote {
                        // The message this one replies to, in a tinted box with a bar on its left.
                        let tint = if m.outgoing || pal.dark {
                            Color32::from_white_alpha(28)
                        } else {
                            Color32::from_black_alpha(14)
                        };
                        let bar = if m.outgoing { color.gamma_multiply(0.85) } else { pal.accent };
                        let q = egui::Frame::new()
                            .fill(tint)
                            .corner_radius(8)
                            .inner_margin(egui::Margin { left: 11, right: 8, top: 4, bottom: 5 })
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 0.0;
                                if !who.is_empty() {
                                    ui.label(egui::RichText::new(who).size(11.5).family(bold()).color(color));
                                }
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(text.replace('\n', " ")).size(12.5).color(color.gamma_multiply(0.85)),
                                    )
                                    .truncate(),
                                );
                            })
                            .response
                            .rect;
                        let left = egui::CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 };
                        ui.painter().rect_filled(Rect::from_min_size(q.min, egui::vec2(3.0, q.height())), left, bar);
                        ui.add_space(3.0);
                    }
                    for (photo, texture) in pictures {
                        let size = texture.resolution_vec2();
                        let scale = (content_w / size.x).min(300.0 / size.y).min(1.0);
                        let image = egui::Image::new((texture.id(), size * scale)).corner_radius(8).sense(egui::Sense::click());
                        if ui.add(image).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            ui.data_mut(|d| d.insert_temp(open_photo_id(), photo.clone()));
                        }
                    }
                    for file in &m.files {
                        let tint = if m.outgoing || pal.dark {
                            Color32::from_white_alpha(28)
                        } else {
                            Color32::from_black_alpha(14)
                        };
                        if file_card(ui, file, color, tint) {
                            save = Some(file.clone());
                        }
                        ui.add_space(3.0);
                    }
                    if !hide_label && !m.text.is_empty() {
                        message_text(ui, &m.text, text_size, color);
                    }
                    if !matches!(link, LinkView::None) {
                        ui.add_space(4.0);
                        let tint = if m.outgoing || pal.dark {
                            Color32::from_white_alpha(28)
                        } else {
                            Color32::from_black_alpha(14)
                        };
                        // The same link can be in several messages, so each card's id is the message's.
                        let id = egui::Id::unique(("link-card", m.time_ms, m.author.as_str(), m.outgoing));
                        bubble_link_card(ui, &link, previews, color, tint, pal, id);
                    }
                });
            });
        if !m.outgoing {
            buttons = tool_strip(ui);
        }
        (buttons, frame.response.rect)
    });
    let (buttons, bubble_rect) = row.inner;

    let mut picked = save.map(BubbleAction::Save);
    let popup_id = egui::Id::unique(("react", m.time_ms, m.author.as_str()));
    let popup_open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let pointer_here = popup_open || ui.rect_contains_pointer(row.response.rect);
    for (tool, rect, resp) in buttons {
        let smiley = tool == Tool::React;
        if pointer_here {
            let v = ui.visuals();
            if resp.hovered() || (smiley && popup_open) {
                ui.painter().circle_filled(rect.center(), 12.0, v.widgets.hovered.weak_bg_fill);
            }
            if smiley {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "🙂", FontId::proportional(15.0), v.text_color());
            } else if tool == Tool::Edit {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Edit", FontId::proportional(12.0), v.text_color());
            } else {
                draw_reply_arrow(ui.painter(), rect.center(), v.text_color());
            }
        }
        if tool == Tool::Edit {
            if resp.on_hover_text(if can_react && choices != GOOGLE_REACTIONS { "Edit message" } else { "Edit in Google Messages if available" }).clicked() {
                picked = Some(BubbleAction::Edit);
            }
            continue;
        }
        if !smiley {
            if resp.on_hover_text("Reply").clicked() {
                picked = Some(BubbleAction::Reply);
            }
            continue;
        }
        let resp = resp.on_hover_text("React");
        egui::Popup::menu(&resp)
            .id(popup_id)
            .align(if m.outgoing { egui::RectAlign::TOP_END } else { egui::RectAlign::TOP_START })
            .align_alternatives(&[egui::RectAlign::BOTTOM_START, egui::RectAlign::BOTTOM_END])
            .show(|ui| {
                ui.horizontal(|ui| {
                    for e in choices {
                        let chosen = m.mine.as_deref() == Some(*e);
                        let b = egui::Button::new(egui::RichText::new(*e).size(22.0))
                            .frame(chosen)
                            .min_size(egui::vec2(36.0, 34.0));
                        if ui.add(b).on_hover_text(if chosen { "Take back" } else { "" }).clicked() {
                            picked = Some(BubbleAction::React((*e).to_owned()));
                        }
                    }
                    // Reply, in line with the reactions.
                    if can_reply {
                        ui.separator();
                        let b = egui::Button::new(egui::RichText::new("Reply").size(13.5))
                            .frame(false)
                            .min_size(egui::vec2(0.0, 34.0));
                        if ui.add(b).on_hover_text("Reply to this message, quoting it").clicked() {
                            picked = Some(BubbleAction::Reply);
                        }
                    }
                });
            });
    }

    // Reactions as small round badges hanging off the bubble's bottom edge (bottom-right for
    // received messages, bottom-left for sent ones), as Signal shows them. Clicking one adds
    // (or takes back) that reaction.
    if !m.reactions.is_empty() {
        let v = ui.visuals().clone();
        let chip_h = 22.0;
        let gap = 3.0;
        let chips: Vec<(String, Arc<egui::Galley>, f32)> = m
            .reactions
            .iter()
            .map(|(e, n)| {
                let label = if *n > 1 { format!("{e} {n}") } else { e.clone() };
                let g = ui.painter().layout_no_wrap(label, FontId::proportional(16.0), v.text_color());
                let w = (g.size().x + 4.0).max(chip_h);
                (e.clone(), g, w)
            })
            .collect();
        let total: f32 = chips.iter().map(|c| c.2).sum::<f32>() + gap * (chips.len() as f32 - 1.0);
        let mut x = if m.outgoing { bubble_rect.min.x + 8.0 } else { bubble_rect.max.x - 8.0 - total };
        // Keep the glyph on the chat background for contrast without a badge.
        let inside = 2.0;
        let top = bubble_rect.max.y - inside;
        // The space the badges take below the bubble.
        ui.add_space(chip_h - inside);
        for (e, g, w) in chips {
            let r = Rect::from_min_size(egui::pos2(x, top), egui::vec2(w, chip_h));
            x += w + gap;
            let id = egui::Id::unique(("reaction", m.time_ms, m.author.as_str(), e.as_str()));
            // Google's own list limits which of its badges can be chosen.
            let google = choices == GOOGLE_REACTIONS;
            let usable = can_react && (!google || choices.contains(&e.as_str()));
            let resp = ui.interact(r, id, if usable { Sense::click() } else { Sense::hover() });
            let mine = m.mine.as_deref() == Some(e.as_str());
            let p = ui.painter();
            p.galley(r.center() - g.size() / 2.0, g, v.text_color());
            let resp = resp.on_hover_text(match (usable, google, mine) {
                (false, _, _) => "Reaction",
                // The page doesn't say which reactions are this account's.
                (true, true, _) => "Add or take back this reaction",
                (true, false, true) => "Your reaction (click to take back)",
                (true, false, false) => "Add this reaction",
            });
            if resp.clicked() {
                picked = Some(BubbleAction::React(e));
            }
        }
        ui.add_space(4.0);
    }
    if !time.is_empty() || mark.is_some() {
        let (mut stamp, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 14.0), Sense::hover());
        if let Some(status) = mark {
            let width = status_width(status);
            let at = Rect::from_min_size(egui::pos2(stamp.max.x - 4.0 - width, stamp.min.y), egui::vec2(width, stamp.height()));
            draw_status(ui.painter(), at, status, ui.visuals().weak_text_color(), pal.accent, ui.visuals().panel_fill);
            let note = if m.status_note.is_empty() { status_word(status) } else { &m.status_note };
            ui.interact(at, egui::Id::unique(("status", m.time_ms, m.author.as_str())), Sense::hover()).on_hover_text(note);
            stamp.max.x = at.min.x - 1.0;
        }
        let (pos, align) = if m.outgoing {
            (stamp.right_center() - egui::vec2(4.0, 0.0), egui::Align2::RIGHT_CENTER)
        } else {
            (stamp.left_center() + egui::vec2(4.0, 0.0), egui::Align2::LEFT_CENTER)
        };
        ui.painter().text(pos, align, time, FontId::proportional(11.0), ui.visuals().weak_text_color());
    }
    picked
}

fn status_word(status: signal::Status) -> &'static str {
    use signal::Status::*;
    match status {
        None => "",
        Sending => "Sending",
        Sent => "Sent",
        Delivered => "Delivered",
        Read => "Read",
    }
}

fn status_width(status: signal::Status) -> f32 {
    if status >= signal::Status::Delivered { 19.0 } else { 12.0 }
}

/// Signal's marks: one ringed check when sent, two when delivered, two filled ones when read,
/// and an empty ring while sending.
fn draw_status(p: &egui::Painter, rect: Rect, status: signal::Status, muted: Color32, accent: Color32, behind: Color32) {
    use signal::Status::*;
    let rings: &[f32] = if status >= Delivered { &[6.0, 13.0] } else { &[6.0] };
    for x in rings {
        let c = egui::pos2(rect.min.x + x, rect.center().y);
        let ink = if status == Read {
            p.circle(c, 5.5, accent, egui::Stroke::new(1.0, behind));
            behind
        } else {
            p.circle(c, 5.5, behind, egui::Stroke::new(1.0, muted));
            muted
        };
        if status != Sending {
            let check = [c + egui::vec2(-2.6, 0.1), c + egui::vec2(-0.7, 2.0), c + egui::vec2(2.8, -1.8)];
            p.line(check.to_vec(), egui::Stroke::new(1.3, ink));
        }
    }
}

/// What a message bubble shows for the link in it.
enum LinkView {
    None,
    /// Someone else's link: its page is only fetched when the person asks.
    Ask(String),
    Loading(String),
    Card { url: String, site: String, title: String, description: String, picture: Option<egui::TextureHandle> },
}

/// The link preview for a message: the fetched one, else the one the message came with (Signal),
/// fetching it for links the person sent and offering it for links others sent.
/// A message's text, with its web links underlined and opening in the browser.
fn message_text(ui: &mut egui::Ui, text: &str, size: f32, color: Color32) {
    let links = linkpreview::links(text);
    if links.is_empty() {
        ui.add(egui::Label::new(egui::RichText::new(text).size(size).color(color)).wrap());
        return;
    }
    let plain = egui::TextFormat::simple(FontId::proportional(size), color);
    let mut linked = plain.clone();
    linked.underline = egui::Stroke::new(1.0, color);
    let mut job = egui::text::LayoutJob::default();
    let mut at = 0;
    for (range, _) in &links {
        job.append(&text[at..range.start], 0.0, plain.clone());
        job.append(&text[range.clone()], 0.0, linked.clone());
        at = range.end;
    }
    job.append(&text[at..], 0.0, plain);
    let (pos, galley, response) = egui::Label::new(job).wrap().sense(egui::Sense::click()).layout_in_ui(ui);
    egui::text_selection::LabelSelectionState::label_text_selection(
        ui, &response, pos, galley.clone(), color, egui::Stroke::NONE,
    );
    let Some(pointer) = response.hover_pos() else { return };
    let Some(byte) = byte_under(&galley, text, (pointer - pos).to_pos2()) else { return };
    if let Some((_, url)) = links.iter().find(|(range, _)| range.contains(&byte)) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if response.clicked() {
            crate::shell::open_in_browser(url);
        }
        response.on_hover_text(url);
    }
}

/// The character (as a byte offset) drawn at `at`, not merely the nearest one.
fn byte_under(galley: &egui::Galley, text: &str, at: Pos2) -> Option<usize> {
    let mut chars = 0;
    let mut under = None;
    for row in &galley.rows {
        for glyph in &row.row.glyphs {
            if glyph.logical_rect().translate(row.pos.to_vec2()).contains(at) {
                under = Some(chars);
            }
            chars += 1;
        }
        chars += usize::from(row.ends_with_newline);
    }
    under.and_then(|i| text.char_indices().nth(i)).map(|(byte, _)| byte)
}

#[test]
fn a_link_is_hit_after_emoji_newlines_and_wrapping() {
    let text = "Hi 👍\nsee https://example.com/a/very/long/path/that/has/to/wrap/onto/more/rows ok";
    let ctx = egui::Context::default();
    let mut found = Vec::new();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        let job = egui::text::LayoutJob::simple(text.to_owned(), FontId::proportional(14.0), Color32::WHITE, 120.0);
        let galley = ui.painter().layout_job(job);
        assert!(galley.rows.len() > 3);
        for row in &galley.rows {
            for glyph in &row.row.glyphs {
                let at = glyph.logical_rect().translate(row.pos.to_vec2()).center();
                if let Some(byte) = byte_under(&galley, text, at) {
                    found.push((glyph.chr, text[byte..].chars().next().unwrap()));
                }
            }
        }
    });
    output.textures_delta.clear();
    assert!(found.len() > 40);
    assert!(found.iter().all(|(drawn, hit)| drawn == hit), "{found:?}");
}

fn bubble_link(m: &signal::Message, previews: &Previews) -> LinkView {
    let carried = m.link.as_ref().filter(|l| linkpreview::allowed(&l.url));
    let Some(url) = carried.map(|l| l.url.clone()).or_else(|| linkpreview::first_url(&m.text)) else {
        return LinkView::None;
    };
    let by_itself = m.outgoing || linkpreview::loads_by_itself(&url);
    if by_itself {
        previews.request(&url);
    }
    match (previews.get(&url), carried) {
        (Some(Shown::Ready(c, picture)), _) => LinkView::Card {
            url,
            site: c.site.clone(),
            title: c.title.clone(),
            description: c.description.clone(),
            picture,
        },
        (_, Some(l)) => LinkView::Card {
            site: link_host(&url),
            title: if l.title.is_empty() { link_host(&url) } else { l.title.clone() },
            description: l.description.clone(),
            url,
            picture: None,
        },
        (Some(Shown::Loading), _) => LinkView::Loading(url),
        (Some(Shown::Failed), _) => LinkView::None,
        (None, _) if by_itself => LinkView::Loading(url),
        (None, _) => LinkView::Ask(url),
    }
}

fn link_host(url: &str) -> String {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_owned()))
        .unwrap_or_default()
}

/// Text cut to a few lines with "…".
fn rows_galley(ui: &egui::Ui, text: &str, font: FontId, color: Color32, width: f32, rows: usize) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, width);
    job.wrap.max_rows = rows;
    ui.painter().layout_job(job)
}

/// The part of a picture that fills a box of another shape without stretching (centred).
fn cover_uv(picture: Vec2, target: Vec2) -> Rect {
    let (src, dst) = (picture.x / picture.y.max(1.0), target.x / target.y.max(1.0));
    if src > dst {
        let w = dst / src;
        Rect::from_min_max(egui::pos2((1.0 - w) / 2.0, 0.0), egui::pos2((1.0 + w) / 2.0, 1.0))
    } else {
        let h = src / dst;
        Rect::from_min_max(egui::pos2(0.0, (1.0 - h) / 2.0), egui::pos2(1.0, (1.0 + h) / 2.0))
    }
}

/// A file in a message bubble: its name, kind and size. Returns whether it should be downloaded;
/// a file already downloaded is opened.
fn file_card(ui: &mut egui::Ui, file: &FileRef, color: Color32, tint: Color32) -> bool {
    let width = ui.available_width();
    let state = file.state();
    let hint = match &state {
        FileState::Idle => "Click to open",
        FileState::Getting => "Downloading…",
        FileState::Saved(_) => "In Downloads",
        FileState::Failed => "Couldn't download. Click to retry",
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 44.0), Sense::click());
    ui.painter().rect_filled(rect, 10, tint);
    let text = rect.shrink2(egui::vec2(10.0, 6.0));
    let name = rows_galley(ui, &format!("📎 {}", file.name), FontId::new(13.0, bold()), color, text.width(), 1);
    ui.painter().galley(text.min, name, color);
    let about = rows_galley(ui, &format!("{} · {hint}", file.about()), FontId::proportional(11.0), color.gamma_multiply(0.75), text.width(), 1);
    ui.painter().galley(egui::pos2(text.min.x, text.max.y - about.size().y), about, color);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(file.name.as_str());
    if !response.clicked() {
        return false;
    }
    match state {
        FileState::Saved(path) if path.is_file() => shell::open_download(&path),
        FileState::Getting => {}
        _ => return true,
    }
    false
}

/// A link's preview inside its message bubble: the page's picture, title, description and site.
/// Clicking it opens the link in the browser.
fn bubble_link_card(
    ui: &mut egui::Ui,
    link: &LinkView,
    previews: &Previews,
    color: Color32,
    tint: Color32,
    pal: &Palette,
    id: egui::Id,
) {
    let width = ui.available_width();
    match link {
        LinkView::None => {}
        LinkView::Ask(url) => {
            let text = egui::RichText::new(format!("Show a preview of {}", link_host(url))).size(12.0).color(color);
            let b = egui::Button::new(text).fill(tint).stroke(egui::Stroke::NONE).corner_radius(10).min_size(egui::vec2(0.0, 26.0));
            if ui.add(b).on_hover_text("Fetches the page's title and picture").clicked() {
                previews.request(url);
            }
        }
        LinkView::Loading(url) => {
            egui::Frame::new().fill(tint).corner_radius(10).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.set_width(width - 20.0);
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(12.0).color(color));
                    ui.label(egui::RichText::new(format!("Getting a preview of {}…", link_host(url))).size(12.0).color(color));
                });
            });
        }
        LinkView::Card { url, site, title, description, picture } => {
            let resp = egui::Frame::new()
                .fill(tint)
                .corner_radius(10)
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if let Some(tex) = picture {
                        let size = tex.resolution_vec2();
                        let h = (width * size.y / size.x.max(1.0)).clamp(70.0, 180.0);
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, h), Sense::hover());
                        egui::Image::new((tex.id(), rect.size()))
                            .uv(cover_uv(size, rect.size()))
                            .corner_radius(egui::CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 })
                            .paint_at(ui, rect);
                    }
                    egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 7, bottom: 8 }).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let w = width - 20.0;
                        ui.set_width(w);
                        ui.label(rows_galley(ui, title, FontId::new(13.0, bold()), color, w, 2));
                        if !description.is_empty() {
                            ui.label(rows_galley(ui, description, FontId::proportional(12.0), color.gamma_multiply(0.85), w, 2));
                        }
                        ui.label(rows_galley(ui, site, FontId::proportional(11.0), color.gamma_multiply(0.65), w, 1));
                    });
                })
                .response;
            let resp = ui
                .interact(resp.rect, id, Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(url.as_str());
            if resp.hovered() {
                ui.painter().rect_stroke(resp.rect, 10, egui::Stroke::new(1.0, pal.accent), egui::StrokeKind::Inside);
            }
            if resp.clicked() {
                shell::open_in_browser(url);
            }
        }
    }
}

/// The preview of the link being written, above the message box. Returns whether × was clicked.
fn compose_preview(ui: &mut egui::Ui, pal: &Palette, url: &str, shown: &Shown) -> bool {
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    let v = ui.visuals().clone();
    let mut close = false;
    egui::Frame::new()
        .fill(pal.list)
        .stroke(line)
        .corner_radius(12)
        .inner_margin(egui::Margin { left: 8, right: 6, top: 8, bottom: 8 })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (thumb, _) = ui.allocate_exact_size(egui::vec2(56.0, 56.0), Sense::hover());
                match shown {
                    Shown::Ready(_, Some(tex)) => {
                        egui::Image::new((tex.id(), thumb.size()))
                            .uv(cover_uv(tex.resolution_vec2(), thumb.size()))
                            .corner_radius(8)
                            .paint_at(ui, thumb);
                    }
                    Shown::Loading => {
                        ui.painter().rect_filled(thumb, 8, pal.received);
                        ui.put(thumb.shrink(18.0), egui::Spinner::new().color(v.weak_text_color()));
                    }
                    _ => {
                        ui.painter().rect_filled(thumb, 8, pal.received);
                        draw_link_mark(ui.painter(), thumb.center(), v.weak_text_color());
                    }
                }
                ui.add_space(4.0);
                let text_w = ui.available_width() - 34.0;
                ui.vertical(|ui| {
                    ui.set_width(text_w);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let strong = v.strong_text_color();
                    match shown {
                        Shown::Ready(card, _) => {
                            ui.label(rows_galley(ui, &card.title, FontId::new(13.0, bold()), strong, text_w, 1));
                            if !card.description.is_empty() {
                                ui.label(rows_galley(ui, &card.description, FontId::proportional(12.0), v.text_color(), text_w, 1));
                            }
                            ui.label(rows_galley(ui, &card.site, FontId::proportional(11.0), v.weak_text_color(), text_w, 1));
                        }
                        _ => {
                            ui.label(egui::RichText::new("Getting a preview…").size(13.0).family(bold()).color(strong));
                            ui.label(egui::RichText::new(link_host(url)).size(11.0).color(v.weak_text_color()));
                        }
                    }
                });
                let x = egui::Button::new(egui::RichText::new("×").size(13.0)).frame(false).corner_radius(13).min_size(egui::vec2(26.0, 26.0));
                if ui.add(x).on_hover_text("Send without the preview").clicked() {
                    close = true;
                }
            });
        });
    close
}

/// Two linked rings: a plain "link" mark.
fn draw_link_mark(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = egui::Stroke::new(2.0, color);
    for (dx, dy) in [(-4.0, 4.0), (4.0, -4.0)] {
        let r = Rect::from_center_size(c + egui::vec2(dx, dy), egui::vec2(16.0, 9.0));
        let rot = egui::emath::Rot2::from_angle(-std::f32::consts::FRAC_PI_4);
        let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()]
            .map(|q| c + egui::vec2(dx, dy) + rot * (q - r.center()));
        p.add(egui::Shape::closed_line(corners.to_vec(), s));
    }
}

// Some apps put both a bitmap and its URL on the clipboard. egui-winit
// reports only text in that case. Read pixels only for a composer paste.
fn clipboard_picture() -> Option<Arc<egui::ColorImage>> {
    let raw = arboard::Clipboard::new().ok()?.get_image().ok()?;
    Some(Arc::new(egui::ColorImage::from_rgba_unmultiplied(
        [raw.width, raw.height], &raw.bytes,
    )))
}

fn take_pasted_image(events: &mut Vec<egui::Event>, fallback: impl FnOnce() -> Option<Arc<egui::ColorImage>>)
    -> Option<Arc<egui::ColorImage>>
{
    let pos = events.iter().rposition(|e| matches!(e, egui::Event::PasteImage(_) | egui::Event::Paste(_)))?;
    let image = match &events[pos] {
        egui::Event::PasteImage(image) => image.clone(),
        egui::Event::Paste(_) => fallback()?,
        _ => return None,
    };
    events.remove(pos);
    Some(image)
}

#[test]
fn composer_paste_respects_clipboard_formats() {
    let mut events = vec![egui::Event::Paste("caption".into())];
    assert!(take_pasted_image(&mut events, || None).is_none());
    assert!(matches!(&events[..], [egui::Event::Paste(s)] if s == "caption"));
    let image = Arc::new(egui::ColorImage::from_rgba_unmultiplied([1, 1], &[0; 4]));
    assert!(take_pasted_image(&mut events, || Some(image.clone())).is_some());
    assert!(events.is_empty());
    events.push(egui::Event::PasteImage(image));
    assert!(take_pasted_image(&mut events, || panic!("already have pixels")).is_some());
    assert!(events.is_empty());
}

/// The message box's right-click menu: cut, copy, paste, select all.
fn edit_menu(ui: &mut egui::Ui, id: egui::Id, chars: usize) {
    let ctx = ui.ctx().clone();
    let run = |cmd: egui::ViewportCommand| {
        ctx.memory_mut(|m| m.request_focus(id));
        ctx.send_viewport_cmd(cmd);
    };
    if ui.button("Cut").clicked() {
        run(egui::ViewportCommand::RequestCut);
        ui.close();
    }
    if ui.button("Copy").clicked() {
        run(egui::ViewportCommand::RequestCopy);
        ui.close();
    }
    if ui.button("Paste").clicked() {
        run(egui::ViewportCommand::RequestPaste);
        ui.close();
    }
    ui.separator();
    if ui.add_enabled(chars > 0, egui::Button::new("Select all")).clicked() {
        if let Some(mut state) = egui::TextEdit::load_state(&ctx, id) {
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(chars),
            )));
            state.store(&ctx, id);
        }
        ctx.memory_mut(|m| m.request_focus(id));
        ui.close();
    }
}

/// A made-up picture for the check's sample previews: sky and two ridges.
fn sample_picture(sky: [u8; 3], low: [u8; 3], ridge: [u8; 3]) -> egui::ColorImage {
    let (w, h) = (480usize, 270usize);
    let mut px = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (fx, t) = (x as f32 / w as f32, y as f32 / h as f32);
            let near = 0.74 + 0.07 * (fx * 5.0 + 1.0).sin();
            let far = 0.52 + 0.11 * (fx * 7.0).sin() + 0.04 * (fx * 19.0).sin();
            let c = if t > near {
                ridge.map(|v| (v as f32 * 0.6) as u8)
            } else if t > far {
                ridge
            } else {
                let k = t / 0.6;
                [0, 1, 2].map(|i| (sky[i] as f32 + (low[i] as f32 - sky[i] as f32) * k.min(1.0)) as u8)
            };
            px.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([w, h], &px)
}

const SAMPLE_LINK_1: &str = "https://example.org/trails/ridge-loop";
const SAMPLE_LINK_2: &str = "https://example.com/visit/parking";

fn about_panel(ui: &mut egui::Ui, pal: &Palette, height: f32) {
    ui.vertical_centered(|ui| {
        ui.add_space(((height - 216.0) / 2.0).max(8.0));
        draw_logo(ui, 68.0);
        ui.add_space(8.0);
        ui.label(egui::RichText::new(APP_NAME).family(bold()).size(26.0).color(ui.visuals().strong_text_color()));
        ui.label(egui::RichText::new(format!("Version {} build {}", env!("CARGO_PKG_VERSION"), include_str!("build_number").trim())).size(14.0).color(pal.accent));
        ui.add_space(12.0);
        let description = egui::RichText::new(
            "Read, search, and reply to Google Messages and Signal chats in one desktop window."
        ).size(14.5);
        ui.add_sized([350.0, 54.0], egui::Label::new(description).wrap().halign(egui::Align::Center));
    });
}

fn draw_logo(ui: &mut egui::Ui, size: f32) {
    let id = egui::Id::unique("grapevine-logo");
    let logo = ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
        let (rgba, n) = crate::icon_rgba();
        let image = egui::ColorImage::from_rgba_unmultiplied([n as usize; 2], &rgba);
        let logo = ui.ctx().load_texture("grapevine-logo", image, egui::TextureOptions::LINEAR);
        ui.ctx().data_mut(|d| d.insert_temp(id, logo.clone()));
        logo
    });
    ui.image((logo.id(), egui::vec2(size, size)));
}

/// Signal's encrypted database and its key live here.
fn signal_dir() -> PathBuf {
    crate::app_folder().join("Signal")
}

/// "Start over" for a Signal that isn't linked (or whose database is broken): its folder is
/// moved aside and cleared, so the next start makes a fresh one. Only ever the app's own folder,
/// and only when the person confirmed it in Settings.
fn forget_signal_folder() {
    let dir = signal_dir();
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    signal::secret::forget(&dir);
    let aside = dir.with_file_name(format!("Signal-reset-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    let target = if std::fs::rename(&dir, &aside).is_ok() { aside } else { dir };
    let _ = std::fs::remove_dir_all(target);
}

/// `--sample-chats`: made-up chats and messages for checking the layout (nothing is sent).
fn fill_samples(ctx: &egui::Context, shared: &Arc<Mutex<Shared>>, signal: &SignalHandle, sample_google: bool, previews: &Previews) -> View {
    let photo = crate::photo::Photo::new(b"sample");
    photo.show(ctx, sample_picture([145, 195, 235], [250, 197, 135], [60, 105, 78]));
    previews.put(Card {
        url: SAMPLE_LINK_1.into(),
        site: "Trail Notes".into(),
        title: "Ridge Loop and Falls".into(),
        description: "A 6-mile loop past two waterfalls, with wide views from the ridge. Moderate; about 3 hours.".into(),
        image: Some(sample_picture([120, 170, 220], [235, 200, 160], [70, 110, 80])),
        image_file: None,
    });
    previews.put(Card {
        url: SAMPLE_LINK_2.into(),
        site: "example.com".into(),
        title: "Visitor parking".into(),
        description: "Free parking in Lot B; the entrance is on Oak Street.".into(),
        image: Some(sample_picture([90, 120, 190], [200, 180, 220], [90, 90, 110])),
        image_file: None,
    });
    let now = chrono::Local::now().timestamp_millis() as u64;
    let min = 60_000u64;
    let g = |id: &str, name: &str, snippet: &str, time: &str, unread: bool| GoogleChat {
        id: id.into(),
        name: name.into(),
        snippet: snippet.into(),
        time: time.into(),
        unread,
    };
    shared.lock().unwrap().google_chats = vec![
        g("s1", "Dentist office", "Reminder: appointment tomorrow at 9:30", "5 min", true),
        g("s2", "Jordan", "Sounds good, see you then", "Yesterday", false),
        g("s3", "555-0142", "Your code is 482913", "Mon", false),
    ];
    if sample_google {
        // `--sample-google`: a Google chat drawn by the app, as if read from the page.
        let item = |divider: bool, outgoing: bool, text: &str, time: &str, media: &str| GoogleItem {
            divider,
            outgoing,
            sender: String::new(),
            text: text.into(),
            time: time.into(),
            media: media.into(),
            photos: if media == "Photo" { vec![photo.clone()] } else { vec![] },
            ..Default::default()
        };
        let mut answer = item(false, true, "Perfect, see you then 👍", "8:07 AM", "");
        answer.status = signal::Status::Delivered;
        let mut moved = item(false, true, "Thanks! Could we move it to 9:30?", "4:20 PM", "");
        moved.status = signal::Status::Read;
        answer.quote = "Dentist office: Reminder: appointment tomorrow at 9:30".into();
        let mut reminder = item(false, false, "Reminder: appointment tomorrow at 9:30", "8:05 AM", "");
        reminder.key = "sample-reacted".into();
        reminder.reactions = vec![("👍".into(), 2), ("😡".into(), 1)];
        let conv = GoogleConv {
            id: "s1".into(),
            found: true,
            items: vec![
                item(true, false, "Yesterday", "", ""),
                item(false, false, "Hi! This is a reminder of your cleaning appointment on Thursday.", "4:12 PM", ""),
                moved,
                item(true, false, "Today", "", ""),
                item(false, false, "Done 👍 Here is the map to our new office: https://example.com/maps/new-office/parking-and-entrance", "8:02 AM", ""),
                item(false, false, "", "8:02 AM", "Photo"),
                reminder,
                answer,
            ],
        };
        let mut s = shared.lock().unwrap();
        s.google_conv = Some((conv, Instant::now()));
    }
    let mut st = signal.state.lock().unwrap();
    st.link = Link::Ready;
    let key = "c:sample-1".to_owned();
    st.chats = vec![
        signal::Chat {
            key: key.clone(),
            name: "Alex Rivera".into(),
            snippet: "Are we still on for Saturday?".into(),
            time_ms: now - 2 * min,
            unread: 2,
            ..Default::default()
        },
        signal::Chat {
            key: "g:sample".into(),
            name: "Hiking club".into(),
            snippet: "Sam: trail map attached".into(),
            time_ms: now - 26 * 60 * min,
            unread: 3,
            group: true,
            muted: true,
            ..Default::default()
        },
        signal::Chat {
            key: "c:sample-2".into(),
            name: "Old roommate".into(),
            snippet: "Happy new year!".into(),
            time_ms: now - 30 * 24 * 60 * min,
            archived: true,
            ..Default::default()
        },
    ];
    st.open = Some(key.clone());
    let m = |ago: u64, out: bool, text: &str| signal::Message {
        time_ms: now - ago * min,
        outgoing: out,
        text: text.into(),
        author: if out { "me".into() } else { "alex".into() },
        ..Default::default()
    };
    let mut tickets = m(48, true, "Yes, two seats in row F. 🎟️");
    tickets.reactions = vec![("🎉".into(), 1), ("❤️".into(), 1)];
    let trip = presage::libsignal_service::proto::AttachmentPointer {
        file_name: Some("trip-plan.html".into()), content_type: Some("text/html".into()), size: Some(18_400), ..Default::default()
    };
    let trip = signal::Message { files: vec![FileRef::new(&trip)], attachment_only: true, ..m(2, false, "📎 trip-plan.html") };
    let mut drive = m(2, false, "I can drive this time.");
    drive.reactions = vec![("👍".into(), 1)];
    drive.mine = Some("👍".into());
    // A reply, quoting an earlier message.
    drive.quote = Some(("You".into(), "Yes, two seats in row F. 🎟️".into()));
    tickets.status = signal::Status::Read;
    let mut found = m(6, true, &format!("Found the trail for Saturday: {SAMPLE_LINK_1}"));
    found.status = signal::Status::Delivered;
    let mut thumb = m(1, true, "👍");
    thumb.status = signal::Status::Sent;
    st.messages = vec![
        m(50, false, "Hey! Did you get the tickets? 😄"),
        tickets,
        found,
        m(5, false, "Parking is at www.example.net/lot-b"),
        signal::Message { photos: vec![photo], ..m(3, false, "Great. Are we still on for Saturday?") },
        trip,
        drive,
        thumb,
    ];
    if sample_google { View::GoogleChat("s1".into()) } else { View::SignalChat(key) }
}

/// Use the fonts Windows already has (Segoe UI, Consolas) instead of bundling fonts in the app.
#[cfg(windows)]
fn use_windows_fonts(ctx: &egui::Context) {
    let dir = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows")).join("Fonts");
    let mut fonts = egui::FontDefinitions::empty();
    let mut add = |name: &str, files: &[&str], family: FontFamily| {
        for f in files {
            if let Ok(bytes) = std::fs::read(dir.join(f)) {
                fonts.font_data.insert(name.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
                fonts.families.entry(family.clone()).or_default().push(name.to_owned());
                return true;
            }
        }
        false
    };
    let ui_font = add("ui", &["segoeui.ttf", "arial.ttf", "tahoma.ttf"], FontFamily::Proportional);
    // Emoji in colour, from the font every Windows 10/11 has.
    let emoji = add("emoji", &["seguiemj.ttf"], FontFamily::Proportional);
    add("symbols", &["seguisym.ttf"], FontFamily::Proportional);
    let mono = add("mono", &["consola.ttf", "cour.ttf"], FontFamily::Monospace);
    // Semibold reads as modern and calm; full bold only where it's missing.
    let bold_font = add("bold", &["seguisb.ttf", "segoeuib.ttf", "arialbd.ttf"], FontFamily::Name("bold".into()));
    if !mono && ui_font {
        fonts.families.entry(FontFamily::Monospace).or_default().push("ui".to_owned());
    }
    if emoji {
        fonts.families.entry(FontFamily::Monospace).or_default().push("emoji".to_owned());
    }
    if ui_font {
        let bold_family = fonts.families.entry(FontFamily::Name("bold".into())).or_default();
        if !bold_font {
            bold_family.push("ui".to_owned());
        }
        if emoji {
            bold_family.push("emoji".to_owned());
        }
        bold_family.push("symbols".to_owned());
        ctx.set_fonts(fonts);
        BOLD_FONT.store(true, Ordering::Relaxed);
    }
}

/// Helvetica Neue for text and Apple's colour emoji, with the built-in fonts behind them.
#[cfg(target_os = "macos")]
fn mac_fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let builtin = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut add = |name: &str, path: &str, index: u32| {
        let Ok(file) = std::fs::File::open(path) else { return false };
        // Mapped, not read: the emoji font is very large. System fonts don't change while we
        // run, and the mapping lives as long as the program.
        let Ok(map) = (unsafe { memmap2::Mmap::map(&file) }) else { return false };
        let mut data = egui::FontData::from_static(Box::leak(Box::new(map)));
        data.index = index;
        fonts.font_data.insert(name.to_owned(), Arc::new(data));
        true
    };
    let text = "/System/Library/Fonts/HelveticaNeue.ttc";
    let ui = add("ui", text, 0);
    let strong = add("strong", text, 1);
    let emoji = add("emoji", "/System/Library/Fonts/Apple Color Emoji.ttc", 0);
    let family = |first: &str, has_first: bool| {
        let mut list = Vec::new();
        if has_first {
            list.push(first.to_owned());
        }
        if emoji {
            list.push("emoji".to_owned());
        }
        list.extend(builtin.iter().cloned());
        list
    };
    let (regular, bold) = (family("ui", ui), family("strong", strong));
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(FontFamily::Name("bold".into()), bold);
    if emoji {
        fonts.families.entry(FontFamily::Monospace).or_default().push("emoji".to_owned());
    }
    fonts
}

#[cfg(target_os = "macos")]
fn use_mac_fonts(ctx: &egui::Context) {
    ctx.set_fonts(mac_fonts());
    BOLD_FONT.store(true, Ordering::Relaxed);
}

#[cfg(target_os = "macos")]
#[test]
fn mac_emoji_are_drawn_in_colour_and_letters_are_not() {
    let ctx = egui::Context::default();
    ctx.set_fonts(mac_fonts());
    let mut drawn = Vec::new();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        for family in [FontFamily::Proportional, FontFamily::Name("bold".into())] {
            let galley = ui.painter().layout_no_wrap("A1😀👍🙏😂".into(), FontId::new(32.0, family), Color32::WHITE);
            drawn.push(galley.rows[0].row.glyphs.iter().map(|g| (g.chr, g.is_color, g.uv_rect.min)).collect::<Vec<_>>());
        }
    });
    output.textures_delta.clear();
    for glyphs in drawn {
        for (chr, colour, _) in &glyphs {
            assert_eq!(*colour, !chr.is_ascii(), "{glyphs:?}");
        }
        let places: std::collections::HashSet<_> = glyphs.iter().map(|g| g.2).collect();
        assert_eq!(places.len(), glyphs.len(), "each character has its own picture: {glyphs:?}");
    }
}

// The windowing backend sets ICON_SMALL. Supply ICON_BIG explicitly for the taskbar.
#[cfg(windows)]
fn set_taskbar_icon(cc: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{LoadIconW, SendMessageW, ICON_BIG, WM_SETICON};

    let Ok(handle) = cc.window_handle() else { return };
    let RawWindowHandle::Win32(win) = handle.as_raw() else { return };
    let Some(instance) = win.hinstance else { return };
    // Resource 1 belongs to this executable. LoadIconW returns a shared handle.
    unsafe {
        let icon = LoadIconW(instance.get() as _, 1usize as *const u16);
        if !icon.is_null() {
            SendMessageW(win.hwnd.get() as _, WM_SETICON, ICON_BIG as usize, icon as isize);
        }
    }
}

pub fn run(args: Args) -> i32 {
    let (rgba, size) = crate::icon_rgba();
    let quiet = args.screenshot.is_some();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_inner_size([1240.0, 800.0])
        .with_min_inner_size([760.0, 460.0])
        .with_icon(egui::IconData { rgba, width: size, height: size });
    if quiet {
        // Checks open quietly: no focus, and behind the person's other windows.
        viewport = viewport.with_active(false).with_window_level(egui::WindowLevel::AlwaysOnBottom);
    }

    let options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Glow, ..Default::default() };

    let result = eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| {
            #[cfg(target_os = "linux")]
            crate::linux::fonts(&cc.egui_ctx);
            #[cfg(target_os = "macos")]
            use_mac_fonts(&cc.egui_ctx);
            #[cfg(windows)]
            {
                use_windows_fonts(&cc.egui_ctx);
                set_taskbar_icon(cc);
            }
            Ok(Box::new(DeskApp::new(&cc.egui_ctx, args)))
        }),
    );
    if result.is_ok() { 0 } else { 1 }
}

#[cfg(test)]
mod scroll_tests {
    use super::keep_bottom;
    use eframe::egui;

    /// One frame of a chat held at its bottom: how far the last message ends from the bottom.
    fn frame(ctx: &egui::Context, older: f32) -> f32 {
        let mut gap = 0.0;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let mut last = 0.0;
            let list = egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                ui.allocate_space(egui::vec2(100.0, older));
                last = ui.allocate_space(egui::vec2(100.0, 40.0)).1.max.y;
            });
            keep_bottom(ui, &list);
            gap = (last - list.inner_rect.max.y).abs();
        });
        output.textures_delta.clear();
        gap
    }

    #[test]
    fn a_picture_arriving_above_does_not_move_the_newest_message() {
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&ctx, 600.0);
        }
        assert!(frame(&ctx, 600.0) < 1.0);
        assert!(frame(&ctx, 850.0) < 1.0, "painted at the old place");
    }
}
