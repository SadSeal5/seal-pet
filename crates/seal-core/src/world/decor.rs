use std::collections::HashSet;
use std::f64::consts::TAU;

use rand::Rng;

use crate::pet::{DecorPlacement, Pet};
use crate::shop::ShopCatalog;

pub const DECOR_SPRITE: f64 = 48.0;
pub const DECOR_GROUND_ROW: f64 = 47.0;
pub const DECOR_SCALE: f64 = 3.0;
pub const BUNTING_ID: &str = "bunting";
pub const BUNTING_Y: f64 = 18.0;
pub const BUNTING_SCALE: f64 = 4.0;
pub const DECOR_HIT_PAD: f64 = 6.0;

#[derive(Debug, Clone, PartialEq)]
pub struct DecorEntity {
    pub id: String,
    pub x: f64,
    pub scale: f64,
    pub dragging: bool,
    pub bob: f64,
    pub phase: f64,
    grab_dx: f64,
}

impl DecorEntity {
    pub fn new(id: impl Into<String>, x: f64, phase: f64) -> Self {
        Self {
            id: id.into(),
            x,
            scale: DECOR_SCALE,
            dragging: false,
            bob: 0.0,
            phase,
            grab_dx: 0.0,
        }
    }

    pub fn is_bunting(&self) -> bool {
        self.id == BUNTING_ID
    }

    pub fn w(&self) -> f64 {
        DECOR_SPRITE * self.scale
    }

    pub fn h(&self) -> f64 {
        DECOR_SPRITE * self.scale
    }

    pub fn center_x(&self) -> f64 {
        self.x + self.w() / 2.0
    }

    pub fn y(&self, ground_y: f64) -> f64 {
        if self.is_bunting() {
            BUNTING_Y
        } else {
            ground_y - DECOR_GROUND_ROW * self.scale + self.bob
        }
    }

    pub fn bunting_tile_size() -> f64 {
        DECOR_SPRITE * BUNTING_SCALE
    }

    pub fn bunting_tiles(&self, w: f64) -> Vec<(f64, f64, f64)> {
        if !self.is_bunting() {
            return Vec::new();
        }
        let tile = Self::bunting_tile_size();
        let mut tiles = Vec::new();
        let mut x = 0.0;
        while x < w + tile {
            tiles.push((x.round(), BUNTING_Y, tile));
            x += tile;
        }
        tiles
    }

    pub fn hit_test(&self, px: f64, py: f64, ground_y: f64) -> bool {
        if self.is_bunting() {
            return false;
        }
        let y = ground_y - DECOR_GROUND_ROW * self.scale;
        px >= self.x - DECOR_HIT_PAD
            && px <= self.x + self.w() + DECOR_HIT_PAD
            && py >= y - DECOR_HIT_PAD
            && py <= y + self.h() + DECOR_HIT_PAD
    }

    pub fn start_drag(&mut self, pointer_x: f64) {
        self.dragging = true;
        self.grab_dx = pointer_x - self.x;
    }

    pub fn drag_to(&mut self, pointer_x: f64, w: f64) {
        let max_x = (w - self.w()).max(0.0);
        self.x = (pointer_x - self.grab_dx).clamp(0.0, max_x);
    }

    pub fn end_drag(&mut self) {
        self.dragging = false;
    }
}

#[derive(Debug, Clone, Default)]
pub struct DecorManager {
    known_ids: Option<HashSet<String>>,
    pub list: Vec<DecorEntity>,
    pub ground_y: f64,
    pub w: f64,
}

impl DecorManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_catalog(catalog: &ShopCatalog) -> Self {
        let known_ids = catalog.decor.iter().map(|d| d.id.clone()).collect();
        Self {
            known_ids: Some(known_ids),
            list: Vec::new(),
            ground_y: 0.0,
            w: 0.0,
        }
    }

    fn is_known(&self, id: &str) -> bool {
        !id.is_empty() && self.known_ids.as_ref().is_none_or(|ids| ids.contains(id))
    }

    pub fn has(&self, id: &str) -> bool {
        self.list.iter().any(|d| d.id == id)
    }

    pub fn get(&self, id: &str) -> Option<&DecorEntity> {
        self.list.iter().find(|d| d.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut DecorEntity> {
        self.list.iter_mut().find(|d| d.id == id)
    }

    pub fn add_at(&mut self, id: &str, x: f64, w: f64, phase: f64) -> Option<&DecorEntity> {
        if !self.is_known(id) || self.has(id) {
            return None;
        }
        let max_x = (w - DECOR_SPRITE * DECOR_SCALE).max(0.0);
        let px = if x.is_finite() {
            x.clamp(0.0, max_x)
        } else {
            0.0
        };
        self.list.push(DecorEntity::new(id, px, phase));
        self.list.last()
    }

    pub fn add(
        &mut self,
        id: &str,
        x: Option<f64>,
        w: f64,
        rng: &mut impl Rng,
    ) -> Option<&DecorEntity> {
        let max_x = (w - DECOR_SPRITE * DECOR_SCALE).max(0.0);
        let px = x.unwrap_or_else(|| rng.gen::<f64>() * max_x.max(1.0));
        let phase = rng.gen::<f64>() * TAU;
        self.add_at(id, px, w, phase)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let Some(idx) = self.list.iter().position(|d| d.id == id) else {
            return false;
        };
        self.list.remove(idx);
        true
    }

    pub fn toggle(&mut self, id: &str, w: f64, rng: &mut impl Rng) -> bool {
        if self.has(id) {
            self.remove(id);
            false
        } else {
            self.add(id, None, w, rng).is_some()
        }
    }

    pub fn update(&mut self, dt: f64, w: f64, h: f64) {
        self.w = w;
        self.ground_y = h - 4.0;
        for d in &mut self.list {
            if d.dragging {
                continue;
            }
            let max_x = (w - d.w()).max(0.0);
            d.x = d.x.clamp(0.0, max_x);
            d.phase += dt;
            d.bob = if d.is_bunting() {
                0.0
            } else {
                (d.phase * 1.2).sin() * 0.6
            };
        }
    }

    pub fn hit_test_index(&self, px: f64, py: f64, h: f64) -> Option<usize> {
        let ground_y = h - 4.0;
        self.list
            .iter()
            .enumerate()
            .rev()
            .find(|(_, d)| d.hit_test(px, py, ground_y))
            .map(|(idx, _)| idx)
    }

    pub fn hit_test(&self, px: f64, py: f64, h: f64) -> Option<&DecorEntity> {
        self.hit_test_index(px, py, h).map(|i| &self.list[i])
    }

    pub fn hit_test_mut(&mut self, px: f64, py: f64, h: f64) -> Option<&mut DecorEntity> {
        let idx = self.hit_test_index(px, py, h)?;
        Some(&mut self.list[idx])
    }

    pub fn serialize(&self) -> Vec<DecorPlacement> {
        self.list
            .iter()
            .map(|d| DecorPlacement {
                id: d.id.clone(),
                x: d.x.round(),
            })
            .collect()
    }

    pub fn sync_from_pet(&mut self, pet: &Pet, w: f64) {
        self.list.clear();
        for item in &pet.decor {
            let _ = self.add_at(&item.id, item.x, w, 0.0);
        }
    }

    pub fn write_to_pet(&self, pet: &mut Pet) {
        pet.decor = self.serialize();
    }
}
