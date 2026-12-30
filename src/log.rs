//! What went wrong, in a file that can be sent with a bug report. A window that was opened from the desktop has no
//! place to print to. It never holds what was typed or what programs print.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::Config;

/// Then it starts over, and the one before is kept.
const LARGEST: u64 = 512 * 1024;
const SHOWN: usize = 30;

/// Prints to the terminal ffs was started from, and to the log.
macro_rules! log {
    ($($text:tt)*) => { $crate::log::write(&format!($($text)*)) };
}

fn file() -> Option<PathBuf> {
    Some(Config::data_dir()?.join("ffs.log"))
}

fn report() -> Option<PathBuf> {
    Some(Config::data_dir()?.join("crash.txt"))
}

/// The report was not mentioned yet.
fn unread() -> Option<PathBuf> {
    Some(Config::data_dir()?.join("crash.new"))
}

pub fn write(text: &str) {
    eprintln!("ffs: {text}");
    if !cfg!(test)
        && let Some(file) = file()
    {
        // Nothing can be told about a log that cannot be written.
        let _ = append(&file, text, LARGEST);
    }
}

fn append(file: &Path, text: &str, largest: u64) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    if std::fs::metadata(file).is_ok_and(|about| about.len() > largest) {
        std::fs::rename(file, file.with_extension("old.log"))?;
    }
    let line = format!("{}  {}\n", time(SystemTime::now()), text.replace('\n', "\n    "));
    std::fs::OpenOptions::new().create(true).append(true).open(file)?.write_all(line.as_bytes())
}

/// Like 2026-12-30 17:05:09, in UTC.
fn time(at: SystemTime) -> String {
    let seconds = at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Counted from March 1 of the year 0, so the day that some years have more is the last one.
    let day = days + 719_468;
    let (era, day) = (day / 146_097, day % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = era * 400 + year + (month <= 2) as u64;
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}", rest / 3600, rest / 60 % 60, rest % 60)
}

/// Writes a report when ffs breaks.
pub fn catch_crashes() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("another thread").to_owned();
        crash(&format!("{panic}\nin: {name}\n\n{}", std::backtrace::Backtrace::force_capture()), name == "main");
        usual(panic);
    }));
    #[cfg(windows)]
    // SAFETY: the function stays for as long as the program.
    unsafe {
        windows_sys::Win32::System::Diagnostics::Debug::SetUnhandledExceptionFilter(Some(broken));
    }
}

/// What Rust cannot catch, like a graphics driver that breaks.
#[cfg(windows)]
unsafe extern "system" fn broken(
    about: *const windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS,
) -> i32 {
    // SAFETY: Windows passes a record that lives until this returns.
    if let Some(record) = unsafe { about.as_ref().and_then(|about| about.ExceptionRecord.as_ref()) } {
        crash(&format!("Windows stopped it: 0x{:08X} at {:?}", record.ExceptionCode, record.ExceptionAddress), true);
    }
    // Windows goes on as usual.
    0
}

/// `over` means that ffs ends with it. A thread that breaks alone is only written down.
fn crash(what: &str, over: bool) {
    let system = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
    let text = format!("ffs {} on {system}\n{}\n\n{what}\n", env!("CARGO_PKG_VERSION"), time(SystemTime::now()));
    write(what.lines().take(2).collect::<Vec<_>>().join(" ").as_str());
    if cfg!(test) {
        return;
    }
    if let Some(report) = report() {
        let _ = std::fs::write(report, text);
    }
    if let Some(unread) = unread().filter(|_| over) {
        let _ = std::fs::write(unread, "");
    }
}

/// Whether ffs broke the last time. Says so once.
pub fn crashed() -> bool {
    unread().is_some_and(|unread| std::fs::remove_file(unread).is_ok())
}

/// What `ffs log` prints.
pub fn show() -> Result<String, String> {
    let file = file().ok_or("There is no folder for the log.")?;
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let mut said = match text.is_empty() {
        true => "Nothing went wrong yet.\n".to_owned(),
        false => last(&text, SHOWN),
    };
    let _ = write!(said, "\nThe whole log: {}", file.display());
    if let Some(report) = report().filter(|report| report.exists()) {
        let _ = write!(said, "\nThe last crash: {}", report.display());
    }
    said += "\nBoth can go with a bug report. They can name folders of yours, so have a look first.";
    Ok(said)
}

fn last(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].iter().map(|line| format!("{line}\n")).collect()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn times() {
        for (seconds, want) in [
            (0, "1970-01-01 00:00:00"),
            (951_782_400, "2000-02-29 00:00:00"),
            (1_798_650_309, "2026-12-30 17:05:09"),
            (4_107_542_399, "2100-02-28 23:59:59"),
            (4_107_542_400, "2100-03-01 00:00:00"),
        ] {
            assert_eq!(time(UNIX_EPOCH + Duration::from_secs(seconds)), want);
        }
    }

    #[test]
    fn the_log_does_not_grow_forever() {
        let dir = std::env::temp_dir().join(format!("ffs-log-{}", std::process::id()));
        let file = dir.join("ffs.log");
        append(&file, "one\ntwo", 10).unwrap();
        append(&file, "three", 10).unwrap();
        let (new, old) = (std::fs::read_to_string(&file).unwrap(), dir.join("ffs.old.log"));
        assert!(new.ends_with("  three\n") && !new.contains("one"), "{new}");
        assert!(std::fs::read_to_string(old).unwrap().ends_with("  one\n    two\n"));
        assert_eq!(last("a\nb\nc\n", 2), "b\nc\n");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
