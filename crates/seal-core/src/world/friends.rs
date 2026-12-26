use std::f64::consts::TAU;
use std::path::Path;

use rand::Rng;

use crate::atlas::{Animator, Atlas, AtlasClip, FrameRect};
use crate::pet::{Pet, SoundCue, VisualEvent};
use crate::CoreError;

pub const FRIEND_SPRITE: f64 = 32.0;
pub const DEFAULT_MAX_ALIVE: usize = 3;
pub const INITIAL_DELAY_MIN: f64 = 24.0;
pub const INITIAL_DELAY_MAX: f64 = 52.0;
pub const DEFAULT_MIN_DELAY: f64 = 55.0;
pub const DEFAULT_MAX_DELAY: f64 = 210.0;
pub const DEFAULT_NEAR_RADIUS: f64 = 105.0;
pub const PROXIMITY_HAPPINESS_GAIN: f64 = 1.0;
pub const PROXIMITY_HAPPINESS_RATE: f64 = 0.14;
pub const FRIEND_PET_COOLDOWN: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeciesConfig {
    pub speed: f64,
    pub scale: f64,
    pub hop: f64,
    pub weight: f64,
    pub float_y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FriendSpecies {
    Penguin,
    Otter,
    Seagull,
    Crab,
    Fish,
    Walrus,
    Narwhal,
    Jellyfish,
}

impl FriendSpecies {
    pub const ALL: [Self; 8] = [
        Self::Penguin,
        Self::Otter,
        Self::Seagull,
        Self::Crab,
        Self::Fish,
        Self::Walrus,
        Self::Narwhal,
        Self::Jellyfish,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Penguin => "penguin",
            Self::Otter => "otter",
            Self::Seagull => "seagull",
            Self::Crab => "crab",
            Self::Fish => "fish",
            Self::Walrus => "walrus",
            Self::Narwhal => "narwhal",
            Self::Jellyfish => "jellyfish",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Penguin => "Penguen Pingu",
            Self::Otter => "Su Samuru Fıstık",
            Self::Seagull => "Martı Rüzgar",
            Self::Crab => "Yengeç Kıskaç",
            Self::Fish => "Balık Mercan",
            Self::Walrus => "Mors Kaptan",
            Self::Narwhal => "Narval Buzkılıç",
            Self::Jellyfish => "Denizanası Jöle",
        }
    }

    pub const fn config(self) -> SpeciesConfig {
        match self {
            Self::Penguin => SpeciesConfig {
                speed: 48.0,
                scale: 3.0,
                hop: 2.8,
                weight: 3.0,
                float_y: 0.0,
            },
            Self::Otter => SpeciesConfig {
                speed: 62.0,
                scale: 3.0,
                hop: 1.5,
                weight: 2.2,
                float_y: 0.0,
            },
            Self::Seagull => SpeciesConfig {
                speed: 88.0,
                scale: 3.0,
                hop: 4.5,
                weight: 2.0,
                float_y: 0.0,
            },
            Self::Crab => SpeciesConfig {
                speed: 56.0,
                scale: 2.2,
                hop: 1.8,
                weight: 2.0,
                float_y: 0.0,
            },
            Self::Fish => SpeciesConfig {
                speed: 72.0,
                scale: 2.2,
                hop: 6.5,
                weight: 1.6,
                float_y: 12.0,
            },
            Self::Walrus => SpeciesConfig {
                speed: 40.0,
                scale: 3.2,
                hop: 1.8,
                weight: 2.0,
                float_y: 0.0,
            },
            Self::Narwhal => SpeciesConfig {
                speed: 66.0,
                scale: 3.0,
                hop: 5.5,
                weight: 1.8,
                float_y: 26.0,
            },
            Self::Jellyfish => SpeciesConfig {
                speed: 44.0,
                scale: 2.8,
                hop: 7.0,
                weight: 1.8,
                float_y: 36.0,
            },
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FriendsAtlas {
    pub atlas: Atlas,
}

impl FriendsAtlas {
    pub fn new(atlas: Atlas) -> Self {
        Self { atlas }
    }

    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        Ok(Self {
            atlas: Atlas::from_json(json)?,
        })
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, CoreError> {
        Ok(Self {
            atlas: Atlas::load(path)?,
        })
    }

    pub fn clip(&self, species: FriendSpecies, clip_name: &str) -> Option<&AtlasClip> {
        let key = format!("{}_{}", species.as_str(), clip_name);
        self.atlas.get(&key)
    }

    pub fn has_species(&self, species: FriendSpecies) -> bool {
        self.clip(species, "walk").is_some()
    }

    pub fn len(&self) -> usize {
        self.atlas.len()
    }

    pub fn is_empty(&self) -> bool {
        self.atlas.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FriendState {
    Enter,
    Idle,
    Play,
    Leave,
}

#[derive(Debug, Clone)]
pub struct Friend {
    pub species: FriendSpecies,
    pub scale: f64,
    pub w: f64,
    pub h: f64,
    pub x: f64,
    pub ground_y: f64,
    pub dir: i8,
    pub state: FriendState,
    pub timer: f64,
    pub bob: f64,
    pub phase: f64,
    pub target_x: Option<f64>,
    pub life: f64,
    pub max_life: f64,
    pub hop_boost: f64,
    pub emote_timer: f64,
    pub pet_cooldown: f64,
    pub greeted: bool,
    pub dead: bool,
    idle_anim: Option<Animator>,
    walk_anim: Option<Animator>,
}

impl Friend {
    pub fn new_with_rng(
        species: FriendSpecies,
        atlas: &FriendsAtlas,
        x: f64,
        ground_y: f64,
        dir: i8,
        rng: &mut impl Rng,
    ) -> Self {
        let cfg = species.config();
        let w = FRIEND_SPRITE * cfg.scale;
        let h = FRIEND_SPRITE * cfg.scale;

        let make_anim = |clip_name: &str| {
            let key = format!("{}_{}", species.as_str(), clip_name);
            atlas.atlas.get(&key).map(|clip| {
                let mut single = std::collections::BTreeMap::new();
                single.insert(clip_name.to_owned(), clip.clone());
                let mut anim = Animator::new(Atlas::new(single));
                anim.play(clip_name, true, false);
                anim
            })
        };

        Self {
            species,
            scale: cfg.scale,
            w,
            h,
            x,
            ground_y,
            dir: if dir >= 0 { 1 } else { -1 },
            state: FriendState::Enter,
            timer: 0.0,
            bob: 0.0,
            phase: rng.gen::<f64>() * TAU,
            target_x: None,
            life: 0.0,
            max_life: 65.0 + rng.gen::<f64>() * 65.0,
            hop_boost: 0.0,
            emote_timer: 0.0,
            pet_cooldown: 0.0,
            greeted: false,
            dead: false,
            idle_anim: make_anim("idle"),
            walk_anim: make_anim("walk"),
        }
    }

    pub fn center_x(&self) -> f64 {
        self.x + self.w / 2.0
    }

    pub fn y(&self) -> f64 {
        self.ground_y - self.h + 4.0 + self.bob - self.species.config().float_y
    }

    pub fn hit_test(&self, px: f64, py: f64) -> bool {
        let y0 = self.y();
        px >= self.x && px <= self.x + self.w && py >= y0 && py <= y0 + self.h
    }

    pub fn active_clip_name(&self) -> &'static str {
        if matches!(
            self.state,
            FriendState::Enter | FriendState::Leave | FriendState::Play
        ) {
            "walk"
        } else {
            "idle"
        }
    }

    pub fn frame_rect(&self) -> Option<FrameRect> {
        let anim = if self.active_clip_name() == "walk" {
            self.walk_anim.as_ref()
        } else {
            self.idle_anim.as_ref()
        };
        anim.and_then(Animator::frame_rect)
    }

    pub fn spot_near(&self, pet: Option<&Pet>, w: f64, rng: &mut impl Rng) -> f64 {
        let near = pet.map_or(w / 2.0, Pet::center_x);
        let gap = 130.0 + rng.gen::<f64>() * 90.0;
        let side = if self.dir >= 0 { 1.0 } else { -1.0 };
        let max_x = (w - self.w - 16.0).max(16.0);
        let mut tx = near + side * gap - self.w / 2.0;
        if tx < 16.0 || tx > max_x {
            tx = near - side * gap - self.w / 2.0;
        }
        tx.clamp(16.0, max_x)
    }

    pub fn update(&mut self, dt: f64, w: f64, pet: Option<&Pet>, rng: &mut impl Rng) {
        self.life += dt;
        self.timer -= dt;
        self.emote_timer = (self.emote_timer - dt).max(0.0);
        self.pet_cooldown = (self.pet_cooldown - dt).max(0.0);

        let cfg = self.species.config();
        let moving = matches!(
            self.state,
            FriendState::Enter | FriendState::Leave | FriendState::Play
        );
        self.phase += dt * if moving { 9.0 } else { 3.0 };
        let hop = self.phase.sin().abs() * (cfg.hop + self.hop_boost);
        self.bob = -hop;

        if moving {
            if let Some(anim) = &mut self.walk_anim {
                anim.update(dt);
            }
        } else if let Some(anim) = &mut self.idle_anim {
            anim.update(dt);
        }

        match self.state {
            FriendState::Enter => {
                if self.target_x.is_none() {
                    let tx = self.spot_near(pet, w, rng);
                    self.target_x = Some(tx);
                    self.timer = (tx - self.x).abs() / cfg.speed + 4.0;
                }
                let tx = self.target_x.unwrap_or(self.x);
                self.walk_to(dt, tx);
                if (self.x - tx).abs() < 6.0 || self.timer < 0.0 {
                    self.set_state(FriendState::Idle, 10.0 + rng.gen::<f64>() * 10.0);
                }
            }
            FriendState::Idle => {
                self.bob *= if cfg.float_y > 0.0 { 0.85 } else { 0.35 };
                self.hop_boost = 0.0;

                if let Some(pet) = pet {
                    let dist = (pet.center_x() - self.center_x()).abs();
                    self.dir = if pet.center_x() >= self.center_x() {
                        1
                    } else {
                        -1
                    };
                    if dist > 240.0 && self.timer > 2.5 {
                        let tx = self.spot_near(Some(pet), w, rng);
                        self.target_x = Some(tx);
                        let time = (tx - self.x).abs() / cfg.speed + 4.0;
                        self.set_state(FriendState::Enter, time);
                        return;
                    }
                    if dist < 230.0 && self.timer < 2.0 {
                        self.timer = 2.0 + rng.gen::<f64>() * 4.0;
                    }
                }

                if self.timer <= 0.0 || self.life > self.max_life {
                    self.leave(w);
                }
            }
            FriendState::Play => {
                if let Some(tx) = self.target_x {
                    self.walk_to(dt, tx);
                }
                if self.timer < 0.0 {
                    self.set_state(FriendState::Idle, 5.0 + rng.gen::<f64>() * 5.0);
                }
            }
            FriendState::Leave => {
                if let Some(tx) = self.target_x {
                    self.walk_to(dt, tx);
                }
                if self.x < -self.w - 20.0 || self.x > w + 20.0 {
                    self.dead = true;
                }
            }
        }
    }

    pub fn set_state(&mut self, state: FriendState, timer: f64) {
        self.state = state;
        self.timer = timer;
    }

    pub fn walk_to(&mut self, dt: f64, target_x: f64) {
        let dx = target_x - self.x;
        if dx.abs() > 2.0 {
            self.dir = if dx > 0.0 { 1 } else { -1 };
            self.x += f64::from(self.dir) * self.species.config().speed * dt;
        }
    }

    pub fn leave(&mut self, w: f64) {
        self.state = FriendState::Leave;
        self.dir = if self.center_x() < w / 2.0 { -1 } else { 1 };
        self.target_x = Some(if self.dir > 0 {
            w + 40.0
        } else {
            -self.w - 40.0
        });
    }
}

#[derive(Debug, Clone)]
pub struct FriendsManager {
    pub atlas: FriendsAtlas,
    pub list: Vec<Friend>,
    pub timer: f64,
    pub min_delay: f64,
    pub max_delay: f64,
    pub max_alive: usize,
}

impl FriendsManager {
    pub fn new(atlas: FriendsAtlas) -> Self {
        let mut rng = rand::thread_rng();
        Self::with_rng(atlas, &mut rng)
    }

    pub fn with_rng(atlas: FriendsAtlas, rng: &mut impl Rng) -> Self {
        Self {
            atlas,
            list: Vec::new(),
            timer: rng.gen_range(INITIAL_DELAY_MIN..=INITIAL_DELAY_MAX),
            min_delay: DEFAULT_MIN_DELAY,
            max_delay: DEFAULT_MAX_DELAY,
            max_alive: DEFAULT_MAX_ALIVE,
        }
    }

    pub fn spawn(
        &mut self,
        species: FriendSpecies,
        w: f64,
        h: f64,
        rng: &mut impl Rng,
    ) -> Option<&Friend> {
        if self.list.len() >= self.max_alive || !self.atlas.has_species(species) {
            return None;
        }
        let dir = if rng.gen::<bool>() { 1 } else { -1 };
        let cfg = species.config();
        let x = if dir > 0 {
            -FRIEND_SPRITE * cfg.scale - 10.0
        } else {
            w + 10.0
        };
        let friend = Friend::new_with_rng(species, &self.atlas, x, h - 4.0, dir, rng);
        self.list.push(friend);
        self.list.last()
    }

    /// Prefers spawning a species not currently on screen for variety.
    pub fn spawn_random(&mut self, w: f64, h: f64, rng: &mut impl Rng) -> Option<&Friend> {
        let present: Vec<FriendSpecies> = self.list.iter().map(|f| f.species).collect();
        let candidates: Vec<FriendSpecies> = FriendSpecies::ALL
            .into_iter()
            .filter(|s| self.atlas.has_species(*s) && !present.contains(s))
            .collect();
        let pool: &[FriendSpecies] = if candidates.is_empty() {
            &FriendSpecies::ALL
        } else {
            &candidates
        };
        let total: f64 = pool.iter().map(|species| species.config().weight).sum();
        let mut roll = rng.gen::<f64>() * total;
        for &species in pool {
            roll -= species.config().weight;
            if roll <= 0.0 {
                return self.spawn(species, w, h, rng);
            }
        }
        self.spawn(pool[0], w, h, rng)
    }

    pub fn hit_test(&self, px: f64, py: f64) -> bool {
        self.list.iter().any(|f| f.hit_test(px, py))
    }

    /// Pets/clicks a friend: triggers a happy bounce, hearts, and rewards!
    pub fn pet_friend(&mut self, px: f64, py: f64, pet: &mut Pet) -> Option<FriendSpecies> {
        let f = self.list.iter_mut().rev().find(|f| f.hit_test(px, py))?;
        let species = f.species;
        f.hop_boost = 9.0;
        f.emote_timer = 1.6;
        f.set_state(FriendState::Play, 1.5);
        f.target_x = Some(f.x);
        if f.pet_cooldown <= 0.0 {
            f.pet_cooldown = FRIEND_PET_COOLDOWN;
            pet.needs.happiness = (pet.needs.happiness + 4.0).min(100.0);
            pet.needs.love = (pet.needs.love + 1.5).min(100.0);
            pet.add_xp(1);
            pet.add_coins(1);
        }
        pet.emit_visual(VisualEvent::Hearts {
            x: f.center_x(),
            y: f.y() + 8.0,
            count: 3,
        });
        pet.push_sound(SoundCue::Happy);
        Some(species)
    }

    pub fn update(&mut self, dt: f64, w: f64, h: f64, pet: Option<&mut Pet>) {
        let mut rng = rand::thread_rng();
        self.update_with_rng(dt, w, h, pet, &mut rng);
    }

    pub fn update_with_rng(
        &mut self,
        dt: f64,
        w: f64,
        h: f64,
        pet: Option<&mut Pet>,
        rng: &mut impl Rng,
    ) {
        if self.list.len() < self.max_alive {
            self.timer -= dt;
            if self.timer <= 0.0 {
                self.spawn_random(w, h, rng);
                self.timer = rng.gen_range(self.min_delay..=self.max_delay);
            }
        }

        let mut greet_events: Vec<(f64, f64)> = Vec::new();
        let pet_center = pet.as_deref().map(Pet::center_x);
        for f in &mut self.list {
            f.update(dt, w, pet.as_deref(), rng);

            if let Some(pet_c) = pet_center {
                let dist = (pet_c - f.center_x()).abs();
                if f.state == FriendState::Idle && !f.greeted && dist < 240.0 {
                    f.greeted = true;
                    f.emote_timer = 1.8;
                    f.hop_boost = 6.0;
                    greet_events.push((f.center_x(), f.y() + 8.0));
                }
                if f.state == FriendState::Idle && dist < 170.0 && rng.gen::<f64>() < dt * 0.22 {
                    f.state = FriendState::Play;
                    f.timer = 2.2;
                    f.hop_boost = 4.5;
                    f.emote_timer = 1.2;
                    let side = if pet_c >= f.center_x() { 1.0 } else { -1.0 };
                    let mut tx = f.center_x() + side * 46.0 - f.w / 2.0;
                    if (tx + f.w / 2.0 - pet_c).abs() < 120.0 {
                        tx = pet_c - side * 120.0 - f.w / 2.0;
                    }
                    let max_x = (w - f.w - 16.0).max(16.0);
                    f.target_x = Some(tx.clamp(16.0, max_x));
                }
            }
        }

        self.list.retain(|f| !f.dead);

        if let Some(pet_mut) = pet {
            for (fx, fy) in greet_events {
                pet_mut.emit_visual(VisualEvent::Hearts {
                    x: fx,
                    y: fy,
                    count: 2,
                });
                if !pet_mut.busy && !pet_mut.sleeping && !pet_mut.dragging {
                    pet_mut.facing = if fx >= pet_mut.center_x() { 1 } else { -1 };
                    pet_mut.play("wave", true, false);
                }
            }
            self.apply_proximity_happiness(dt, pet_mut, rng);
        }
    }

    pub fn near_pet(&self, pet: &Pet, radius: f64) -> bool {
        self.list
            .iter()
            .any(|f| (pet.center_x() - f.center_x()).abs() < radius)
    }

    pub fn apply_proximity_happiness(&self, dt: f64, pet: &mut Pet, rng: &mut impl Rng) -> bool {
        if self.near_pet(pet, DEFAULT_NEAR_RADIUS)
            && !pet.busy
            && !pet.sleeping
            && rng.gen::<f64>() < dt * PROXIMITY_HAPPINESS_RATE
        {
            pet.play("happy", true, false);
            pet.needs.happiness = (pet.needs.happiness + PROXIMITY_HAPPINESS_GAIN).min(100.0);
            pet.emit_visual(VisualEvent::Hearts {
                x: pet.center_x(),
                y: pet.y + 10.0 * pet.scale as f64,
                count: 2,
            });
            true
        } else {
            false
        }
    }
}
