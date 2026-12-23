//! Checking for, downloading and installing new versions from the project's GitHub releases.
//!
//! - The check reads the latest published release of [`REPO`] (drafts are never seen) and
//!   compares its version with this build's.
//! - An install downloads this platform's file of that release, but only from that release's own
//!   download address.
//! - The release's `SHA256SUMS.txt` must carry the owner's signature (`SHA256SUMS.txt.sig`), made with a key
//!   that is not on GitHub, so whoever can change a release still can't pass off a file as ours.
//! - The file is checked against those sums before anything is unpacked.
//! - Then the new copy replaces this one, and the program starts again:
//!   - macOS: the app is copied out of the disk image beside the running `CrawlCraft.app`, its
//!     bundle id and version are checked, and it takes the old one's place.
//!   - Windows: the zip's files are unpacked beside the running program, each old file renamed to
//!     `<name>.old` first (a running program can be renamed but not overwritten); those are
//!     removed at the next start.
//!
//! Where the copy can't be replaced (no write access, or it isn't an installed app), the
//! download's folder or the release page is opened instead, and the dialog says so.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crawlcraft_core::json::Field;
use sha2::{Digest, Sha256};

/// The GitHub repository releases come from, and the only one downloads are taken from.
pub const REPO: &str = "ByEzel93/CrawlCraft";
/// This build's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The macOS bundle id a downloaded app must carry.
#[cfg(target_os = "macos")]
const BUNDLE_ID: &str = "io.github.byezel93.crawlcraft";
/// The public halves of the keys releases are signed with, one Base64 line each: a second one while the key changes.
const RELEASE_KEYS: &str = include_str!("../assets/release-keys.txt");
/// The checksums of a release's files, and the signature over that file.
const SUMS: &str = "SHA256SUMS.txt";
const SUMS_SIGNATURE: &str = "SHA256SUMS.txt.sig";
/// The largest download accepted.
const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;

/// A file of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

/// A published release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// The version, without the tag's "v".
    pub version: String,
    pub tag: String,
    /// The release notes (Markdown, shown as text).
    pub notes: String,
    /// The release's web page.
    pub page: String,
    pub assets: Vec<Asset>,
}

/// Where a check or an install is.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading {
        got: u64,
        total: u64,
    },
    Installing,
    /// Installed: the new copy is starting and this one should close.
    Restart,
    /// Downloaded but not installed here; the file's folder (or the release page) was opened.
    Manual(String),
    Failed(String),
}

/// A version as three numbers ("v1.2.3", "1.2.3-beta" and "1.2" read as 1.2.3, 1.2.3 and 1.2.0).
pub fn parse_version(s: &str) -> Option<[u64; 3]> {
    let core = s.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
    let mut out = [0u64; 3];
    let parts: Vec<&str> = core.split('.').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    for (slot, p) in out.iter_mut().zip(&parts) {
        *slot = p.parse().ok()?;
    }
    Some(out)
}

/// Whether `remote` is a later version than `local`.
pub fn is_newer(remote: &str, local: &str) -> bool {
    matches!((parse_version(remote), parse_version(local)), (Some(r), Some(l)) if r > l)
}

/// Reads GitHub's answer for one release.
pub fn parse_release(json: &str) -> Result<Release, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let tag = v.field("tag_name").as_str().ok_or("The release has no tag.")?.to_string();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    parse_version(&version).ok_or("The release's tag isn't a version.")?;
    let assets = v
        .field("assets")
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    Some(Asset {
                        name: x.field("name").as_str()?.to_string(),
                        url: x.field("browser_download_url").as_str()?.to_string(),
                        size: x.field("size").as_u64().unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Release {
        version,
        notes: v.field("body").as_str().unwrap_or_default().to_string(),
        page: v.field("html_url").as_str().map_or_else(|| format!("https://github.com/{REPO}/releases/tag/{tag}"), str::to_string),
        tag,
        assets,
    })
}

/// The ending of this platform's file in a release, if releases have one for it.
fn platform_suffix() -> Option<String> {
    if cfg!(target_os = "macos") {
        Some("-macos-universal.dmg".into())
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Some("-windows-x64.zip".into())
    } else if cfg!(target_os = "linux") {
        linux_install().map(|kind| linux_suffix(std::env::consts::ARCH, kind))
    } else {
        None
    }
}

/// How this copy was installed on Linux, which decides the file an update downloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinuxInstall {
    /// Run from an AppImage (`$APPIMAGE` names it): replaced in place.
    AppImage,
    /// Installed under /usr by a Debian package or an rpm: the same kind of package, installed by hand.
    Deb,
    Rpm,
    /// Unpacked from the tar.gz (or built from source).
    Tar,
}

fn linux_install() -> Option<LinuxInstall> {
    if std::env::var_os("APPIMAGE").is_some() {
        return Some(LinuxInstall::AppImage);
    }
    let exe = std::env::current_exe().ok()?;
    let packaged = exe.starts_with("/usr/bin");
    Some(if packaged && Path::new("/usr/bin/dpkg").exists() {
        LinuxInstall::Deb
    } else if packaged && Path::new("/usr/bin/rpm").exists() {
        LinuxInstall::Rpm
    } else {
        LinuxInstall::Tar
    })
}

/// The ending of the Linux release file for `arch` (`x86_64`, `aarch64`) and an install kind.
fn linux_suffix(arch: &str, kind: LinuxInstall) -> String {
    let ext = match kind {
        LinuxInstall::AppImage => "AppImage",
        LinuxInstall::Deb => "deb",
        LinuxInstall::Rpm => "rpm",
        LinuxInstall::Tar => "tar.gz",
    };
    format!("-linux-{arch}.{ext}")
}

/// This platform's file in `release`.
pub fn platform_asset(release: &Release) -> Option<&Asset> {
    pick(release, platform_suffix().as_deref())
}

/// The file in `release` named `CrawlCraft-<version><suffix>`, if there is one and `suffix` is known.
fn pick<'a>(release: &'a Release, suffix: Option<&str>) -> Option<&'a Asset> {
    let name = format!("CrawlCraft-{}{}", release.version, suffix?);
    release.assets.iter().find(|a| a.name == name)
}

/// The SHA-256 that `sums` (a `SHA256SUMS.txt`) gives for `name`, in lower case.
pub fn checksum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hash, file) = l.trim().split_once(char::is_whitespace)?;
        let file = file.trim().trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hash.to_ascii_lowercase())
    })
}

/// Whether `signature` (Base64) is an Ed25519 signature over `sums` by one of `keys`.
fn is_signed(sums: &[u8], signature: &str, keys: &str) -> bool {
    use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
    use base64::Engine as _;
    let bytes = |text: &str| base64::engine::general_purpose::STANDARD.decode(text.trim()).unwrap_or_default();
    let signature = bytes(signature);
    keys.lines().any(|key| UnparsedPublicKey::new(&ED25519, bytes(key)).verify(sums, &signature).is_ok())
}

/// A download is accepted only from the release's own address in [`REPO`].
pub fn is_release_download(release: &Release, asset: &Asset) -> bool {
    asset.url == format!("https://github.com/{REPO}/releases/download/{}/{}", release.tag, asset.name)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(format!("CrawlCraft/{VERSION} (update check)"))
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .build()
        .into()
}

/// The latest published release, or `None` when there is none yet.
pub fn fetch_latest() -> Result<Option<Release>, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    match agent().get(&url).header("Accept", "application/vnd.github+json").call() {
        Ok(mut r) => r.body_mut().read_to_string().map_err(|e| e.to_string()).and_then(|t| parse_release(&t)).map(Some),
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(ureq::Error::StatusCode(403 | 429)) => Err("GitHub is limiting requests right now; try again later.".into()),
        Err(e) => Err(e.to_string()),
    }
}

/// Downloads `url` into `to`, reporting progress, and returns the file's SHA-256 (lower case).
fn download(url: &str, to: &Path, status: &Mutex<Status>, cancel: &AtomicBool) -> Result<String, String> {
    let resp = agent().get(url).call().map_err(|e| e.to_string())?;
    let total = resp.body().content_length().unwrap_or(0);
    let mut reader = resp.into_body().into_with_config().limit(MAX_DOWNLOAD).reader();
    let mut file = std::fs::File::create_new(to).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut got = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Canceled.".into());
        }
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        let chunk = buf.get(..n).unwrap_or_default();
        file.write_all(chunk).map_err(|e| e.to_string())?;
        hasher.update(chunk);
        got += n as u64;
        set(status, Status::Downloading { got, total });
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn set(status: &Mutex<Status>, s: Status) {
    if let Ok(mut g) = status.lock() {
        *g = s;
    }
}

/// Downloads, checks and installs `release` for this platform; the outcome goes into `status`.
pub fn install(release: &Release, status: &Mutex<Status>, cancel: &AtomicBool) {
    let outcome = install_steps(release, status, cancel);
    set(status, outcome.unwrap_or_else(Status::Failed));
}

const NOT_SIGNED: &str = "The release isn't signed with CrawlCraft's key, so it wasn't installed.";

fn install_steps(release: &Release, status: &Mutex<Status>, cancel: &AtomicBool) -> Result<Status, String> {
    let asset = platform_asset(release).ok_or("This release has no file for this system.")?;
    let named = |name: &str| release.assets.iter().find(|a| a.name == name);
    let sums = named(SUMS).ok_or("The release has no checksums.")?;
    let signature = named(SUMS_SIGNATURE).ok_or(NOT_SIGNED)?;
    if ![asset, sums, signature].iter().all(|a| is_release_download(release, a)) {
        return Err("The release's download addresses aren't its own.".into());
    }
    let text = |a: &Asset| agent().get(&a.url).call().map_err(|e| e.to_string())?.body_mut().read_to_string().map_err(|e| e.to_string());
    let sums_text = text(sums)?;
    // The sums name each file with its version, so those of an older release don't fit this one.
    if !is_signed(sums_text.as_bytes(), &text(signature)?, RELEASE_KEYS) {
        return Err(NOT_SIGNED.into());
    }
    let want = checksum_for(&sums_text, &asset.name).ok_or("The checksums don't list this system's file.")?;
    // Nobody else can change the file here between its check and its installation.
    let dir = crawlcraft_engine::private_temp::folder("update").map_err(|e| e.to_string())?;
    let file = dir.join(&asset.name);
    set(status, Status::Downloading { got: 0, total: asset.size });
    let got = download(&asset.url, &file, status, cancel).inspect_err(|_| _ = std::fs::remove_dir_all(&dir))?;
    if got != want {
        let _ = std::fs::remove_dir_all(&dir);
        return Err("The download doesn't match the release's checksum, so it wasn't installed.".into());
    }
    set(status, Status::Installing);
    let placed = place(&file, &dir, release);
    // Once installed, the download isn't needed; a file left for installing by hand stays.
    if placed == Ok(Status::Restart) {
        let _ = std::fs::remove_dir_all(&dir);
    }
    placed
}

#[cfg(target_os = "macos")]
fn place(file: &Path, dir: &Path, release: &Release) -> Result<Status, String> {
    let Some(app) = running_bundle() else { return reveal(file) };
    let parent = app.parent().ok_or("The app has no folder.")?;
    if !writable(parent) {
        return reveal(file);
    }
    let mount = dir.join("mount");
    let _ = std::fs::create_dir_all(&mount);
    run("/usr/bin/hdiutil", &["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint", path_str(&mount)?, path_str(file)?])?;
    let staged = parent.join(".CrawlCraft-update.app");
    let copied = copy_checked(&mount.join("CrawlCraft.app"), &staged, release);
    let _ = run("/usr/bin/hdiutil", &["detach", "-quiet", path_str(&mount)?]);
    copied?;
    let old = parent.join(".CrawlCraft-old.app");
    let _ = std::fs::remove_dir_all(&old);
    std::fs::rename(&app, &old).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(&staged, &app) {
        let _ = std::fs::rename(&old, &app);
        return Err(e.to_string());
    }
    let _ = std::fs::remove_dir_all(&old);
    // Started again once this copy has closed.
    std::process::Command::new("/bin/sh").args(["-c", "sleep 1; /usr/bin/open -n \"$0\"", path_str(&app)?]).spawn().map_err(|e| e.to_string())?;
    Ok(Status::Restart)
}

/// Copies the app out of the disk image and checks it is CrawlCraft at the release's version.
#[cfg(target_os = "macos")]
fn copy_checked(from: &Path, to: &Path, release: &Release) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(to);
    run("/usr/bin/ditto", &[path_str(from)?, path_str(to)?])?;
    let plist = to.join("Contents").join("Info.plist");
    let read = |key: &str| run("/usr/libexec/PlistBuddy", &["-c", &format!("Print :{key}"), path_str(&plist).unwrap_or_default()]);
    let ok = read("CFBundleIdentifier").is_ok_and(|v| v.trim() == BUNDLE_ID) && read("CFBundleShortVersionString").is_ok_and(|v| v.trim() == release.version);
    if !ok {
        let _ = std::fs::remove_dir_all(to);
        return Err("The downloaded app isn't this release of CrawlCraft, so it wasn't installed.".into());
    }
    Ok(())
}

/// The `CrawlCraft.app` this program runs from, if it runs from one.
#[cfg(target_os = "macos")]
fn running_bundle() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
}

#[cfg(windows)]
fn place(file: &Path, dir: &Path, _release: &Release) -> Result<Status, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let target = exe.parent().ok_or("The program has no folder.")?.to_path_buf();
    if !writable(&target) {
        return reveal(file);
    }
    let unpacked = dir.join("unpacked");
    let _ = std::fs::remove_dir_all(&unpacked);
    std::fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
    // tar.exe (bsdtar) ships with Windows 10 and later and reads zip files.
    run("tar", &["-xf", path_str(file)?, "-C", path_str(&unpacked)?])?;
    let inner = std::fs::read_dir(&unpacked).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).find(|p| p.is_dir()).unwrap_or(unpacked.clone());
    if !inner.join("crawlcraft.exe").is_file() {
        return Err("The download has no crawlcraft.exe.".into());
    }
    swap_in(&inner, &target)?;
    std::process::Command::new(target.join("crawlcraft.exe")).spawn().map_err(|e| e.to_string())?;
    Ok(Status::Restart)
}

/// Linux: an AppImage is swapped for the new one and started again; packages and the tar.gz are
/// shown in the file manager for installing by hand.
#[cfg(not(any(target_os = "macos", windows)))]
fn place(file: &Path, _dir: &Path, _release: &Release) -> Result<Status, String> {
    use std::os::unix::fs::PermissionsExt;
    let Some(current) = std::env::var_os("APPIMAGE").map(std::path::PathBuf::from).filter(|_| file.extension().is_some_and(|e| e == "AppImage")) else {
        return reveal(file);
    };
    let folder = current.parent().ok_or("The AppImage has no folder.")?;
    if !writable(folder) {
        return reveal(file);
    }
    let staged = folder.join(".CrawlCraft-update.AppImage");
    std::fs::copy(file, &staged).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(&staged, &current) {
        let _ = std::fs::remove_file(&staged);
        return Err(e.to_string());
    }
    std::process::Command::new(&current).spawn().map_err(|e| e.to_string())?;
    Ok(Status::Restart)
}

/// Puts the files of `inner` in place of the same-named files in `target`. Every new copy is staged
/// beside its old file first, and if any step fails the old files are put back as they were.
#[cfg(any(windows, test))]
fn swap_in(inner: &Path, target: &Path) -> Result<(), String> {
    let names: Vec<std::ffi::OsString> = std::fs::read_dir(inner).map_err(|e| e.to_string())?.flatten().map(|e| e.file_name()).collect();
    let mut staged = Vec::new();
    for name in &names {
        let new = target.join(format!("{}.new", name.to_string_lossy()));
        staged.push(new.clone());
        if let Err(e) = std::fs::copy(inner.join(name), &new) {
            remove_files(&staged);
            return Err(e.to_string());
        }
    }
    // Each original is renamed to `.old` and its staged copy moved into its place; `aside` and `placed` record what to undo.
    let mut aside = Vec::new();
    let mut placed = Vec::new();
    let mut failure = None;
    for (name, new) in names.iter().zip(&staged) {
        let dest = target.join(name);
        let old = target.join(format!("{}.old", name.to_string_lossy()));
        if dest.exists() {
            let _ = std::fs::remove_file(&old);
            if let Err(e) = std::fs::rename(&dest, &old) {
                failure = Some(e.to_string());
                break;
            }
            aside.push((dest.clone(), old));
        }
        if let Err(e) = std::fs::rename(new, &dest) {
            failure = Some(e.to_string());
            break;
        }
        placed.push(dest);
    }
    let Some(e) = failure else { return Ok(()) };
    remove_files(&placed);
    for (dest, old) in aside.iter().rev() {
        let _ = std::fs::rename(old, dest);
    }
    remove_files(&staged);
    Err(e)
}

#[cfg(any(windows, test))]
fn remove_files(paths: &[std::path::PathBuf]) {
    for path in paths {
        let _ = std::fs::remove_file(path);
    }
}

/// Removes the files a Windows update renamed out of the way (`*.old` beside the program).
pub fn clean_after_update() {
    if !cfg!(windows) {
        return;
    }
    let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) else { return };
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.path().extension().is_some_and(|x| x == "old") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Shows the downloaded file in the file manager, for installing by hand.
fn reveal(file: &Path) -> Result<Status, String> {
    let folder = file.parent().unwrap_or(file);
    open_path(folder).map_err(|e| format!("The update was downloaded to {}, but its folder couldn't be opened: {e}", folder.display()))?;
    Ok(Status::Manual(folder.display().to_string()))
}

/// Opens a folder, file or web address with the system's default program; an error when that program can't start.
pub fn open_path(target: impl AsRef<std::ffi::OsStr>) -> Result<(), String> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    open_with(program, target)
}

fn open_with(program: &str, target: impl AsRef<std::ffi::OsStr>) -> Result<(), String> {
    std::process::Command::new(program).arg(target).spawn().map(drop).map_err(|e| format!("{program}: {e}"))
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(".crawlcraft-write-test");
    let ok = std::fs::File::create(&probe).is_ok();
    let _ = std::fs::remove_file(probe);
    ok
}

/// A path as text, for the macOS and Windows installers' command lines.
#[cfg(any(target_os = "macos", windows))]
fn path_str(p: &Path) -> Result<&str, String> {
    p.to_str().ok_or_else(|| "A path isn't valid text.".to_string())
}

/// Runs a program (the macOS and Windows installers' tools); its output, or an error with what it said.
#[cfg(any(target_os = "macos", windows))]
fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new(program).args(args).output().map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("{program}: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// The update preferences, kept in the settings folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prefs {
    /// Check once at every start.
    pub auto: bool,
    /// A version the person chose to skip: its prompt doesn't come up at start.
    pub skipped: Option<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { auto: true, skipped: None }
    }
}

impl Prefs {
    pub fn load() -> Prefs {
        let Some(path) = crate::i18n::settings_file("updates.json") else { return Prefs::default() };
        let (v, _): (serde_json::Value, _) = crate::saved_file::load_json(&path);
        Prefs { auto: v.field("auto_check").as_bool().unwrap_or(true), skipped: v.field("skipped").as_str().map(str::to_string) }
    }

    pub fn save(&self) {
        let Some(path) = crate::i18n::settings_file("updates.json") else { return };
        let v = serde_json::json!({ "auto_check": self.auto, "skipped": self.skipped });
        let _ = crawlcraft_engine::session::write_whole(&path, v.to_string().as_bytes());
    }
}

/// The checker's state in the window: the shared status, the preferences and the dialog.
pub struct Updates {
    pub status: Arc<Mutex<Status>>,
    cancel: Arc<AtomicBool>,
    pub prefs: Prefs,
    /// The dialog is open.
    pub open: bool,
    /// The running check was asked for (Help › Check for Updates), so "up to date" is shown too.
    manual: bool,
    started: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Updates {
            status: Arc::new(Mutex::new(Status::Idle)),
            cancel: Arc::new(AtomicBool::new(false)),
            prefs: Prefs::load(),
            open: false,
            manual: false,
            started: false,
        }
    }
}

impl Updates {
    pub fn status(&self) -> Status {
        self.status.lock().map(|g| g.clone()).unwrap_or(Status::Idle)
    }

    fn busy(&self) -> bool {
        matches!(self.status(), Status::Checking | Status::Downloading { .. } | Status::Installing)
    }

    /// Starts a check in the background. `manual`: asked for, so the dialog opens at once.
    pub fn check(&mut self, manual: bool, ctx: &egui::Context) {
        if self.busy() {
            self.open |= manual;
            return;
        }
        self.manual = manual;
        self.open = manual;
        set(&self.status, Status::Checking);
        let (status, ctx) = (self.status.clone(), ctx.clone());
        std::thread::spawn(move || {
            let s = match fetch_latest() {
                Ok(Some(r)) if is_newer(&r.version, VERSION) => Status::Available(r),
                Ok(_) => Status::UpToDate,
                Err(e) => Status::Failed(e),
            };
            set(&status, s);
            ctx.request_repaint();
        });
    }

    /// The check at start (once per launch, when it's on), and opening the dialog when a check
    /// in the background found a version that wasn't skipped.
    pub fn tick(&mut self, ctx: &egui::Context) {
        if !self.started {
            self.started = true;
            clean_after_update();
            if self.prefs.auto && !cfg!(debug_assertions) {
                self.check(false, ctx);
            }
        }
        if !self.open && !self.manual {
            match self.status() {
                Status::Available(r) if self.prefs.skipped.as_deref() != Some(r.version.as_str()) => self.open = true,
                Status::UpToDate | Status::Failed(_) => set(&self.status, Status::Idle),
                _ => {}
            }
        }
        if self.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    pub fn start_install(&mut self, release: Release, ctx: &egui::Context) {
        self.cancel.store(false, Ordering::Relaxed);
        let (status, cancel, ctx) = (self.status.clone(), self.cancel.clone(), ctx.clone());
        std::thread::spawn(move || {
            install(&release, &status, &cancel);
            ctx.request_repaint();
        });
    }

    pub fn cancel_download(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Closes the dialog; a finished check goes back to idle.
    pub fn close(&mut self) {
        self.open = false;
        self.manual = false;
        if !self.busy() {
            set(&self.status, Status::Idle);
        }
    }

    pub fn skip(&mut self, version: &str) {
        self.prefs.skipped = Some(version.to_string());
        self.prefs.save();
        self.close();
    }

    pub fn set_auto(&mut self, on: bool) {
        self.prefs.auto = on;
        self.prefs.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, names: &[&str]) -> Release {
        let assets =
            names.iter().map(|n| Asset { name: (*n).to_string(), url: format!("https://github.com/{REPO}/releases/download/{tag}/{n}"), size: 1 }).collect();
        Release { version: tag.trim_start_matches('v').to_string(), tag: tag.to_string(), notes: String::new(), page: String::new(), assets }
    }

    #[test]
    fn a_missing_opener_is_an_error_naming_it() {
        let e = open_with("crawlcraft-no-such-opener", ".").unwrap_err();
        assert!(e.contains("crawlcraft-no-such-opener"), "{e}");
    }

    #[test]
    fn a_linux_update_downloads_the_same_kind_of_file_it_was_installed_from() {
        let names = [
            "CrawlCraft-0.2.0-linux-x86_64.AppImage",
            "CrawlCraft-0.2.0-linux-x86_64.deb",
            "CrawlCraft-0.2.0-linux-aarch64.rpm",
            "CrawlCraft-0.2.0-linux-x86_64.tar.gz",
        ];
        let r = release("v0.2.0", &names);
        for (arch, kind, want) in [
            ("x86_64", LinuxInstall::AppImage, names[0]),
            ("x86_64", LinuxInstall::Deb, names[1]),
            ("aarch64", LinuxInstall::Rpm, names[2]),
            ("x86_64", LinuxInstall::Tar, names[3]),
        ] {
            let picked = pick(&r, Some(linux_suffix(arch, kind).as_str())).map(|a| a.name.as_str());
            assert_eq!(picked, Some(want), "{arch} {kind:?}");
        }
        assert!(pick(&r, None).is_none());
    }

    #[test]
    fn later_versions_are_newer_by_number_not_by_text() {
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("1.0", "0.99.99"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0-beta", "0.1.0"));
        assert!(!is_newer("not-a-version", "0.1.0"));
    }

    #[test]
    fn a_download_is_accepted_only_from_the_release_itself() {
        let mut r = release("v0.2.0", &["CrawlCraft-0.2.0-macos-universal.dmg"]);
        assert!(is_release_download(&r, &r.assets[0]));
        r.assets[0].url = "https://example.com/CrawlCraft-0.2.0-macos-universal.dmg".into();
        assert!(!is_release_download(&r, &r.assets[0]));
        r.assets[0].url = format!("https://github.com/{REPO}/releases/download/v0.1.0/CrawlCraft-0.2.0-macos-universal.dmg");
        assert!(!is_release_download(&r, &r.assets[0]));
    }

    #[test]
    fn the_checksum_is_the_one_listed_for_that_exact_file() {
        let a = "a".repeat(64);
        let b = "B".repeat(64);
        let sums = format!("{a}  CrawlCraft-0.2.0-windows-x64.zip\n{b} *CrawlCraft-0.2.0-macos-universal.dmg\nnot a line\n");
        assert_eq!(checksum_for(&sums, "CrawlCraft-0.2.0-macos-universal.dmg"), Some("b".repeat(64)));
        assert_eq!(checksum_for(&sums, "CrawlCraft-0.2.0-windows-x64.zip"), Some(a));
        assert_eq!(checksum_for(&sums, "CrawlCraft-0.2.0-macos-universal.dmg.zip"), None);
    }

    #[test]
    fn checksums_count_only_with_a_signature_by_our_key() {
        use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
        use base64::Engine as _;
        let base64 = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        let key = || Ed25519KeyPair::generate().unwrap_or_else(|e| panic!("{e}"));
        let (ours, next, theirs) = (key(), key(), key());
        let keys = format!("{}\n{}\n", base64(ours.public_key().as_ref()), base64(next.public_key().as_ref()));
        // The hashes are fine in every case: only who signed them differs.
        let sums = format!("{}  CrawlCraft-0.2.0-macos-universal.dmg\n", "a".repeat(64));
        let by = |k: &Ed25519KeyPair| format!("{}\n", base64(k.sign(sums.as_bytes()).as_ref()));
        assert!(is_signed(sums.as_bytes(), &by(&ours), &keys) && is_signed(sums.as_bytes(), &by(&next), &keys));
        assert!(!is_signed(sums.as_bytes(), &by(&theirs), &keys), "somebody else's key");
        assert!(!is_signed(sums.replace('a', "b").as_bytes(), &by(&ours), &keys), "other sums");
        assert!(!is_signed(sums.as_bytes(), "", &keys) && !is_signed(sums.as_bytes(), &by(&ours), "\n"), "no signature, no key");
    }

    #[test]
    fn the_program_holds_a_key_to_check_releases_with() {
        use base64::Engine as _;
        let length = |k: &str| base64::engine::general_purpose::STANDARD.decode(k).map_or(0, |b| b.len());
        assert!(!RELEASE_KEYS.trim().is_empty() && RELEASE_KEYS.lines().all(|k| length(k) == 32), "made by scripts/release-key.sh");
    }

    #[test]
    fn a_release_is_read_from_githubs_answer() {
        let json = r#"{"tag_name":"v0.2.0","body":"Notes","html_url":"https://github.com/x/y/releases/tag/v0.2.0",
            "assets":[{"name":"SHA256SUMS.txt","browser_download_url":"u","size":10},{"name":"broken"}]}"#;
        let r = parse_release(json).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((r.version.as_str(), r.notes.as_str(), r.assets.len()), ("0.2.0", "Notes", 1));
        assert!(parse_release(r#"{"tag_name":"latest"}"#).is_err());
    }

    #[test]
    fn this_systems_file_is_picked_by_its_exact_name() {
        let r = release("v0.2.0", &["CrawlCraft-0.2.0-macos-universal.dmg", "CrawlCraft-0.2.0-windows-x64.zip", "crawlcraft-cli-0.2.0-macos-universal.zip"]);
        let picked = platform_asset(&r).map(|a| a.name.as_str());
        if cfg!(target_os = "macos") {
            assert_eq!(picked, Some("CrawlCraft-0.2.0-macos-universal.dmg"));
        } else if cfg!(all(windows, target_arch = "x86_64")) {
            assert_eq!(picked, Some("CrawlCraft-0.2.0-windows-x64.zip"));
        }
        assert!(platform_asset(&release("v0.3.0", &["CrawlCraft-0.2.0-macos-universal.dmg", "CrawlCraft-0.2.0-windows-x64.zip"])).is_none());
    }

    #[test]
    fn a_failed_windows_update_puts_the_old_files_back() {
        let base = std::env::temp_dir().join(format!("crawlcraft-swap-{}", std::process::id()));
        let (inner, target) = (base.join("inner"), base.join("target"));
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(inner.join("crawlcraft.exe"), "new program").unwrap();
        std::fs::write(inner.join("lib.dll"), "new library").unwrap();
        std::fs::write(target.join("crawlcraft.exe"), "old program").unwrap();
        std::fs::write(target.join("lib.dll"), "old library").unwrap();
        // A folder where lib.dll's new copy has to go makes one of the copies fail, whichever comes first.
        std::fs::create_dir(target.join("lib.dll.new")).unwrap();
        assert!(swap_in(&inner, &target).is_err());
        assert_eq!(std::fs::read_to_string(target.join("crawlcraft.exe")).unwrap(), "old program");
        assert_eq!(std::fs::read_to_string(target.join("lib.dll")).unwrap(), "old library");
        assert!(!target.join("crawlcraft.exe.new").exists());
        assert!(!target.join("crawlcraft.exe.old").exists());
        assert!(!target.join("lib.dll.old").exists());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
