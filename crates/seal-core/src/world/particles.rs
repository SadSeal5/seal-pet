use std::f64::consts::TAU;

use rand::Rng;

pub const MAX_PARTICLES: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParticleKind {
    Heart,
    Star,
    Bubble,
    Dust,
    Confetti,
    Sparkle,
    Zzz,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Particle {
    pub kind: ParticleKind,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub size: f64,
    pub life: f64,
    pub max_life: f64,
    pub gravity: f64,
    pub sway: f64,
    pub phase: f64,
    pub rot: f64,
    pub vrot: f64,
    pub color: [u8; 3],
}

impl Particle {
    pub fn alpha(&self) -> f32 {
        if self.max_life <= 0.0 {
            return 0.0;
        }
        (self.life / self.max_life).clamp(0.0, 1.0) as f32
    }
}

#[derive(Debug, Clone, Default)]
pub struct ParticleSystem {
    pub list: Vec<Particle>,
}

impl ParticleSystem {
    pub fn new() -> Self {
        Self { list: Vec::new() }
    }

    pub fn push(&mut self, p: Particle) {
        if self.list.len() >= MAX_PARTICLES {
            self.list.remove(0);
        }
        self.list.push(p);
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }

    pub fn update(&mut self, dt: f64) {
        if dt <= 0.0 || !dt.is_finite() {
            return;
        }
        self.list.retain_mut(|p| {
            p.life -= dt;
            if p.life <= 0.0 {
                return false;
            }
            p.vy += p.gravity * dt;
            p.phase += dt * 4.5;
            p.x += (p.vx + p.phase.sin() * p.sway) * dt;
            p.y += p.vy * dt;
            p.rot += p.vrot * dt;
            let drag = match p.kind {
                ParticleKind::Confetti => 0.25_f64.powf(dt),
                ParticleKind::Dust => 0.08_f64.powf(dt),
                _ => 0.8_f64.powf(dt),
            };
            p.vx *= drag;
            true
        });
    }

    pub fn spawn_hearts(&mut self, x: f64, y: f64, count: usize, rng: &mut impl Rng) {
        for _ in 0..count {
            self.push(Particle {
                kind: ParticleKind::Heart,
                x: x + rng.gen_range(-24.0..=24.0),
                y: y + rng.gen_range(-10.0..=10.0),
                vx: rng.gen_range(-18.0..=18.0),
                vy: rng.gen_range(-78.0..=-44.0),
                size: rng.gen_range(16.0..=24.0),
                life: rng.gen_range(0.75..=1.25),
                max_life: 1.25,
                gravity: -8.0,
                sway: rng.gen_range(12.0..=28.0),
                phase: rng.gen::<f64>() * TAU,
                rot: 0.0,
                vrot: 0.0,
                color: [0xff, 0x8a, 0xa8],
            });
        }
    }

    pub fn spawn_stars(&mut self, x: f64, y: f64, count: usize, rng: &mut impl Rng) {
        for _ in 0..count {
            let ang = rng.gen::<f64>() * TAU;
            let spd = rng.gen_range(35.0..=110.0);
            self.push(Particle {
                kind: ParticleKind::Star,
                x: x + rng.gen_range(-12.0..=12.0),
                y: y + rng.gen_range(-12.0..=12.0),
                vx: ang.cos() * spd,
                vy: ang.sin() * spd - 35.0,
                size: rng.gen_range(12.0..=20.0),
                life: rng.gen_range(0.45..=0.9),
                max_life: 0.9,
                gravity: 140.0,
                sway: 0.0,
                phase: 0.0,
                rot: rng.gen::<f64>() * TAU,
                vrot: rng.gen_range(-4.0..=4.0),
                color: [0xff, 0xd1, 0x66],
            });
        }
    }

    pub fn spawn_bubbles(&mut self, x: f64, y: f64, count: usize, rng: &mut impl Rng) {
        for _ in 0..count {
            self.push(Particle {
                kind: ParticleKind::Bubble,
                x: x + rng.gen_range(-34.0..=34.0),
                y: y + rng.gen_range(-16.0..=12.0),
                vx: rng.gen_range(-14.0..=14.0),
                vy: rng.gen_range(-90.0..=-40.0),
                size: rng.gen_range(12.0..=26.0),
                life: rng.gen_range(0.8..=1.5),
                max_life: 1.5,
                gravity: -16.0,
                sway: rng.gen_range(16.0..=36.0),
                phase: rng.gen::<f64>() * TAU,
                rot: 0.0,
                vrot: 0.0,
                color: [0x8f, 0xd6, 0xf2],
            });
        }
    }

    pub fn spawn_dust(&mut self, x: f64, y: f64, count: usize, rng: &mut impl Rng) {
        for _ in 0..count {
            self.push(Particle {
                kind: ParticleKind::Dust,
                x: x + rng.gen_range(-20.0..=20.0),
                y: y + rng.gen_range(-4.0..=2.0),
                vx: rng.gen_range(-55.0..=55.0),
                vy: rng.gen_range(-32.0..=-8.0),
                size: rng.gen_range(5.0..=10.0),
                life: rng.gen_range(0.28..=0.52),
                max_life: 0.52,
                gravity: 60.0,
                sway: 0.0,
                phase: 0.0,
                rot: 0.0,
                vrot: 0.0,
                color: [0xdf, 0xed, 0xf8],
            });
        }
    }

    pub fn spawn_confetti(&mut self, x: f64, y: f64, count: usize, rng: &mut impl Rng) {
        const PALETTE: [[u8; 3]; 6] = [
            [0xff, 0x6b, 0x9d],
            [0xff, 0xd1, 0x66],
            [0x4a, 0xde, 0x80],
            [0x60, 0xa5, 0xfa],
            [0xc0, 0x84, 0xfc],
            [0xfb, 0x92, 0x3c],
        ];
        for _ in 0..count {
            let color = PALETTE[rng.gen_range(0..PALETTE.len())];
            self.push(Particle {
                kind: ParticleKind::Confetti,
                x: x + rng.gen_range(-20.0..=20.0),
                y: y + rng.gen_range(-16.0..=8.0),
                vx: rng.gen_range(-170.0..=170.0),
                vy: rng.gen_range(-260.0..=-110.0),
                size: rng.gen_range(6.0..=9.0),
                life: rng.gen_range(0.9..=1.7),
                max_life: 1.7,
                gravity: 340.0,
                sway: rng.gen_range(20.0..=45.0),
                phase: rng.gen::<f64>() * TAU,
                rot: rng.gen::<f64>() * TAU,
                vrot: rng.gen_range(-8.0..=8.0),
                color,
            });
        }
    }

    pub fn spawn_sparkle(&mut self, x: f64, y: f64, count: usize, rng: &mut impl Rng) {
        for _ in 0..count {
            self.push(Particle {
                kind: ParticleKind::Sparkle,
                x: x + rng.gen_range(-24.0..=24.0),
                y: y + rng.gen_range(-24.0..=24.0),
                vx: rng.gen_range(-15.0..=15.0),
                vy: rng.gen_range(-42.0..=-15.0),
                size: rng.gen_range(5.0..=9.0),
                life: rng.gen_range(0.35..=0.65),
                max_life: 0.65,
                gravity: -10.0,
                sway: 0.0,
                phase: 0.0,
                rot: 0.0,
                vrot: 0.0,
                color: [0xff, 0xf3, 0xb0],
            });
        }
    }

    pub fn spawn_zzz(&mut self, x: f64, y: f64) {
        self.push(Particle {
            kind: ParticleKind::Zzz,
            x,
            y,
            vx: 14.0,
            vy: -24.0,
            size: 10.0,
            life: 1.6,
            max_life: 1.6,
            gravity: -2.0,
            sway: 10.0,
            phase: 0.0,
            rot: 0.0,
            vrot: 0.0,
            color: [0x8f, 0xd6, 0xf2],
        });
    }
}
