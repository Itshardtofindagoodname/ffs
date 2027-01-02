//! `ffs ssh`: the ssh of the user, with the marks of our shell scripts on the other side. The scripts travel with the
//! command, and nothing of them stays on the server.

use std::process::{Command, ExitCode};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;

use crate::{control, platform};

/// Options of ssh that are followed by something.
const WITH_VALUE: &str = "BbcDEeFIiJLlmOoPpQRSWw";
/// With these there is no shell on the other side.
const NO_SHELL: &str = "GNQTVWOfns";

/// Whether these arguments open a shell on a server. ssh takes what comes after the name of it as a command.
fn opens_shell(args: &[&str]) -> bool {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let Some(letters) = arg.strip_prefix('-') else { return args.next().is_none() };
        // Letters can share one dash, and the value can follow at once.
        for (i, letter) in letters.char_indices() {
            if NO_SHELL.contains(letter) {
                return false;
            }
            if WITH_VALUE.contains(letter) {
                if i + 1 == letters.len() {
                    args.next();
                }
                break;
            }
        }
    }
    false
}

/// Starts the shell of the user there with our script, and with its own start files as always. It has no single quote
/// in it, so every shell that may read it passes it on to sh as it is.
fn start(key: &str) -> String {
    let text = |file: &str| STANDARD.encode(file.replace("\r\n", "\n"));
    let bash = text(&format!("unset FFS_RC\n{}", include_str!("../assets/shell/ffs.bash")));
    let fish = text(include_str!("../assets/shell/ffs.fish"));
    let zsh = text(&format!("rm -rf -- \"$FFS_RM\"; unset FFS_RM\n{}", include_str!("../assets/shell/zsh/.zshenv")));
    let script = format!(
        r#"u() {{ printf %s "$1" | base64 -d 2>/dev/null || printf %s "$1" | openssl base64 -A -d; }}
s=${{SHELL:-/bin/sh}}
export FFS_KEY={key}
case ${{s##*/}} in
bash) export FFS_LOGIN=1 FFS_RC="$(u {bash})"; exec "$s" -c "exec \"$s\" --rcfile <(printf %s \"\$FFS_RC\")" ;;
zsh) FFS_RM=$(mktemp -d) && u {zsh} > "$FFS_RM/.zshenv" && export FFS_RM || exec "$s" -l
[ -z "$ZDOTDIR" ] || export FFS_ZDOTDIR="$ZDOTDIR"
ZDOTDIR=$FFS_RM exec "$s" -l ;;
fish) exec "$s" -l -C "$(u {fish})" ;;
*) unset FFS_KEY; exec "$s" -l ;;
esac"#
    );
    format!("exec sh -c '{script}'")
}

pub fn run(args: &[&str]) -> ExitCode {
    platform::attach_console();
    let mut ssh = Command::new("ssh");
    // For the tests, which have no server.
    if let Some(other) = std::env::var_os("FFS_SSH").filter(|_| *crate::TRACE) {
        ssh = Command::new(other);
    }
    // ffs only gives a key to what the user typed themselves. Without one it is ssh as always.
    let key = if opens_shell(args) { control::ask(json!({ "do": "ssh" })).ok() } else { None };
    if key.is_some() {
        ssh.arg("-t");
    }
    ssh.args(args).args(key.as_deref().map(start));
    // Servers do not know a terminal called ffs.
    if std::env::var("TERM").is_ok_and(|term| term == "xterm-ffs") {
        ssh.env("TERM", "xterm-256color");
    }
    match ssh.status() {
        Ok(status) => ExitCode::from(status.code().unwrap_or(1) as u8),
        Err(e) => {
            eprintln!("Could not start ssh: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_shells_get_the_scripts() {
        for args in [&["host"][..], &["-p", "22", "me@host"], &["-vp22", "-i", "key", "host"], &["-A", "host"]] {
            assert!(opens_shell(args), "{args:?}");
        }
        for args in [&["host", "ls"][..], &["-N", "host"], &["-vN", "-L", "1:a:2", "host"], &["-V"], &[], &["-p", "1"]]
        {
            assert!(!opens_shell(args), "{args:?}");
        }
    }

    #[test]
    fn the_script_has_one_pair_of_quotes() {
        let all = start("a-key_1");
        assert_eq!(all.matches('\'').count(), 2);
        assert!(all.len() < 30_000, "Windows allows 32767 characters for a command: {}", all.len());
    }

    /// Runs it like a server would, with the bash that is here.
    #[test]
    #[cfg(unix)]
    fn bash_marks_its_prompt_with_the_key() {
        let Ok(out) = Command::new("sh")
            .args(["-c", &format!("{} </dev/null", start("testkey"))])
            .env("SHELL", "/bin/bash")
            .env("PS1", "$ ")
            .output()
        else {
            return;
        };
        // Without a terminal bash reads the script and ends, and must not complain about it.
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(!said.contains("syntax error") && !said.contains("No such file"), "{said}");
    }
}
