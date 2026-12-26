use rand::Rng;

use crate::pet::{Pet, SoundCue, VisualEvent, SPRITE};
use crate::world::friends::{FriendState, FriendsManager};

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
    pub angle: f64,
    pub squash: f64,
    pub hit_cooldown: f64,
    pub held_by_pet: bool,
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
            angle: 0.0,
            squash: 0.0,
            hit_cooldown: 0.0,
            held_by_pet: false,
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
        if self.vx.abs() < 110.0 {
            self.vx = if rng.gen::<bool>() { 180.0 } else { -180.0 };
        }
        self.vy = -760.0;
        self.grounded = false;
        self.held_by_pet = false;
        self.hit_cooldown = 0.25;
        self.squash = 0.22;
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

    pub fn center_y(&self) -> f64 {
        self.y + self.h() / 2.0
    }

    pub fn update(&mut self, dt: f64, w: f64, ground_y: f64) {
        if dt > 0.0 && dt.is_finite() {
            self.age += dt;
            self.hit_cooldown = (self.hit_cooldown - dt).max(0.0);
            self.squash = (self.squash - dt * 4.5).max(0.0);
        }
        if self.dragging || self.held_by_pet {
            return;
        }

        self.vy += TOY_GRAVITY * dt;
        self.x += self.vx * dt;
        self.y += self.vy * dt;

        if self.kind == ToyKind::Ball && dt.is_finite() {
            let radius = (self.w() * 0.5).max(1.0);
            self.angle += (self.vx / radius) * dt;
        }

        let h = self.h();
        if self.y + h > ground_y {
            self.y = ground_y - h;
            if self.vy.abs() > BOUNCE_THRESHOLD {
                self.squash = (self.vy.abs() / 900.0).clamp(0.10, 0.30);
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
            self.squash = 0.16;
        } else if self.x > max_x {
            self.x = max_x;
            self.vx = -self.vx * WALL_RESTITUTION;
            self.squash = 0.16;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BallOutcome {
    None,
    Watching,
    Chasing,
    Kicked,
    Juggled,
    Balancing,
    FriendPassed,
}

/// Interactive seal <-> ball <-> friends physics:
/// - Keeps chase target glued to the moving ball's real center.
/// - Handles real-ball nose juggling when the ball flies into the seal.
/// - Lets the seal kick, pass to nearby friends, or balance the real ball on its nose.
/// - Lets friends nudge the ball back toward the seal!
pub fn handle_ball_step(
    ball: &mut Option<Toy>,
    pet: &mut Pet,
    friends: &mut FriendsManager,
    dt: f64,
    w: f64,
    _ground_y: f64,
    rng: &mut impl Rng,
) -> BallOutcome {
    let Some(b) = ball.as_mut() else {
        pet.balancing_ball = false;
        return BallOutcome::None;
    };

    // If user grabs the ball, release balance and make seal watch excitedly.
    if b.dragging {
        b.held_by_pet = false;
        pet.balancing_ball = false;
        pet.balance_timer = 0.0;
        if !pet.sleeping && !pet.dragging {
            let dx = b.center_x() - pet.center_x();
            pet.facing = if dx >= 0.0 { 1 } else { -1 };
            if !pet.busy {
                pet.chase_ball = true;
            }
        }
        return BallOutcome::Watching;
    }

    // Real ball balanced on the seal's nose!
    if b.held_by_pet {
        if !pet.balancing_ball || pet.dragging || pet.sleeping {
            b.held_by_pet = false;
            let dir = f64::from(pet.facing);
            b.vx = dir * rng.gen_range(210.0..=360.0);
            b.vy = -rng.gen_range(500.0..=640.0);
            b.hit_cooldown = 0.45;
            b.squash = 0.25;
            if !pet.dragging && !pet.sleeping {
                pet.play("boop", true, true);
                pet.push_sound(SoundCue::Pop);
                pet.needs.happiness = (pet.needs.happiness + 3.0).min(100.0);
                pet.add_xp(1);
                pet.emit_visual(VisualEvent::Stars {
                    x: b.center_x(),
                    y: b.center_y(),
                    count: 5,
                });
                pet.emit_visual(VisualEvent::Dust {
                    x: b.center_x(),
                    y: b.center_y(),
                    count: 2,
                });
            }
            return BallOutcome::Kicked;
        }
        let (nx, ny) = pet.nose_pos();
        let wobble = (pet.fx_time * 6.0).sin() * 3.0;
        b.x = nx - b.w() * 0.5 + wobble;
        b.y = ny - b.h() - 2.0 + (pet.fx_time * 10.0).cos().abs() * 2.0;
        b.vx = 0.0;
        b.vy = 0.0;
        b.angle += dt * 1.4 * f64::from(pet.facing);
        return BallOutcome::Balancing;
    }

    let s = pet.scale as f64;
    let bcx = b.center_x();
    let bcy = b.center_y();
    let pcx = pet.center_x();
    let (nx, ny) = pet.nose_pos();

    // Airborne header / nose juggle if the ball arcs onto the seal!
    if !pet.sleeping && !pet.dragging && b.hit_cooldown <= 0.0 && !b.grounded {
        let near_head = (bcx - nx).abs() < 20.0 * s && (bcy - ny).abs() < 24.0 * s;
        let near_body = (bcx - pcx).abs() < 22.0 * s && bcy >= pet.y && bcy <= pet.feet_y();
        if (near_head || near_body) && b.vy > -120.0 {
            pet.facing = if bcx >= pcx { 1 } else { -1 };
            // Aim playfully toward the opposite side (or toward a friend if one is around!)
            let pass_dir = pick_pass_dir(pcx, bcx, w, friends, rng);
            let speed = rng.gen_range(200.0..=360.0);
            b.vx = pass_dir * speed;
            b.vy = -rng.gen_range(500.0..=660.0);
            b.hit_cooldown = 0.42;
            b.squash = 0.28;
            pet.chase_ball = true;
            pet.ball_rally = pet.ball_rally.saturating_add(1);
            pet.needs.happiness = (pet.needs.happiness + 2.5).min(100.0);
            pet.add_xp(1);
            if pet.ball_rally.is_multiple_of(3) {
                pet.add_coins(1);
                pet.emit_visual(VisualEvent::Confetti {
                    x: bcx,
                    y: bcy,
                    count: 8,
                });
            }
            pet.emit_visual(VisualEvent::Stars {
                x: bcx,
                y: bcy,
                count: 5,
            });
            pet.play("boop", true, true);
            pet.push_sound(SoundCue::Pop);
            pet.emit_visual(VisualEvent::Sparkle {
                x: nx,
                y: ny,
                count: 3,
            });
            return BallOutcome::Juggled;
        }
    }

    // Active ball chasing: continuously update target_x to the real moving ball!
    if pet.chase_ball && !pet.sleeping && !pet.dragging {
        let side = if bcx >= pcx { 1.0 } else { -1.0 };
        let desired_x = bcx - (if side > 0.0 { 36.0 * s } else { 12.0 * s });
        let max_x = (w - SPRITE * s).max(0.0);
        pet.target_x = Some(desired_x.clamp(0.0, max_x));

        let dist = (pcx - bcx).abs();
        let reached = dist < 28.0 * s;
        let ball_low = b.grounded || bcy > pet.y - 12.0 * s;

        if reached && ball_low && b.hit_cooldown <= 0.0 && pet.on_ground && !pet.busy {
            pet.facing = if bcx >= pcx { 1 } else { -1 };
            pet.target_x = None;

            if rng.gen::<f64>() < 0.32 {
                // Balance the REAL ball right on the seal's nose!
                b.held_by_pet = true;
                b.vx = 0.0;
                b.vy = 0.0;
                pet.chase_ball = false;
                pet.balancing_ball = true;
                pet.balance_timer = rng.gen_range(1.3..=2.0);
                pet.play("happy", true, true);
                pet.push_sound(SoundCue::Happy);
                pet.needs.happiness = (pet.needs.happiness + 4.0).min(100.0);
                pet.add_xp(1);
                pet.emit_visual(VisualEvent::Stars {
                    x: nx,
                    y: ny - 12.0,
                    count: 4,
                });
                return BallOutcome::Balancing;
            }

            // Kick / boop the ball playfully!
            let pass_dir = pick_pass_dir(pcx, bcx, w, friends, rng);
            b.vx = pass_dir * rng.gen_range(240.0..=420.0);
            b.vy = -rng.gen_range(440.0..=620.0);
            b.grounded = false;
            b.hit_cooldown = 0.45;
            b.squash = 0.25;
            pet.chase_ball = rng.gen::<f64>() < 0.55;
            pet.needs.happiness = (pet.needs.happiness + 3.0).min(100.0);
            pet.add_xp(1);
            pet.play("boop", true, true);
            pet.push_sound(SoundCue::Pop);
            pet.emit_visual(VisualEvent::Stars {
                x: bcx,
                y: bcy,
                count: 4,
            });
            pet.emit_visual(VisualEvent::Dust {
                x: bcx,
                y: b.y + b.h(),
                count: 3,
            });
            return BallOutcome::Kicked;
        }
        return BallOutcome::Chasing;
    }

    // Friends can playfully nudge a ball that rolls close to them back toward the seal!
    if b.hit_cooldown <= 0.0 && b.grounded {
        for f in &mut friends.list {
            if f.state == FriendState::Leave {
                continue;
            }
            let fcx = f.center_x();
            if (bcx - fcx).abs() < f.w * 0.45 + b.w() * 0.4 {
                let to_pet = if pcx >= fcx { 1.0 } else { -1.0 };
                b.vx = to_pet * rng.gen_range(190.0..=320.0);
                b.vy = -rng.gen_range(340.0..=480.0);
                b.grounded = false;
                b.hit_cooldown = 0.65;
                b.squash = 0.22;
                f.dir = if to_pet > 0.0 { 1 } else { -1 };
                f.hop_boost = 7.0;
                f.set_state(FriendState::Play, 1.4);
                f.emote_timer = 1.4;
                pet.chase_ball = true;
                pet.emit_visual(VisualEvent::Stars {
                    x: bcx,
                    y: bcy,
                    count: 3,
                });
                pet.push_sound(SoundCue::Pop);
                return BallOutcome::FriendPassed;
            }
        }
    }

    // If the ball lands fast near an awake idle pet, get excited and chase it!
    if !pet.sleeping
        && !pet.dragging
        && !pet.busy
        && !pet.chase_ball
        && b.vx.hypot(b.vy) > 220.0
        && (bcx - pcx).abs() < w * 0.75
    {
        pet.chase_ball = true;
        return BallOutcome::Chasing;
    }

    BallOutcome::None
}

fn pick_pass_dir(
    pet_cx: f64,
    ball_cx: f64,
    w: f64,
    friends: &FriendsManager,
    rng: &mut impl Rng,
) -> f64 {
    // If a friend is on screen within comfortable range, 60% chance to pass to them!
    if let Some(f) = friends.list.iter().find(|f| {
        f.state != FriendState::Leave && (f.center_x() - pet_cx).abs() > 80.0
    }) {
        if rng.gen::<f64>() < 0.6 {
            return if f.center_x() >= pet_cx { 1.0 } else { -1.0 };
        }
    }
    if ball_cx < w * 0.2 {
        1.0
    } else if ball_cx > w * 0.8 {
        -1.0
    } else if rng.gen::<bool>() {
        1.0
    } else {
        -1.0
    }
}
