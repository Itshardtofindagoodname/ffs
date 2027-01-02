//! Models on this computer: Ollama, LM Studio, llama.cpp, or anything else that speaks the language of OpenAI.

use std::io::Write;
use std::process::{Command, ExitCode, Stdio};

use serde_json::{Value, json};

use crate::config::Config;
use crate::{agents, links, platform, settings};

/// Agents that can work with one.
pub const AGENTS: [&str; 5] = ["claude", "codex", "opencode", "aider", "goose"];

/// Whether it is safe as a part of a command, in every shell.
pub fn is_model(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_.:/@".contains(c);
    !name.is_empty() && !name.starts_with(['-', '@']) && name.chars().all(plain)
}

/// It is given to curl and to agents.
pub fn is_address(text: &str) -> bool {
    links::host(text).is_some()
        && text.split_once("://").is_some_and(|(scheme, _)| matches!(scheme, "http" | "https"))
        && !text.contains(|c: char| c.is_whitespace() || c.is_control() || "\"'?#{}[]".contains(c))
}

/// `said` is what to send, if there is something.
fn fetch(address: &str, path: &str, said: Option<&Value>) -> Result<Value, String> {
    let url = format!("{}/v1/{path}", address.trim_end_matches('/'));
    let mut curl = Command::new("curl");
    // A proxy would get to see what is meant to stay here.
    curl.args(["-q", "--silent", "--show-error", "--proto", "=http,https", "--noproxy", "localhost,127.0.0.1"]);
    curl.args(["--connect-timeout", "3", "--max-time", if said.is_some() { "180" } else { "10" }]);
    if said.is_some() {
        curl.args(["--header", "Content-Type: application/json", "--data-binary", "@-"]);
    }
    curl.args(["--url", &url]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    platform::no_window(&mut curl);
    let mut curl = curl.spawn().map_err(|e| format!("Talking to a local model needs curl: {e}"))?;
    if let (Some(mut to), Some(said)) = (curl.stdin.take(), said) {
        let _ = to.write_all(said.to_string().as_bytes());
    }
    let done = curl.wait_with_output().map_err(|e| e.to_string())?;
    if !done.status.success() {
        return Err(format!(
            "No local model answers at {address}. Start Ollama, or say where it is: ffs local at <address>"
        ));
    }
    let answer: Value = serde_json::from_slice(&done.stdout)
        .map_err(|_| format!("What answers at {address} is not a server for local models."))?;
    match answer.get("error") {
        Some(e) => Err(e["message"].as_str().or(e.as_str()).unwrap_or("The model could not answer.").to_owned()),
        None => Ok(answer),
    }
}

/// The chosen one comes first.
pub fn models(config: &Config) -> Result<Vec<String>, String> {
    let answer = fetch(&config.local_model_address, "models", None)?;
    let all = answer["data"].as_array().into_iter().flatten();
    let mut all: Vec<String> =
        all.filter_map(|m| m["id"].as_str()).filter(|name| is_model(name)).map(str::to_owned).collect();
    all.sort_by_key(|name| *name != config.local_model);
    if all.is_empty() {
        return Err("There is no local model yet. With Ollama: ollama pull <name>".into());
    }
    Ok(all)
}

/// The command for what the user wants to do. It is never run from here.
pub fn ask(config: &Config, shell: &str, question: &str) -> Result<String, String> {
    let model = models(config)?.remove(0);
    let system = format!(
        "You turn a request into one command line for the shell {shell} on {}. Answer with that one line only: no \
         explanation, no Markdown, no comment.",
        std::env::consts::OS
    );
    let said = json!({
        "model": model,
        "stream": false,
        "temperature": 0,
        "messages": [{ "role": "system", "content": system }, { "role": "user", "content": question }],
    });
    let answer = fetch(&config.local_model_address, "chat/completions", Some(&said))?;
    line_of(answer["choices"][0]["message"]["content"].as_str().unwrap_or_default())
        .ok_or_else(|| format!("{model} did not answer with a command."))
}

/// Small models write more than they were asked for.
fn line_of(answer: &str) -> Option<String> {
    let answer = answer.rsplit_once("</think>").map_or(answer, |all| all.1);
    let fenced = answer.split("```").nth(1).map(|code| code.split_once('\n').map_or(code, |all| all.1));
    let line =
        fenced.unwrap_or(answer).lines().map(|line| line.trim().trim_matches('`')).find(|line| !line.is_empty())?;
    let line: String = line.trim_start_matches("$ ").chars().filter(|c| !c.is_control()).take(2000).collect();
    (!line.trim().is_empty()).then(|| line.trim().to_owned())
}

/// Variables and arguments.
type Start = (Vec<(&'static str, String)>, Vec<String>);

/// What an agent needs to use this model and no other: variables and arguments.
fn start(agent: &str, address: &str, model: &str) -> Option<Start> {
    let address = address.trim_end_matches('/');
    let (api, text) = (format!("{address}/v1"), |text: &str| text.to_owned());
    Some(match agent {
        "claude" => {
            let env = vec![
                ("ANTHROPIC_BASE_URL", text(address)),
                ("ANTHROPIC_AUTH_TOKEN", text("local")),
                ("ANTHROPIC_API_KEY", String::new()),
                // It uses smaller ones for side jobs.
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL", text(model)),
                ("ANTHROPIC_DEFAULT_SONNET_MODEL", text(model)),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", text(model)),
                ("CLAUDE_CODE_SUBAGENT_MODEL", text(model)),
                ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", text("1")),
            ];
            // The settings of the user win over variables, and these win over those.
            let all: serde_json::Map<_, _> = env.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
            let settings = json!({ "env": all }).to_string();
            (env, vec![text("--settings"), settings, text("--model"), text(model)])
        }
        "codex" => (vec![("CODEX_OSS_BASE_URL", api)], vec![text("--oss"), text("--model"), text(model)]),
        "opencode" => {
            let provider = json!({
                "npm": "@ai-sdk/openai-compatible",
                "name": "Local",
                "options": { "baseURL": api },
                "models": { model: { "name": model } },
            });
            let config = json!({
                "provider": { "ffs-local": provider },
                "model": format!("ffs-local/{model}"),
                "small_model": format!("ffs-local/{model}"),
            });
            (vec![("OPENCODE_CONFIG_CONTENT", config.to_string())], Vec::new())
        }
        "aider" => {
            let env = vec![("OPENAI_API_BASE", api), ("OPENAI_API_KEY", text("local"))];
            (env, vec![text("--model"), format!("openai/{model}")])
        }
        "goose" => {
            let env = vec![
                ("GOOSE_PROVIDER", text("openai")),
                ("OPENAI_HOST", text(address)),
                ("OPENAI_API_KEY", text("local")),
                ("GOOSE_MODEL", text(model)),
            ];
            (env, vec![text("session")])
        }
        _ => return None,
    })
}

/// Since version 2 opencode has one server for all its windows, which would not get to know about the model.
fn shares_server(opencode: &std::path::Path) -> bool {
    let mut command = Command::new(opencode);
    platform::no_window(&mut command);
    let said = command.arg("--version").stdin(Stdio::null()).output().map(|done| done.stdout).unwrap_or_default();
    let number: String = String::from_utf8_lossy(&said)
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    number.parse::<u32>().is_ok_and(|major| major >= 2)
}

/// What to type to start an agent with one of them.
pub fn line(agent: &str, model: &str) -> String {
    format!("{} local {agent} --model {model}", agents::our_name())
}

/// `ffs local ...`
pub fn run(args: &[&str]) -> ExitCode {
    platform::attach_console();
    match answer(args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn answer(args: &[&str]) -> Result<ExitCode, String> {
    let config = Config::load()?;
    match args {
        [] => {
            for model in models(&config)? {
                println!("{} {model}", if model == config.local_model { "*" } else { " " });
            }
            println!(
                "\nstart an agent with one: ffs local <agent> [--model <name>]\nalways take this one:    ffs local use <name>"
            );
        }
        ["use", model] => {
            if !is_model(model) {
                return Err(format!("\"{model}\" cannot be the name of a model."));
            }
            settings::save(&settings::write_local(&settings::file_text()?, "local_model", model)?)?;
            println!("The local model is {model}.");
        }
        ["at", address] => {
            settings::save(&settings::write_local(&settings::file_text()?, "local_model_address", address)?)?;
            println!("Local models are asked at {address}.");
        }
        ["ask", words @ ..] if !words.is_empty() => {
            let shell = if cfg!(windows) { "PowerShell".into() } else { std::env::var("SHELL").unwrap_or("sh".into()) };
            println!("{}", ask(&config, &shell, &words.join(" "))?);
        }
        [agent, rest @ ..] if AGENTS.contains(agent) => {
            let at = rest.iter().position(|arg| matches!(*arg, "--model" | "-m"));
            let (model, rest) = match at.and_then(|at| Some((at, rest.get(at + 1)?))) {
                Some((at, model)) => (model.to_string(), [&rest[..at], &rest[at + 2..]].concat()),
                None => (models(&config)?.remove(0), rest.to_vec()),
            };
            if !is_model(&model) {
                return Err(format!("\"{model}\" cannot be the name of a model."));
            }
            let program = agents::program(agent).ok_or_else(|| format!("{agent} is not installed."))?;
            let (env, args) = start(agent, &config.local_model_address, &model).ok_or("This agent cannot do that.")?;
            let mut args = args;
            if *agent == "opencode" && shares_server(&program) {
                args.push("--standalone".into());
            }
            let done = Command::new(program).envs(env).args(args).args(rest).status();
            let done = done.map_err(|e| format!("Could not start {agent}: {e}"))?;
            return Ok(ExitCode::from(done.code().unwrap_or(1) as u8));
        }
        _ => {
            return Err(format!(
                "usage: ffs local [use <model> | at <address> | ask <what you want to do> | <agent>]\nagents: {}",
                AGENTS.join(", ")
            ));
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_command_is_taken_from_an_answer() {
        for (answer, want) in [
            ("ls -la", Some("ls -la")),
            ("<think>\nhm\n</think>\n\n`ls`", Some("ls")),
            ("Sure:\n```bash\n$ du -sh *\n```\nThis shows sizes.", Some("du -sh *")),
            ("rm\u{1b}[31m x\r\nsecond", Some("rm[31m x")),
            ("  \n", None),
        ] {
            assert_eq!(line_of(answer).as_deref(), want, "{answer:?}");
        }
    }

    #[test]
    fn nothing_else_gets_into_a_command() {
        assert!(is_model("qwen3:0.6b") && is_model("hf.co/a/B-GGUF:Q4_K_M"));
        for name in ["", "-x", "a b", "a;b", "$(a)", "a'b", "@a"] {
            assert!(!is_model(name), "{name}");
        }
        assert!(is_address("http://127.0.0.1:11434") && is_address("https://box.lan/api"));
        for address in ["file:///etc", "127.0.0.1", "http://a b", "http://{a,b}", "--url", "http://a?b", "http://a\"b"]
        {
            assert!(!is_address(address), "{address}");
        }
    }

    #[test]
    fn every_agent_gets_the_model_and_the_address() {
        for agent in AGENTS {
            let (env, args) = start(agent, "http://127.0.0.1:1/", "tiny:1b").unwrap();
            let all = format!("{env:?} {args:?}");
            assert!(all.contains("http://127.0.0.1:1") && !all.contains(":1//") && all.contains("tiny:1b"), "{all}");
            assert!(agents::by_program(agent).is_some());
        }
    }
}
