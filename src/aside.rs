//! What the sidebar says about a tab besides its name: the pull request of its branch, the ports that its programs
//! listen on, and the last words of its agent.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

use crate::{agents, platform, shell};

/// While something runs, it is looked at this often.
pub const EVERY: Duration = Duration::from_secs(5);
/// GitHub is asked once in this time for a branch.
const FRESH: Duration = Duration::from_secs(60);
/// So much of the end of a session is read.
const END: u64 = 256 * 1024;

/// What to look at.
pub struct About {
    pub session: u64,
    /// The shell, and whether something runs in it.
    pub pid: Option<u32>,
    pub running: bool,
    pub folder: Option<PathBuf>,
    pub branch: Option<String>,
    /// The program of the agent that runs there, and since when.
    pub agent: Option<(&'static str, SystemTime)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Aside {
    pub request: Option<String>,
    pub ports: Vec<u16>,
    pub said: Option<String>,
}

/// Takes a moment, so not in the thread of the windows.
pub fn look(all: Vec<About>) -> Vec<(u64, Aside)> {
    let any = all.iter().any(|one| one.running && one.pid.is_some());
    let (parents, open) = if any { (parents(), listening()) } else { Default::default() };
    let one = |one: About| {
        let ports = one.pid.filter(|_| one.running).map_or(Vec::new(), |pid| ports_below(pid, &parents, &open));
        let folder = one.folder.as_deref();
        let request = folder.zip(one.branch.as_deref()).and_then(|(folder, branch)| request(folder, branch));
        let said = folder.zip(one.agent).and_then(|(folder, (agent, since))| agents::last_words(agent, folder, since));
        (one.session, Aside { request, ports, said })
    };
    all.into_iter().map(one).collect()
}

/// The ports of a process and of all that it has started.
fn ports_below(pid: u32, parents: &HashMap<u32, u32>, open: &[(u32, u16)]) -> Vec<u16> {
    let below = |mut process: u32| {
        // Numbers of processes are used again, so there can be a circle.
        for _ in 0..64 {
            if process == pid {
                return true;
            }
            match parents.get(&process) {
                Some(&parent) if parent != 0 && parent != process => process = parent,
                _ => return false,
            }
        }
        false
    };
    let mut ports: Vec<u16> = open.iter().filter(|(process, _)| below(*process)).map(|(_, port)| *port).collect();
    ports.sort();
    ports.dedup();
    ports
}

/// The parent of every process.
#[cfg(windows)]
fn parents() -> HashMap<u32, u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    let mut all = HashMap::new();
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return all;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(list, &mut entry);
        while more != 0 {
            all.insert(entry.th32ProcessID, entry.th32ParentProcessID);
            more = Process32NextW(list, &mut entry);
        }
        CloseHandle(list);
    }
    all
}

/// The process and the port of everything that waits for connections.
#[cfg(windows)]
fn listening() -> Vec<(u32, u16)> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP_STATE_LISTEN, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
        TCP_TABLE_OWNER_PID_LISTENER,
    };
    /// The rows start after their number, at the next place that fits them.
    fn rows<T: Copy>(family: u32) -> Vec<T> {
        let mut size = 0;
        for _ in 0..4 {
            // Of numbers, so that the rows lie where they have to.
            let mut table = vec![0u32; (size as usize).div_ceil(4).max(1)];
            let to = table.as_mut_ptr().cast();
            let done = unsafe { GetExtendedTcpTable(to, &mut size, 0, family, TCP_TABLE_OWNER_PID_LISTENER, 0) };
            if done == 0 {
                let most = (table.len() * 4 - 4) / size_of::<T>();
                let first = unsafe { table.as_ptr().add(1).cast::<T>() };
                return (0..most.min(table[0] as usize)).map(|i| unsafe { first.add(i).read_unaligned() }).collect();
            }
        }
        Vec::new()
    }
    let port = |port: u32| u16::from_be(port as u16);
    let four = rows::<MIB_TCPROW_OWNER_PID>(2).into_iter().map(|row| (row.dwState, row.dwOwningPid, row.dwLocalPort));
    let six = rows::<MIB_TCP6ROW_OWNER_PID>(23).into_iter().map(|row| (row.dwState, row.dwOwningPid, row.dwLocalPort));
    four.chain(six).filter(|row| row.0 == MIB_TCP_STATE_LISTEN as u32).map(|row| (row.1, port(row.2))).collect()
}

#[cfg(target_os = "linux")]
fn parents() -> HashMap<u32, u32> {
    let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    all.filter_map(|dir| {
        let pid = dir.file_name().to_str()?.parse().ok()?;
        let stat = std::fs::read_to_string(dir.path().join("stat")).ok()?;
        // The name before it can have spaces and brackets.
        Some((pid, stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()?))
    })
    .collect()
}

#[cfg(target_os = "linux")]
fn listening() -> Vec<(u32, u16)> {
    let mut sockets = HashMap::new();
    for file in ["/proc/net/tcp", "/proc/net/tcp6"] {
        for line in std::fs::read_to_string(file).unwrap_or_default().lines().skip(1) {
            let words: Vec<&str> = line.split_whitespace().collect();
            if let [_, at, _, "0A", ..] = words[..]
                && let Some(socket) = words.get(9)
                && let Some(port) = at.rsplit_once(':').and_then(|at| u16::from_str_radix(at.1, 16).ok())
            {
                sockets.insert(format!("socket:[{socket}]"), port);
            }
        }
    }
    let mut all = Vec::new();
    for dir in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = dir.file_name().to_str().and_then(|name| name.parse().ok()) else { continue };
        for file in std::fs::read_dir(dir.path().join("fd")).into_iter().flatten().flatten() {
            let to = std::fs::read_link(file.path()).ok();
            if let Some(port) = to.and_then(|to| sockets.get(to.to_str()?)) {
                all.push((pid, *port));
            }
        }
    }
    all
}

#[cfg(target_os = "macos")]
fn parents() -> HashMap<u32, u32> {
    let text = said(Command::new("ps").args(["-axo", "pid=,ppid="])).unwrap_or_default();
    let line = |line: &str| {
        let mut words = line.split_whitespace().filter_map(|word| word.parse().ok());
        Some((words.next()?, words.next()?))
    };
    text.lines().filter_map(line).collect()
}

#[cfg(target_os = "macos")]
fn listening() -> Vec<(u32, u16)> {
    let text = said(Command::new("lsof").args(["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpn"])).unwrap_or_default();
    let (mut pid, mut all) = (0, Vec::new());
    for line in text.lines() {
        if let Some(process) = line.strip_prefix('p') {
            pid = process.parse().unwrap_or(0);
        } else if let Some(port) = line.strip_prefix('n').and_then(|at| at.rsplit_once(':')?.1.parse().ok()) {
            all.push((pid, port));
        }
    }
    all
}

fn said(command: &mut Command) -> Option<String> {
    platform::no_window(command);
    let done = command.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    done.status.success().then(|| String::from_utf8_lossy(&done.stdout).into_owned())
}

type Asked = HashMap<(String, String), (Instant, Option<String>)>;

/// The pull request of a branch, if it has one at GitHub and the user has `gh`.
fn request(folder: &Path, branch: &str) -> Option<String> {
    static ASKED: LazyLock<Mutex<Asked>> = LazyLock::new(Mutex::default);
    if matches!(branch, "main" | "master") {
        return None;
    }
    let remotes = remotes(&std::fs::read_to_string(shell::git_config(folder)?).ok()?);
    let of = |name: &str| remotes.iter().find(|(remote, _)| remote == name).map(|(_, repo)| repo.clone());
    let origin = of("origin");
    // A fork asks for its changes to be taken over there.
    let (repo, head) = match (of("upstream"), &origin) {
        (Some(up), Some(ours)) if up != *ours => (up, format!("{}:{branch}", ours.split('/').next()?)),
        (Some(up), _) => (up, branch.to_owned()),
        (None, _) => (origin?, branch.to_owned()),
    };
    // It would be an option.
    if head.starts_with('-') {
        return None;
    }
    let key = (repo, head);
    let lock = || ASKED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, known)) = lock().get(&key)
        && at.elapsed() < FRESH
    {
        return known.clone();
    }
    let mut gh = Command::new(agents::program("gh")?);
    gh.args(["pr", "view", &key.1, "--repo", &key.0, "--json"]);
    gh.arg("number,state,isDraft,reviewDecision,statusCheckRollup");
    // Not in the repository, whose settings could start programs.
    gh.current_dir(std::env::temp_dir()).env("GH_PROMPT_DISABLED", "1").env("GH_NO_UPDATE_NOTIFIER", "1");
    let found = said(&mut gh).and_then(|text| serde_json::from_str(&text).ok()).and_then(|about| state(&about));
    lock().insert(key, (Instant::now(), found.clone()));
    found
}

/// The repositories at GitHub in the settings of git, as owner/name.
fn remotes(config: &str) -> Vec<(String, String)> {
    let (mut all, mut name) = (Vec::new(), None);
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            name = line.strip_prefix("[remote \"").and_then(|rest| rest.strip_suffix("\"]")).map(str::to_owned);
        } else if let (Some(name), Some((key, url))) = (&name, line.split_once('='))
            && key.trim() == "url"
            && let Some(repo) = repository(url.trim())
        {
            all.push((name.clone(), repo));
        }
    }
    all
}

fn repository(url: &str) -> Option<String> {
    let rest = ["https://github.com/", "git@github.com:", "ssh://git@github.com/"]
        .iter()
        .find_map(|start| url.strip_prefix(start))?;
    let (owner, name) = rest.trim_end_matches('/').split_once('/')?;
    let name = name.strip_suffix(".git").unwrap_or(name);
    let plain = |text: &str| {
        !text.is_empty()
            && !text.starts_with('-')
            && text.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    (plain(owner) && plain(name)).then(|| format!("{owner}/{name}"))
}

/// What GitHub says about it, in two words.
fn state(about: &Value) -> Option<String> {
    let checks = about["statusCheckRollup"].as_array().into_iter().flatten();
    let (mut failed, mut runs) = (false, false);
    for check in checks {
        // Checks have a conclusion once they are done, and older ones only a state.
        let end = check["conclusion"].as_str().filter(|end| !end.is_empty()).or(check["state"].as_str());
        match end {
            Some("FAILURE" | "ERROR" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE") => {
                failed = true
            }
            Some("SUCCESS" | "NEUTRAL" | "SKIPPED" | "STALE") => {}
            _ => runs = true,
        }
    }
    let how = match about["state"].as_str()? {
        "MERGED" => "merged",
        "CLOSED" => "closed",
        _ if failed => "checks failed",
        _ if runs => "checks run",
        _ if about["isDraft"] == true => "draft",
        _ if about["reviewDecision"] == "APPROVED" => "approved",
        _ if about["reviewDecision"] == "CHANGES_REQUESTED" => "changes asked",
        _ => "open",
    };
    Some(format!("#{} {how}", about["number"].as_u64()?))
}

/// The last lines of a file with one value in each, the newest first.
pub fn from_the_end(file: &Path) -> Option<Vec<Value>> {
    let mut file = std::fs::File::open(file).ok()?;
    let size = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(END))).ok()?;
    let mut bytes = Vec::new();
    file.take(END).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    Some(text.lines().rev().filter_map(|line| serde_json::from_str(line).ok()).collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_pull_request_in_two_words() {
        let with = |more: Value| {
            let mut about = json!({ "number": 7, "state": "OPEN", "isDraft": false, "statusCheckRollup": [] });
            about.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            state(&about).unwrap()
        };
        assert_eq!(with(json!({})), "#7 open");
        assert_eq!(with(json!({ "reviewDecision": "APPROVED" })), "#7 approved");
        let checks = |all: Value| with(json!({ "statusCheckRollup": all }));
        assert_eq!(checks(json!([{ "conclusion": "SUCCESS" }, { "state": "FAILURE" }])), "#7 checks failed");
        assert_eq!(checks(json!([{ "conclusion": "", "status": "IN_PROGRESS" }])), "#7 checks run");
        assert_eq!(with(json!({ "state": "MERGED", "isDraft": true })), "#7 merged");
        assert_eq!(state(&json!({})), None);
    }

    #[test]
    fn only_repositories_at_github_are_asked_for() {
        let config = "[core]\n\turl = https://github.com/no/no\n[remote \"origin\"]\n\turl = git@github.com:me/a.b.git\n\
                      [remote \"upstream\"]\n\turl = https://github.com/them/a\n[remote \"x\"]\n\turl = https://e.com/a/b";
        let want = [("origin", "me/a.b"), ("upstream", "them/a")].map(|(a, b)| (a.to_owned(), b.to_owned()));
        assert_eq!(remotes(config), want);
        for url in
            ["https://github.com/a", "https://github.com/-a/b", "https://github.com/a/b c", "https://github.com.x/a/b"]
        {
            assert_eq!(repository(url), None, "{url}");
        }
    }

    #[test]
    fn ports_of_what_a_shell_started() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let (parents, open) = (parents(), listening());
        let us = std::process::id();
        assert!(ports_below(us, &parents, &open).contains(&port), "ours");
        assert!(ports_below(parents[&us], &parents, &open).contains(&port), "and that of who started us");
        let circle = HashMap::from([(1, 2), (2, 1)]);
        assert!(ports_below(3, &circle, &[(1, 80)]).is_empty());
    }
}
