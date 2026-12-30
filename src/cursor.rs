//! How the cursor looks, moves and blinks.

use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle};
use serde::{Deserialize, Serialize};

use crate::fx::{ease_in_out, ease_out, hash};
use crate::gpu::{Frame, Rect};
use crate::theme::{Rgb, Theme, mix};

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Block,
    Rounded,
    Bar,
    Underline,
    Outline,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    Jump,
    Glide,
    Spring,
    Stretch,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Blink {
    #[serde(rename = "blink")]
    Hard,
    Fade,
    Pulse,
}

/// What happens around the cursor when it moves.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Animation {
    Off,
    Ripple,
    Echo,
    Sparkle,
    Fire,
    Bubbles,
    Orbit,
    Lightning,
    Petals,
    Confetti,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Cursor {
    pub shape: Shape,
    pub motion: Motion,
    pub blink: Blink,
    pub glow: bool,
    pub animation: Animation,
}

impl Default for Cursor {
    fn default() -> Self {
        Self {
            shape: Shape::Rounded,
            motion: Motion::Glide,
            blink: Blink::Hard,
            glow: false,
            animation: Animation::Off,
        }
    }
}

impl Cursor {
    /// What the terminal uses until a program asks for something else.
    pub fn style(&self) -> CursorStyle {
        let shape = match self.shape {
            Shape::Block | Shape::Rounded => CursorShape::Block,
            Shape::Bar => CursorShape::Beam,
            Shape::Underline => CursorShape::Underline,
            Shape::Outline => CursorShape::HollowBlock,
        };
        CursorStyle { shape, blinking: false }
    }

    pub fn shown(&self, asked: CursorShape) -> Option<Shape> {
        Some(match asked {
            CursorShape::Hidden => return None,
            asked if asked == self.style().shape => self.shape,
            CursorShape::Block => Shape::Block,
            CursorShape::Underline => Shape::Underline,
            CursorShape::Beam => Shape::Bar,
            CursorShape::HollowBlock => Shape::Outline,
        })
    }

    pub fn alpha(&self, since: Duration) -> f32 {
        let wave = |period: f32| 0.5 + 0.5 * (since.as_secs_f32() / period * std::f32::consts::TAU).cos();
        match self.blink {
            Blink::Hard => (since.as_millis() / 500).is_multiple_of(2) as u8 as f32,
            Blink::Fade => wave(1.1),
            Blink::Pulse => 0.35 + 0.65 * wave(1.5),
        }
    }
}

/// The way from one place to the next, in pixels.
#[derive(Default)]
pub struct Moves {
    from: (f32, f32),
    to: (f32, f32),
    start: Option<Instant>,
    /// The newest last.
    recent: VecDeque<Step>,
}

/// Where it left from and went to, and when.
type Step = ((f32, f32), (f32, f32), Instant);

/// How long an animation goes on after a move, in seconds, and how many moves are still seen.
const LASTS: f32 = 0.8;
const KEPT: usize = 10;

/// Where the cursor is drawn while it moves, and how much longer it is than usual.
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub extra: f32,
    pub there: bool,
}

impl Moves {
    pub fn go(&mut self, to: (f32, f32), motion: Motion, speed: f32) {
        if to != self.to || self.start.is_none() {
            let now = self.place(motion, speed);
            self.from = if self.start.is_some() { (now.x, now.y) } else { to };
            if self.start.is_some() {
                self.recent.push_back((self.to, to, Instant::now()));
                self.recent.drain(..self.recent.len().saturating_sub(KEPT));
            }
            (self.to, self.start) = (to, Some(Instant::now()));
        }
    }

    pub fn active(&self, look: &Cursor, speed: f32) -> bool {
        let plays = |last: &Step| last.2.elapsed().as_secs_f32() * speed < LASTS;
        self.start.is_some() && !self.place(look.motion, speed).there
            || look.animation != Animation::Off && self.recent.back().is_some_and(plays)
    }

    pub fn place(&self, motion: Motion, speed: f32) -> Place {
        let t = self.start.map_or(1.0, |start| start.elapsed().as_secs_f32() * speed);
        self.after(motion, t)
    }

    fn after(&self, motion: Motion, seconds: f32) -> Place {
        let lasts = match motion {
            Motion::Jump => 0.0,
            Motion::Glide => 0.11,
            Motion::Spring => 0.34,
            Motion::Stretch => 0.2,
        };
        let there = Place { x: self.to.0, y: self.to.1, extra: 0.0, there: true };
        if self.from == self.to || seconds >= lasts {
            return there;
        }
        let t = seconds / lasts;
        let on_way = |part: f32| {
            let mix = |a: f32, b: f32| a + (b - a) * part;
            (mix(self.from.0, self.to.0), mix(self.from.1, self.to.1))
        };
        let (part, tail) = match motion {
            Motion::Spring => (1.0 - (-6.0 * t).exp() * (8.0 * t).cos(), None),
            // To another line it would become a large box.
            Motion::Stretch if self.from.1 == self.to.1 => (ease_out((t * 2.0).min(1.0)), Some(ease_in_out(t))),
            _ => (ease_out(t), None),
        };
        let (x, y) = on_way(part);
        let other = tail.map_or(x, |tail| on_way(tail).0);
        Place { x: x.min(other), y, extra: (x - other).abs(), there: false }
    }
}

/// Everything ends soon after the cursor rests, so a terminal that waits does not draw. The size is that of the cursor,
/// which begins `up` below the top of its cell.
pub fn animate(
    frame: &mut Frame,
    look: &Cursor,
    moves: &Moves,
    (w, h, up): (f32, f32, f32),
    speed: f32,
    theme: &Theme,
    s: f32,
) {
    if look.animation == Animation::Off {
        return;
    }
    let ([_, red, _, yellow, _, pink, ..], accent) = (theme.ansi, theme.accent);
    let newest = moves.recent.len().saturating_sub(1);
    for (n, &(from, to, at)) in moves.recent.iter().enumerate() {
        let (from, to) = ((from.0, from.1 + up), (to.0, to.1 + up));
        let t = at.elapsed().as_secs_f32() * speed / LASTS;
        if t >= 1.0 {
            continue;
        }
        let (x, y) = (to.0 + w / 2.0, to.1 + h / 2.0);
        let left = 1.0 - t;
        let luck = |k: usize, what: f32| hash(to.0 * 0.37 + k as f32 * 7.3, to.1 * 0.53 + what);
        let dot = |frame: &mut Frame, x: f32, y: f32, size: f32, color: Rgb, alpha: f32| {
            let size = size * s;
            frame.pad([x - size / 2.0, y - size / 2.0, size, size], size / 2.0, 0.6 * s, color, alpha);
        };
        match look.animation {
            Animation::Off => {}
            Animation::Ripple => {
                for (late, strong) in [(0.0, 0.8), (0.22, 0.45)] {
                    let t = (t - late) / (1.0 - late);
                    if t > 0.0 {
                        let out = ease_out(t) * h * 0.95;
                        let ring = [to.0 - out, to.1 - out, w + 2.0 * out, h + 2.0 * out];
                        frame.ring(ring, w.min(h) * 0.35 + out, 1.6 * s, accent, (1.0 - t).powi(2) * strong);
                    }
                }
            }
            Animation::Echo => {
                let alpha = left * left * 0.5;
                let small = t * h * 0.12;
                let ghost = [from.0 + small, from.1 + small, w - 2.0 * small, h - 2.0 * small];
                frame.pad(ghost, w.min(h) * 0.3, 0.0, accent, alpha);
            }
            Animation::Sparkle => {
                for k in 0..4 {
                    let (angle, far) = (luck(k, 1.0) * TAU, h * (0.45 + 0.6 * luck(k, 2.0)) * ease_out(t));
                    let (x, y) = (x + angle.cos() * far, y + angle.sin() * far);
                    // Each one lights up at its own time.
                    let light = ((t * 1.5 - 0.5 * luck(k, 3.0)).clamp(0.0, 1.0) * TAU / 2.0).sin();
                    let long = (3.0 + 5.0 * luck(k, 4.0)) * light * s;
                    let color = if k % 2 == 0 { yellow } else { accent };
                    frame.pad([x - long, y - 0.6 * s, 2.0 * long, 1.2 * s], 0.6 * s, 0.0, color, light);
                    frame.pad([x - 0.6 * s, y - long, 1.2 * s, 2.0 * long], 0.6 * s, 0.0, color, light);
                }
            }
            Animation::Fire => {
                for k in 0..12 {
                    let t = (t * (1.1 + luck(k, 1.0))).min(1.0);
                    let sway = (t * 5.0 + luck(k, 2.0) * TAU).sin() * w * 0.2;
                    let x = to.0 + w * luck(k, 3.0) + sway;
                    let y = to.1 + h * (0.95 - 0.3 * luck(k, 5.0) - 1.4 * t * (0.5 + 0.5 * luck(k, 4.0)));
                    dot(frame, x, y, 13.0 * (1.0 - t), red, (1.0 - t) * 0.22);
                    dot(frame, x, y, 6.5 * (1.0 - 0.7 * t), mix(yellow, red, t), (1.0 - t) * 0.95);
                }
            }
            Animation::Bubbles => {
                for k in 0..4 {
                    let size = (3.0 + 5.0 * luck(k, 1.0)) * s * (0.5 + 0.5 * t);
                    let x = x + (luck(k, 2.0) - 0.5) * 2.4 * w + (t * 6.0 + luck(k, 3.0) * TAU).sin() * 2.0 * s;
                    let y = y - h * t * (0.5 + 0.9 * luck(k, 4.0));
                    let bubble = [x - size / 2.0, y - size / 2.0, size, size];
                    frame.ring(bubble, size / 2.0, 1.1 * s, accent, left.min(4.0 * t) * 0.9);
                }
            }
            // Only around the place where it is now.
            Animation::Orbit if n == newest => {
                for k in 0..3 {
                    let angle = t * TAU * 1.25 + k as f32 * TAU / 3.0;
                    let (across, down) = (w * 0.6 + 7.0 * s, h * 0.55 + 3.0 * s);
                    for tail in 0..5 {
                        let (angle, thin) = (angle - tail as f32 * 0.16, 1.0 - tail as f32 / 5.0);
                        let (x, y) = (x + angle.cos() * across, y + angle.sin() * down);
                        dot(frame, x, y, 3.6 * thin, accent, thin * (left * 3.0).min(1.0) * 0.9);
                    }
                }
            }
            Animation::Orbit => {}
            Animation::Lightning => {
                // It strikes from above and flickers.
                let light = (1.0 - t * 2.2).max(0.0) * if (t * 22.0) as i32 % 3 == 1 { 0.35 } else { 1.0 };
                let (steps, tall) = (18, h * 1.5);
                let bend = |k: usize| (luck(k / 3, 5.0) - 0.5) * w * 1.5 * (1.0 - k as f32 / steps as f32);
                for k in 0..steps {
                    let part = (k % 3) as f32 / 3.0;
                    let x = x + bend(k) + (bend(k + 3) - bend(k)) * part;
                    let bolt = [x - 0.8 * s, to.1 - tall + tall * k as f32 / steps as f32, 1.6 * s, tall / 15.0];
                    frame.pad(bolt, 0.8 * s, 3.0 * s, accent, light * 0.4);
                    frame.pad(bolt, 0.8 * s, 0.0, mix(yellow, [255; 3], 0.4), light);
                }
            }
            Animation::Petals => {
                for k in 0..3 {
                    let x = x + (luck(k, 1.0) - 0.5) * 3.0 * w + (t * 4.0 + luck(k, 2.0) * TAU).sin() * 5.0 * s;
                    let y = to.1 + h * (1.5 * t * (0.6 + 0.4 * luck(k, 3.0)) - 0.2);
                    // Turning makes it thin and wide again.
                    let turn = 0.35 + 0.65 * (t * 9.0 + luck(k, 4.0) * TAU).sin().abs();
                    let (across, down) = (5.5 * s, 4.5 * s * turn);
                    let petal = [x - across / 2.0, y - down / 2.0, across, down];
                    frame.pad(petal, down / 2.0, 0.0, mix(pink, [255; 3], 0.35 * luck(k, 5.0)), (left * 2.0).min(0.95));
                }
            }
            Animation::Confetti => {
                for k in 0..6 {
                    let (angle, far) = (luck(k, 1.0) * TAU, h * (0.4 + 0.8 * luck(k, 2.0)));
                    let (x, y) = (x + angle.cos() * far * ease_out(t), y + angle.sin() * far * ease_out(t) + t * t * h);
                    let size = (2.0 + 2.0 * luck(k, 3.0)) * s;
                    let turn = 0.3 + 0.7 * (t * 12.0 + k as f32).cos().abs();
                    let paper = [x - size, y - size * turn, 2.0 * size, 2.0 * size * turn];
                    frame.pad(paper, 0.5 * s, 0.0, theme.ansi[1 + k], (left * 2.0).min(1.0));
                }
            }
        }
    }
}

/// Over everything that was drawn before.
pub fn draw_above(frame: &mut Frame, look: &Cursor, area: Rect, color: Rgb, alpha: f32, s: f32) {
    let from = frame.below();
    draw(frame, look, look.shape, area, color, alpha, s);
    frame.raise(from);
}

pub fn draw(frame: &mut Frame, look: &Cursor, shape: Shape, area: Rect, color: Rgb, alpha: f32, s: f32) {
    let [x, y, w, h] = area;
    let thin = (2.0 * s).round().max(frame.cell.stroke);
    let (radius, solid) = match shape {
        Shape::Block | Shape::Outline => (0.0, [x, y, w, h]),
        Shape::Rounded => ((w.min(h) * 0.35).round(), [x, y, w, h]),
        Shape::Bar => (thin / 2.0, [x, y, thin + (w - frame.cell.w).max(0.0), h]),
        Shape::Underline => (0.0, [x, y + h - thin, w, thin]),
    };
    if look.glow && shape != Shape::Outline {
        frame.pad(solid, radius, 7.0 * s, color, alpha * 0.55);
    }
    if shape == Shape::Outline {
        let t = frame.cell.stroke;
        for side in [[x, y, w, t], [x, y + h - t, w, t], [x, y + t, t, h - 2.0 * t], [x + w - t, y + t, t, h - 2.0 * t]]
        {
            frame.pad(side, 0.0, 0.0, color, alpha);
        }
    } else {
        frame.pad(solid, radius, 0.0, color, alpha);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_motion_starts_and_ends_where_it_should() {
        let moves = Moves { from: (10.0, 5.0), to: (90.0, 5.0), start: Some(Instant::now()), ..Moves::default() };
        for motion in [Motion::Jump, Motion::Glide, Motion::Spring, Motion::Stretch] {
            let end = moves.after(motion, 1.0);
            assert!((end.x, end.y, end.extra) == (90.0, 5.0, 0.0) && end.there, "{motion:?}");
            let start = moves.after(motion, 0.0);
            assert!(motion == Motion::Jump || (start.x == 10.0 && !start.there), "{motion:?}");
        }
        let middle = moves.after(Motion::Stretch, 0.08);
        assert!(middle.extra > 10.0 && middle.x >= 10.0 && middle.x + middle.extra <= 90.0);
    }

    #[test]
    fn animations_follow_moves_and_end() {
        let look = Cursor { motion: Motion::Jump, animation: Animation::Fire, ..Default::default() };
        let mut moves = Moves::default();
        moves.go((5.0, 5.0), look.motion, 1.0);
        assert!(!moves.active(&look, 1.0), "it only appeared");
        for x in 0..30 {
            moves.go((x as f32 * 8.0, 5.0), look.motion, 1.0);
        }
        assert_eq!(moves.recent.len(), KEPT);
        assert!(moves.active(&look, 1.0) && !moves.active(&Cursor { animation: Animation::Off, ..look }, 1.0));
        moves.recent.iter_mut().for_each(|m| m.2 -= Duration::from_secs(1));
        assert!(!moves.active(&look, 1.0));
    }

    #[test]
    fn programs_can_choose_another_shape() {
        let look = Cursor { shape: Shape::Rounded, ..Default::default() };
        assert_eq!(look.shown(CursorShape::Block), Some(Shape::Rounded));
        assert_eq!(look.shown(CursorShape::Beam), Some(Shape::Bar));
        assert_eq!(look.shown(CursorShape::Hidden), None);
    }
}
