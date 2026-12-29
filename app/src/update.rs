//! Updates from the project's GitHub releases: finds the latest one, downloads this
//! platform's package, checks it against the release's SHA256SUMS, installs it and starts
//! the new version. Nothing is installed unless the person asks.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use sha2::{Digest, Sha256};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_PAGE: &str = "https://github.com/uhlix-net/grapevine/releases/latest";
const FEED: &str = "https://api.github.com/repos/uhlix-net/grapevine/releases/latest";
const SUMS: &str = "SHA256SUMS";
/// Far above any real package.
const MAX_PACKAGE: u64 = 300 * 1024 * 1024;

/// How this platform's package name ends.
const SUFFIX: &str = if cfg!(windows) {
    "_setup.exe"
} else if cfg!(target_os = "macos") {
    "-arm64.dmg"
} else if cfg!(feature = "webkit40") {
    ".el9.x86_64.rpm"
} else {
    ".el10.x86_64.rpm"
};

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// This platform's package: (file name, address).
    package: (String, String),
    sums: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    NotChecked,
    Checking,
    /// Nothing newer; holds the latest release's version.
    Current(String),
    Available(Release),
    /// Downloading, with the percentage so far.
    Downloading(Release, u8),
    Installing(Release),
    /// Installed (or the installer is running): the app should close now.
    Restart,
    CheckFailed(String),
    InstallFailed(Release, String),
}

#[derive(Clone)]
pub struct Updater {
    state: Arc<Mutex<State>>,
    ctx: egui::Context,
}

impl Updater {
    pub fn new(ctx: &egui::Context) -> Self {
        Self { state: Arc::new(Mutex::new(State::NotChecked)), ctx: ctx.clone() }
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    fn set(&self, state: State) {
        *self.state.lock().unwrap() = state;
        self.ctx.request_repaint();
    }

    /// Look for a newer release, in the background.
    pub fn check(&self) {
        {
            let mut s = self.state.lock().unwrap();
            if matches!(*s, State::Checking | State::Downloading(..) | State::Installing(_) | State::Restart) {
                return;
            }
            *s = State::Checking;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            me.set(match block_on(latest()) {
                Ok((version, Some(r))) if newer(&version, VERSION) => State::Available(r),
                Ok((version, None)) if newer(&version, VERSION) => {
                    State::CheckFailed(format!("Version {version} has no download for this computer yet."))
                }
                Ok((version, _)) => State::Current(version),
                Err(e) => State::CheckFailed(e),
            });
        });
    }

    /// Download, check and install a release, in the background.
    pub fn install(&self, release: Release) {
        {
            let mut s = self.state.lock().unwrap();
            if matches!(*s, State::Downloading(..) | State::Installing(_) | State::Restart) {
                return;
            }
            *s = State::Downloading(release.clone(), 0);
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let result = block_on(me.download(&release)).and_then(|file| {
                me.set(State::Installing(release.clone()));
                install_package(&file)
            });
            me.set(match result {
                Ok(()) => State::Restart,
                Err(e) => State::InstallFailed(release, e),
            });
        });
    }

    async fn download(&self, release: &Release) -> Result<PathBuf, String> {
        // Fail before downloading anything when this copy can't be updated in place.
        can_install()?;
        let client = client(Duration::from_secs(900))?;
        let sums = get(&client, &release.sums).await?.text().await.map_err(net)?;
        let (name, url) = &release.package;
        let expected = checksum(&sums, name).ok_or("The release lists no checksum for this download.")?;

        let mut response = get(&client, url).await?;
        let total = response.content_length().unwrap_or(0);
        let folder = private_folder()?;
        // The address's own name is never used as a path.
        let file = folder.join(format!("grapevine-update{SUFFIX}"));
        let mut out = std::fs::File::create(&file).map_err(disk)?;
        let (mut hash, mut done, mut shown) = (Sha256::new(), 0u64, 0u8);
        while let Some(chunk) = response.chunk().await.map_err(net)? {
            done += chunk.len() as u64;
            if done > MAX_PACKAGE {
                return Err("The download is far larger than expected.".into());
            }
            hash.update(&chunk);
            std::io::Write::write_all(&mut out, &chunk).map_err(disk)?;
            let percent = if total > 0 { (done * 100 / total).min(100) as u8 } else { 0 };
            if percent != shown {
                shown = percent;
                self.set(State::Downloading(release.clone(), percent));
            }
        }
        let actual: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if actual != expected {
            let _ = std::fs::remove_dir_all(&folder);
            return Err("The download doesn't match the release's checksum.".into());
        }
        Ok(file)
    }
}

fn block_on<T>(work: impl std::future::Future<Output = Result<T, String>>) -> Result<T, String> {
    tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?.block_on(work)
}

fn net(e: reqwest::Error) -> String {
    format!("Couldn't reach GitHub ({}).", e.without_url())
}

fn disk(e: std::io::Error) -> String {
    format!("Couldn't save the download ({e}).")
}

fn client(timeout: Duration) -> Result<reqwest::Client, String> {
    let builder = reqwest::Client::builder()
        .user_agent(concat!("Grapevine/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(timeout);
    // Release builds only ever talk HTTPS.
    builder.https_only(!cfg!(feature = "update-test")).build().map_err(net)
}

async fn get(client: &reqwest::Client, url: &str) -> Result<reqwest::Response, String> {
    let r = client.get(url).send().await.map_err(net)?;
    if !r.status().is_success() {
        return Err(format!("GitHub answered {}.", r.status()));
    }
    Ok(r)
}

fn feed() -> String {
    // Only test builds can be pointed somewhere else.
    #[cfg(feature = "update-test")]
    if let Ok(url) = std::env::var("GRAPEVINE_UPDATE_FEED") {
        return url;
    }
    FEED.to_owned()
}

/// The latest release's version, and its download for this platform if it has one.
async fn latest() -> Result<(String, Option<Release>), String> {
    let body = get(&client(Duration::from_secs(20))?, &feed()).await?.text().await.map_err(net)?;
    read_release(&body, SUFFIX)
}

fn read_release(body: &str, suffix: &str) -> Result<(String, Option<Release>), String> {
    let bad = || "GitHub's answer couldn't be read.".to_owned();
    let v: serde_json::Value = serde_json::from_str(body).map_err(|_| bad())?;
    let tag = v["tag_name"].as_str().ok_or_else(bad)?;
    let version = tag.trim_start_matches('v').to_owned();
    parse(&version).ok_or_else(bad)?;
    let assets = v["assets"].as_array().ok_or_else(bad)?;
    let find = |wanted: &dyn Fn(&str) -> bool| {
        assets.iter().find_map(|a| {
            let name = a["name"].as_str()?;
            wanted(name).then(|| Some((name.to_owned(), a["browser_download_url"].as_str()?.to_owned())))?
        })
    };
    let release = match (find(&|n| n.ends_with(suffix)), find(&|n| n == SUMS)) {
        (Some(package), Some((_, sums))) => Some(Release { version: version.clone(), package, sums }),
        _ => None,
    };
    Ok((version, release))
}

/// `1.2.3` or `1.2.3-rc4` as numbers that sort correctly: a release is after its candidates.
fn parse(version: &str) -> Option<[u64; 4]> {
    let (numbers, rc) = match version.split_once("-rc") {
        Some((n, rc)) => (n, rc.parse().ok()?),
        None => (version, u64::MAX),
    };
    let mut parts = numbers.split('.').map(|p| p.parse::<u64>().ok());
    let out = [parts.next()??, parts.next()??, parts.next()??, rc];
    parts.next().is_none().then_some(out)
}

fn newer(candidate: &str, current: &str) -> bool {
    matches!((parse(candidate), parse(current)), (Some(a), Some(b)) if a > b)
}

/// The SHA-256 that SHA256SUMS gives for a file. GitHub stores `~` in a name as `.`.
fn checksum(sums: &str, name: &str) -> Option<String> {
    let plain = |n: &str| n.replace('~', ".");
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let (hash, file) = (parts.next()?, parts.next()?);
        (plain(file.trim_start_matches('*')) == plain(name)
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| hash.to_ascii_lowercase())
    })
}

const FOLDER_PREFIX: &str = "grapevine-update-";

/// A new folder only this person can use.
fn private_folder() -> Result<PathBuf, String> {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let folder = std::env::temp_dir().join(format!("{FOLDER_PREFIX}{}-{nanos}", std::process::id()));
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&folder).map_err(disk)?;
    Ok(folder)
}

/// Removes downloads left by earlier updates.
pub fn tidy() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else { return };
    for e in entries.flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > Duration::from_secs(600));
        if old && e.file_name().to_string_lossy().starts_with(FOLDER_PREFIX) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

fn this_program() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("Couldn't find this program ({e})."))
}

#[cfg(windows)]
fn installed_folder() -> Result<PathBuf, String> {
    let exe = this_program()?;
    let folder = exe.parent().filter(|f| f.join("Uninstall.exe").is_file());
    folder.map(Path::to_path_buf).ok_or_else(|| "This copy wasn't put here by the installer.".into())
}

#[cfg(windows)]
fn can_install() -> Result<(), String> {
    installed_folder().map(drop)
}

/// The signer of a file's valid Authenticode signature, `None` when it has none.
#[cfg(windows)]
fn signer(file: &Path) -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = "$s = Get-AuthenticodeSignature -LiteralPath $env:GRAPEVINE_SIGNED; \
                  if ($s.Status -eq 'Valid') { $s.SignerCertificate.Subject }";
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("GRAPEVINE_SIGNED", file)
        // A PowerShell 7 module path would stop Windows PowerShell loading the cmdlet.
        .env_remove("PSModulePath")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let subject = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (!subject.is_empty()).then_some(subject)
}

/// Runs the new installer silently. It asks for administrator rights, closes this program,
/// replaces it and starts the new one without those rights (`/UPDATE` in setup.nsi).
#[cfg(windows)]
fn install_package(file: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    // A signed copy only accepts an update signed by the same publisher.
    if let Some(mine) = signer(&this_program()?) {
        if signer(file).as_deref() != Some(mine.as_str()) {
            return Err("The installer isn't signed by Grapevine's publisher.".into());
        }
    }
    let folder = installed_folder()?;
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain(std::iter::once(0)).collect::<Vec<u16>>();
    // NSIS reads /D= as the rest of the line, so it goes last and unquoted.
    let mut args = std::ffi::OsString::from("/S /UPDATE /D=");
    args.push(&folder);
    let (op, target, args) = (wide("runas".as_ref()), wide(file.as_os_str()), wide(&args));
    let code = unsafe {
        ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), target.as_ptr(), args.as_ptr(), std::ptr::null(), SW_SHOWNORMAL)
    };
    if code as usize > 32 {
        Ok(())
    } else {
        Err("Windows didn't start the installer. The update may have been cancelled.".into())
    }
}

/// Starts `command` once this process has ended, so the two never share the data folder.
#[cfg(not(windows))]
fn start_after_exit(command: &[&std::ffi::OsStr]) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    std::process::Command::new("/bin/sh")
        .args(["-c", r#"while kill -0 "$0" 2>/dev/null; do sleep 0.2; done; exec "$@""#])
        .arg(std::process::id().to_string())
        .args(command)
        .process_group(0)
        .spawn()
        .map(drop)
        .map_err(|e| format!("Installed, but couldn't restart ({e}). Close and reopen Grapevine."))
}

#[cfg(target_os = "linux")]
const PROGRAM: &str = "/usr/bin/grapevine";

#[cfg(target_os = "linux")]
fn can_install() -> Result<(), String> {
    if this_program()? != Path::new(PROGRAM) || !Path::new("/usr/bin/dnf").exists() {
        return Err("This copy wasn't installed from the RPM.".into());
    }
    if Path::new("/run/ostree-booted").exists() {
        return Err("This system installs packages with rpm-ostree.".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn install_package(file: &Path) -> Result<(), String> {
    use std::process::Command;
    let root = unsafe { libc::geteuid() } == 0;
    let mut command = if root {
        Command::new("/usr/bin/dnf")
    } else {
        let mut c = Command::new("/usr/bin/pkexec");
        c.arg("/usr/bin/dnf");
        c
    };
    let out = command.args(["-y", "install"]).arg(file).output().map_err(|e| format!("Couldn't run the package manager ({e})."))?;
    match out.status.code() {
        Some(0) => start_after_exit(&[PROGRAM.as_ref()]),
        Some(126 | 127) if !root => Err("Permission wasn't given, so nothing was installed.".into()),
        _ => {
            let text = String::from_utf8_lossy(&out.stderr);
            let why = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no reason given");
            Err(format!("The package manager failed: {why}"))
        }
    }
}

/// The `.app` this program runs from, when it can be replaced.
#[cfg(target_os = "macos")]
fn app_bundle() -> Result<PathBuf, String> {
    let exe = this_program()?;
    let app = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|e| e == "app"));
    let app = app.ok_or("This copy isn't running from Grapevine.app.")?;
    if app.to_string_lossy().contains("/AppTranslocation/") {
        return Err("Move Grapevine to Applications, open it from there, then update.".into());
    }
    Ok(app.to_path_buf())
}

#[cfg(target_os = "macos")]
fn can_install() -> Result<(), String> {
    let app = app_bundle()?;
    let test = app.with_file_name(format!(".grapevine-write-{}", std::process::id()));
    std::fs::create_dir(&test).map_err(|_| "Grapevine's folder can't be changed by this account.")?;
    let _ = std::fs::remove_dir(test);
    Ok(())
}

#[cfg(target_os = "macos")]
fn install_package(file: &Path) -> Result<(), String> {
    use std::process::Command;
    let run = |program: &str, args: &[&std::ffi::OsStr]| -> Result<(), String> {
        let ok = Command::new(program).args(args).output().map(|o| o.status.success()).unwrap_or(false);
        ok.then_some(()).ok_or_else(|| format!("{} failed.", program.rsplit('/').next().unwrap_or(program)))
    };
    let app = app_bundle()?;
    let mount = private_folder()?;
    let staged = app.with_file_name(".Grapevine-new.app");
    let previous = app.with_file_name(".Grapevine-previous.app");
    let _ = std::fs::remove_dir_all(&staged);
    let _ = std::fs::remove_dir_all(&previous);
    run("/usr/bin/hdiutil", &["attach".as_ref(), "-nobrowse".as_ref(), "-readonly".as_ref(), "-mountpoint".as_ref(), mount.as_os_str(), file.as_os_str()])?;
    let copied = run("/usr/bin/ditto", &[mount.join("Grapevine.app").as_os_str(), staged.as_os_str()]);
    let _ = run("/usr/bin/hdiutil", &["detach".as_ref(), mount.as_os_str()]);
    let ready = copied.and_then(|()| run("/usr/bin/codesign", &["--verify".as_ref(), "--strict".as_ref(), staged.as_os_str()]));
    if let Err(e) = ready {
        let _ = std::fs::remove_dir_all(&staged);
        return Err(e);
    }
    let swap = |e: std::io::Error| format!("Couldn't replace the app ({e}).");
    std::fs::rename(&app, &previous).map_err(swap)?;
    if let Err(e) = std::fs::rename(&staged, &app) {
        let _ = std::fs::rename(&previous, &app);
        return Err(swap(e));
    }
    let _ = std::fs::remove_dir_all(&previous);
    start_after_exit(&["/usr/bin/open".as_ref(), "-n".as_ref(), app.as_os_str()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_come_before_their_release() {
        for (old, new) in [("0.5.0", "0.5.1-rc1"), ("0.5.1-rc2", "0.5.1-rc10"), ("0.5.1-rc10", "0.5.1"), ("0.5.9", "0.10.0")] {
            assert!(newer(new, old), "{new} after {old}");
            assert!(!newer(old, new), "{old} not after {new}");
        }
        assert!(!newer("0.5.1", "0.5.1"));
        assert!(!newer("nonsense", "0.5.0"));
        assert!(!newer("0.5", "0.4.0"));
        assert!(parse(VERSION).is_some(), "this build's own version must be readable");
    }

    #[test]
    fn a_release_gives_each_platform_its_own_package() {
        let body = r#"{"tag_name":"v0.6.0","assets":[
            {"name":"grapevine-0.6.0-30.el9.x86_64.rpm","browser_download_url":"https://x/9"},
            {"name":"grapevine-0.6.0-30.el10.x86_64.rpm","browser_download_url":"https://x/10"},
            {"name":"grapevine_0.6.0_setup.exe","browser_download_url":"https://x/w"},
            {"name":"SHA256SUMS","browser_download_url":"https://x/s"}]}"#;
        for (suffix, url) in [(".el9.x86_64.rpm", "https://x/9"), (".el10.x86_64.rpm", "https://x/10"), ("_setup.exe", "https://x/w")] {
            let (version, release) = read_release(body, suffix).unwrap();
            assert_eq!(version, "0.6.0");
            assert_eq!(release.unwrap().package.1, url);
        }
        assert!(read_release(body, "-arm64.dmg").unwrap().1.is_none());
        assert!(read_release(r#"{"message":"Not Found"}"#, "_setup.exe").is_err());
    }

    #[test]
    fn checksums_are_matched_by_file_name() {
        let a = "a".repeat(64);
        let sums = format!("{a}  grapevine-0.6.0~rc1-30.el9.x86_64.rpm\nshort  other\n");
        assert_eq!(checksum(&sums, "grapevine-0.6.0.rc1-30.el9.x86_64.rpm"), Some(a));
        assert_eq!(checksum(&sums, "other"), None);
        assert_eq!(checksum(&sums, "missing"), None);
    }

    /// Against the real GitHub: `cargo test -- --ignored`.
    #[test]
    #[ignore = "goes online"]
    fn the_published_release_is_readable() {
        let (version, release) = block_on(latest()).unwrap();
        println!("latest {version}: {release:?}");
        assert!(release.is_some(), "no download for this platform");
    }

    /// `GRAPEVINE_SIGNED_FILE=<signed file> cargo test -- --ignored signature`.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs a signed file"]
    fn a_signature_is_read() {
        let file = std::env::var("GRAPEVINE_SIGNED_FILE").expect("GRAPEVINE_SIGNED_FILE");
        assert!(signer(Path::new(&file)).is_some());
        assert_eq!(signer(&std::env::current_exe().unwrap()), None);
    }
}
