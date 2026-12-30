//! What a screen reader gets: the tabs, the text of the pane in use with its cursor, and what is new.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use accesskit::{
    Action, ActionRequest, Live, Node, NodeId, Rect, Role, TextDirection, TextPosition, TextSelection, TreeId,
    TreeInfo, TreeUpdate,
};

const WINDOW: NodeId = NodeId(0);
const TABS: NodeId = NodeId(1);
const TEXT: NodeId = NodeId(2);
const NEWS: NodeId = NodeId(3);
const TAB: u64 = 100;
const LINE: u64 = 10_000;

/// Output comes in pieces. It is read when it rests for a moment.
const REST: Duration = Duration::from_millis(150);
/// Nobody wants to hear all of a long output, so this much from its end.
const MOST: usize = 1500;

#[derive(Default)]
pub struct Shown {
    pub size: (f32, f32),
    pub title: String,
    /// Another one has other text, none of it is new.
    pub session: u64,
    pub tabs: Vec<String>,
    pub active: usize,
    pub area: [f32; 4],
    /// The number of a line counts from the oldest one that is kept.
    pub lines: Vec<(i64, String)>,
    /// The line in `lines` and the letter.
    pub cursor: Option<(usize, usize)>,
    /// What is open in front of the text: the chosen command, a question, a message.
    pub front: String,
}

/// What was said already.
#[derive(Default)]
pub struct Said {
    lines: HashMap<i64, String>,
    session: Option<u64>,
    front: String,
    news: String,
    waiting: Option<(Instant, String)>,
    /// Two times the same is said two times.
    turn: bool,
}

impl Said {
    /// What to say now, and when to look again.
    fn news(&mut self, shown: &Shown, now: Instant) -> (String, Option<Duration>) {
        if shown.front != self.front {
            self.front = shown.front.clone();
            if !shown.front.is_empty() {
                self.say(shown.front.clone());
            }
        }
        let same = self.session.replace(shown.session) == Some(shown.session);
        let lines: HashMap<i64, String> = shown.lines.iter().cloned().collect();
        // The line with the cursor is being typed, and the screen reader says those letters itself.
        let typed = shown.cursor.and_then(|(i, _)| shown.lines.get(i)).map(|line| line.0);
        if same {
            let new = shown
                .lines
                .iter()
                .filter(|(n, text)| Some(*n) != typed && !text.trim().is_empty() && self.lines.get(n) != Some(text));
            let new: Vec<&str> = new.map(|(_, text)| text.trim()).collect();
            if !new.is_empty() {
                let (_, waiting) = self.waiting.get_or_insert((now, String::new()));
                *waiting += &(new.join("\n") + "\n");
                self.waiting.as_mut().expect("just set").0 = now;
            }
        } else {
            self.waiting = None;
        }
        self.lines = lines;
        match &self.waiting {
            Some((at, _)) if now.duration_since(*at) < REST => {
                let left = REST - now.duration_since(*at);
                return (self.news.clone(), Some(left));
            }
            Some((_, text)) => {
                let start = text.char_indices().rev().nth(MOST - 1).map_or(0, |(i, _)| i);
                let text = text[start..].trim_end().to_owned();
                self.waiting = None;
                self.say(text);
            }
            None => {}
        }
        (self.news.clone(), None)
    }

    fn say(&mut self, text: String) {
        self.turn = !self.turn;
        self.news = if self.turn { text } else { text + " " };
    }

    /// The whole tree, and when to look again.
    pub fn tree(&mut self, shown: &Shown, now: Instant) -> (TreeUpdate, Option<Duration>) {
        let (news, wait) = self.news(shown, now);
        let rect = |[x, y, w, h]: [f32; 4]| Rect::new(x as f64, y as f64, (x + w) as f64, (y + h) as f64);
        let mut nodes = Vec::with_capacity(shown.lines.len() + shown.tabs.len() + 4);

        let mut window = Node::new(Role::Window);
        window.set_label(shown.title.as_str());
        window.set_bounds(rect([0.0, 0.0, shown.size.0, shown.size.1]));
        window.set_children(vec![TABS, TEXT, NEWS]);
        nodes.push((WINDOW, window));

        let mut tabs = Node::new(Role::TabList);
        tabs.set_children((0..shown.tabs.len()).map(|i| NodeId(TAB + i as u64)).collect::<Vec<_>>());
        nodes.push((TABS, tabs));
        for (i, name) in shown.tabs.iter().enumerate() {
            let mut tab = Node::new(Role::Tab);
            tab.set_label(name.as_str());
            tab.set_selected(i == shown.active);
            tab.add_action(Action::Click);
            nodes.push((NodeId(TAB + i as u64), tab));
        }

        let id = |i: usize| NodeId(LINE + i as u64);
        let mut text = Node::new(Role::Terminal);
        text.set_label("Terminal");
        text.set_read_only();
        text.set_bounds(rect(shown.area));
        text.set_children((0..shown.lines.len()).map(id).collect::<Vec<_>>());
        if let Some((line, letter)) = shown.cursor.filter(|(line, _)| *line < shown.lines.len()) {
            let letter = letter.min(shown.lines[line].1.chars().count());
            let at = TextPosition { node: id(line), character_index: letter };
            text.set_text_selection(TextSelection { anchor: at, focus: at });
        }
        nodes.push((TEXT, text));
        let last = shown.lines.len().saturating_sub(1);
        for (i, (_, line)) in shown.lines.iter().enumerate() {
            let line = if i < last { format!("{line}\n") } else { line.clone() };
            let mut run = Node::new(Role::TextRun);
            run.set_text_direction(TextDirection::LeftToRight);
            run.set_character_lengths(line.chars().map(|c| c.len_utf8() as u8).collect::<Vec<_>>());
            run.set_word_starts(words(&line));
            run.set_value(line);
            nodes.push((id(i), run));
        }

        let mut said = Node::new(Role::Label);
        said.set_value(news);
        said.set_live(Live::Polite);
        nodes.push((NEWS, said));
        let tree = Some(TreeInfo::new(WINDOW));
        (TreeUpdate { nodes, tree, tree_id: TreeId::ROOT, focus: TEXT }, wait)
    }
}

/// Where words start. They are told apart up to letter 255, that is all there is room for.
fn words(line: &str) -> Vec<u8> {
    let mut before = true;
    let starts = line.chars().enumerate().filter_map(|(i, c)| {
        let start = std::mem::replace(&mut before, c.is_whitespace()) && !c.is_whitespace();
        start.then(|| u8::try_from(i).ok()).flatten()
    });
    starts.collect()
}

/// The tab that a screen reader wants to go to.
pub fn tab(request: &ActionRequest) -> Option<usize> {
    let i = request.target_node.0.checked_sub(TAB)?;
    (request.action == Action::Click && i < LINE - TAB).then_some(i as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(lines: &[&str]) -> Shown {
        let lines: Vec<(i64, String)> = lines.iter().enumerate().map(|(i, l)| (i as i64, l.to_string())).collect();
        let cursor = Some((lines.len() - 1, 2));
        Shown { title: "pwsh".into(), tabs: vec!["pwsh".into()], lines, cursor, ..Shown::default() }
    }

    #[test]
    fn only_new_output_is_read() {
        let (mut said, start) = (Said::default(), Instant::now());
        let mut news = |lines: &[&str], ms| said.news(&shown(lines), start + Duration::from_millis(ms)).0;
        assert_eq!(news(&["old", "> "], 0), "", "what was there before");
        assert_eq!(news(&["old", "> ls"], 200), "", "what is typed");
        assert_eq!(news(&["old", "> ls", "a.txt", ""], 400), "", "more may come");
        assert_eq!(news(&["old", "> ls", "a.txt", "b.txt", "> "], 450), "");
        assert_eq!(news(&["old", "> ls", "a.txt", "b.txt", "> "], 700).trim_end(), "a.txt\nb.txt");
    }

    #[test]
    fn a_message_is_read_at_once_and_again() {
        let (mut said, now) = (Said::default(), Instant::now());
        let mut front = |text: &str| said.news(&Shown { front: text.into(), ..shown(&["x"]) }, now).0;
        let first = front("New tab");
        assert_eq!(first, "New tab");
        front("");
        let again = front("New tab");
        assert!(again.trim_end() == "New tab" && again != first, "a change is what makes it speak");
    }

    #[test]
    fn the_tree_fits_together() {
        let (tree, _) = Said::default().tree(&shown(&["dir a", "é日"]), Instant::now());
        let find = |id| &tree.nodes.iter().find(|n| n.0 == id).unwrap().1;
        let mut all = vec![WINDOW];
        for (_, node) in &tree.nodes {
            all.extend(node.children());
        }
        assert_eq!(all.len(), tree.nodes.len());
        assert!(all.into_iter().all(|id| find(id).role() != Role::Unknown));
        let line = find(NodeId(LINE + 1));
        assert_eq!((line.value(), line.character_lengths()), (Some("é日"), &[2, 3][..]));
        assert_eq!(find(NodeId(LINE)).word_starts(), [0, 4]);
        assert_eq!(find(TEXT).text_selection().unwrap().focus.character_index, 2);
    }
}
