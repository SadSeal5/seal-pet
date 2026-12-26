use rand::Rng;

use crate::pet::{Pet, SPRITE};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AmbientState {
    pub idle: f64,
    pub on_battery: bool,
    pub hour: u8,
}

impl Default for AmbientState {
    fn default() -> Self {
        Self {
            idle: 0.0,
            on_battery: false,
            hour: 12,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldHint {
    pub width: f64,
    pub has_ball: bool,
    pub ball_x: f64,
    pub has_active_undragged_fish: bool,
    pub follow_cursor: bool,
    pub mouse_x: f64,
}

impl Default for WorldHint {
    fn default() -> Self {
        Self {
            width: 800.0,
            has_ball: false,
            ball_x: 0.0,
            has_active_undragged_fish: false,
            follow_cursor: false,
            mouse_x: -999.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AiAction {
    Idle,
    Blink,
    Look,
    Slide,
    Yawn,
    Clap,
    Spin,
    Bubble,
    Balance,
    Happy,
    Sad,
    Annoyed,
    Chase,
    Follow,
    Sleep,
}

#[derive(Debug, Clone)]
pub struct UtilityAi {
    timer: f64,
}

impl Default for UtilityAi {
    fn default() -> Self {
        Self::new()
    }
}

impl UtilityAi {
    pub fn new() -> Self {
        Self { timer: 2.0 }
    }

    pub fn timer(&self) -> f64 {
        self.timer
    }

    pub fn update(&mut self, dt: f64, pet: &mut Pet, world: &WorldHint, ambient: &AmbientState) {
        let mut rng = rand::thread_rng();
        self.update_with_rng(dt, pet, world, ambient, &mut rng);
    }

    pub fn update_with_rng<R: Rng + ?Sized>(
        &mut self,
        dt: f64,
        pet: &mut Pet,
        world: &WorldHint,
        ambient: &AmbientState,
        rng: &mut R,
    ) {
        self.timer -= dt;
        if self.timer > 0.0 {
            return;
        }
        self.timer = rng.gen_range(1.5..=4.0);

        if pet.dragging || pet.busy || world.has_active_undragged_fish {
            return;
        }

        if ambient.idle > 600.0 && !pet.sleeping {
            pet.sleep();
            return;
        }

        if pet.sleeping {
            if pet.needs.energy > 88.0 {
                pet.wake();
            }
            return;
        }

        if pet.needs.energy < 16.0 {
            pet.sleep();
            return;
        }

        let options = Self::compute_weights(pet, world, ambient);
        let total: f64 = options.iter().map(|(_, w)| *w).sum();
        if total <= 0.0 {
            return;
        }

        let mut roll = rng.gen::<f64>() * total;
        let mut pick = AiAction::Idle;
        for (action, weight) in options {
            if weight <= 0.0 {
                continue;
            }
            roll -= weight;
            if roll <= 0.0 {
                pick = action;
                break;
            }
        }

        Self::run_action(pick, pet, world, rng);
    }

    pub fn compute_weights(
        pet: &Pet,
        world: &WorldHint,
        ambient: &AmbientState,
    ) -> [(AiAction, f64); 15] {
        let night = ambient.hour >= 22 || ambient.hour < 7;
        [
            (AiAction::Idle, 3.0),
            (AiAction::Blink, 2.0),
            (AiAction::Look, 2.5),
            (AiAction::Slide, 3.0),
            (
                AiAction::Yawn,
                (if pet.needs.energy < 55.0 { 3.0 } else { 0.4 }) + (if night { 2.5 } else { 0.0 }),
            ),
            (AiAction::Clap, 1.0),
            (AiAction::Spin, 0.8),
            (AiAction::Bubble, 1.0),
            (AiAction::Balance, 0.7),
            (
                AiAction::Happy,
                if pet.needs.happiness > 55.0 { 1.2 } else { 0.0 },
            ),
            (
                AiAction::Sad,
                if pet.needs.happiness < 30.0 { 5.0 } else { 0.0 },
            ),
            (
                AiAction::Annoyed,
                (if pet.needs.hunger < 25.0 { 4.0 } else { 0.0 })
                    + (if ambient.on_battery { 1.5 } else { 0.0 }),
            ),
            (AiAction::Chase, if world.has_ball { 2.0 } else { 0.0 }),
            (
                AiAction::Follow,
                if world.follow_cursor { 2.5 } else { 0.0 },
            ),
            (
                AiAction::Sleep,
                if night && pet.needs.energy < 45.0 {
                    2.0
                } else {
                    0.0
                },
            ),
        ]
    }

    pub fn run_action<R: Rng + ?Sized>(
        action: AiAction,
        pet: &mut Pet,
        world: &WorldHint,
        rng: &mut R,
    ) {
        let scale = pet.scale as f64;
        match action {
            AiAction::Idle => {}
            AiAction::Blink => pet.play("blink", true, false),
            AiAction::Look => {
                let dx = world.mouse_x - pet.center_x();
                pet.facing = if dx >= 0.0 { 1 } else { -1 };
                let clip = if dx >= 0.0 { "look_right" } else { "look_left" };
                pet.play(clip, true, false);
            }
            AiAction::Slide => {
                let margin = SPRITE * scale;
                let span = (world.width - margin * 2.0).max(1.0);
                pet.chase_ball = false;
                pet.target_x = Some((margin + rng.gen::<f64>() * span).round());
            }
            AiAction::Yawn => {
                if rng.gen::<f64>() < 0.18 {
                    pet.play("sneeze", true, false);
                } else {
                    pet.play("yawn", true, false);
                }
            }
            AiAction::Clap => {
                if rng.gen::<f64>() < 0.35 {
                    pet.play("wave", true, false);
                } else {
                    pet.play("clap", true, false);
                }
            }
            AiAction::Spin => {
                if rng.gen::<f64>() < 0.45 {
                    pet.play("roll", true, false);
                } else {
                    pet.play("spin", true, false);
                }
            }
            AiAction::Bubble => pet.play("bubble", true, false),
            AiAction::Balance => {
                pet.chase_ball = false;
                pet.play("balance_ball", true, false);
            }
            AiAction::Happy => {
                if rng.gen::<f64>() < 0.45 {
                    pet.play("dance", true, false);
                } else {
                    pet.play("happy", true, false);
                }
            }
            AiAction::Sad => pet.play("sad", false, false),
            AiAction::Annoyed => pet.play("annoyed", true, false),
            AiAction::Sleep => pet.sleep(),
            AiAction::Chase => {
                if world.has_ball {
                    pet.target_x = Some((world.ball_x - 12.0 * scale).round());
                    pet.chase_ball = true;
                }
            }
            AiAction::Follow => {
                if world.mouse_x >= 0.0 {
                    let dir = if world.mouse_x > pet.center_x() {
                        1.0
                    } else {
                        -1.0
                    };
                    let target = world.mouse_x - 40.0 * scale * dir;
                    pet.chase_ball = false;
                    let max_x = (world.width - SPRITE * scale).max(0.0);
                    pet.target_x = Some(target.clamp(0.0, max_x).round());
                }
            }
        }
    }
}
