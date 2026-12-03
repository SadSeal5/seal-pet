use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rand::rngs::ThreadRng;
use seal_app::interaction::{
    over_entity, should_be_interactive, DragTarget, InteractiveTracker, VelocityTracker,
};
use seal_app::renderer::{Renderer, WorldRenderInput};
use seal_app::sprites::{load_window_icon, resolve_assets_dir, SpriteAssets};
use seal_audio::AudioPlayer;
use seal_core::pet::FEET;
use seal_core::world::{handle_fish_step, DecorManager, FriendsManager, MiniGame, Toy};
use seal_core::{read_save, write_save, AmbientState, Pet, UtilityAi, WorldHint};
use seal_platform::{
    ambient_snapshot, configure_overlay_window, cursor_pos_relative, hwnd_from_window,
    set_always_on_top, set_click_through, work_area, SingleInstance, HWND,
};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

const SINGLE_INSTANCE_MUTEX: &str = "Local\\FokDesktopPetMutex";
const FRAME_INTERVAL: Duration = Duration::from_millis(16);
const CURSOR_POLL_INTERVAL: Duration = Duration::from_millis(33);
const AMBIENT_POLL_INTERVAL: Duration = Duration::from_millis(5000);
const SAVE_INTERVAL: Duration = Duration::from_secs(15);
const DOUBLE_CLICK_WINDOW: Duration = Duration::from_millis(400);

fn default_save_path() -> PathBuf {
    if let Ok(custom) = std::env::var("FOK_SAVE_PATH") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    match std::env::var_os("APPDATA") {
        Some(appdata) => PathBuf::from(appdata).join("fok").join("save.json"),
        None => PathBuf::from("save.json"),
    }
}

struct SmokeConfig {
    enabled: bool,
    duration: Duration,
    dump_path: Option<PathBuf>,
}

impl SmokeConfig {
    fn from_env() -> Self {
        let enabled = std::env::var("FOK_SMOKE").ok().as_deref() == Some("1");
        let ms = std::env::var("FOK_SMOKE_MS")
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(3000)
            .max(250);
        let dump_path = std::env::var_os("FOK_SMOKE_DUMP")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        Self {
            enabled,
            duration: Duration::from_millis(ms),
            dump_path,
        }
    }
}

struct App {
    assets_dir: PathBuf,
    assets: SpriteAssets,
    save_path: PathBuf,
    smoke: SmokeConfig,
    boot_at: Instant,

    window: Option<Arc<Window>>,
    hwnd: Option<HWND>,
    renderer: Option<Renderer>,
    logical_w: f64,
    logical_h: f64,
    scale_factor: f64,

    pet: Pet,
    ai: UtilityAi,
    friends: FriendsManager,
    decor: DecorManager,
    minigame: MiniGame,
    ball: Option<Toy>,
    fish: Option<Toy>,
    audio: AudioPlayer,
    ambient: AmbientState,
    rng: ThreadRng,

    mouse_x: f64,
    mouse_y: f64,
    drag: Option<DragTarget>,
    velocity: VelocityTracker,
    interactive: InteractiveTracker,
    last_click: Option<(Instant, f64, f64)>,

    last_tick: Instant,
    last_cursor_poll: Instant,
    last_ambient_poll: Instant,
    last_save: Instant,
    next_frame: Instant,
    exiting: bool,
    fatal_error: Option<String>,
}

impl App {
    fn new(assets_dir: PathBuf, assets: SpriteAssets, smoke: SmokeConfig) -> Self {
        let wa = work_area();
        let w = f64::from(wa.width);
        let h = f64::from(wa.height);
        let save_path = default_save_path();

        let mut pet = Pet::new(assets.seal_atlas.clone());
        if let Some(saved) = read_save(&save_path) {
            pet.apply(&saved);
        }
        let max_x = (w - pet.box_w()).max(0.0);
        pet.x = pet.x.clamp(0.0, max_x);
        pet.y = h - 4.0 - FEET * f64::from(pet.scale);

        let mut decor = DecorManager::from_catalog(&assets.shop);
        decor.sync_from_pet(&pet, w);

        let friends = FriendsManager::new(assets.friends_atlas.clone());
        let mut rng = rand::thread_rng();
        let ball = Some(Toy::spawn_ball(w, h, &mut rng));
        let audio = AudioPlayer::new(smoke.enabled || !pet.settings.sound);
        let ambient = ambient_snapshot();
        let now = Instant::now();

        Self {
            assets_dir,
            assets,
            save_path,
            smoke,
            boot_at: now,
            window: None,
            hwnd: None,
            renderer: None,
            logical_w: w,
            logical_h: h,
            scale_factor: 1.0,
            pet,
            ai: UtilityAi::new(),
            friends,
            decor,
            minigame: MiniGame::new(),
            ball,
            fish: None,
            audio,
            ambient,
            rng,
            mouse_x: -999.0,
            mouse_y: -999.0,
            drag: None,
            velocity: VelocityTracker::default(),
            interactive: InteractiveTracker::new(),
            last_click: None,
            last_tick: now,
            last_cursor_poll: now,
            last_ambient_poll: now,
            last_save: now,
            next_frame: now,
            exiting: false,
            fatal_error: None,
        }
    }

    fn save_now(&mut self) {
        if self.smoke.enabled {
            return;
        }
        self.decor.write_to_pet(&mut self.pet);
        let _ = write_save(&self.save_path, &self.pet.serialize());
    }

    fn update_interactive(&mut self) {
        let over = over_entity(
            self.mouse_x,
            self.mouse_y,
            self.logical_h,
            &self.pet,
            self.ball.as_ref(),
            self.fish.as_ref(),
            &self.decor,
        );
        let next = should_be_interactive(self.drag.is_some(), self.minigame.active, false, over);
        if let Some(active) = self.interactive.update(next) {
            if let Some(hwnd) = self.hwnd {
                set_click_through(hwnd, !active);
            }
        }
    }

    fn apply_mouse(&mut self, x: f64, y: f64, now: Instant) {
        self.mouse_x = x;
        self.mouse_y = y;

        if let Some(drag) = &mut self.drag {
            match drag {
                DragTarget::Pet {
                    start_x,
                    start_y,
                    moved,
                } => {
                    self.pet.drag_to(x, y, self.logical_w, self.logical_h);
                    if (x - *start_x).hypot(y - *start_y) > 6.0 {
                        *moved = true;
                    }
                }
                DragTarget::Decor { id } => {
                    if let Some(item) = self.decor.get_mut(id) {
                        item.drag_to(x, self.logical_w);
                    }
                }
                DragTarget::Ball { dx, dy } => {
                    if let Some(ball) = &mut self.ball {
                        ball.x = x - *dx;
                        ball.y = y - *dy;
                    }
                }
                DragTarget::Fish { dx, dy } => {
                    if let Some(fish) = &mut self.fish {
                        fish.x = x - *dx;
                        fish.y = y - *dy;
                    }
                }
            }
            self.velocity.push(now, x, y);
        }

        self.update_interactive();
    }

    fn cancel_drag(&mut self) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        match drag {
            DragTarget::Pet { .. } => {
                self.pet.dragging = false;
                self.pet.vx = 0.0;
                self.pet.vy = 0.0;
                let base = self.pet.base_clip();
                self.pet.play(base, false, true);
            }
            DragTarget::Decor { id } => {
                if let Some(item) = self.decor.get_mut(&id) {
                    item.end_drag();
                }
            }
            DragTarget::Ball { .. } => {
                if let Some(ball) = &mut self.ball {
                    ball.dragging = false;
                }
            }
            DragTarget::Fish { .. } => {
                if let Some(fish) = &mut self.fish {
                    fish.dragging = false;
                }
            }
        }
        self.velocity.clear();
        self.update_interactive();
    }

    fn on_left_down(&mut self, now: Instant) {
        let x = self.mouse_x;
        let y = self.mouse_y;

        if self.minigame.active {
            self.minigame.click(x, y);
            return;
        }

        if let Some(item) = self.decor.hit_test_mut(x, y, self.logical_h) {
            item.start_drag(x);
            let id = item.id.clone();
            self.drag = Some(DragTarget::Decor { id });
            self.velocity.clear();
            self.velocity.push(now, x, y);
            return;
        }

        if let Some(fish) = &mut self.fish {
            if fish.hit_test(x, y) {
                fish.dragging = true;
                self.drag = Some(DragTarget::Fish {
                    dx: x - fish.x,
                    dy: y - fish.y,
                });
                self.velocity.clear();
                return;
            }
        }

        if let Some(ball) = &mut self.ball {
            if ball.hit_test(x, y) {
                ball.dragging = true;
                self.drag = Some(DragTarget::Ball {
                    dx: x - ball.x,
                    dy: y - ball.y,
                });
                self.velocity.clear();
                return;
            }
        }

        if self.pet.hit_test(x, y) {
            let is_dbl = self.last_click.is_some_and(|(t, lx, ly)| {
                now.duration_since(t) <= DOUBLE_CLICK_WINDOW && (x - lx).hypot(y - ly) <= 6.0
            });
            if is_dbl {
                self.last_click = None;
                self.pet.celebrate();
                return;
            }
            self.last_click = Some((now, x, y));

            self.pet.start_drag(x, y);
            self.drag = Some(DragTarget::Pet {
                start_x: x,
                start_y: y,
                moved: false,
            });
            self.velocity.clear();
            self.velocity.push(now, x, y);
        }
    }

    fn on_left_up(&mut self) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        let (vx, vy) = self.velocity.velocity();
        self.velocity.clear();

        match drag {
            DragTarget::Pet { moved, .. } => {
                if !moved {
                    self.pet.dragging = false;
                    self.pet.vx = 0.0;
                    self.pet.vy = 0.0;
                    self.pet.pet_it();
                } else {
                    self.pet.end_drag(vx, vy);
                }
            }
            DragTarget::Decor { id } => {
                if let Some(item) = self.decor.get_mut(&id) {
                    item.end_drag();
                }
                self.save_now();
            }
            DragTarget::Ball { .. } => {
                if let Some(ball) = &mut self.ball {
                    ball.dragging = false;
                    ball.vx = vx;
                    ball.vy = vy;
                }
            }
            DragTarget::Fish { .. } => {
                if let Some(fish) = &mut self.fish {
                    fish.dragging = false;
                    fish.vx = vx;
                    fish.vy = vy;
                }
            }
        }
        self.update_interactive();
    }

    fn step_simulation(&mut self, now: Instant) {
        let dt = now.duration_since(self.last_tick).as_secs_f64().min(0.05);
        self.last_tick = now;

        if now.duration_since(self.last_ambient_poll) >= AMBIENT_POLL_INTERVAL {
            self.last_ambient_poll = now;
            self.ambient = ambient_snapshot();
        }

        if now.duration_since(self.last_cursor_poll) >= CURSOR_POLL_INTERVAL {
            self.last_cursor_poll = now;
            if let Some(hwnd) = self.hwnd {
                if let Some((px, py)) = cursor_pos_relative(hwnd) {
                    let lx = f64::from(px) / self.scale_factor;
                    let ly = f64::from(py) / self.scale_factor;
                    self.apply_mouse(lx, ly, now);
                }
            }
        }

        let w = self.logical_w;
        let h = self.logical_h;

        self.pet.update(dt, w, h);

        let world_hint = WorldHint {
            width: w,
            has_ball: self.ball.is_some(),
            ball_x: self.ball.as_ref().map_or(0.0, |b| b.x),
            has_active_undragged_fish: self.fish.as_ref().is_some_and(|f| !f.dragging),
            follow_cursor: self.pet.settings.follow,
            mouse_x: self.mouse_x,
        };
        self.ai
            .update_with_rng(dt, &mut self.pet, &world_hint, &self.ambient, &mut self.rng);
        self.friends
            .update_with_rng(dt, w, h, Some(&mut self.pet), &mut self.rng);
        self.decor.update(dt, w, h);

        if let Some(reward) = self.minigame.update_with_rng(dt, w, h, &mut self.rng) {
            reward.apply_to(&mut self.pet);
        }

        if let Some(ball) = &mut self.ball {
            ball.update(dt, w, h - 4.0);
        }
        if let Some(fish) = &mut self.fish {
            fish.update(dt, w, h - 4.0);
        }
        handle_fish_step(&mut self.fish, &mut self.pet);

        for cue in self.pet.drain_sounds() {
            self.audio.play(cue);
        }
        for cue in self.minigame.drain_sounds() {
            self.audio.play(cue);
        }

        self.update_interactive();

        if !self.smoke.enabled && now.duration_since(self.last_save) >= SAVE_INTERVAL {
            self.last_save = now;
            self.save_now();
        }
    }

    fn render_frame(&mut self, event_loop: &ActiveEventLoop) {
        let input = WorldRenderInput {
            width: self.logical_w as f32,
            height: self.logical_h as f32,
            pet: &self.pet,
            decor: &self.decor,
            friends: &self.friends,
            ball: self.ball.as_ref(),
            fish: self.fish.as_ref(),
            minigame: &self.minigame,
        };
        let Some(renderer) = &mut self.renderer else {
            return;
        };
        match renderer.render_world(&input) {
            Ok(()) => {}
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                renderer.reconfigure();
            }
            Err(wgpu::SurfaceError::Timeout) => {}
            Err(wgpu::SurfaceError::OutOfMemory) => {
                self.fatal_error = Some("GPU surface out of memory".to_owned());
                self.exiting = true;
                event_loop.exit();
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let wa = work_area();
        let attrs = Window::default_attributes()
            .with_title("Fok")
            .with_transparent(true)
            .with_decorations(false)
            .with_resizable(false)
            .with_visible(!self.smoke.enabled)
            .with_position(PhysicalPosition::new(wa.x, wa.y))
            .with_inner_size(PhysicalSize::new(wa.width as u32, wa.height as u32))
            .with_window_icon(load_window_icon(&self.assets_dir));

        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.fatal_error = Some(format!("create_window failed: {e}"));
                event_loop.exit();
                return;
            }
        };

        let scale_factor = window.scale_factor().max(1.0);
        let physical = window.inner_size();
        self.scale_factor = scale_factor;
        self.logical_w = f64::from(physical.width.max(1)) / scale_factor;
        self.logical_h = f64::from(physical.height.max(1)) / scale_factor;

        self.pet.x = self
            .pet
            .x
            .clamp(0.0, (self.logical_w - self.pet.box_w()).max(0.0));
        self.pet.y = self.logical_h - 4.0 - FEET * f64::from(self.pet.scale);
        self.ball = Some(Toy::spawn_ball(
            self.logical_w,
            self.logical_h,
            &mut self.rng,
        ));
        self.decor.update(0.0, self.logical_w, self.logical_h);

        let hwnd = hwnd_from_window(&window);
        if let Some(hwnd) = hwnd {
            configure_overlay_window(hwnd);
            set_always_on_top(hwnd, self.pet.settings.top);
            set_click_through(hwnd, true);
        }
        self.hwnd = hwnd;

        let renderer = match Renderer::new(
            Arc::clone(&window),
            &self.assets,
            (self.logical_w as f32, self.logical_h as f32),
        ) {
            Ok(r) => r,
            Err(e) => {
                self.fatal_error = Some(e);
                event_loop.exit();
                return;
            }
        };

        println!(
            "[boot] W={:.0} H={:.0} scale_factor={:.2} alpha_mode={:?} clips={}",
            self.logical_w,
            self.logical_h,
            self.scale_factor,
            renderer.alpha_mode(),
            self.assets.seal.len(),
        );

        self.renderer = Some(renderer);
        self.window = Some(window);
        self.last_tick = Instant::now();
        self.next_frame = self.last_tick;
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                self.save_now();
                self.exiting = true;
                event_loop.exit();
            }
            WindowEvent::Resized(physical) => {
                if let Some(window) = &self.window {
                    self.scale_factor = window.scale_factor().max(1.0);
                }
                self.logical_w = f64::from(physical.width.max(1)) / self.scale_factor;
                self.logical_h = f64::from(physical.height.max(1)) / self.scale_factor;
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(physical, (self.logical_w as f32, self.logical_h as f32));
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale_factor = scale_factor.max(1.0);
                if let Some(window) = &self.window {
                    let physical = window.inner_size();
                    self.logical_w = f64::from(physical.width.max(1)) / self.scale_factor;
                    self.logical_h = f64::from(physical.height.max(1)) / self.scale_factor;
                    if let Some(renderer) = &mut self.renderer {
                        renderer.resize(physical, (self.logical_w as f32, self.logical_h as f32));
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let lx = position.x / self.scale_factor;
                let ly = position.y / self.scale_factor;
                self.apply_mouse(lx, ly, Instant::now());
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => self.on_left_down(Instant::now()),
                ElementState::Released => self.on_left_up(),
            },
            WindowEvent::Focused(false) => {
                self.cancel_drag();
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && event.logical_key == Key::Named(NamedKey::Escape) =>
            {
                if let Some(reward) = self.minigame.finish() {
                    reward.apply_to(&mut self.pet);
                    self.update_interactive();
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame(event_loop);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.exiting {
            return;
        }
        let now = Instant::now();

        if now >= self.next_frame {
            self.step_simulation(now);
            while self.next_frame <= now {
                self.next_frame += FRAME_INTERVAL;
            }
            if !self.smoke.enabled {
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
        }

        if self.smoke.enabled && now.duration_since(self.boot_at) >= self.smoke.duration {
            if let Some(dump_path) = self.smoke.dump_path.clone() {
                let input = WorldRenderInput {
                    width: self.logical_w as f32,
                    height: self.logical_h as f32,
                    pet: &self.pet,
                    decor: &self.decor,
                    friends: &self.friends,
                    ball: self.ball.as_ref(),
                    fish: self.fish.as_ref(),
                    minigame: &self.minigame,
                };
                if let Some(renderer) = &mut self.renderer {
                    if let Err(err) = renderer.render_to_png(&input, &dump_path) {
                        self.fatal_error = Some(err);
                    }
                }
            }
            println!("[smoke] ok, exiting");
            self.exiting = true;
            event_loop.exit();
            return;
        }

        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.save_now();
    }
}

fn main() -> ExitCode {
    let Some(_instance) = SingleInstance::acquire(SINGLE_INSTANCE_MUTEX) else {
        return ExitCode::SUCCESS;
    };

    let assets_dir = match resolve_assets_dir() {
        Ok(dir) => dir,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::FAILURE;
        }
    };
    let assets = match SpriteAssets::load(&assets_dir) {
        Ok(a) => a,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::FAILURE;
        }
    };

    let event_loop = match EventLoop::new() {
        Ok(el) => el,
        Err(err) => {
            eprintln!("error creating event loop: {err}");
            return ExitCode::FAILURE;
        }
    };

    let mut app = App::new(assets_dir, assets, SmokeConfig::from_env());
    if let Err(err) = event_loop.run_app(&mut app) {
        eprintln!("event loop error: {err}");
        return ExitCode::FAILURE;
    }

    if let Some(err) = app.fatal_error {
        eprintln!("fatal error: {err}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
