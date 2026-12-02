use rand::Rng;

use crate::pet::Pet;

pub const TOY_SCALE: f64 = 3.0;
pub const TOY_GRAVITY: f64 = 1900.0;
pub const BOUNCE_THRESHOLD: f64 = 140.0;
pub const BOUNCE_RESTITUTION: f64 = 0.45;
pub const BOUNCE_VX_DAMPING: f64 = 0.92;
pub const FLOOR_FRICTION_BASE: f64 = 0.05;
pub const STOP_SPEED: f64 = 4.0;
pub const WALL_RESTITUTION: f64 = 0.6;
pub const TOY_HIT_PAD: f64 = 4.0;
pub const FISH_EXPIRY_SECS: f64 = 45.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToyKind {
    Ball,
    Fish,
}

impl ToyKind {
    pub const fn base_size(self) -> (f64, f64) {
        match self {
            Self::Ball => (16.0, 16.0),
            Self::Fish => (16.0, 12.0),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toy {
    pub kind: ToyKind,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub scale: f64,
    pub base_w: f64,
    pub base_h: f64,
    pub dragging: bool,
    pub grounded: bool,
    pub age: f64,
}

impl Toy {
    pub fn new(kind: ToyKind, x: f64, y: f64, scale: f64) -> Self {
        let (base_w, base_h) = kind.base_size();
        Self::with_size(kind, x, y, scale, base_w, base_h)
    }

    pub fn with_size(kind: ToyKind, x: f64, y: f64, scale: f64, base_w: f64, base_h: f64) -> Self {
        Self {
            kind,
            x,
            y,
            vx: 0.0,
            vy: 0.0,
            scale,
            base_w,
            base_h,
            dragging: false,
            grounded: false,
            age: 0.0,
        }
    }

    pub fn spawn_ball(w: f64, h: f64, rng: &mut impl Rng) -> Self {
        let (bw, bh) = ToyKind::Ball.base_size();
        let x = rng.gen::<f64>() * (w - bw * TOY_SCALE).max(1.0);
        let y = h - 4.0 - bh * TOY_SCALE;
        Self::new(ToyKind::Ball, x, y, TOY_SCALE)
    }

    pub fn spawn_fish(pet: &Pet, w: f64, rng: &mut impl Rng) -> Self {
        let (bw, _) = ToyKind::Fish.base_size();
        let max_x = (w - bw * TOY_SCALE).max(0.0);
        let jitter = rng.gen::<f64>() * 90.0 - 45.0;
        let x = (pet.center_x() - 8.0 * TOY_SCALE + jitter).clamp(0.0, max_x);
        let mut fish = Self::new(ToyKind::Fish, x, -40.0, TOY_SCALE);
        fish.vy = 80.0;
        fish
    }

    pub fn throw_from_pet(&mut self, pet: &Pet, w: f64, h: f64, rng: &mut impl Rng) {
        let max_x = (w - self.w()).max(0.0);
        self.x = (pet.center_x() - self.w() / 2.0).clamp(0.0, max_x);
        self.y = (h - 4.0 - self.h() - 140.0).max(0.0);
        self.vx = (rng.gen::<f64>() - 0.5) * 520.0;
        self.vy = -760.0;
        self.grounded = false;
    }

    pub fn w(&self) -> f64 {
        self.base_w * self.scale
    }

    pub fn h(&self) -> f64 {
        self.base_h * self.scale
    }

    pub fn center_x(&self) -> f64 {
        self.x + self.w() / 2.0
    }

    pub fn update(&mut self, dt: f64, w: f64, ground_y: f64) {
        if dt > 0.0 && dt.is_finite() {
            self.age += dt;
        }
        if self.dragging {
            return;
        }

        self.vy += TOY_GRAVITY * dt;
        self.x += self.vx * dt;
        self.y += self.vy * dt;

        let h = self.h();
        if self.y + h > ground_y {
            self.y = ground_y - h;
            if self.vy.abs() > BOUNCE_THRESHOLD {
                self.vy *= -BOUNCE_RESTITUTION;
                self.vx *= BOUNCE_VX_DAMPING;
            } else {
                self.vy = 0.0;
                self.vx *= FLOOR_FRICTION_BASE.powf(dt);
                if self.vx.abs() < STOP_SPEED {
                    self.vx = 0.0;
                }
            }
            self.grounded = true;
        } else {
            self.grounded = false;
        }

        let max_x = (w - self.w()).max(0.0);
        if self.x < 0.0 {
            self.x = 0.0;
            self.vx = -self.vx * WALL_RESTITUTION;
        } else if self.x > max_x {
            self.x = max_x;
            self.vx = -self.vx * WALL_RESTITUTION;
        }
    }

    pub fn hit_test(&self, px: f64, py: f64) -> bool {
        px >= self.x - TOY_HIT_PAD
            && px <= self.x + self.w() + TOY_HIT_PAD
            && py >= self.y - TOY_HIT_PAD
            && py <= self.y + self.h() + TOY_HIT_PAD
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FishOutcome {
    None,
    Expired,
    Chasing,
    Eaten,
}

pub fn handle_fish_step(fish: &mut Option<Toy>, pet: &mut Pet) -> FishOutcome {
    let Some(f) = fish.as_ref() else {
        return FishOutcome::None;
    };
    if f.dragging {
        return FishOutcome::None;
    }
    if f.age >= FISH_EXPIRY_SECS {
        *fish = None;
        return FishOutcome::Expired;
    }
    if !f.grounded {
        return FishOutcome::None;
    }

    if pet.sleeping {
        pet.wake();
    }

    let fx = f.center_x();
    let dist = (pet.center_x() - fx).abs();
    let scale = pet.scale as f64;

    if dist > 26.0 * scale {
        pet.target_x = Some((f.x - 10.0 * scale).round());
        FishOutcome::Chasing
    } else if !pet.busy && pet.on_ground {
        *fish = None;
        pet.eat_fish();
        FishOutcome::Eaten
    } else {
        FishOutcome::None
    }
}
