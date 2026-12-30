use crate::gpu::Rect;
use crate::ui::contains;

/// How the panes of a tab share its space. They go by the id of their session.
#[derive(Debug, Clone, PartialEq)]
pub enum Tree {
    Pane(u64),
    Cut { down: bool, part: f32, sides: Box<[Tree; 2]> },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    pub down: bool,
    /// What the bar divides.
    pub area: Rect,
    pub line: Rect,
}

pub fn cut([x, y, w, h]: Rect, down: bool, part: f32) -> (Rect, Rect, Bar) {
    let (a, b, line) = if down {
        let top = (h * part).round();
        ([x, y, w, top], [x, y + top, w, h - top], [x, y + top - 1.0, w, 1.0])
    } else {
        let left = (w * part).round();
        ([x, y, left, h], [x + left, y, w - left, h], [x + left - 1.0, y, 1.0, h])
    };
    (a, b, Bar { down, area: [x, y, w, h], line })
}

/// The pane that is nearest to this one to the right (1, 0), below (0, 1), and so on.
pub fn beside(panes: &[(usize, Rect)], from: usize, (right, down): (i32, i32)) -> Option<usize> {
    let middle = |[x, y, w, h]: Rect| (x + w / 2.0, y + h / 2.0);
    let own = panes.iter().find(|p| p.0 == from)?.1;
    let (x, y) = middle(own);
    // Only panes that lie past the edge of this one.
    let past = |[a, b, w, h]: Rect| match (right, down) {
        (1, _) => a >= own[0] + own[2] - 1.0,
        (-1, _) => a + w <= own[0] + 1.0,
        (_, 1) => b >= own[1] + own[3] - 1.0,
        _ => b + h <= own[1] + 1.0,
    };
    let far = |rect: Rect| {
        let (a, b) = middle(rect);
        (a - x).hypot(b - y)
    };
    panes.iter().filter(|p| past(p.1)).min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map(|p| p.0)
}

/// Where something that is dropped goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// Without a pane it goes next to all of them.
    pub at: Option<u64>,
    pub down: bool,
    /// To the left or above.
    pub first: bool,
    pub area: Rect,
}

/// Next to the pane under the mouse, on the side the mouse is nearest to. Closer than `edge` to the border of
/// `all`, next to everything in it.
pub fn spot(panes: &[(u64, Rect)], all: Rect, mouse: (f32, f32), moved: Option<u64>, edge: f32) -> Option<Spot> {
    if !contains(all, mouse) || panes.iter().all(|p| Some(p.0) == moved) && moved.is_some() {
        return None;
    }
    let nearest = |[x, y, w, h]: Rect| {
        let sides = [mouse.0 - x, x + w - mouse.0, mouse.1 - y, y + h - mouse.1];
        let part = [sides[0] / w, sides[1] / w, sides[2] / h, sides[3] / h];
        let side = (0..4).min_by(|&a, &b| part[a].total_cmp(&part[b])).unwrap_or(0);
        (side, sides.into_iter().fold(f32::MAX, f32::min))
    };
    let (at, area) = match panes.iter().find(|p| contains(p.1, mouse)) {
        Some(&(id, area)) if nearest(all).1 >= edge => (Some(id).filter(|id| Some(*id) != moved), area),
        _ => (None, all),
    };
    if at.is_none() && area != all {
        return None;
    }
    let side = nearest(area).0;
    let (down, first) = (side > 1, side % 2 == 0);
    let halves = cut(area, down, 0.5);
    Some(Spot { at, down, first, area: if first { halves.0 } else { halves.1 } })
}

impl Tree {
    /// Puts other panes next to one of these, or next to all of them.
    pub fn join(self, new: Tree, at: Option<u64>, down: bool, first: bool) -> Tree {
        match self {
            Tree::Cut { down: d, part, sides } if at.is_some() => {
                let [a, b] = *sides;
                let (a, b) =
                    if a.has(at) { (a.join(new, at, down, first), b) } else { (a, b.join(new, at, down, first)) };
                Tree::Cut { down: d, part, sides: Box::new([a, b]) }
            }
            old => Tree::Cut { down, part: 0.5, sides: Box::new(if first { [new, old] } else { [old, new] }) },
        }
    }

    fn has(&self, pane: Option<u64>) -> bool {
        match self {
            Tree::Pane(id) => Some(*id) == pane,
            Tree::Cut { sides, .. } => sides.iter().any(|side| side.has(pane)),
        }
    }

    pub fn without(self, gone: u64) -> Option<Tree> {
        match self {
            Tree::Pane(id) => (id != gone).then_some(self),
            Tree::Cut { down, part, sides } => {
                let [a, b] = *sides;
                match (a.without(gone), b.without(gone)) {
                    (Some(a), Some(b)) => Some(Tree::Cut { down, part, sides: Box::new([a, b]) }),
                    (a, b) => a.or(b),
                }
            }
        }
    }

    pub fn place(&self, area: Rect, panes: &mut Vec<(u64, Rect)>, bars: &mut Vec<Bar>) {
        match self {
            Tree::Pane(id) => panes.push((*id, area)),
            Tree::Cut { down, part, sides } => {
                let (a, b, bar) = cut(area, *down, *part);
                bars.push(bar);
                sides[0].place(a, panes, bars);
                sides[1].place(b, panes, bars);
            }
        }
    }

    /// Moves a bar, counted like `place` lists them. Returns how many are still to go.
    pub fn drag(&mut self, i: usize, to: f32) -> Option<usize> {
        let Tree::Cut { part, sides, .. } = self else { return Some(i) };
        if i == 0 {
            *part = to;
            return None;
        }
        let i = sides[0].drag(i - 1, to)?;
        sides[1].drag(i, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(tree: &Tree) -> (Vec<(u64, Rect)>, Vec<Bar>) {
        let (mut panes, mut bars) = Default::default();
        tree.place([0.0, 0.0, 100.0, 80.0], &mut panes, &mut bars);
        (panes, bars)
    }

    #[test]
    fn panes_are_found_by_direction() {
        // One at the left, two above each other at the right.
        let panes = [(0, [0.0, 0.0, 50.0, 100.0]), (1, [50.0, 0.0, 50.0, 50.0]), (2, [50.0, 50.0, 50.0, 50.0])];
        assert_eq!((beside(&panes, 1, (-1, 0)), beside(&panes, 1, (0, 1))), (Some(0), Some(2)));
        assert_eq!((beside(&panes, 2, (0, -1)), beside(&panes, 2, (1, 0))), (Some(1), None));
        assert!(beside(&panes, 0, (1, 0)).is_some_and(|i| i > 0));
    }

    #[test]
    fn panes_split_close_and_resize() {
        let tree = Tree::Pane(1).join(Tree::Pane(2), Some(1), false, false);
        let tree = tree.join(Tree::Pane(3), Some(2), true, false);
        let mut tree = tree.join(Tree::Pane(4), Some(1), true, false);
        let (panes, bars) = places(&tree);
        let want = [
            (1, [0.0, 0.0, 50.0, 40.0]),
            (4, [0.0, 40.0, 50.0, 40.0]),
            (2, [50.0, 0.0, 50.0, 40.0]),
            (3, [50.0, 40.0, 50.0, 40.0]),
        ];
        assert_eq!(panes, want);
        assert_eq!(bars.iter().map(|b| b.down).collect::<Vec<_>>(), [false, true, true]);

        assert_eq!(tree.drag(2, 0.25), None);
        assert_eq!(places(&tree).0[3], (3, [50.0, 20.0, 50.0, 60.0]));
        assert_eq!(tree.drag(3, 0.9), Some(0));

        let tree = tree.without(2).unwrap().without(1).unwrap();
        assert_eq!(places(&tree).0, [(4, [0.0, 0.0, 50.0, 80.0]), (3, [50.0, 0.0, 50.0, 80.0])]);
        assert_eq!(tree.without(4).unwrap().without(3), None);
    }

    #[test]
    fn groups_go_next_to_a_pane_or_next_to_everything() {
        let all = [0.0, 0.0, 100.0, 80.0];
        let group = Tree::Pane(1).join(Tree::Pane(2), None, true, false);
        let (panes, _) = places(&group);
        // Near the left border: next to the whole group, whatever pane is there.
        let left = spot(&panes, all, (3.0, 20.0), None, 5.0).unwrap();
        assert_eq!((left.at, left.down, left.first, left.area), (None, false, true, [0.0, 0.0, 50.0, 80.0]));
        let tree = group.clone().join(Tree::Pane(3), left.at, left.down, left.first);
        let want = [(3, [0.0, 0.0, 50.0, 80.0]), (1, [50.0, 0.0, 50.0, 40.0]), (2, [50.0, 40.0, 50.0, 40.0])];
        assert_eq!(places(&tree).0, want);

        // Inside a pane: next to that one only. A group stays a group.
        let right = spot(&panes, all, (90.0, 60.0), None, 5.0).unwrap();
        assert_eq!((right.at, right.down, right.first, right.area), (Some(2), false, false, [50.0, 40.0, 50.0, 40.0]));
        let pair = Tree::Pane(3).join(Tree::Pane(4), None, true, false);
        let tree = group.join(pair, right.at, right.down, right.first);
        let want = [
            (1, [0.0, 0.0, 100.0, 40.0]),
            (2, [0.0, 40.0, 50.0, 40.0]),
            (3, [50.0, 40.0, 50.0, 20.0]),
            (4, [50.0, 60.0, 50.0, 20.0]),
        ];
        assert_eq!(places(&tree).0, want);

        // Not next to itself, and not outside.
        assert_eq!(spot(&panes, all, (50.0, 60.0), Some(2), 5.0), None);
        assert_eq!(spot(&panes[..1], all, (3.0, 20.0), Some(1), 5.0), None);
        assert_eq!(spot(&panes, all, (50.0, 90.0), None, 5.0), None);
        assert_eq!(spot(&[], all, (90.0, 40.0), None, 5.0).unwrap().at, None);
    }
}
