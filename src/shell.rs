use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use crate::config::{Config, Shell};
use crate::marks::is_away;

const SCRIPTS: &[(&str, &[u8])] = &[
    ("ffs.ps1", include_bytes!("../assets/shell/ffs.ps1")),
    ("ffs.bash", include_bytes!("../assets/shell/ffs.bash")),
    ("ffs.fish", include_bytes!("../assets/shell/ffs.fish")),
    ("zsh/.zshenv", include_bytes!("../assets/shell/zsh/.zshenv")),
];

pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
    /// It marks its prompts and commands.
    pub marked: bool,
    /// Shows that the marks come from our scripts. They take it out of the environment.
    pub key: Option<String>,
}

impl Launch {
    pub fn new(config: &Config) -> Self {
        let (program, args) = match &config.shell {
            Some(shell) => (shell.program.clone(), shell.args.clone()),
            None => default_shell(),
        };
        let mut launch = Self { program, args, env: HashMap::new(), marked: false, key: None };
        if config.shell_integration {
            match write_files("shell", SCRIPTS) {
                Ok(dir) => launch.add_scripts(&dir),
                Err(e) => log!("no command blocks, the shell scripts could not be written: {e}"),
            }
        }
        if launch.marked {
            let key = crate::remote::random(18);
            launch.env.insert("FFS_KEY".into(), key.clone());
            launch.key = Some(key);
        }
        launch
    }

    pub fn name(&self) -> String {
        let name = self.program.rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
        name.strip_suffix(".exe").map(str::to_owned).unwrap_or(name)
    }

    fn add_scripts(&mut self, dir: &Path) {
        let path = |file: &str| dir.join(file).to_string_lossy().into_owned();
        let has = |options: &[&str]| self.args.iter().any(|a| options.contains(&a.to_lowercase().as_str()));
        match self.name().as_str() {
            "pwsh" | "powershell" => {
                if has(&["-c", "-command", "-f", "-file", "-e", "-encodedcommand", "-noninteractive"]) {
                    return;
                }
                // Works around the default execution policy.
                let file = path("ffs.ps1").replace('\'', "''");
                let load = format!(". ([ScriptBlock]::Create([IO.File]::ReadAllText('{file}')))");
                self.args.extend(["-NoExit".into(), "-Command".into(), load]);
                if let Some(settings) = Config::path() {
                    self.env.insert("FFS_SETTINGS".into(), settings.to_string_lossy().into_owned());
                }
                self.marked = true;
            }
            "bash" => {
                if self.args.iter().any(|a| a == "-c" || !a.starts_with('-')) {
                    return;
                }
                // --rcfile is ignored by login shells, the script sources the profile itself.
                let before = self.args.len();
                self.args.retain(|a| a != "-l" && a != "--login");
                if self.args.len() < before {
                    self.env.insert("FFS_LOGIN".into(), "1".into());
                }
                self.args.splice(0..0, ["--rcfile".into(), path("ffs.bash").replace('\\', "/")]);
                self.marked = true;
            }
            "zsh" => {
                if let Ok(dir) = std::env::var("ZDOTDIR") {
                    self.env.insert("FFS_ZDOTDIR".into(), dir);
                }
                self.env.insert("ZDOTDIR".into(), path("zsh"));
                self.marked = true;
            }
            "fish" if !has(&["-c", "--command"]) => {
                let file = path("ffs.fish").replace('\\', "/").replace('\'', "\\'");
                self.args.extend(["-C".into(), format!("source '{file}'")]);
                self.marked = true;
            }
            _ => {}
        }
    }
}

/// A shell to choose from.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// For `ffs shell`.
    pub id: String,
    pub name: String,
    pub shell: Shell,
}

impl Found {
    fn new(name: &str, program: &str, args: &[&str]) -> Self {
        let id = name.to_lowercase();
        let id: Vec<_> = id.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
        let args = args.iter().map(|a| a.to_string()).collect();
        Self { id: id.join("-"), name: name.into(), shell: Shell { program: program.into(), args } }
    }

    /// Whether new tabs start it.
    pub fn is_default(&self, config: &Config) -> bool {
        match &config.shell {
            Some(shell) => *shell == self.shell,
            None => default_shell() == (self.shell.program.clone(), self.shell.args.clone()),
        }
    }
}

/// The ones from the settings, then what is installed.
pub fn all(config: &Config) -> Vec<Found> {
    static INSTALLED: std::sync::LazyLock<Vec<Found>> = std::sync::LazyLock::new(installed);
    let own = config.shells.iter().map(|s| Found {
        shell: Shell { program: s.program.clone(), args: s.args.clone() },
        ..Found::new(&s.name, "", &[])
    });
    own.chain(INSTALLED.iter().cloned()).collect()
}

fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    // Store apps are links that cannot be followed.
    std::env::split_paths(&path).map(|dir| dir.join(name)).find(|file| file.symlink_metadata().is_ok())
}

#[cfg(windows)]
fn installed() -> Vec<Found> {
    let mut found = Vec::new();
    if on_path("pwsh.exe").is_some() {
        found.push(Found::new("PowerShell", "pwsh", &["-NoLogo"]));
    }
    found.push(Found::new("Windows PowerShell", "powershell", &["-NoLogo"]));
    found.push(Found::new("Command Prompt", "cmd", &[]));
    let folder = |name: &str, git: &str| std::env::var_os(name).map(|dir| PathBuf::from(dir).join(git));
    let git = on_path("git.exe").and_then(|git| Some(git.parent()?.parent()?.to_owned()));
    let git = [git, folder("ProgramFiles", "Git"), folder("LOCALAPPDATA", "Programs/Git")];
    if let Some(bash) = git.into_iter().flatten().map(|git| git.join("bin").join("bash.exe")).find(|b| b.is_file()) {
        found.push(Found::new("Git Bash", &bash.to_string_lossy().replace('\\', "/"), &["-l", "-i"]));
    }
    if on_path("nu.exe").is_some() {
        found.push(Found::new("Nushell", "nu", &[]));
    }
    let mut query = std::process::Command::new("reg");
    query.args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss", "/s", "/v", "DistributionName"]);
    crate::platform::no_window(&mut query);
    if let Ok(answer) = query.stdin(std::process::Stdio::null()).output() {
        let answer = String::from_utf8_lossy(&answer.stdout).into_owned();
        found.extend(distributions(&answer).map(|name| Found::new(&format!("WSL {name}"), "wsl", &["-d", name])));
    }
    found
}

/// The Linux systems in what `reg query` prints. Those of Docker have no shell for people.
#[cfg(windows)]
fn distributions(answer: &str) -> impl Iterator<Item = &str> {
    let names = answer.lines().filter_map(|line| Some(line.split_once("REG_SZ")?.1.trim()));
    names.filter(|name| !name.is_empty() && !name.starts_with("docker-desktop"))
}

#[cfg(not(windows))]
fn installed() -> Vec<Found> {
    let (usual, args) = default_shell();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let listed = std::fs::read_to_string("/etc/shells").unwrap_or_default();
    let listed = listed.lines().map(str::trim).filter(|l| l.starts_with('/')).map(PathBuf::from);
    let more = ["bash", "zsh", "fish", "nu", "elvish", "xonsh", "pwsh"].into_iter().filter_map(on_path);
    let mut found: Vec<Found> = Vec::new();
    for file in std::iter::once(PathBuf::from(usual)).chain(listed).chain(more) {
        let Some(name) = file.file_name().and_then(|n| n.to_str()) else { continue };
        // The same shell is often in /bin and in /usr/bin.
        if file.is_file() && !found.iter().any(|f| f.name == name) {
            found.push(Found::new(name, &file.to_string_lossy(), &args));
        }
    }
    found
}

/// The name of the terminal for programs on Linux. Ours only if the whole system knows it, as with the .deb: sudo starts
/// programs without TERMINFO, and then they would not know the terminal at all.
pub fn term(root: &Path) -> &'static str {
    let known = ["etc/terminfo", "lib/terminfo", "usr/lib/terminfo", "usr/share/terminfo"]
        .iter()
        .any(|dir| root.join(dir).join("x/xterm-ffs").is_file());
    if known { "xterm-ffs" } else { "xterm-256color" }
}

fn write_files(folder: &str, files: &[(&str, &[u8])]) -> io::Result<PathBuf> {
    let dir = dirs::data_local_dir().ok_or_else(|| io::Error::other("no data folder"))?.join("ffs").join(folder);
    for (name, text) in files {
        let file = dir.join(name);
        if std::fs::read(&file).is_ok_and(|old| old == *text) {
            continue;
        }
        std::fs::create_dir_all(file.parent().unwrap_or(&dir))?;
        std::fs::write(file, text)?;
    }
    Ok(dir)
}

fn default_shell() -> (String, Vec<String>) {
    if cfg!(windows) {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let pwsh = std::env::split_paths(&path).any(|d| d.join("pwsh.exe").symlink_metadata().is_ok());
        return (if pwsh { "pwsh" } else { "powershell" }.into(), vec!["-NoLogo".into()]);
    }
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    // macOS sets up PATH in login shells.
    (shell, if cfg!(target_os = "macos") { vec!["-l".into()] } else { vec![] })
}

pub fn branch(folder: &Path) -> Option<String> {
    let head = std::fs::read_to_string(git_folder(folder)?.join("HEAD")).ok()?;
    let head = head.trim();
    Some(match head.strip_prefix("ref: refs/heads/") {
        Some(branch) => branch.to_owned(),
        None => head.get(..7)?.to_owned(),
    })
}

/// The settings of its repository.
pub fn git_config(folder: &Path) -> Option<PathBuf> {
    let git = git_folder(folder)?;
    // Worktrees share them.
    let shared = std::fs::read_to_string(git.join("commondir")).ok().map(|text| git.join(text.trim()));
    Some(shared.filter(|dir| !is_away(&dir.to_string_lossy())).unwrap_or(git).join("config"))
}

fn git_folder(folder: &Path) -> Option<PathBuf> {
    let git = folder.ancestors().map(|dir| dir.join(".git")).find(|git| git.exists())?;
    if git.is_file() {
        let text = std::fs::read_to_string(&git).ok()?;
        let git = git.parent()?.join(text.strip_prefix("gitdir:")?.trim());
        // Whoever made the folder chose this path, the user did not.
        if is_away(&git.to_string_lossy()) && !is_away(&folder.to_string_lossy()) {
            return None;
        }
        return Some(git);
    }
    Some(git)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(program: &str, args: &[&str]) -> Launch {
        let args = args.iter().map(|a| a.to_string()).collect();
        let mut launch = Launch { program: program.into(), args, env: HashMap::new(), marked: false, key: None };
        launch.add_scripts(Path::new("/it's"));
        launch
    }

    #[test]
    fn scripts_are_added_to_interactive_shells_only() {
        let pwsh = launch(r"C:\Program Files\PowerShell\7\pwsh.EXE", &["-NoLogo"]);
        assert_eq!(pwsh.args[..3], ["-NoLogo", "-NoExit", "-Command"]);
        assert!(pwsh.args[3].contains("it''s"), "{}", pwsh.args[3]);
        assert_eq!(launch("pwsh", &["-File", "x.ps1"]).args.len(), 2);

        let bash = launch("C:/Program Files/Git/bin/bash.exe", &["-l", "-i"]);
        assert_eq!((bash.args[0].as_str(), bash.args[2].as_str()), ("--rcfile", "-i"));
        assert_eq!(bash.env["FFS_LOGIN"], "1");
        assert_eq!(launch("bash", &["-c", "ls"]).args, ["-c", "ls"]);
        assert_eq!(launch("cmd.exe", &["/k"]).args, ["/k"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn programs_know_xterm_ffs() {
        let dir = std::env::temp_dir().join(format!("ffs-terminfo-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("x")).unwrap();
        std::fs::write(dir.join("x/xterm-ffs"), include_bytes!("../assets/terminfo/xterm-ffs")).unwrap();
        for (what, want) in [("colors", "256"), ("smcup", "\x1b[?1049h")] {
            let mut tput = std::process::Command::new("tput");
            let said = tput.args(["-T", "xterm-ffs", what]).env("TERMINFO", &dir).output().unwrap();
            assert!(said.status.success() && said.stdout.starts_with(want.as_bytes()), "{said:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn programs_under_sudo_know_the_terminal() {
        let root = std::env::temp_dir().join(format!("ffs-term-{}", std::process::id()));
        std::fs::create_dir_all(root.join("usr/share/terminfo/x")).unwrap();
        assert_eq!(term(&root), "xterm-256color");
        std::fs::write(root.join("usr/share/terminfo/x/xterm-ffs"), "").unwrap();
        assert_eq!(term(&root), "xterm-ffs");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn there_are_shells_to_choose_from() {
        let mut config = Config::default();
        let ssh =
            crate::config::Named { name: "My Server".into(), program: "ssh".into(), args: vec!["me@host".into()] };
        config.shells.push(ssh);
        let all = all(&config);
        assert_eq!((all[0].id.as_str(), all[0].shell.args.len()), ("my-server", 1));
        assert_eq!(all.iter().filter(|f| f.is_default(&config)).count(), 1, "{all:?}");
        config.shell = Some(all[0].shell.clone());
        assert!(all[0].is_default(&config) && !all[1].is_default(&config));
    }

    #[cfg(windows)]
    #[test]
    fn linux_on_windows() {
        let answer = "\r\nHKEY_CURRENT_USER\\Lxss\\{1}\r\n    DistributionName    REG_SZ    Ubuntu-24.04\r\n\r\n\
            HKEY_CURRENT_USER\\Lxss\\{2}\r\n    DistributionName    REG_SZ    docker-desktop\r\n\r\nEnd of search\r\n";
        assert_eq!(distributions(answer).collect::<Vec<_>>(), ["Ubuntu-24.04"]);
    }

    #[test]
    fn branches() {
        let root = std::env::temp_dir().join(format!("ffs-branch-{}", std::process::id()));
        let deep = root.join("repo/src/deep");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir_all(root.join("repo/.git/worktrees/w")).unwrap();
        std::fs::create_dir_all(root.join("tree")).unwrap();
        std::fs::write(root.join("repo/.git/HEAD"), "ref: refs/heads/feature/x\n").unwrap();
        std::fs::write(root.join("repo/.git/worktrees/w/HEAD"), "0123456789abcdef\n").unwrap();
        std::fs::write(root.join("tree/.git"), "gitdir: ../repo/.git/worktrees/w\n").unwrap();
        assert_eq!(branch(&deep).as_deref(), Some("feature/x"));
        assert_eq!(branch(&root.join("tree")).as_deref(), Some("0123456"));
        std::fs::remove_dir_all(root).unwrap();
    }
}
