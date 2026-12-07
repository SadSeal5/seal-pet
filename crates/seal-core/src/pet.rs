use std::collections::{BTreeMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::atlas::{Animator, Atlas};
use crate::shop::Slot;

pub const SPRITE: f64 = 48.0;
pub const FEET: f64 = 44.0;
pub const GRAVITY: f64 = 1900.0;
pub const WALK_SPEED: f64 = 84.0;
pub const PET_COOLDOWN: f64 = 2.0;
pub const WASH_COOLDOWN: f64 = 20.0;
pub const MAX_OFFLINE_DECAY_SECS: f64 = 3600.0;

fn clamp_bounds(v: f64, min: f64, max: f64) -> f64 {
    if max < min {
        min
    } else {
        v.clamp(min, max)
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SoundCue {
    Blip,
    Happy,
    Thud,
    Eat,
    Pop,
    Sad,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Needs {
    pub hunger: f64,
    pub happiness: f64,
    pub energy: f64,
    pub clean: f64,
    pub love: f64,
}

impl Default for Needs {
    fn default() -> Self {
        Self {
            hunger: 82.0,
            happiness: 78.0,
            energy: 85.0,
            clean: 92.0,
            love: 8.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PetSettings {
    pub top: bool,
    pub sound: bool,
    pub follow: bool,
}

impl Default for PetSettings {
    fn default() -> Self {
        Self {
            top: true,
            sound: true,
            follow: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DecorPlacement {
    pub id: String,
    pub x: f64,
}

impl Default for DecorPlacement {
    fn default() -> Self {
        Self {
            id: String::new(),
            x: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SaveData {
    pub name: String,
    pub needs: Needs,
    pub xp: i64,
    pub scale: i32,
    pub x: f64,
    pub coins: i64,
    pub owned: Vec<String>,
    pub equipped: BTreeMap<Slot, String>,
    pub decor: Vec<DecorPlacement>,
    pub settings: PetSettings,
    pub last_seen: Option<u64>,
}

impl Default for SaveData {
    fn default() -> Self {
        Self {
            name: "Buz".to_owned(),
            needs: Needs::default(),
            xp: 0,
            scale: 3,
            x: 260.0,
            coins: 30,
            owned: Vec::new(),
            equipped: BTreeMap::new(),
            decor: Vec::new(),
            settings: PetSettings::default(),
            last_seen: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Pet {
    pub anim: Animator,
    pub scale: u32,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub facing: i8,

    pub state: String,
    pub busy: bool,
    pub dragging: bool,
    pub sleeping: bool,
    pub on_ground: bool,
    pub target_x: Option<f64>,
    pub chase_ball: bool,
    pub thrown: bool,
    pub max_y: f64,

    pub pet_cooldown: f64,
    pub wash_cooldown: f64,

    pub needs: Needs,
    pub xp: u64,
    pub name: String,
    pub settings: PetSettings,

    pub coins: u64,
    pub owned: Vec<String>,
    pub equipped: BTreeMap<Slot, String>,
    pub decor: Vec<DecorPlacement>,

    grab_dx: f64,
    grab_dy: f64,
    sounds: Vec<SoundCue>,
}

impl Pet {
    pub fn new(atlas: Atlas) -> Self {
        Self::from_animator(Animator::new(atlas))
    }

    pub fn from_animator(anim: Animator) -> Self {
        let mut pet = Self {
            anim,
            scale: 3,
            x: 260.0,
            y: 0.0,
            vx: 0.0,
            vy: 0.0,
            facing: 1,
            state: String::new(),
            busy: false,
            dragging: false,
            sleeping: false,
            on_ground: true,
            target_x: None,
            chase_ball: false,
            thrown: false,
            max_y: 0.0,
            pet_cooldown: 0.0,
            wash_cooldown: 0.0,
            needs: Needs::default(),
            xp: 0,
            name: "Buz".to_owned(),
            settings: PetSettings::default(),
            coins: 30,
            owned: Vec::new(),
            equipped: BTreeMap::new(),
            decor: Vec::new(),
            grab_dx: 0.0,
            grab_dy: 0.0,
            sounds: Vec::new(),
        };
        pet.play("idle", false, true);
        pet
    }

    pub fn level(&self) -> u64 {
        self.xp / 25 + 1
    }

    pub fn box_w(&self) -> f64 {
        SPRITE * self.scale as f64
    }

    pub fn center_x(&self) -> f64 {
        self.x + (SPRITE / 2.0) * self.scale as f64
    }

    pub fn set_scale(&mut self, scale: i32) {
        self.scale = scale.clamp(2, 5) as u32;
    }

    pub fn pending_sounds(&self) -> &[SoundCue] {
        &self.sounds
    }

    pub fn drain_sounds(&mut self) -> Vec<SoundCue> {
        std::mem::take(&mut self.sounds)
    }

    pub fn play(&mut self, name: &str, once: bool, force: bool) {
        let clip_name = if self.anim.has_clip(name) {
            name
        } else {
            "idle"
        };
        if self.state == clip_name && !force {
            return;
        }
        self.state.clear();
        self.state.push_str(clip_name);
        self.busy = once;
        self.anim.play(clip_name, force, once);
    }

    fn on_clip_end(&mut self) {
        self.busy = false;
        let base = self.base_clip();
        self.state.clear();
        self.play(base, false, true);
    }

    pub fn base_clip(&self) -> &'static str {
        if self.sleeping {
            "sleep"
        } else if !self.on_ground {
            "fall"
        } else if self.needs.happiness < 22.0 {
            "sad"
        } else {
            "idle"
        }
    }

    pub fn update(&mut self, dt: f64, w: f64, h: f64) {
        let s = self.scale as f64;
        let max_y = h - 4.0 - FEET * s;
        let max_x = w - SPRITE * s;
        self.max_y = max_y;

        self.pet_cooldown = (self.pet_cooldown - dt).max(0.0);
        self.wash_cooldown = (self.wash_cooldown - dt).max(0.0);

        if !self.dragging {
            if let Some(tx) = self.target_x {
                self.target_x = if tx.is_finite() {
                    Some(clamp_bounds(tx, 0.0, max_x))
                } else {
                    None
                };
            }

            let walking =
                self.target_x.is_some() && !self.busy && self.y >= max_y - 1.0 && !self.sleeping;

            if walking {
                let tx = self.target_x.unwrap_or(self.x);
                let dx = tx - self.x;
                if dx.abs() < 3.0 {
                    self.target_x = None;
                    self.vx = 0.0;
                    if self.chase_ball {
                        self.chase_ball = false;
                        self.play("balance_ball", true, false);
                    } else {
                        let base = self.base_clip();
                        self.play(base, false, true);
                    }
                } else {
                    self.facing = if dx > 0.0 { 1 } else { -1 };
                    self.x = clamp_bounds(self.x + dx.signum() * WALK_SPEED * dt, 0.0, max_x);

                    if (dx > 0.0 && self.x >= max_x) || (dx < 0.0 && self.x <= 0.0) {
                        self.target_x = None;
                        self.vx = 0.0;
                        self.chase_ball = false;
                        let base = self.base_clip();
                        self.play(base, false, true);
                    } else {
                        self.play("slide", false, false);
                    }
                }
            } else {
                self.vy += GRAVITY * dt;
                self.x += self.vx * dt;
                self.y += self.vy * dt;
            }

            if self.y > max_y {
                let impact = self.vy;
                self.y = max_y;
                if impact > 340.0 {
                    self.vy = -impact * 0.3;
                    self.vx *= 0.7;
                    self.sounds.push(SoundCue::Thud);
                    if self.thrown && impact > 470.0 {
                        self.thrown = false;
                        self.play("dizzy", true, false);
                    } else {
                        self.play("land", true, false);
                    }
                } else {
                    self.vy = 0.0;
                    if self.state == "fall" {
                        let base = self.base_clip();
                        self.play(base, false, true);
                    }
                    self.vx *= 0.02_f64.powf(dt);
                    if self.vx.abs() < 5.0 {
                        self.vx = 0.0;
                    }
                }
            }

            if self.x < 0.0 {
                self.x = 0.0;
                self.vx = self.vx.abs() * 0.4;
            } else if self.x > max_x {
                self.x = max_x.max(0.0);
                self.vx = -self.vx.abs() * 0.4;
            }
        }

        self.on_ground = !self.dragging && self.y >= max_y - 1.0;

        if !self.on_ground
            && !self.dragging
            && self.vy > 90.0
            && self.state != "fall"
            && self.state != "land"
            && self.state != "jump"
        {
            self.play("fall", false, true);
        }

        self.tick_needs(dt);
        if self.anim.update(dt) {
            self.on_clip_end();
        }
    }

    pub fn tick_needs(&mut self, dt: f64) {
        if self.sleeping {
            self.needs.energy = (self.needs.energy + dt * 1.4).min(100.0);
            self.needs.hunger = (self.needs.hunger - dt * 0.012).max(0.0);
        } else {
            self.needs.energy = (self.needs.energy - dt * 0.05).max(0.0);
            self.needs.hunger = (self.needs.hunger - dt * 0.04).max(0.0);
            self.needs.happiness = (self.needs.happiness - dt * 0.022).max(0.0);
            self.needs.clean = (self.needs.clean - dt * 0.008).max(0.0);
            if self.needs.clean < 25.0 {
                self.needs.happiness = (self.needs.happiness - dt * 0.02).max(0.0);
            }
        }
        if !self.sleeping && self.needs.energy <= 0.5 {
            self.sleep();
        }
    }

    pub fn pet_it(&mut self) {
        if self.sleeping {
            self.wake();
        }
        self.needs.happiness = (self.needs.happiness + 9.0).min(100.0);
        self.needs.love = (self.needs.love + 3.0).min(100.0);
        if self.pet_cooldown <= 0.0 {
            self.pet_cooldown = PET_COOLDOWN;
            self.add_xp(2);
            self.add_coins(1);
        }
        self.play("hearts", true, false);
        self.sounds.push(SoundCue::Happy);
    }

    pub fn eat_fish(&mut self) {
        if self.sleeping {
            self.wake();
        }
        self.needs.hunger = (self.needs.hunger + 32.0).min(100.0);
        self.needs.happiness = (self.needs.happiness + 4.0).min(100.0);
        self.needs.love = (self.needs.love + 1.0).min(100.0);
        self.add_xp(3);
        self.add_coins(2);
        self.play("eat", true, false);
        self.sounds.push(SoundCue::Eat);
    }

    pub fn celebrate(&mut self) {
        self.add_xp(1);
        self.play("celebrate", true, false);
        self.sounds.push(SoundCue::Happy);
    }

    pub fn wash(&mut self) -> bool {
        if self.sleeping {
            self.wake();
        }
        if self.wash_cooldown > 0.0 {
            return false;
        }
        self.wash_cooldown = WASH_COOLDOWN;
        self.needs.clean = 100.0;
        self.needs.happiness = (self.needs.happiness + 3.0).min(100.0);
        self.add_xp(1);
        self.play("bubble", true, false);
        self.sounds.push(SoundCue::Pop);
        true
    }

    pub fn sleep(&mut self) {
        if self.sleeping {
            return;
        }
        self.sleeping = true;
        self.target_x = None;
        self.chase_ball = false;
        self.vx = 0.0;
        self.play("sleep", false, true);
    }

    pub fn wake(&mut self) {
        if !self.sleeping {
            return;
        }
        self.sleeping = false;
        self.play("wake", true, false);
    }

    pub fn add_xp(&mut self, n: u64) {
        self.xp = self.xp.saturating_add(n);
    }

    pub fn add_coins(&mut self, n: i64) {
        self.coins = self.coins.saturating_add_signed(n);
    }

    pub fn owns(&self, id: &str) -> bool {
        self.owned.iter().any(|owned_id| owned_id == id)
    }

    pub fn buy(&mut self, id: &str, price: u64) -> bool {
        if self.owns(id) || self.coins < price {
            return false;
        }
        self.coins -= price;
        self.owned.push(id.to_owned());
        self.sounds.push(SoundCue::Happy);
        true
    }

    /// Equips an owned accessory or unequips it if already equipped in `slot`.
    /// Returns `true` when equipped, `false` when unequipped or unowned.
    pub fn toggle_equip(&mut self, id: &str, slot: Slot) -> bool {
        if !self.owns(id) {
            return false;
        }
        if self.equipped.get(&slot).is_some_and(|eq| eq == id) {
            self.equipped.remove(&slot);
            self.sounds.push(SoundCue::Blip);
            return false;
        }
        self.equipped.insert(slot, id.to_owned());
        self.sounds.push(SoundCue::Blip);
        true
    }

    pub fn start_drag(&mut self, mx: f64, my: f64) {
        self.dragging = true;
        self.grab_dx = mx - self.x;
        self.grab_dy = my - self.y;
        self.target_x = None;
        self.chase_ball = false;
        self.thrown = false;
        self.vx = 0.0;
        self.vy = 0.0;
        if self.sleeping {
            self.wake();
        }
        self.play("dangle", false, true);
    }

    pub fn drag_to(&mut self, mx: f64, my: f64, w: f64, h: f64) {
        let s = self.scale as f64;
        self.x = clamp_bounds(mx - self.grab_dx, -10.0, w - SPRITE * s + 10.0);
        self.y = clamp_bounds(my - self.grab_dy, -24.0, h - 4.0 - FEET * s);
    }

    pub fn end_drag(&mut self, vx: f64, vy: f64) {
        self.dragging = false;
        self.vx = if vx.is_finite() {
            vx.clamp(-1500.0, 1500.0)
        } else {
            0.0
        };
        self.vy = if vy.is_finite() {
            vy.clamp(-1500.0, 1500.0)
        } else {
            0.0
        };
        self.thrown = self.vx.hypot(self.vy) > 600.0;
        self.play("fall", false, true);
    }

    pub fn hit_test(&self, px: f64, py: f64) -> bool {
        let s = self.scale as f64;
        let x0 = self.x + 2.0 * s;
        let y0 = self.y + 7.0 * s;
        px >= x0 && px <= x0 + 44.0 * s && py >= y0 && py <= y0 + 37.0 * s
    }

    pub fn serialize(&self) -> SaveData {
        self.serialize_at(now_unix_ms())
    }

    pub fn serialize_at(&self, now_ms: u64) -> SaveData {
        SaveData {
            name: self.name.clone(),
            needs: self.needs.clone(),
            xp: self.xp as i64,
            scale: self.scale as i32,
            x: self.x.round(),
            coins: self.coins as i64,
            owned: self.owned.clone(),
            equipped: self.equipped.clone(),
            decor: self
                .decor
                .iter()
                .map(|d| DecorPlacement {
                    id: d.id.clone(),
                    x: d.x.round(),
                })
                .collect(),
            settings: self.settings.clone(),
            last_seen: Some(now_ms),
        }
    }

    pub fn apply(&mut self, data: &SaveData) {
        self.apply_at(data, now_unix_ms());
    }

    pub fn apply_at(&mut self, data: &SaveData, now_ms: u64) {
        self.set_sanitized_name(&data.name);

        let pairs = [
            (&mut self.needs.hunger, data.needs.hunger),
            (&mut self.needs.happiness, data.needs.happiness),
            (&mut self.needs.energy, data.needs.energy),
            (&mut self.needs.clean, data.needs.clean),
            (&mut self.needs.love, data.needs.love),
        ];
        for (dst, src) in pairs {
            if src.is_finite() {
                *dst = src.clamp(0.0, 100.0);
            }
        }

        self.xp = data.xp.max(0) as u64;
        self.scale = data.scale.clamp(2, 5) as u32;
        if data.x.is_finite() {
            self.x = data.x;
        }
        self.coins = data.coins.max(0) as u64;

        let mut seen = HashSet::new();
        self.owned = data
            .owned
            .iter()
            .filter(|id| seen.insert(id.as_str()))
            .cloned()
            .collect();

        self.equipped.clear();
        for (slot, id) in &data.equipped {
            if self.owns(id) {
                self.equipped.insert(*slot, id.clone());
            }
        }

        self.settings = data.settings.clone();
        self.decor = data
            .decor
            .iter()
            .map(|d| DecorPlacement {
                id: d.id.clone(),
                x: if d.x.is_finite() { d.x } else { 0.0 },
            })
            .collect();

        self.apply_offline_since(data.last_seen.map(|v| v as f64), now_ms);
    }

    pub fn apply_json(&mut self, value: &Value) {
        self.apply_json_at(value, now_unix_ms());
    }

    pub fn apply_json_at(&mut self, value: &Value, now_ms: u64) {
        let Some(obj) = value.as_object() else {
            return;
        };

        if let Some(name) = obj.get("name").and_then(Value::as_str) {
            self.set_sanitized_name(name);
        }

        if let Some(needs) = obj.get("needs").and_then(Value::as_object) {
            let fields = [
                ("hunger", &mut self.needs.hunger),
                ("happiness", &mut self.needs.happiness),
                ("energy", &mut self.needs.energy),
                ("clean", &mut self.needs.clean),
                ("love", &mut self.needs.love),
            ];
            for (key, dst) in fields {
                if let Some(v) = needs
                    .get(key)
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite())
                {
                    *dst = v.clamp(0.0, 100.0);
                }
            }
        }

        if let Some(xp) = obj
            .get("xp")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
        {
            self.xp = xp.floor().max(0.0) as u64;
        }

        if let Some(scale) = obj
            .get("scale")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
        {
            self.scale = scale.round().clamp(2.0, 5.0) as u32;
        }

        if let Some(x) = obj
            .get("x")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
        {
            self.x = x;
        }

        if let Some(coins) = obj
            .get("coins")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
        {
            self.coins = coins.floor().max(0.0) as u64;
        }

        if let Some(owned) = obj.get("owned").and_then(Value::as_array) {
            let mut seen = HashSet::new();
            self.owned = owned
                .iter()
                .filter_map(Value::as_str)
                .filter(|id| seen.insert(*id))
                .map(str::to_owned)
                .collect();
        }

        if let Some(equipped) = obj.get("equipped").and_then(Value::as_object) {
            self.equipped.clear();
            for (slot_key, id_val) in equipped {
                let Some(id) = id_val.as_str() else {
                    continue;
                };
                if !self.owns(id) {
                    continue;
                }
                if let Ok(slot) = serde_json::from_value::<Slot>(Value::String(slot_key.clone())) {
                    self.equipped.insert(slot, id.to_owned());
                }
            }
        }

        if let Some(settings) = obj.get("settings").and_then(Value::as_object) {
            if let Some(top) = settings.get("top").and_then(Value::as_bool) {
                self.settings.top = top;
            }
            if let Some(sound) = settings.get("sound").and_then(Value::as_bool) {
                self.settings.sound = sound;
            }
            if let Some(follow) = settings.get("follow").and_then(Value::as_bool) {
                self.settings.follow = follow;
            }
        }

        if let Some(decor) = obj.get("decor").and_then(Value::as_array) {
            self.decor = decor
                .iter()
                .filter_map(|item| {
                    let map = item.as_object()?;
                    let id = map.get("id")?.as_str()?.to_owned();
                    let x = map
                        .get("x")
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite())
                        .unwrap_or(0.0);
                    Some(DecorPlacement { id, x })
                })
                .collect();
        }

        self.apply_offline_since(obj.get("lastSeen").and_then(Value::as_f64), now_ms);
    }

    fn set_sanitized_name(&mut self, raw: &str) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            self.name = trimmed.chars().take(24).collect();
        }
    }

    fn apply_offline_since(&mut self, last_seen_ms: Option<f64>, now_ms: u64) {
        let last_seen = last_seen_ms
            .filter(|v| v.is_finite())
            .unwrap_or(now_ms as f64);
        let elapsed = ((now_ms as f64 - last_seen) / 1000.0).clamp(0.0, MAX_OFFLINE_DECAY_SECS);
        self.needs.hunger = (self.needs.hunger - elapsed * 0.02).max(0.0);
        self.needs.energy = (self.needs.energy - elapsed * 0.02).max(0.0);
        self.needs.happiness = (self.needs.happiness - elapsed * 0.012).max(0.0);
        self.needs.clean = (self.needs.clean - elapsed * 0.005).max(0.0);
    }
}
