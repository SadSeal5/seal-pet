use std::path::Path;
use std::sync::Arc;

use seal_core::world::{DecorManager, FriendsManager, MiniGame, ParticleSystem, Toy};
use seal_core::Pet;
use seal_platform::{hwnd_from_window, LayeredSurface, HWND};
use winit::dpi::PhysicalSize;
use winit::window::Window;

use crate::cpu_renderer::{save_bgra_png, CpuWorldRenderer};
use crate::sprites::SpriteAssets;

pub struct WorldRenderInput<'a> {
    pub width: f32,
    pub height: f32,
    pub pet: &'a Pet,
    pub decor: &'a DecorManager,
    pub friends: &'a FriendsManager,
    pub ball: Option<&'a Toy>,
    pub fish: Option<&'a Toy>,
    pub minigame: &'a MiniGame,
    pub particles: Option<&'a ParticleSystem>,
}

pub struct UiFrame<'a> {
    pub textures_delta: &'a egui::TexturesDelta,
    pub paint_jobs: &'a [egui::ClippedPrimitive],
    pub pixels_per_point: f32,
}

pub struct Renderer {
    window: Arc<Window>,
    hwnd: HWND,
    surface: LayeredSurface,
    cpu: CpuWorldRenderer,
    logical_size: (f32, f32),
    win_pos: (i32, i32),
}

impl Renderer {
    pub fn new(
        window: Arc<Window>,
        assets: Arc<SpriteAssets>,
        logical_size: (f32, f32),
        physical_size: PhysicalSize<u32>,
    ) -> Result<Self, String> {
        let hwnd =
            hwnd_from_window(&window).ok_or_else(|| "window has no Win32 HWND".to_owned())?;
        let surface = LayeredSurface::new(physical_size.width.max(1), physical_size.height.max(1))?;
        let cpu = CpuWorldRenderer::new(assets);
        let win_pos = window
            .outer_position()
            .map(|p| (p.x, p.y))
            .unwrap_or((0, 0));

        Ok(Self {
            window,
            hwnd,
            surface,
            cpu,
            logical_size,
            win_pos,
        })
    }

    pub fn logical_size(&self) -> (f32, f32) {
        self.logical_size
    }

    pub fn physical_size(&self) -> (u32, u32) {
        (self.surface.width(), self.surface.height())
    }

    pub fn set_position(&mut self, x: i32, y: i32) {
        self.win_pos = (x, y);
    }

    pub fn resize(
        &mut self,
        physical: PhysicalSize<u32>,
        logical_size: (f32, f32),
    ) -> Result<(), String> {
        if physical.width == 0 || physical.height == 0 {
            return Ok(());
        }
        let prev = (self.surface.width(), self.surface.height());
        self.surface.resize(physical.width, physical.height)?;
        if (self.surface.width(), self.surface.height()) != prev {
            self.cpu.reset_dirty();
        }
        self.logical_size = logical_size;
        if let Ok(pos) = self.window.outer_position() {
            self.win_pos = (pos.x, pos.y);
        }
        Ok(())
    }

    pub fn apply_egui_textures(&mut self, delta: &egui::TexturesDelta) {
        self.cpu.apply_egui_textures(delta);
    }

    pub fn render_if_dirty(
        &mut self,
        input: &WorldRenderInput<'_>,
        ui: Option<UiFrame<'_>>,
        dirty: bool,
    ) -> Result<bool, String> {
        let full_required = self.surface.needs_full_present();
        if !dirty && !full_required {
            if let Some(ui_frame) = &ui {
                if !ui_frame.textures_delta.set.is_empty()
                    || !ui_frame.textures_delta.free.is_empty()
                {
                    self.cpu.apply_egui_textures(ui_frame.textures_delta);
                }
            }
            return Ok(false);
        }

        let w = self.surface.width();
        let h = self.surface.height();
        let (delta, jobs, ppp) = match ui {
            Some(u) => (Some(u.textures_delta), u.paint_jobs, u.pixels_per_point),
            None => (None, &[][..], 1.0),
        };
        let dirty_rect =
            self.cpu
                .render_into(w, h, self.surface.pixels_mut(), input, delta, jobs, ppp);

        if full_required {
            self.surface
                .present(self.hwnd, self.win_pos.0, self.win_pos.1, None)?;
            Ok(true)
        } else if let Some(rect) = dirty_rect {
            self.surface.present(
                self.hwnd,
                self.win_pos.0,
                self.win_pos.1,
                Some(rect.to_rect_px()),
            )?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub fn render_to_png(
        &mut self,
        input: &WorldRenderInput<'_>,
        ui: Option<UiFrame<'_>>,
        path: &Path,
    ) -> Result<(), String> {
        let w = self.surface.width();
        let h = self.surface.height();
        let (delta, jobs, ppp) = match ui {
            Some(u) => (Some(u.textures_delta), u.paint_jobs, u.pixels_per_point),
            None => (None, &[][..], 1.0),
        };
        let _ = self
            .cpu
            .render_into(w, h, self.surface.pixels_mut(), input, delta, jobs, ppp);
        save_bgra_png(self.surface.pixels(), w, h, path)
    }
}
