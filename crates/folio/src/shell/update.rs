//! Checking GitHub for a newer Folio release and installing it in place.
//!
//! The check reads the repository's latest release. Installing downloads that release's signed
//! zip, refuses it unless it is signed by the same Apple team as the running app and reports the
//! release's version, then swaps it in for the running `Folio.app`. The swap takes effect when
//! Folio restarts. Network and process work runs off the UI thread and lands through `poll`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::shared::AppState;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_RELEASE_API: &str = "https://api.github.com/repos/MRL-00/folio/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/MRL-00/folio/releases/latest";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub page_url: String,
    /// The signed app zip for this Mac's architecture, when the release has one.
    pub zip_url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Installing(Release),
    /// The new app is in place; restarting Folio opens it.
    Installed(Release),
    Failed(String),
}

pub(crate) enum Outcome {
    Checked(Result<Option<Release>, String>),
    Installed { release: Release, result: Result<(), String> },
}

/// How long Settings waits for GitHub before it reports that the check failed.
const CHECK_TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Default)]
pub struct UpdateState {
    pub status: Status,
    pub(crate) slot: Arc<Mutex<Option<Outcome>>>,
    /// When the GitHub request still running started. Only one runs at a time.
    in_flight: Option<Instant>,
}

/// Check GitHub for a newer release. An automatic check stays quiet unless it finds one; a
/// manual check shows its answer in Settings, including the answer to a check already running.
pub fn check(s: &mut AppState, automatic: bool) {
    let update = &mut s.shell.update;
    if matches!(update.status, Status::Installing(_)) {
        return;
    }
    if !automatic {
        update.status = Status::Checking;
    }
    if update.in_flight.is_some() {
        return;
    }
    update.in_flight = Some(Instant::now());
    let delay = if automatic { Duration::from_secs(3) } else { Duration::ZERO };
    let slot = Arc::clone(&update.slot);
    let wake = s.shell.waker.clone();
    if let Some(wake) = wake.clone() {
        // Wake `poll` after the timeout even if the request never answers.
        let _ = rune::task::spawn_after("folio update timeout", delay + CHECK_TIMEOUT, move || wake());
    }
    let _ = rune::task::spawn_after("folio update check", delay, move || {
        let result = fetch_latest().map(|release| {
            is_newer(&release.version, CURRENT_VERSION).then_some(release)
        });
        deliver(&slot, wake, Outcome::Checked(result));
    });
}

/// Download, verify and put the release in place of the running app.
pub fn install(s: &mut AppState, release: Release) {
    s.shell.update.status = Status::Installing(release.clone());
    let slot = Arc::clone(&s.shell.update.slot);
    let wake = s.shell.waker.clone();
    let _ = rune::task::spawn("folio update install", move || {
        let result = install_release(&release);
        deliver(&slot, wake, Outcome::Installed { release, result });
    });
}

fn deliver(slot: &Mutex<Option<Outcome>>, wake: Option<rune::Waker>, outcome: Outcome) {
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(outcome);
    }
    if let Some(wake) = wake {
        wake();
    }
}

/// Apply a finished check or install. Returns true when visible state changed.
pub(crate) fn poll(s: &mut AppState) -> bool {
    let outcome = s.shell.update.slot.lock().ok().and_then(|mut slot| slot.take());
    let update = &mut s.shell.update;
    let Some(outcome) = outcome else {
        if update.status == Status::Checking
            && update.in_flight.is_some_and(|started| started.elapsed() >= CHECK_TIMEOUT)
        {
            update.status = Status::Failed("Couldn't check for updates: GitHub didn't answer".to_owned());
            return true;
        }
        return false;
    };
    match outcome {
        Outcome::Checked(result) => {
            update.in_flight = None;
            let shown = update.status == Status::Checking;
            match result {
                Ok(Some(release)) => {
                    if !shown && !s.shell.settings_open {
                        s.shell.notice = Some(format!(
                            "Folio {} is available. Open Settings (⌘,) to update.",
                            release.version
                        ));
                    }
                    update.status = Status::Available(release);
                }
                Ok(None) if shown => update.status = Status::UpToDate,
                Err(error) if shown => {
                    update.status = Status::Failed(format!("Couldn't check for updates: {error}"));
                }
                Ok(None) => {}
                Err(error) => eprintln!("folio: update check failed: {error}"),
            }
        }
        Outcome::Installed { release, result: Ok(()) } => update.status = Status::Installed(release),
        Outcome::Installed { release, result: Err(error) } => {
            update.status = Status::Failed(format!("Couldn't install Folio {}: {error}", release.version));
        }
    }
    true
}

/// Whether Folio runs from an app bundle it can replace; otherwise updates open GitHub.
pub fn can_install() -> bool {
    cfg!(target_os = "macos") && running_bundle().is_some()
}

fn running_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let macos = exe.parent().filter(|dir| dir.file_name().is_some_and(|name| name == "MacOS"))?;
    let bundle = macos.parent().filter(|dir| dir.file_name().is_some_and(|name| name == "Contents"))?.parent()?;
    bundle
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
        .then(|| bundle.to_path_buf())
}

/// Compare dotted numeric versions such as `0.10.0` and `v0.9.2`.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    fn parts(version: &str) -> Vec<u64> {
        version
            .trim()
            .trim_start_matches('v')
            .split(['-', '+'])
            .next()
            .unwrap_or("")
            .split('.')
            .map(|part| part.parse().unwrap_or(0))
            .collect()
    }
    let (a, b) = (parts(candidate), parts(current));
    let len = a.len().max(b.len());
    let at = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
    (0..len).map(|i| at(&a, i).cmp(&at(&b, i))).find(|o| o.is_ne()) == Some(std::cmp::Ordering::Greater)
}

fn zip_suffix() -> &'static str {
    if cfg!(target_arch = "aarch64") { "-macOS-arm64.zip" } else { "-macOS-x86_64.zip" }
}

/// Read GitHub's latest-release JSON.
pub fn parse_release(json: &str) -> Result<Release, String> {
    let release: Value = serde_json::from_str(json).map_err(|_| "GitHub sent an unexpected reply".to_owned())?;
    let tag = release
        .get("tag_name")
        .and_then(Value::as_str)
        .filter(|tag| !tag.is_empty())
        .ok_or("the latest release has no version tag")?;
    let page_url = release
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or(RELEASES_PAGE)
        .to_owned();
    let zip_url = release
        .get("assets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|asset| asset.get("name").and_then(Value::as_str).is_some_and(|name| name.ends_with(zip_suffix())))
        .and_then(|asset| asset.get("browser_download_url").and_then(Value::as_str))
        .filter(|url| url.starts_with("https://github.com/"))
        .map(str::to_owned);
    Ok(Release { version: tag.trim_start_matches('v').to_owned(), page_url, zip_url })
}

fn fetch_latest() -> Result<Release, String> {
    let output = Command::new(curl())
        .args(["-fsSL", "--max-time", "20", "-H", "Accept: application/vnd.github+json", "-A"])
        .arg(format!("Folio/{CURRENT_VERSION}"))
        .arg(LATEST_RELEASE_API)
        .output()
        .map_err(|error| format!("couldn't run curl ({error})"))?;
    if !output.status.success() {
        return Err("GitHub couldn't be reached".to_owned());
    }
    parse_release(&String::from_utf8_lossy(&output.stdout))
}

fn curl() -> &'static str {
    if Path::new("/usr/bin/curl").exists() { "/usr/bin/curl" } else { "curl" }
}

fn run(program: &str, args: &[&std::ffi::OsStr]) -> Result<std::process::Output, String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("couldn't run {program} ({error})"))?;
    if output.status.success() {
        Ok(output)
    } else {
        Err(format!("{program} failed"))
    }
}

/// The signing identifier and Apple team of a bundle, from `codesign -dv`.
fn signature(app: &Path) -> Result<(String, String), String> {
    let output = run("/usr/bin/codesign", &["-dv".as_ref(), "--verbose=2".as_ref(), app.as_os_str()])?;
    let info = String::from_utf8_lossy(&output.stderr);
    let field = |name: &str| {
        info.lines()
            .find_map(|line| line.strip_prefix(name))
            .map(str::to_owned)
            .filter(|value| value != "not set")
    };
    match (field("Identifier="), field("TeamIdentifier=")) {
        (Some(id), Some(team)) => Ok((id, team)),
        _ => Err(format!("{} isn't signed by a developer team", app.display())),
    }
}

fn install_release(release: &Release) -> Result<(), String> {
    let bundle = running_bundle().ok_or("Folio isn't running from an app bundle")?;
    let zip_url = release.zip_url.as_deref().ok_or("the release has no download for this Mac")?;
    let expected = signature(&bundle)?;
    let parent = bundle.parent().ok_or("Folio's folder couldn't be found")?;
    let staging = parent.join(format!(".Folio-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir(&staging)
        .map_err(|_| format!("Folio can't write to {}", parent.display()))?;
    let result = stage_and_swap(&bundle, &staging, zip_url, &release.version, &expected);
    let _ = std::fs::remove_dir_all(&staging);
    result
}

fn stage_and_swap(
    bundle: &Path,
    staging: &Path,
    zip_url: &str,
    version: &str,
    expected: &(String, String),
) -> Result<(), String> {
    let zip = staging.join("Folio.zip");
    let unpacked = staging.join("unpacked");
    run(curl(), &["-fsSL".as_ref(), "--max-time".as_ref(), "600".as_ref(), "-o".as_ref(), zip.as_os_str(), zip_url.as_ref()])
        .map_err(|_| "the download failed".to_owned())?;
    run("/usr/bin/ditto", &["-x".as_ref(), "-k".as_ref(), zip.as_os_str(), unpacked.as_os_str()])
        .map_err(|_| "the download couldn't be unzipped".to_owned())?;
    let new_app = unpacked.join("Folio.app");
    run("/usr/bin/codesign", &["--verify".as_ref(), "--deep".as_ref(), "--strict".as_ref(), new_app.as_os_str()])
        .map_err(|_| "the download's signature is invalid".to_owned())?;
    if signature(&new_app)? != *expected {
        return Err("the download isn't signed by Folio's developer".to_owned());
    }
    let plist = new_app.join("Contents/Info.plist");
    let output = run(
        "/usr/bin/plutil",
        &["-extract".as_ref(), "CFBundleShortVersionString".as_ref(), "raw".as_ref(), "-o".as_ref(), "-".as_ref(), plist.as_os_str()],
    )?;
    if String::from_utf8_lossy(&output.stdout).trim() != version {
        return Err("the download's version doesn't match the release".to_owned());
    }

    let old = staging.join("Folio-old.app");
    std::fs::rename(bundle, &old).map_err(|_| format!("Folio can't replace {}", bundle.display()))?;
    if let Err(error) = std::fs::rename(&new_app, bundle) {
        let _ = std::fs::rename(&old, bundle);
        return Err(format!("the new app couldn't be moved into place ({error})"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_versions_compare_each_number() {
        assert!(is_newer("0.10.0", "0.9.9"), "numbers compare as numbers, not text");
        assert!(is_newer("v0.2.2", "0.2.1"));
        assert!(is_newer("1.0", "0.99.99"));
        assert!(is_newer("0.2.1.1", "0.2.1"));
        assert!(!is_newer("0.2.1", "0.2.1"));
        assert!(!is_newer("v0.2.1", "0.2.1.0"));
        assert!(!is_newer("0.2.0", "0.2.1"));
        assert!(!is_newer("0.1.9", "0.2.0"));
    }

    #[test]
    fn a_waiting_manual_check_always_gets_an_answer() {
        let mut s = crate::shell::initial_state();
        // The launch check is already running when the user asks; its answer is the one shown.
        s.shell.update.in_flight = Some(Instant::now());
        check(&mut s, false);
        assert_eq!(s.shell.update.status, Status::Checking);
        deliver(&s.shell.update.slot, None, Outcome::Checked(Ok(None)));
        assert!(poll(&mut s));
        assert_eq!(s.shell.update.status, Status::UpToDate);

        // A request that never answers ends with a failure instead of checking forever.
        s.shell.update.status = Status::Checking;
        s.shell.update.in_flight = Instant::now().checked_sub(CHECK_TIMEOUT);
        assert!(poll(&mut s));
        assert!(matches!(s.shell.update.status, Status::Failed(_)));
    }

    #[test]
    fn release_json_picks_this_macs_signed_zip() {
        let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x86_64" };
        let other = if arch == "arm64" { "x86_64" } else { "arm64" };
        let json = format!(
            r#"{{
                "tag_name": "v0.3.0",
                "html_url": "https://github.com/MRL-00/folio/releases/tag/v0.3.0",
                "assets": [
                    {{"name": "Folio-0.3.0-macOS-{other}.zip", "browser_download_url": "https://github.com/MRL-00/folio/releases/download/v0.3.0/Folio-0.3.0-macOS-{other}.zip"}},
                    {{"name": "Folio-0.3.0-macOS-{arch}.zip", "browser_download_url": "https://github.com/MRL-00/folio/releases/download/v0.3.0/Folio-0.3.0-macOS-{arch}.zip"}}
                ]
            }}"#
        );
        let release = parse_release(&json).unwrap();
        assert_eq!(release.version, "0.3.0");
        assert_eq!(release.page_url, "https://github.com/MRL-00/folio/releases/tag/v0.3.0");
        assert_eq!(
            release.zip_url.as_deref(),
            Some(format!("https://github.com/MRL-00/folio/releases/download/v0.3.0/Folio-0.3.0-macOS-{arch}.zip").as_str())
        );

        let no_zip = parse_release(r#"{"tag_name": "v0.3.0", "assets": []}"#).unwrap();
        assert_eq!(no_zip.zip_url, None, "without a zip the update opens the release page");
        assert_eq!(no_zip.page_url, RELEASES_PAGE);
        assert!(parse_release(r#"{"message": "API rate limit exceeded"}"#).is_err());
    }
}
