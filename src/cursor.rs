//! How the cursor looks, moves and blinks.

use std::time::{Duration, Instant};

use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle};
use serde::{Deserialize, Serialize};

use crate::fx::{ease_in_out, ease_out};
use crate::gpu::{Frame, Rect};
use crate::theme::Rgb;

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

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Cursor {
    pub shape: Shape,
    pub motion: Motion,
    pub blink: Blink,
    pub glow: bool,
}

impl Default for Cursor {
    fn default() -> Self {
        Self { shape: Shape::Rounded, motion: Motion::Glide, blink: Blink::Hard, glow: false }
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
}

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
            (self.to, self.start) = (to, Some(Instant::now()));
        }
    }

    pub fn active(&self, motion: Motion, speed: f32) -> bool {
        self.start.is_some() && !self.place(motion, speed).there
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
        let moves = Moves { from: (10.0, 5.0), to: (90.0, 5.0), start: Some(Instant::now()) };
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
    fn programs_can_choose_another_shape() {
        let look = Cursor { shape: Shape::Rounded, ..Default::default() };
        assert_eq!(look.shown(CursorShape::Block), Some(Shape::Rounded));
        assert_eq!(look.shown(CursorShape::Beam), Some(Shape::Bar));
        assert_eq!(look.shown(CursorShape::Hidden), None);
    }
}
