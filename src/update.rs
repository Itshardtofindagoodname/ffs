//! Looks for a newer ffs, and installs it with the script that also installs the first one.

use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};

use crate::platform;

const RELEASES: &str = "https://github.com/Itshardtofindagoodname/ffs/releases";
/// How the file for this system ends. Each system gets its files when they are done, some later than others.
const OURS: &str = if cfg!(windows) {
    "-windows-x64-setup.exe"
} else if cfg!(target_os = "macos") {
    "-macos.dmg"
} else {
    "-linux-x86_64.tar.gz"
};
const SCRIPT: &str = include_str!("../install.ps1");

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Unknown,
    Looking,
    Newest,
    Out(String),
    Installing(String),
}

static STATE: Mutex<State> = Mutex::new(State::Unknown);

pub fn state() -> State {
    STATE.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

pub fn set(state: State) {
    *STATE.lock().unwrap_or_else(PoisonError::into_inner) = state;
}

/// This version. Tests pretend to be an old one.
pub fn current() -> String {
    std::env::var("FFS_VERSION").unwrap_or(env!("CARGO_PKG_VERSION").into())
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let numbers: Vec<u32> = version.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    numbers.try_into().ok()
}

/// The versions in the feed of releases, the newest first.
fn versions(feed: &str) -> Vec<&str> {
    let tags = feed.split("/releases/tag/v").skip(1).filter_map(|rest| rest.split('"').next());
    tags.filter(|v| numbers(v).is_some()).collect()
}

/// Asks GitHub for the newest version that is there for this system. This takes a moment.
pub fn look() -> Result<Option<String>, String> {
    let feed = fetch(&format!("{RELEASES}.atom"))?.unwrap_or_default();
    let versions = versions(&feed);
    if versions.is_empty() {
        return Err("GitHub did not say which ffs is the newest.".into());
    }
    let ours = current();
    for version in versions.into_iter().filter(|v| numbers(v) > numbers(&ours)) {
        let sums = fetch(&format!("{RELEASES}/download/v{version}/SHA256SUMS"))?;
        if sums.is_some_and(|sums| sums.lines().any(|line| line.ends_with(OURS))) {
            return Ok(Some(version.to_owned()));
        }
    }
    Ok(None)
}

/// What is at an address, or nothing if there is no such page.
fn fetch(address: &str) -> Result<Option<String>, String> {
    let mut curl = Command::new("curl");
    curl.args(["-q", "--fail", "--silent", "--show-error", "--location", "--max-time", "20", "--proto", "=https"]);
    // On some networks a connection opens at once or never, so give up early and try again.
    curl.args(["--connect-timeout", "3", "--retry", "10", "--retry-delay", "1"]);
    curl.arg(address);
    platform::no_window(&mut curl);
    let done = curl.stdin(Stdio::null()).output().map_err(|e| format!("Looking for updates needs curl: {e}"))?;
    // Curl says 22 for a page that is not there.
    if done.status.code() == Some(22) {
        return Ok(None);
    }
    if !done.status.success() {
        return Err(format!("Could not look for updates. {}", String::from_utf8_lossy(&done.stderr).trim()));
    }
    Ok(Some(String::from_utf8_lossy(&done.stdout).into_owned()))
}

/// Only what the Windows installer put there can be replaced like this.
pub fn can_install() -> bool {
    cfg!(windows) && std::env::current_exe().is_ok_and(|exe| exe.with_file_name("unins000.exe").exists())
}

pub fn open_page() {
    platform::open(&crate::links::Target::Web(RELEASES.into()));
}

/// Starts the installer. It closes every ffs, so it has to outlive this one, and opens the new one at the end.
pub fn install() -> Result<Child, String> {
    let wrong = |e: std::io::Error| format!("Could not start the update: {e}");
    let exe = std::env::current_exe().map_err(wrong)?;
    let script = std::env::temp_dir().join(format!("ffs-update-{}.ps1", std::process::id()));
    let text = format!(
        "try {{
{SCRIPT}
    Start-Process $env:FFS_NEW -WorkingDirectory $HOME
}} catch {{
    [Console]::Error.WriteLine($_.Exception.Message)
    if (-not (Get-Process ffs -ErrorAction Ignore | Where-Object {{ $_.Path -eq $env:FFS_NEW }})) {{
        Start-Process $env:FFS_NEW -WorkingDirectory $HOME
    }}
    exit 1
}} finally {{
    Remove-Item -LiteralPath $PSCommandPath -ErrorAction Ignore
}}
"
    );
    std::fs::write(&script, text).map_err(wrong)?;
    let mut shell = Command::new("powershell");
    shell.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]).arg(script);
    // Windows PowerShell cannot use the modules of a newer one that may have started us.
    shell.env_remove("PSModulePath").env_remove("FFS_VERSION").env("FFS_NEW", exe);
    shell.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    platform::no_window(&mut shell);
    shell.spawn().map_err(wrong)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_feed_has_versions() {
        let entry = |tag: &str| format!("<link href=\"https://github.com/a/b/releases/tag/{tag}\"/>\n");
        let feed = ["v1.1.10", "v1.1.9", "v1.2", "v1.2.x; rm", "nightly"].map(entry).concat();
        assert_eq!(versions(&feed), ["1.1.10", "1.1.9"]);
        assert!(versions("").is_empty());
        assert!(numbers("1.1.10") > numbers("1.1.9") && numbers("2.0.0") > numbers("1.9.9"));
    }
}
