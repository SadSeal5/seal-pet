use std::time::{Duration, Instant};

use seal_core::world::{DecorManager, MiniGame, MiniGameReward, Toy};
use seal_core::Pet;

use crate::interaction::{
    over_entity, should_be_interactive, DragTarget, InteractiveTracker, VelocityTracker,
};
use crate::ui::UiState;

pub const DOUBLE_CLICK_WINDOW: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LeftDownOutcome {
    pub started_pet_drag: bool,
    pub celebrated: bool,
    pub hit_minigame: bool,
    pub consumed_by_ui: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LeftUpOutcome {
    pub save_needed: bool,
    pub pet_drag_ended: bool,
    pub petted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscapeOutcome {
    None,
    ClosedMinigame(MiniGameReward),
    ClosedPanel,
}

#[derive(Debug, Default)]
pub struct InputController {
    pub mouse_x: f64,
    pub mouse_y: f64,
    pub drag: Option<DragTarget>,
    pub velocity: VelocityTracker,
    pub interactive: InteractiveTracker,
    last_click: Option<(Instant, f64, f64)>,
}

impl InputController {
    pub fn new() -> Self {
        Self {
            mouse_x: -999.0,
            mouse_y: -999.0,
            drag: None,
            velocity: VelocityTracker::default(),
            interactive: InteractiveTracker::new(),
            last_click: None,
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_interactive(
        &mut self,
        height: f64,
        pet: &Pet,
        ball: Option<&Toy>,
        fish: Option<&Toy>,
        decor: &DecorManager,
        minigame: &MiniGame,
        ui: &UiState,
    ) -> Option<bool> {
        let over = over_entity(self.mouse_x, self.mouse_y, height, pet, ball, fish, decor);
        let ui_hit = ui.contains(self.mouse_x, self.mouse_y);
        let next = should_be_interactive(self.drag.is_some(), minigame.active, ui_hit, over);
        self.interactive.update(next)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn cursor_moved(
        &mut self,
        x: f64,
        y: f64,
        now: Instant,
        width: f64,
        height: f64,
        pet: &mut Pet,
        decor: &mut DecorManager,
        ball: &mut Option<Toy>,
        fish: &mut Option<Toy>,
        minigame: &MiniGame,
        ui: &UiState,
    ) -> Option<bool> {
        self.mouse_x = x;
        self.mouse_y = y;

        if let Some(drag) = &mut self.drag {
            match drag {
                DragTarget::Pet {
                    start_x,
                    start_y,
                    moved,
                } => {
                    pet.drag_to(x, y, width, height);
                    if (x - *start_x).hypot(y - *start_y) > 6.0 {
                        *moved = true;
                    }
                }
                DragTarget::Decor { id } => {
                    if let Some(item) = decor.get_mut(id) {
                        item.drag_to(x, width);
                    }
                }
                DragTarget::Ball { dx, dy } => {
                    if let Some(b) = ball {
                        b.x = x - *dx;
                        b.y = y - *dy;
                    }
                }
                DragTarget::Fish { dx, dy } => {
                    if let Some(f) = fish {
                        f.x = x - *dx;
                        f.y = y - *dy;
                    }
                }
            }
            self.velocity.push(now, x, y);
        }

        self.update_interactive(
            height,
            pet,
            ball.as_ref(),
            fish.as_ref(),
            decor,
            minigame,
            ui,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_left_down(
        &mut self,
        now: Instant,
        height: f64,
        pet: &mut Pet,
        decor: &mut DecorManager,
        ball: &mut Option<Toy>,
        fish: &mut Option<Toy>,
        minigame: &mut MiniGame,
        ui: &mut UiState,
    ) -> LeftDownOutcome {
        let x = self.mouse_x;
        let y = self.mouse_y;

        if ui.contains(x, y) {
            return LeftDownOutcome {
                consumed_by_ui: true,
                ..Default::default()
            };
        }

        if minigame.active {
            let hit = minigame.click(x, y);
            return LeftDownOutcome {
                hit_minigame: hit,
                ..Default::default()
            };
        }

        ui.hide_panels();

        if let Some(item) = decor.hit_test_mut(x, y, height) {
            item.start_drag(x);
            let id = item.id.clone();
            self.drag = Some(DragTarget::Decor { id });
            self.velocity.clear();
            self.velocity.push(now, x, y);
            return LeftDownOutcome::default();
        }

        if let Some(f) = fish {
            if f.hit_test(x, y) {
                f.dragging = true;
                self.drag = Some(DragTarget::Fish {
                    dx: x - f.x,
                    dy: y - f.y,
                });
                self.velocity.clear();
                self.velocity.push(now, x, y);
                return LeftDownOutcome::default();
            }
        }

        if let Some(b) = ball {
            if b.hit_test(x, y) {
                b.dragging = true;
                self.drag = Some(DragTarget::Ball {
                    dx: x - b.x,
                    dy: y - b.y,
                });
                self.velocity.clear();
                self.velocity.push(now, x, y);
                return LeftDownOutcome::default();
            }
        }

        if pet.hit_test(x, y) {
            let is_dbl = self.last_click.is_some_and(|(t, lx, ly)| {
                now.duration_since(t) <= DOUBLE_CLICK_WINDOW && (x - lx).hypot(y - ly) <= 6.0
            });
            if is_dbl {
                self.last_click = None;
                pet.celebrate();
                return LeftDownOutcome {
                    celebrated: true,
                    ..Default::default()
                };
            }
            self.last_click = Some((now, x, y));

            pet.start_drag(x, y);
            self.drag = Some(DragTarget::Pet {
                start_x: x,
                start_y: y,
                moved: false,
            });
            self.velocity.clear();
            self.velocity.push(now, x, y);
            return LeftDownOutcome {
                started_pet_drag: true,
                ..Default::default()
            };
        }

        LeftDownOutcome::default()
    }

    pub fn on_left_up(
        &mut self,
        pet: &mut Pet,
        decor: &mut DecorManager,
        ball: &mut Option<Toy>,
        fish: &mut Option<Toy>,
    ) -> LeftUpOutcome {
        let Some(drag) = self.drag.take() else {
            return LeftUpOutcome::default();
        };
        let (vx, vy) = self.velocity.velocity();
        self.velocity.clear();

        match drag {
            DragTarget::Pet { moved, .. } => {
                if !moved {
                    pet.dragging = false;
                    pet.vx = 0.0;
                    pet.vy = 0.0;
                    pet.pet_it();
                    LeftUpOutcome {
                        petted: true,
                        ..Default::default()
                    }
                } else {
                    pet.end_drag(vx, vy);
                    LeftUpOutcome {
                        pet_drag_ended: true,
                        ..Default::default()
                    }
                }
            }
            DragTarget::Decor { id } => {
                if let Some(item) = decor.get_mut(&id) {
                    item.end_drag();
                }
                LeftUpOutcome {
                    save_needed: true,
                    ..Default::default()
                }
            }
            DragTarget::Ball { .. } => {
                if let Some(b) = ball {
                    b.dragging = false;
                    b.vx = vx;
                    b.vy = vy;
                }
                LeftUpOutcome::default()
            }
            DragTarget::Fish { .. } => {
                if let Some(f) = fish {
                    f.dragging = false;
                    f.vx = vx;
                    f.vy = vy;
                }
                LeftUpOutcome::default()
            }
        }
    }

    pub fn on_right_down(
        &mut self,
        viewport_w: f32,
        viewport_h: f32,
        pet: &Pet,
        ui: &mut UiState,
    ) -> bool {
        let x = self.mouse_x;
        let y = self.mouse_y;
        if ui.contains(x, y) {
            return false;
        }
        if pet.hit_test(x, y) {
            ui.open_menu(x as f32, y as f32, viewport_w, viewport_h);
            return true;
        }
        false
    }

    pub fn on_escape(
        &mut self,
        pet: &mut Pet,
        minigame: &mut MiniGame,
        ui: &mut UiState,
    ) -> EscapeOutcome {
        if let Some(reward) = minigame.finish() {
            reward.apply_to(pet);
            return EscapeOutcome::ClosedMinigame(reward);
        }
        if ui.has_open_panel() {
            ui.hide_panels();
            return EscapeOutcome::ClosedPanel;
        }
        EscapeOutcome::None
    }

    pub fn cancel_drag(
        &mut self,
        pet: &mut Pet,
        decor: &mut DecorManager,
        ball: &mut Option<Toy>,
        fish: &mut Option<Toy>,
    ) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        match drag {
            DragTarget::Pet { .. } => {
                pet.dragging = false;
                pet.vx = 0.0;
                pet.vy = 0.0;
                let base = pet.base_clip();
                pet.play(base, false, true);
            }
            DragTarget::Decor { id } => {
                if let Some(item) = decor.get_mut(&id) {
                    item.end_drag();
                }
            }
            DragTarget::Ball { .. } => {
                if let Some(b) = ball {
                    b.dragging = false;
                }
            }
            DragTarget::Fish { .. } => {
                if let Some(f) = fish {
                    f.dragging = false;
                }
            }
        }
        self.velocity.clear();
    }
}
