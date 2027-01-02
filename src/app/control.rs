//! What scripts and agents may do with the terminals and web pages, one step at a time. See `crate::control`.

use std::sync::mpsc::SyncSender;

use serde_json::{Value, json};

use super::*;
use crate::config::Control;
use crate::{control, web};

pub type Reply = SyncSender<Result<String, String>>;

/// It waits for the user.
pub(super) struct Asked {
    what: String,
    step: Value,
    reply: Reply,
    since: Instant,
}

/// A no counts for a while, so nobody is asked again and again.
const NO: Duration = Duration::from_secs(120);

/// A key by the name that people write, as what a terminal gets.
fn key_bytes(name: &str, mode: TermMode) -> Option<Vec<u8>> {
    if let Some(letter) = name.to_lowercase().strip_prefix("ctrl+").map(str::to_owned) {
        let one = letter.chars().count() == 1;
        return keys::encode(&Key::Character(letter.as_str().into()), None, ModifiersState::CONTROL, mode)
            .filter(|_| one);
    }
    let key = match name.to_lowercase().trim_start_matches("arrow") {
        "enter" | "return" => NamedKey::Enter,
        "escape" | "esc" => NamedKey::Escape,
        "tab" => NamedKey::Tab,
        "space" => NamedKey::Space,
        "backspace" => NamedKey::Backspace,
        "delete" => NamedKey::Delete,
        "up" => NamedKey::ArrowUp,
        "down" => NamedKey::ArrowDown,
        "left" => NamedKey::ArrowLeft,
        "right" => NamedKey::ArrowRight,
        "home" => NamedKey::Home,
        "end" => NamedKey::End,
        "pageup" => NamedKey::PageUp,
        "pagedown" => NamedKey::PageDown,
        _ => return None,
    };
    keys::encode(&Key::Named(key), None, ModifiersState::empty(), mode)
}

/// Whether the user typed `ffs ssh ...`, and nothing else with it.
fn is_ssh(line: &str) -> bool {
    let mut words = line.split_whitespace();
    let program = words.next().and_then(|word| word.rsplit(['/', '\\']).next()).unwrap_or_default();
    matches!(program, "ffs" | "ffs.exe" | "ffs.com")
        && words.next() == Some("ssh")
        && !line.contains([';', '|', '&', '\n', '`', '(', '<', '>'])
}

impl App {
    /// Does one step, and answers now or when the user has decided.
    pub(super) fn control(&mut self, event_loop: &ActiveEventLoop, step: Value, reply: Reply) {
        if let Some(done) = self.control_step(event_loop, &step, &reply) {
            let _ = reply.try_send(done);
        }
    }

    /// The pane that asks. Some agents do not say which one that is.
    fn asker(&self, step: &Value) -> Option<(WindowId, usize, usize)> {
        self.find(step["session"].as_u64().unwrap_or(0)).or_else(|| self.agent_pane())
    }

    /// Returns what to answer if this is not allowed, or nothing at all while the user is asked.
    fn may(
        &mut self,
        (what, title, about): (String, String, &str),
        step: &Value,
        reply: &Reply,
    ) -> Result<(), Option<String>> {
        if self.allowed.contains(&what) {
            return Ok(());
        }
        if self.denied.get(&what).is_some_and(|at| at.elapsed() < NO) {
            return Err(Some("The user does not want that. Do not ask again, go on without it.".into()));
        }
        let Some((id, _)) = self.tab_of(step["session"].as_u64().unwrap_or(0)) else {
            return Err(Some("There is no ffs window where the user could be asked.".into()));
        };
        let Some(win) = self.windows.get_mut(&id) else { return Err(None) };
        match &win.form {
            None => win.form = Some(Form::allow(what.clone(), title, about)),
            // It was asked before, and nobody waits for that answer any more.
            Some(form) if form.asks_for() == Some(what.as_str()) => {}
            Some(_) => return Err(Some("Another question is open for the user. Try it again later.".into())),
        }
        win.window.request_redraw();
        if !win.focused && self.config.notifications {
            platform::notify("ffs", "An agent or a script asks for something.");
            win.window.request_user_attention(Some(UserAttentionType::Informational));
        }
        self.asked = Some(Asked { what, step: step.clone(), reply: reply.clone(), since: Instant::now() });
        Err(None)
    }

    /// The user has allowed it, or not.
    pub(super) fn answer_asked(&mut self, event_loop: &ActiveEventLoop, what: &str, allow: bool) {
        if allow {
            self.allowed.insert(what.into());
        } else {
            self.denied.insert(what.into(), Instant::now());
        }
        let Some(asked) = self.asked.take_if(|asked| asked.what == what) else { return };
        if !allow {
            let _ = asked.reply.try_send(Err("The user said no. Go on without it.".into()));
        // Later than this nobody listens, and it would come as a surprise.
        } else if asked.since.elapsed() < control::PATIENCE {
            self.control(event_loop, asked.step, asked.reply);
        }
    }

    fn control_step(
        &mut self,
        event_loop: &ActiveEventLoop,
        step: &Value,
        reply: &Reply,
    ) -> Option<Result<String, String>> {
        if step["do"] == "page" {
            return self.page_step(event_loop, step, reply);
        }
        if step["do"] == "ssh" {
            return Some(self.key_for_ssh(step));
        }
        let asker = self.asker(step);
        match self.config.agent_control {
            Control::On => {}
            Control::Off => {
                return Some(Err("The user does not let scripts use the terminals: ffs agent-control is off.".into()));
            }
            Control::Ask => {
                let pane = asker.map(|(id, i, j)| &self.windows[&id].tabs[i].panes[j].session);
                let (number, name) =
                    pane.map_or((0, "A script".into()), |s| (s.id, format!("{} (pane {})", s.label(), s.id)));
                let question = (
                    format!("shells {number}"),
                    "Let it use your terminals?".to_owned(),
                    &*format!(
                        "{name} wants to open terminals, read them and type in them. What it types runs as you. \
                         This counts for that pane until ffs ends."
                    ),
                );
                if let Err(answer) = self.may(question, step, reply) {
                    return answer.map(Err);
                }
            }
        }
        Some(match step["do"].as_str().unwrap_or_default() {
            "may" => Ok(String::new()),
            "panes" => Ok(self.list_panes(asker)),
            "new" => self.new_for(step, asker),
            "close" => self.pane_of(step).map(|(id, i, j)| {
                self.close_pane(event_loop, id, i, j);
                "Closed.".into()
            }),
            "busy" => self.pane_of(step).map(|(id, i, j)| {
                let pane = &self.windows[&id].tabs[i].panes[j];
                // What it was opened for has not begun yet.
                let busy = pane.start.is_some() || info(pane).running.is_some();
                if busy { "yes" } else { "no" }.into()
            }),
            "read" => self.pane_of(step).map(|(id, i, j)| {
                let lines = step["lines"].as_u64().unwrap_or(80).clamp(1, 2000) as usize;
                let term = self.windows[&id].tabs[i].panes[j].session.term.lock();
                let end = Point::new(term.bottommost_line(), term.last_column());
                let text = term.bounds_to_string(Point::new(term.topmost_line(), Column(0)), end);
                let all: Vec<&str> = text.trim_end().lines().collect();
                all[all.len().saturating_sub(lines)..].join("\n")
            }),
            "type" => self.type_for(step),
            _ => Err("There is no such request.".into()),
        })
    }

    /// A key for the marks of a shell on a server. Only once for a command that the user typed, which our own marks
    /// prove, so no other program can get one and pretend to be a prompt.
    fn key_for_ssh(&self, step: &Value) -> Result<String, String> {
        let no = || "This is not for other programs.".to_owned();
        let (id, i, j) = self.find(step["session"].as_u64().unwrap_or(0)).ok_or_else(no)?;
        let session = &self.windows[&id].tabs[i].panes[j].session;
        if session.peer || !session.marked || !session.blocks().current().is_some_and(|(line, _)| is_ssh(line)) {
            return Err(no());
        }
        let mut guest = session.guest.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if guest.is_some() {
            return Err(no());
        }
        let key = remote::random(18);
        *guest = Some(key.clone());
        Ok(key)
    }

    /// The pane that a step is about. Those of other computers are not for scripts of this one.
    fn pane_of(&self, step: &Value) -> Result<(WindowId, usize, usize), String> {
        let number = step["pane"].as_u64().ok_or("Say the number of the pane.")?;
        let place = self.find(number).ok_or_else(|| format!("There is no pane {number}."))?;
        let peer = self.windows[&place.0].tabs[place.1].panes[place.2].session.peer;
        if peer { Err("That terminal is on another computer.".into()) } else { Ok(place) }
    }

    fn list_panes(&self, asker: Option<(WindowId, usize, usize)>) -> String {
        let mut all = Vec::new();
        for (id, win) in &self.windows {
            for (i, tab) in win.tabs.iter().enumerate() {
                for (j, pane) in tab.panes.iter().enumerate().filter(|(_, pane)| !pane.session.peer) {
                    let (info, (shell, folder)) = (info(pane), pane.session.place());
                    let what = info.running.map_or("waits for a command".into(), |what| format!("runs {what}"));
                    let own = if asker == Some((*id, i, j)) { ", this is where you are" } else { "" };
                    let text = format!("{}: {shell} in {folder}, tab {}, {what}{own}", info.id, i + 1);
                    all.push((info.id, text));
                }
            }
        }
        all.sort();
        all.into_iter().map(|(_, text)| text).collect::<Vec<_>>().join("\n")
    }

    /// Opens it without taking the keyboard from what the user does.
    fn new_for(&mut self, step: &Value, asker: Option<(WindowId, usize, usize)>) -> Result<String, String> {
        let folder = step["folder"].as_str().map(PathBuf::from).filter(|folder| folder.is_dir());
        let folder = folder.ok_or("There is no such folder.")?;
        let line = step["command"].as_str().map(str::to_owned).filter(|line| !line.trim().is_empty());
        if line.as_ref().is_some_and(|line| line.contains(|c: char| c.is_control())) {
            return Err("The command has to be one line.".into());
        }
        let place = asker.or_else(|| self.tab_of(0).map(|(id, i)| (id, i, self.windows[&id].tabs[i].focus)));
        let (id, i, j) = place.ok_or("There is no ffs window.")?;
        let pane = self.windows[&id].tabs[i].panes.get(j);
        let shell = pane.and_then(|pane| pane.shell.clone());
        let env = platform::current_env();
        let number = match step["split"].as_str() {
            Some(way) if pane.is_some() => self.split_pane(id, (i, j), way == "down", &folder, line).ok_or(NO_ROOM)?,
            _ => {
                let tab = self.make_tab(id, &folder, env, shell, line).ok_or("The shell did not start.")?;
                let number = tab.panes[0].session.id;
                if let Some(win) = self.windows.get_mut(&id) {
                    win.tabs.push(tab);
                    win.layout(&self.config, &self.fonts);
                }
                number
            }
        };
        Ok(format!("Opened pane {number} in {}.", folder.display()))
    }

    fn type_for(&mut self, step: &Value) -> Result<String, String> {
        let (id, i, j) = self.pane_of(step)?;
        let pane = &self.windows[&id].tabs[i].panes[j];
        let mode = *pane.session.term.lock().mode();
        let bytes = match (step["key"].as_str(), step["text"].as_str().filter(|text| !text.is_empty())) {
            (Some(key), _) => key_bytes(key, mode).ok_or_else(|| format!("There is no key {key}."))?,
            (None, Some(text)) => {
                // Only text, and no keys in disguise.
                let text: String = text.chars().filter(|&c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
                if text.contains('\n') { keys::paste(&text, mode) } else { text.into_bytes() }
            }
            (None, None) => return Err("Say what to type.".into()),
        };
        pane.session.write(bytes);
        Ok("Typed it.".into())
    }

    fn page_step(
        &mut self,
        event_loop: &ActiveEventLoop,
        step: &Value,
        reply: &Reply,
    ) -> Option<Result<String, String>> {
        let no = |why: &str| Some(Err(why.to_owned()));
        if !web::WORKS {
            return no("Web pages open in the browser on Linux, where ffs cannot read them.");
        }
        if !self.config.agents || self.config.agent_control == Control::Off {
            return no("The user does not let agents use web pages in ffs.");
        }
        let session = step["session"].as_u64().unwrap_or(0);
        let act = step["act"].as_str().unwrap_or_default();
        let asks = |host: &str| {
            let about = "It can read this site, click and type there, until ffs ends. If you are signed in there, it \
                         acts as you.";
            (format!("use {host}"), format!("Let an agent use {host}?"), about)
        };
        if act == "open" {
            let Some(Target::Web(url)) = links::resolve(&control::address(step["url"].as_str()?), None) else {
                return no("That is not a web address. Files have to be served, on localhost for example.");
            };
            let Some(host) = links::host(&url) else { return no("That address cannot be read.") };
            if !links::is_here(&url)
                && let Err(answer) = self.may(asks(&host), step, reply)
            {
                return answer.map(Err);
            }
            let Some((id, i)) = self.tab_of(session) else { return no("There is no ffs window.") };
            self.look_at(id, i, Target::Web(url), false);
            return Some(Ok(format!("The user sees {host} now.")));
        }
        let (id, i) = match self.tab_of(session) {
            Some((id, i)) if self.windows[&id].tabs[i].preview.is_some() => (id, i),
            _ => return no(control::NO_PAGE),
        };
        if act == "close" {
            self.close_preview(event_loop, id, i);
            return Some(Ok("Closed.".into()));
        }
        self.wake_page(id, i);
        let preview = self.windows.get_mut(&id).and_then(|win| win.tabs[i].preview.as_mut())?;
        if !matches!(preview.target, Target::Web(_)) {
            return no(control::NO_PAGE);
        }
        if act == "back" {
            preview.go_back();
            return Some(Ok("Went back.".into()));
        }
        let Some((_, url)) = preview.page() else { return no("The page is not there yet. Try it again.") };
        let Some(host) = links::host(&url) else { return no("This page cannot be read.") };
        // What only says whether it is ready is for us, not for the agent.
        if act != "state"
            && !links::is_here(&url)
            && let Err(answer) = self.may(asks(&host), step, reply)
        {
            return answer.map(Err);
        }
        let reply = reply.clone();
        let preview = self.windows.get(&id).and_then(|win| win.tabs[i].preview.as_ref())?;
        preview.page()?.0.run(&control::script(step, &host), move |said| {
            let _ = reply.try_send(match said.split_once('\n') {
                Some(("yes", text)) => Ok(text.into()),
                Some((_, text)) => Err(text.into()),
                None => Err("The page does not answer.".into()),
            });
        });
        None
    }

    /// A page in a tab that is not shown is only made when someone goes there. Agents do not wait for that.
    fn wake_page(&mut self, id: WindowId, i: usize) {
        let Some(win) = self.windows.get_mut(&id) else { return };
        let (area, scale, shown) = (win.area(), win.scale(), i == win.active);
        let place = win.tabs[i].places(area).preview;
        if let (Some(place), Some(preview)) = (place, &mut win.tabs[i].preview) {
            if !shown {
                preview.show(false);
            }
            preview.place(&win.window, place, scale);
        }
    }

    /// For the tests: what the questions are.
    pub(super) fn asks(&self) -> String {
        json!(self.windows.values().filter_map(|win| Some(win.form.as_ref()?.said())).collect::<Vec<_>>()).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_typed_ssh_gets_a_key() {
        assert!(is_ssh("ffs ssh -p 22 me@host") && is_ssh("/opt/ffs/ffs ssh host"));
        for line in ["ssh host", "ffs ssh host; ./other", "evil ffs ssh host", "ffs sshx", "ffs ssh a | cat"] {
            assert!(!is_ssh(line), "{line}");
        }
    }

    #[test]
    fn keys_go_by_their_names() {
        let bytes = |name| key_bytes(name, TermMode::empty());
        assert_eq!(bytes("Enter"), Some(b"\r".to_vec()));
        assert_eq!(bytes("ctrl+C"), Some(vec![3]));
        assert_eq!(bytes("ArrowUp"), Some(b"\x1b[A".to_vec()));
        assert_eq!(bytes("Ctrl+Delete"), None);
        assert_eq!(bytes("anything"), None);
    }
}
