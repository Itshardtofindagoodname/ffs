//! Looks for a newer ffs, and installs it with the script that also installs the first one.

use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};

use crate::platform;

const LATEST: &str = "https://github.com/Itshardtofindagoodname/ffs/releases/latest";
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

/// The version that a release address ends with, if it is newer than ours.
fn newer(address: &str, ours: &str) -> Result<Option<String>, String> {
    let version = address.trim().rsplit_once("/tag/v").map(|a| a.1).filter(|v| numbers(v).is_some());
    let version = version.ok_or("GitHub did not say which ffs is the newest.")?;
    Ok((numbers(version) > numbers(ours)).then(|| version.to_owned()))
}

/// Asks GitHub. This takes a moment.
pub fn look() -> Result<Option<String>, String> {
    let mut curl = Command::new("curl");
    curl.args(["-q", "--fail", "--silent", "--show-error", "--max-time", "20", "--proto", "=https"]);
    // On some networks a connection opens at once or never, so give up early and try again.
    curl.args(["--connect-timeout", "3", "--retry", "10", "--retry-delay", "1"]);
    curl.args(["--output", if cfg!(windows) { "NUL" } else { "/dev/null" }, "--write-out", "%{redirect_url}", LATEST]);
    platform::no_window(&mut curl);
    let done = curl.stdin(Stdio::null()).output().map_err(|e| format!("Looking for updates needs curl: {e}"))?;
    if !done.status.success() {
        return Err(format!("Could not look for updates. {}", String::from_utf8_lossy(&done.stderr).trim()));
    }
    newer(&String::from_utf8_lossy(&done.stdout), &current())
}

/// Only what the Windows installer put there can be replaced like this.
pub fn can_install() -> bool {
    cfg!(windows) && std::env::current_exe().is_ok_and(|exe| exe.with_file_name("unins000.exe").exists())
}

pub fn open_page() {
    platform::open(&crate::links::Target::Web(LATEST.into()));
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
    fn only_newer_versions_count() {
        let at = |v: &str| newer(&format!("https://github.com/a/b/releases/tag/{v}"), "1.1.9");
        assert_eq!(at("v1.1.10"), Ok(Some("1.1.10".into())));
        assert_eq!(at("v2.0.0\n"), Ok(Some("2.0.0".into())));
        assert_eq!((at("v1.1.9"), at("v1.0.12")), (Ok(None), Ok(None)));
        assert!(at("v1.2").is_err() && at("v1.2.x; rm").is_err() && newer("", "1.0.0").is_err());
    }
}
