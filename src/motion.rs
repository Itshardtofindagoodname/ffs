//! Small movements of the interface: what the mouse is over, what was just opened, chosen or moved.

use std::collections::HashMap;
use std::time::Instant;

use crate::fx::ease_out;
use crate::ui::Action;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Id {
    Hover(Action),
    /// A number of some part of the window, like its position.
    Part(&'static str, usize),
}

struct Value {
    from: f32,
    to: f32,
    start: Instant,
    seconds: f32,
    /// The last frame that asked for it.
    frame: u64,
}

impl Value {
    fn passed(&self, speed: f32) -> f32 {
        (self.start.elapsed().as_secs_f32() * speed / self.seconds).min(1.0)
    }
}

pub struct Motions {
    values: HashMap<Id, Value>,
    frame: u64,
    on: bool,
    speed: f32,
}

impl Default for Motions {
    fn default() -> Self {
        Self { values: HashMap::new(), frame: 0, on: true, speed: 1.0 }
    }
}

impl Motions {
    /// Forgets what the last frame did not show, so it arrives again when it comes back.
    pub fn begin(&mut self, on: bool, speed: f32) {
        (self.on, self.speed) = (on, speed);
        let last = self.frame;
        self.values.retain(|_, v| v.frame == last);
        self.frame += 1;
    }

    pub fn active(&self) -> bool {
        self.on && self.values.values().any(|v| v.from != v.to && v.passed(self.speed) < 1.0)
    }

    /// On its way to `to`, from wherever it is now. The first time it is there at once.
    pub fn to(&mut self, id: Id, to: f32, seconds: f32) -> f32 {
        self.follow(id, to, to, seconds)
    }

    /// From 0 when something appears to 1, at an even pace.
    pub fn arrive(&mut self, id: Id, seconds: f32) -> f32 {
        self.follow(id, 0.0, 1.0, seconds);
        self.values.get(&id).filter(|_| self.on).map_or(1.0, |v| v.passed(self.speed))
    }

    fn follow(&mut self, id: Id, first: f32, to: f32, seconds: f32) -> f32 {
        let (frame, speed) = (self.frame, self.speed);
        let fresh = || Value { from: first, to: first, start: Instant::now(), seconds, frame };
        let value = self.values.entry(id).or_insert_with(fresh);
        value.frame = frame;
        let now = value.from + (value.to - value.from) * ease_out(value.passed(speed));
        if value.to != to {
            (value.from, value.to, value.start) = (now, to, Instant::now());
        }
        if self.on { now } else { to }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_travel_settle_and_are_forgotten() {
        let id = Id::Part("test", 0);
        let mut motions = Motions::default();
        motions.begin(true, 1.0);
        assert_eq!(motions.to(id, 5.0, 60.0), 5.0);
        assert!(!motions.active());
        assert!(motions.to(id, 9.0, 60.0) < 5.1 && motions.active());
        motions.begin(true, 1.0);
        assert!(motions.to(id, 9.0, 60.0) < 5.1);
        // Two frames without it.
        motions.begin(true, 1.0);
        motions.begin(true, 1.0);
        assert_eq!(motions.to(id, 9.0, 60.0), 9.0);

        assert!(motions.arrive(Id::Part("new", 0), 60.0) < 0.1);
        motions.begin(false, 1.0);
        assert_eq!((motions.arrive(Id::Part("new", 0), 60.0), motions.active()), (1.0, false));
    }
}
