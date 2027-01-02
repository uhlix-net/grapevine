//! WebKitGTK child of the shared egui window. Both toolkits use the X11
//! backend (XWayland on a Wayland desktop), on the same UI thread.
use crate::shell;
use eframe::egui;
use glib::translate::{from_glib_full, ToGlibPtr};
use gtk::{gdk, gio, glib, prelude::*};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::{Path, PathBuf};
use std::time::Duration;
use webkit2gtk::{
    CookieManagerExt, CookiePersistentStorage, LoadEvent, NavigationPolicyDecision,
    NavigationPolicyDecisionExt, NotificationPermissionRequest, PermissionRequestExt,
    PolicyDecisionExt, PolicyDecisionType, SettingsExt as WebSettingsExt, URIRequestExt, UserContentInjectedFrames,
    UserContentManagerExt, UserScript, UserScriptInjectionTime, WebContext, WebViewExt,
    WebsiteDataManager, WebsiteDataManagerExt, WebsiteDataManagerExtManual,
};

pub enum PageLoadEvent {
    Started,
    Finished,
}

extern "C" {
    fn gdk_x11_window_foreign_new_for_display(
        display: *mut gdk::ffi::GdkDisplay,
        window: x11::xlib::Window,
    ) -> *mut gdk::ffi::GdkWindow;
}

fn parent(frame: &eframe::Frame) -> Result<gdk::Window, String> {
    let RawWindowHandle::Xlib(handle) = frame.window_handle().map_err(|e| e.to_string())?.as_raw()
    else {
        return Err("Grapevine requires X11 or XWayland".into());
    };
    let display = gdk::Display::default().ok_or("No display")?;
    // GTK is initialized with the X11 backend before eframe starts. GDK returns
    // an owned wrapper for the existing winit window, not ownership of its XID.
    let window: Option<gdk::Window> = unsafe {
        from_glib_full(gdk_x11_window_foreign_new_for_display(
            display.to_glib_none().0,
            handle.window,
        ))
    };
    window.ok_or_else(|| "Cannot embed WebKitGTK".into())
}

pub fn save_window_png(frame: &eframe::Frame, path: &Path) -> Result<(), String> {
    let win = parent(frame)?;
    win.pixbuf(0, 0, win.width(), win.height())
        .ok_or("No window image")?
        .savev(path, "png", &[])
        .map_err(|e| e.to_string())
}

pub struct WebView {
    host: gtk::Window,
    parent: gdk::Window,
    page: webkit2gtk::WebView,
    manager: WebsiteDataManager,
}

impl Drop for WebView {
    fn drop(&mut self) {
        self.page.stop_loading();
        self.host.close();
    }
}

impl WebView {
    pub fn new(
        frame: &eframe::Frame,
        px: [i32; 4],
        data: PathBuf,
        url: &str,
        dark: bool,
        script: &str,
        ipc: impl Fn(&str) + 'static,
        load: impl Fn(PageLoadEvent, String) + 'static,
        title: impl Fn(String) + 'static,
    ) -> Result<Self, String> {
        let parent = parent(frame)?;
        std::fs::create_dir_all(&data).map_err(|e| e.to_string())?;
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
        let webview = webkit2gtk::WebView::with_context(&context);
        if let Some(settings) = WebViewExt::settings(&webview) {
            settings.set_enable_developer_extras(false);
            settings.set_javascript_can_access_clipboard(true);
        }
        let content = webview
            .user_content_manager()
            .ok_or("No WebKit script manager")?;
        content.connect_script_message_received(Some("grapevine"), move |_, msg| {
            if let Some(value) = msg.js_value() {
                ipc(&value.to_string());
            }
        });
        if !content.register_script_message_handler("grapevine") {
            return Err("WebKit message channel unavailable".into());
        }
        let source = format!("window.ipc = window.webkit.messageHandlers.grapevine;\n{script}");
        content.add_script(&UserScript::new(
            &source,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::Start,
            &["https://messages.google.com/*"],
            &[],
        ));
        webview.connect_load_changed(move |page, event| {
            let event = match event {
                LoadEvent::Started => PageLoadEvent::Started,
                LoadEvent::Finished => PageLoadEvent::Finished,
                _ => return,
            };
            load(event, page.uri().map(|s| s.to_string()).unwrap_or_default());
        });
        webview
            .connect_title_notify(move |page| title(page.title().map(|s| s.to_string()).unwrap_or_default()));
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

        let host = gtk::Window::new(gtk::WindowType::Popup);
        host.add(&webview);
        webview.show();
        WidgetExt::realize(&host);
        let child = host.window().ok_or("No WebKit child window")?;
        child.reparent(&parent, px[0], px[1]);
        let view = Self {
            parent,
            host,
            page: webview,
            manager,
        };
        view.set_bounds(px);
        view.set_dark(dark);
        view.page.load_uri(url);
        Ok(view)
    }

    pub fn set_bounds(&self, [x, y, w, h]: [i32; 4]) {
        self.host.resize(w, h);
        self.host.move_(x, y);
    }
    // GTK can reposition a popup when mapping or resizing it. Clip the actual
    // X11 child as well so it cannot paint over or intercept clicks in native
    // chats. Keep WebKit mapped for message layout and page updates.
    pub fn set_background(&self, background: bool) {
        if let Some(child) = self.host.window() {
            let clip = background.then(gtk::cairo::Region::create);
            child.shape_combine_region(clip.as_ref(), 0, 0);
        }
    }
    pub fn set_visible(&self, visible: bool) {
        self.host.set_visible(visible);
    }
    pub fn focus(&self) {
        if self.host.is_visible() {
            self.page.grab_focus();
            if let Some(win) = self.host.window() {
                win.focus(0);
            }
        }
    }
    pub fn focus_parent(&self) {
        self.parent.focus(0);
    }
    pub fn set_dark(&self, dark: bool) {
        if let Some(settings) = gtk::Settings::default() {
            settings.set_property("gtk-application-prefer-dark-theme", &dark);
        }
    }
    /// A real click at this point of the page, for Google's controls that ignore scripted ones.
    pub fn click(&self, x: f64, y: f64) {
        click(&self.page, x, y);
    }
    pub fn reload(&self) {
        self.page.reload();
    }
    pub fn zoom(&self, level: f64) {
        self.page.set_zoom_level(level);
    }
    pub fn url(&self) -> Result<String, ()> {
        self.page.uri().map(|s| s.to_string()).ok_or(())
    }
    pub fn evaluate_script(&self, js: &str) {
        if self
            .url()
            .is_ok_and(|u| u.starts_with("https://messages.google.com/"))
        {
            #[allow(deprecated)]
            self.page
                .run_javascript(js, None::<&gio::Cancellable>, |_| {});
        }
    }
    pub fn clear_all_browsing_data(&self) {
        let page = glib::SendWeakRef::from(self.page.downgrade());
        self.page.load_uri("about:blank");
        self.manager.clear(
            webkit2gtk::WebsiteDataTypes::ALL,
            glib::TimeSpan::from_seconds(0),
            None::<&gio::Cancellable>,
            move |result| {
                if result.is_ok() {
                    if let Some(page) = page.upgrade() {
                        page.load_uri(crate::HOME_URL);
                    }
                } else {
                    eprintln!("WebKit could not clear Google Messages data");
                }
            },
        );
    }
}

/// Presses and releases the left button on the page itself. WebKit takes these as the
/// person's own (the page sees `isTrusted`), and the pointer doesn't move.
fn click(page: &webkit2gtk::WebView, x: f64, y: f64) {
    let Some(window) = page.window() else { return };
    // The events say they come from the pointer, which GTK requires of a button event.
    let pointer = unsafe {
        let display = gdk::ffi::gdk_display_get_default();
        (!display.is_null()).then(|| gdk::ffi::gdk_device_manager_get_client_pointer(gdk::ffi::gdk_display_get_device_manager(display)))
    };
    for kind in [gdk::ffi::GDK_BUTTON_PRESS, gdk::ffi::GDK_BUTTON_RELEASE] {
        // The event owns a reference to the window, which gdk_event_free gives back.
        unsafe {
            let event = gdk::ffi::gdk_event_new(kind);
            let button = event as *mut gdk::ffi::GdkEventButton;
            let window: *mut gdk::ffi::GdkWindow = window.to_glib_full();
            (*button).window = window;
            (*button).button = 1;
            (*button).x = x;
            (*button).y = y;
            if let Some(pointer) = pointer.filter(|p| !p.is_null()) {
                gdk::ffi::gdk_event_set_device(event, pointer);
            }
            gtk::ffi::gtk_widget_event(page.upcast_ref::<gtk::Widget>().to_glib_none().0, event);
            gdk::ffi::gdk_event_free(event);
        }
    }
}

/// Needs an X display: `xvfb-run cargo test --features click-test -- --ignored`. Off by
/// default, as having it in the ordinary test program makes that crash as it exits.
#[cfg(all(test, feature = "click-test"))]
#[test]
#[ignore]
fn a_real_click_is_trusted_by_the_page() {
    gtk::init().unwrap();
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_default_size(300, 200);
    let page = webkit2gtk::WebView::new();
    window.add(&page);
    window.show_all();
    // As the app has it behind a native chat: mapped, but clipped to nothing.
    page.window()
        .unwrap()
        .shape_combine_region(Some(&gtk::cairo::Region::create()), 0, 0);
    page.load_html(
        "<button style='position:fixed;left:0;top:0;width:200px;height:100px' \
         onclick=\"document.title=event.isTrusted?'trusted':'scripted'\">Send</button>",
        None,
    );
    let spin = || {
        for _ in 0..300 {
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    spin();
    click(&page, 100.0, 50.0);
    spin();
    assert_eq!(page.title().as_deref(), Some("trusted"));
}

pub fn pump(ctx: &egui::Context) {
    // Bound the work so a busy page cannot starve native input.
    for _ in 0..64 {
        if !gtk::events_pending() {
            break;
        }
        gtk::main_iteration_do(false);
    }
    ctx.request_repaint_after(Duration::from_millis(32));
}

pub fn fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, pattern) in [
        ("symbols", "DejaVu Sans"),
        ("emoji", "Noto Color Emoji"),
        ("bold", "sans-serif:style=Bold"),
    ] {
        let Ok(out) = std::process::Command::new("fc-match")
            .args(["-f", "%{file}", pattern])
            .output()
        else {
            continue;
        };
        let Ok(bytes) = std::fs::read(String::from_utf8_lossy(&out.stdout).as_ref()) else {
            continue;
        };
        fonts.font_data.insert(
            name.into(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        if name != "bold" {
            fonts
                .families
                .get_mut(&egui::FontFamily::Proportional)
                .unwrap()
                .insert(1, name.into());
        } else {
            let mut family = fonts.families[&egui::FontFamily::Proportional].clone();
            family.insert(0, name.into());
            fonts
                .families
                .insert(egui::FontFamily::Name(name.into()), family);
            crate::desktop::BOLD_FONT.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    ctx.set_fonts(fonts);
}
// A VMware adapter can expose both card0 and renderD128 even with guest 3D
// disabled. In that configuration WebKit DMA-BUF initialization leaves a GLX
// error that winit reports as GLXBadWindow on the next X11 focus change.
fn needs_webkit_fallback(sys: &std::path::Path, dri: &std::path::Path, software: bool) -> bool {
    software || !dri.exists()
        || sys.join("module/vmwgfx").exists()
        || sys.join("module/nvidia_drm").exists()
        || std::fs::read_to_string(sys.join("class/dmi/id/sys_vendor"))
            .is_ok_and(|vendor| vendor.trim().eq_ignore_ascii_case("VMware, Inc."))
}

fn configure_webkit_renderer() {
    use std::path::Path;
    // Keep an explicit user choice and only change WebKit in this process.
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_some() {
        return;
    }
    let software = std::env::var("LIBGL_ALWAYS_SOFTWARE")
        .is_ok_and(|s| s == "1" || s.eq_ignore_ascii_case("true"));
    if Path::new("/proc/driver/nvidia/version").exists()
        || needs_webkit_fallback(Path::new("/sys"), Path::new("/dev/dri"), software)
    {
        // Set before GTK or WebKit start any threads.
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

#[test]
fn vmware_with_a_render_device_still_needs_the_webkit_fallback() {
    let root = std::env::temp_dir().join(format!("grapevine-graphics-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let dri = root.join("dri");
    assert!(needs_webkit_fallback(&root, &dri, false));
    std::fs::create_dir(&dri).unwrap();
    std::fs::File::create(dri.join("renderD128")).unwrap();
    assert!(!needs_webkit_fallback(&root, &dri, false));
    assert!(needs_webkit_fallback(&root, &dri, true));
    std::fs::create_dir_all(root.join("module/vmwgfx")).unwrap();
    assert!(needs_webkit_fallback(&root, &dri, false));
    std::fs::remove_dir(root.join("module/vmwgfx")).unwrap();
    std::fs::create_dir_all(root.join("class/dmi/id")).unwrap();
    std::fs::write(root.join("class/dmi/id/sys_vendor"), "VMware, Inc.\n").unwrap();
    assert!(needs_webkit_fallback(&root, &dri, false));
    std::fs::remove_dir_all(root).unwrap();
}

pub fn run(args: crate::Args) -> i32 {
    configure_webkit_renderer();
    std::env::set_var("GDK_BACKEND", "x11");
    std::env::set_var("GDK_SCALE", "1");
    glib::set_prgname(Some("grapevine"));
    if gtk::init().is_err() {
        eprintln!("Grapevine needs X11 or XWayland.");
        return 1;
    }
    crate::desktop::run(args)
}
