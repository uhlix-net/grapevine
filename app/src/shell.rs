//! Opening links in the person's default browser, and saved downloads.

/// Only web links are handed to the system here, never files or programs.
pub fn open_in_browser(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return;
    }
    hand_over(std::ffi::OsStr::new(url));
}

/// Opens a saved download, or its folder when it isn't a document or media file.
pub fn open_download(path: &std::path::Path) {
    if crate::files::opens(path) {
        hand_over(path.as_os_str());
    } else if let Some(folder) = path.parent() {
        hand_over(folder.as_os_str());
    }
}

fn hand_over(what: &std::ffi::OsStr) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use std::os::windows::ffi::OsStrExt;
        let wide = |s: &std::ffi::OsStr| s.encode_wide().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let op = wide(std::ffi::OsStr::new("open"));
        let target = wide(what);
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
    #[cfg(not(windows))]
    {
        // The desktop's own "open this link" helper; the address is passed as one argument.
        let opener = if cfg!(target_os = "macos") { "/usr/bin/open" } else { "xdg-open" };
        let _ = std::process::Command::new(opener)
            .arg(what)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
}
