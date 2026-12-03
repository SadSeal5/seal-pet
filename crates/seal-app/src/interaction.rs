use std::collections::VecDeque;
use std::time::{Duration, Instant};

use seal_core::world::{DecorManager, Toy};
use seal_core::Pet;

const MAX_VELOCITY_SAMPLES: usize = 8;
const VELOCITY_WINDOW: Duration = Duration::from_millis(120);

pub fn over_entity(
    x: f64,
    y: f64,
    height: f64,
    pet: &Pet,
    ball: Option<&Toy>,
    fish: Option<&Toy>,
    decor: &DecorManager,
) -> bool {
    pet.hit_test(x, y)
        || ball.is_some_and(|b| b.hit_test(x, y))
        || fish.is_some_and(|f| f.hit_test(x, y))
        || decor.hit_test(x, y, height).is_some()
}

pub fn should_be_interactive(
    dragging: bool,
    game_active: bool,
    ui_contains: bool,
    over_entity: bool,
) -> bool {
    dragging || game_active || ui_contains || over_entity
}

#[derive(Debug, Clone, Copy, Default)]
pub struct InteractiveTracker {
    interactive: bool,
}

impl InteractiveTracker {
    pub fn new() -> Self {
        Self { interactive: false }
    }

    pub fn is_interactive(&self) -> bool {
        self.interactive
    }

    /// Updates interactive state and returns `Some(new_state)` only on transitions.
    pub fn update(&mut self, next: bool) -> Option<bool> {
        if next != self.interactive {
            self.interactive = next;
            Some(next)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone)]
pub enum DragTarget {
    Pet {
        start_x: f64,
        start_y: f64,
        moved: bool,
    },
    Decor {
        id: String,
    },
    Ball {
        dx: f64,
        dy: f64,
    },
    Fish {
        dx: f64,
        dy: f64,
    },
}

#[derive(Debug, Default)]
pub struct VelocityTracker {
    samples: VecDeque<(Instant, f64, f64)>,
}

impl VelocityTracker {
    pub fn clear(&mut self) {
        self.samples.clear();
    }

    pub fn push(&mut self, now: Instant, x: f64, y: f64) {
        self.samples.push_back((now, x, y));
        while self.samples.len() > MAX_VELOCITY_SAMPLES {
            self.samples.pop_front();
        }
    }

    pub fn velocity(&self) -> (f64, f64) {
        if self.samples.len() < 2 {
            return (0.0, 0.0);
        }
        let &(last_t, last_x, last_y) = self.samples.back().expect("non-empty");
        let cutoff = last_t.checked_sub(VELOCITY_WINDOW).unwrap_or(last_t);
        let first = self
            .samples
            .iter()
            .find(|(t, _, _)| *t >= cutoff)
            .unwrap_or(&self.samples[0]);
        let dt = last_t.duration_since(first.0).as_secs_f64();
        if dt <= 0.001 {
            return (0.0, 0.0);
        }
        ((last_x - first.1) / dt, (last_y - first.2) / dt)
    }
}
