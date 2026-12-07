use std::f64::consts::TAU;

use rand::Rng;

use crate::pet::{Pet, SoundCue};

pub const DURATION: f64 = 20.0;
pub const FISH_SCALE: f64 = 3.0;
pub const BUBBLE_SCALE: f64 = 3.4;
pub const GRAVITY: f64 = 1250.0;
pub const MIN_SPAWN_INTERVAL: f64 = 0.22;
pub const CLICK_PAD: f64 = 8.0;
pub const POPUP_LIFE: f64 = 0.8;
pub const POPUP_RISE_SPEED: f64 = 42.0;

pub const FISH_BASE_W: f64 = 16.0;
pub const FISH_BASE_H: f64 = 12.0;
pub const BUBBLE_BASE_SIZE: f64 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MiniGameMode {
    FishCatch,
    BubblePop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MiniGameReward {
    pub mode: MiniGameMode,
    pub score: u32,
    pub best_combo: u32,
    pub coins: u64,
    pub xp: u64,
    pub happiness: u32,
    pub love: u32,
}

impl MiniGameReward {
    pub fn from_score(mode: MiniGameMode, score: u32, best_combo: u32) -> Self {
        Self {
            mode,
            score,
            best_combo,
            coins: u64::from(score),
            xp: u64::from(score.min(20)),
            happiness: score.min(15),
            love: (score / 3).min(5),
        }
    }

    pub fn apply_to(&self, pet: &mut Pet) {
        pet.add_coins(self.coins as i64);
        pet.add_xp(self.xp);
        pet.needs.happiness = (pet.needs.happiness + f64::from(self.happiness)).min(100.0);
        pet.needs.love = (pet.needs.love + f64::from(self.love)).min(100.0);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MiniGameItem {
    pub mode: MiniGameMode,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub w: f64,
    pub h: f64,
    pub scale: f64,
    pub rot: f64,
    pub sway: f64,
    pub phase: f64,
    pub born: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScorePopup {
    pub x: f64,
    pub y: f64,
    pub text: String,
    pub life: f64,
}

#[derive(Debug, Clone)]
pub struct MiniGame {
    pub active: bool,
    pub mode: MiniGameMode,
    pub time: f64,
    pub score: u32,
    pub combo: u32,
    pub best_combo: u32,
    pub items: Vec<MiniGameItem>,
    pub pops: Vec<ScorePopup>,
    pub spawn_timer: f64,
    pub w: f64,
    pub h: f64,
    sounds: Vec<SoundCue>,
}

impl Default for MiniGame {
    fn default() -> Self {
        Self::new()
    }
}

impl MiniGame {
    pub fn new() -> Self {
        Self {
            active: false,
            mode: MiniGameMode::FishCatch,
            time: 0.0,
            score: 0,
            combo: 0,
            best_combo: 0,
            items: Vec::new(),
            pops: Vec::new(),
            spawn_timer: 0.0,
            w: 0.0,
            h: 0.0,
            sounds: Vec::new(),
        }
    }

    pub fn base_spawn_interval(mode: MiniGameMode, time_remaining: f64) -> f64 {
        let progress = (1.0 - time_remaining / DURATION).clamp(0.0, 1.0);
        let base = match mode {
            MiniGameMode::FishCatch => 0.85,
            MiniGameMode::BubblePop => 0.55,
        };
        (base - progress * 0.35).max(MIN_SPAWN_INTERVAL)
    }

    pub fn pending_sounds(&self) -> &[SoundCue] {
        &self.sounds
    }

    pub fn drain_sounds(&mut self) -> Vec<SoundCue> {
        std::mem::take(&mut self.sounds)
    }

    pub fn start(&mut self, mode: MiniGameMode, w: f64, h: f64) -> bool {
        if self.active {
            return false;
        }
        self.active = true;
        self.mode = mode;
        self.time = DURATION;
        self.score = 0;
        self.combo = 0;
        self.best_combo = 0;
        self.items.clear();
        self.pops.clear();
        self.spawn_timer = 0.3;
        self.w = w;
        self.h = h;
        self.sounds.push(SoundCue::Blip);
        true
    }

    pub fn finish(&mut self) -> Option<MiniGameReward> {
        if !self.active {
            return None;
        }
        self.active = false;
        self.items.clear();
        self.pops.clear();
        self.sounds.push(SoundCue::Happy);
        Some(MiniGameReward::from_score(
            self.mode,
            self.score,
            self.best_combo,
        ))
    }

    pub fn spawn_with_rng(&mut self, rng: &mut impl Rng) {
        match self.mode {
            MiniGameMode::FishCatch => {
                let w = FISH_BASE_W * FISH_SCALE;
                let h = FISH_BASE_H * FISH_SCALE;
                let from_left = rng.gen::<bool>();
                let max_x = (self.w - w - 30.0).max(31.0);
                let x = rng.gen_range(30.0..=max_x);
                self.items.push(MiniGameItem {
                    mode: MiniGameMode::FishCatch,
                    x,
                    y: self.h - 4.0 - h,
                    vx: (if from_left { 1.0 } else { -1.0 }) * rng.gen_range(40.0..=130.0),
                    vy: -rng.gen_range(560.0..=780.0),
                    w,
                    h,
                    scale: FISH_SCALE,
                    rot: 0.0,
                    sway: 0.0,
                    phase: 0.0,
                    born: 0.0,
                });
            }
            MiniGameMode::BubblePop => {
                let scale = BUBBLE_SCALE * rng.gen_range(0.8..=1.35);
                let w = BUBBLE_BASE_SIZE * scale;
                let h = BUBBLE_BASE_SIZE * scale;
                let max_x = (self.w - w - 12.0).max(13.0);
                let x = rng.gen_range(12.0..=max_x);
                self.items.push(MiniGameItem {
                    mode: MiniGameMode::BubblePop,
                    x,
                    y: self.h + h,
                    vx: 0.0,
                    vy: -rng.gen_range(70.0..=135.0),
                    w,
                    h,
                    scale,
                    rot: 0.0,
                    sway: rng.gen_range(0.8..=2.2),
                    phase: rng.gen::<f64>() * TAU,
                    born: 0.0,
                });
            }
        }
    }

    pub fn update(&mut self, dt: f64, w: f64, h: f64) -> Option<MiniGameReward> {
        let mut rng = rand::thread_rng();
        self.update_with_rng(dt, w, h, &mut rng)
    }

    pub fn update_with_rng(
        &mut self,
        dt: f64,
        w: f64,
        h: f64,
        rng: &mut impl Rng,
    ) -> Option<MiniGameReward> {
        self.w = w;
        self.h = h;
        if !self.active {
            return None;
        }

        self.time -= dt;
        if self.time <= 0.0 {
            self.time = 0.0;
            return self.finish();
        }

        self.spawn_timer -= dt;
        if self.spawn_timer <= 0.0 {
            self.spawn_with_rng(rng);
            self.spawn_timer =
                Self::base_spawn_interval(self.mode, self.time) * rng.gen_range(0.75..=1.25);
        }

        let ground = h - 4.0;
        self.items.retain_mut(|it| match it.mode {
            MiniGameMode::FishCatch => {
                it.vy += GRAVITY * dt;
                it.x += it.vx * dt;
                it.y += it.vy * dt;
                it.rot = (it.vy / 900.0).clamp(-1.0, 1.0) * 0.5;
                let hit_ground = it.y + it.h > ground && it.vy > 0.0;
                let off_screen = it.x < -80.0 || it.x > w + 80.0;
                !hit_ground && !off_screen
            }
            MiniGameMode::BubblePop => {
                it.phase += dt * it.sway;
                it.x += it.phase.sin() * 26.0 * dt;
                it.y += it.vy * dt;
                it.born += dt;
                it.y + it.h >= -30.0
            }
        });

        self.pops.retain_mut(|p| {
            p.life -= dt;
            p.y -= POPUP_RISE_SPEED * dt;
            p.life > 0.0
        });

        None
    }

    pub fn click(&mut self, x: f64, y: f64) -> bool {
        if !self.active {
            return false;
        }

        for i in (0..self.items.len()).rev() {
            let it = &self.items[i];
            if x < it.x - CLICK_PAD
                || x > it.x + it.w + CLICK_PAD
                || y < it.y - CLICK_PAD
                || y > it.y + it.h + CLICK_PAD
            {
                continue;
            }

            let it = self.items.remove(i);
            self.score += 1;
            self.combo += 1;
            self.best_combo = self.best_combo.max(self.combo);
            self.pops.push(ScorePopup {
                x: it.x + it.w / 2.0,
                y: it.y,
                text: if self.combo > 2 {
                    format!("+1 x{}", self.combo)
                } else {
                    "+1".to_owned()
                },
                life: POPUP_LIFE,
            });
            self.sounds.push(SoundCue::Pop);
            return true;
        }

        self.combo = 0;
        false
    }
}
