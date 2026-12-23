//! Linux window: a GTK 3 window with a slim top bar, and the messages page shown by
//! WebKitGTK, the web engine the distribution already provides.
//!
//! Built against WebKitGTK 4.1 by default (Red Hat Enterprise Linux 10 with EPEL, Fedora) and
//! against WebKitGTK 4.0 with the `webkit40` feature (Red Hat Enterprise Linux 9).

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[allow(unused_imports)]
use gdk::prelude::*;
use gtk::prelude::*;
use gtk::{gdk, gdk_pixbuf, glib};
use webkit2gtk::{
    CookieManagerExt, CookiePersistentStorage, LoadEvent, NavigationPolicyDecision,
    NavigationPolicyDecisionExt, NotificationPermissionRequest, PermissionRequestExt,
    PolicyDecisionExt, PolicyDecisionType, SettingsExt, URIRequestExt, WebContext, WebView,
    WebViewExt, WebsiteDataManager, WebsiteDataManagerExt,
};

use crate::{page_looks_connected, parse_unread, shell, Args, APP_NAME, HOME_URL, ZOOM_STEPS};

/// glib changed how a repeating timer says "keep going" between the two toolkit versions.
#[cfg(feature = "webkit40")]
fn keep_going(yes: bool) -> glib::Continue {
    glib::Continue(yes)
}
#[cfg(not(feature = "webkit40"))]
fn keep_going(yes: bool) -> glib::ControlFlow {
    if yes { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
}

struct Bar {
    window: gtk::Window,
    webview: WebView,
    dot: gtk::Label,
    status: gtk::Label,
    zoom_label: gtk::Label,
    zoom_index: Cell<usize>,
    unread: Cell<u32>,
    loading: Cell<bool>,
    loaded_at: Cell<Option<Instant>>,
}

impl Bar {
    /// Grey while loading, amber until signed in and paired, green (or blue with unread) after.
    fn refresh(&self) {
        let uri = self.webview.uri().map(|u| u.to_string()).unwrap_or_default();
        let connected = page_looks_connected(&uri);
        let unread = self.unread.get();
        let (color, text) = if self.loading.get() && !connected {
            ("#9aa0a6", "Loading…".to_owned())
        } else if !connected {
            ("#f29900", "Sign in or pair your phone to start".to_owned())
        } else if unread > 0 {
            ("#1a73e8", format!("{unread} unread"))
        } else {
            ("#1e8e3e", "Connected".to_owned())
        };
        self.dot.set_markup(&format!("<span foreground=\"{color}\" size=\"large\">●</span>"));
        self.status.set_text(&text);
    }

    fn set_zoom(&self, index: usize) {
        let i = index.min(ZOOM_STEPS.len() - 1);
        self.zoom_index.set(i);
        self.webview.set_zoom_level(ZOOM_STEPS[i]);
        self.zoom_label.set_text(&format!("{:.0}%", ZOOM_STEPS[i] * 100.0));
    }

    fn title_changed(&self, quiet: bool) {
        let title = self.webview.title().map(|t| t.to_string()).unwrap_or_default();
        let unread = parse_unread(&title);
        if unread > self.unread.get() && !self.window.is_active() && !quiet {
            self.window.set_urgency_hint(true);
        }
        self.unread.set(unread);
        let window_title = if unread > 0 { format!("({unread}) {APP_NAME}") } else { APP_NAME.to_owned() };
        self.window.set_title(&window_title);
        self.refresh();
    }
}

fn make_webview(data: &PathBuf) -> WebView {
    let data_s = data.to_string_lossy().to_string();
    let cache_s = data.join("cache").to_string_lossy().to_string();
    let manager = WebsiteDataManager::builder()
        .base_data_directory(data_s.as_str())
        .base_cache_directory(cache_s.as_str())
        .build();
    // Keep the sign-in between launches (WebKitGTK forgets cookies unless told where to keep them).
    if let Some(cookies) = manager.cookie_manager() {
        let file = data.join("cookies.sqlite").to_string_lossy().to_string();
        cookies.set_persistent_storage(&file, CookiePersistentStorage::Sqlite);
    }
    let context = WebContext::with_website_data_manager(&manager);
    let webview = WebView::with_context(&context);
    if let Some(settings) = WebViewExt::settings(&webview) {
        settings.set_enable_developer_extras(false);
        settings.set_javascript_can_access_clipboard(true);
    }
    webview
}

fn button(label: &str, tip: &str) -> gtk::Button {
    let b = gtk::Button::with_label(label);
    b.set_tooltip_text(Some(tip));
    b.set_relief(gtk::ReliefStyle::None);
    b
}

/// With NVIDIA's own graphics driver, WebKitGTK's newer way of handing pictures to the screen
/// often leaves the page blank or white (common on gaming setups like Bazzite). Use its
/// older, reliable path there, unless the person set this themselves.
fn avoid_blank_page_on_nvidia() {
    let nvidia = std::path::Path::new("/proc/driver/nvidia/version").exists()
        || std::path::Path::new("/sys/module/nvidia_drm").exists();
    if nvidia && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // Set before GTK or WebKit start any threads.
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

pub fn run(args: Args) -> i32 {
    avoid_blank_page_on_nvidia();
    glib::set_prgname(Some("grapevine"));
    if gtk::init().is_err() {
        eprintln!("{APP_NAME} needs a graphical desktop session to start.");
        return 1;
    }
    let quiet = args.screenshot.is_some();

    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title(APP_NAME);
    window.set_default_size(1100, 760);
    window.set_size_request(480, 400);
    window.set_icon_name(Some("grapevine"));
    let (rgba, n) = crate::icon_rgba();
    let pixbuf = gdk_pixbuf::Pixbuf::from_mut_slice(rgba, gdk_pixbuf::Colorspace::Rgb, true, 8, n as i32, n as i32, n as i32 * 4);
    window.set_icon(Some(&pixbuf));
    if quiet {
        // Checks open without taking focus (not lowered: some Linux desktops stop drawing it).
        window.set_focus_on_map(false);
        window.set_accept_focus(false);
    }

    // --- top bar
    let bar_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    bar_box.set_margin_start(10);
    bar_box.set_margin_end(10);
    bar_box.set_margin_top(4);
    bar_box.set_margin_bottom(4);
    let logo = gtk::Image::from_pixbuf(pixbuf.scale_simple(20, 20, gdk_pixbuf::InterpType::Bilinear).as_ref());
    let dot = gtk::Label::new(None);
    let status = gtk::Label::new(Some("Connecting…"));
    status.style_context().add_class("dim-label");
    bar_box.pack_start(&logo, false, false, 0);
    bar_box.pack_start(&dot, false, false, 4);
    bar_box.pack_start(&status, false, false, 0);

    let plus = button("+", "Make text bigger");
    let zoom_label = gtk::Label::new(Some("100%"));
    zoom_label.style_context().add_class("dim-label");
    let minus = button("−", "Make text smaller");
    let reload = button("Reload", "Reload the page");
    let inbox = button("Inbox", "Back to your conversations");
    bar_box.pack_end(&plus, false, false, 0);
    bar_box.pack_end(&zoom_label, false, false, 0);
    bar_box.pack_end(&minus, false, false, 0);
    bar_box.pack_end(&gtk::Separator::new(gtk::Orientation::Vertical), false, false, 4);
    bar_box.pack_end(&reload, false, false, 0);
    bar_box.pack_end(&inbox, false, false, 0);

    // --- page
    let data = crate::data_dir(quiet);
    let _ = std::fs::create_dir_all(&data);
    let webview = make_webview(&data);

    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
    vbox.pack_start(&bar_box, false, false, 0);
    vbox.pack_start(&gtk::Separator::new(gtk::Orientation::Horizontal), false, false, 0);
    vbox.pack_start(&webview, true, true, 0);
    window.add(&vbox);

    let bar = Rc::new(Bar {
        window: window.clone(),
        webview: webview.clone(),
        dot,
        status,
        zoom_label,
        zoom_index: Cell::new(4),
        unread: Cell::new(0),
        loading: Cell::new(true),
        loaded_at: Cell::new(None),
    });
    bar.refresh();

    { let b = bar.clone(); plus.connect_clicked(move |_| b.set_zoom(b.zoom_index.get() + 1)); }
    { let b = bar.clone(); minus.connect_clicked(move |_| b.set_zoom(b.zoom_index.get().saturating_sub(1))); }
    { let b = bar.clone(); reload.connect_clicked(move |_| b.webview.reload()); }
    { let b = bar.clone(); inbox.connect_clicked(move |_| b.webview.load_uri(HOME_URL)); }

    {
        let b = bar.clone();
        webview.connect_load_changed(move |_, event| {
            match event {
                LoadEvent::Started => b.loading.set(true),
                LoadEvent::Finished => {
                    b.loading.set(false);
                    b.loaded_at.set(Some(Instant::now()));
                }
                _ => {}
            }
            b.refresh();
        });
    }
    // Google Messages changes screens without reloading; WebKitGTK still reports the address.
    { let b = bar.clone(); webview.connect_uri_notify(move |_| b.refresh()); }
    { let b = bar.clone(); webview.connect_title_notify(move |_| b.title_changed(quiet)); }
    {
        let b = bar.clone();
        window.connect_is_active_notify(move |w| {
            if w.is_active() {
                w.set_urgency_hint(false);
                b.webview.grab_focus();
            }
        });
    }

    // Links in conversations open in the person's normal browser, not inside the app.
    webview.connect_decide_policy(|_, decision, kind| {
        if kind == PolicyDecisionType::NewWindowAction {
            if let Some(nav) = decision.downcast_ref::<NavigationPolicyDecision>() {
                #[allow(unused_mut)]
                if let Some(mut action) = nav.navigation_action() {
                    if let Some(uri) = action.request().and_then(|r| r.uri()) {
                        shell::open_in_browser(uri.as_str());
                    }
                }
            }
            decision.ignore();
            return true;
        }
        false
    });
    // Desktop notifications for new messages; other requests get WebKit's normal answer.
    webview.connect_permission_request(|_, request| {
        if request.is::<NotificationPermissionRequest>() {
            request.allow();
            return true;
        }
        false
    });

    window.connect_destroy(|_| gtk::main_quit());
    window.show_all();
    webview.load_uri(&args.start_url);
    if !quiet {
        webview.grab_focus();
    }

    let exit_code = Rc::new(Cell::new(0));
    if let Some(path) = args.screenshot.clone() {
        let b = bar.clone();
        let code = exit_code.clone();
        let started = Instant::now();
        glib::timeout_add_local(Duration::from_millis(250), move || {
            let settled = b.loaded_at.get().is_some_and(|t| t.elapsed() >= Duration::from_millis(2500));
            if !settled && started.elapsed() < Duration::from_secs(20) {
                return keep_going(true);
            }
            let saved = b
                .window
                .window()
                .and_then(|gw| gw.pixbuf(0, 0, gw.width(), gw.height()))
                .map(|pb| pb.savev(&path, "png", &[]).is_ok())
                .unwrap_or(false);
            if !saved {
                eprintln!("screenshot failed: the desktop did not hand over the window's picture");
                code.set(1);
            }
            gtk::main_quit();
            keep_going(false)
        });
    }

    gtk::main();
    exit_code.get()
}
