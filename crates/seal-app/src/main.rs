#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rand::rngs::ThreadRng;
use seal_app::input::{EscapeOutcome, InputController};
use seal_app::renderer::{Renderer, UiFrame, WorldRenderInput};
use seal_app::sprites::{load_window_icon, resolve_assets_dir, SpriteAssets};
use seal_app::tray::{TrayCommand, TrayController};
use seal_app::ui::{
    apply_shop_action, configure_egui_style, repo_basename, ActivePanel, DevPanelAction,
    DevServerSnapshot, LastDevEventView, MenuCommand, SettingUpdate, UiAction, UiState,
    DEFAULT_TOAST_DURATION,
};
use seal_audio::AudioPlayer;
use seal_core::dev::{DevConfig, DevEvent, DevLinkQueue, DevStore, RepoState};
use seal_core::pet::FEET;
use seal_core::world::{
    handle_ball_step, handle_fish_step, DecorManager, FriendsManager, MiniGame, MiniGameMode,
    ParticleSystem, Toy,
};
use seal_core::{
    read_save, write_save, AmbientState, Pet, SoundCue, UtilityAi, VisualEvent, WorldHint,
};
use seal_platform::{
    ambient_snapshot, configure_overlay_window, cursor_pos_relative, dev_config_path,
    hwnd_from_window, is_autostart_enabled, local_time_hms, open_folder, probe_repo, save_path,
    set_always_on_top, set_autostart, set_click_through, set_overlay_visible, work_area, DevServer,
    DevServerOptions, DevWatcher, DevWatcherConfig, SingleInstance, SystemGitRunner,
    AUTOSTART_SUBKEY, AUTOSTART_VALUE, DEFAULT_HOST, HWND,
};
use serde_json::json;
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::platform::windows::WindowAttributesExtWindows;
use winit::window::{Window, WindowId};

const SINGLE_INSTANCE_MUTEX: &str = "Local\\FokDesktopPetMutex";
const FRAME_INTERVAL: Duration = Duration::from_millis(16);
const HIDDEN_POLL_INTERVAL: Duration = Duration::from_millis(100);
const CURSOR_POLL_INTERVAL: Duration = Duration::from_millis(33);
const AMBIENT_POLL_INTERVAL: Duration = Duration::from_millis(5000);
const SAVE_INTERVAL: Duration = Duration::from_secs(15);
const GIT_PROBE_TIMEOUT: Duration = Duration::from_secs(4);

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn resolve_default_repo(assets_dir: Option<&Path>) -> String {
    if let Some(root) = assets_dir.and_then(Path::parent) {
        if root.join(".git").exists() {
            return root.to_string_lossy().into_owned();
        }
    }
    std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

struct SmokeConfig {
    enabled: bool,
    duration: Duration,
    dump_path: Option<PathBuf>,
    panel: Option<String>,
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
        let panel = std::env::var("FOK_SMOKE_PANEL")
            .ok()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        Self {
            enabled,
            duration: Duration::from_millis(ms),
            dump_path,
            panel,
        }
    }
}

enum DevBridgeMsg {
    WatcherUpdate(RepoState),
    WatcherEvent(DevEvent),
    ServerEvent(DevEvent),
    RefreshDone(RepoState),
    PickedRepo(Option<PathBuf>),
}

fn compute_world_fingerprint(input: &WorldRenderInput<'_>, physical: (u32, u32)) -> u64 {
    let mut h = DefaultHasher::new();
    physical.hash(&mut h);
    input.width.to_bits().hash(&mut h);
    input.height.to_bits().hash(&mut h);

    let ground_y = f64::from(input.height) - 4.0;
    input.decor.list.len().hash(&mut h);
    for d in &input.decor.list {
        d.id.hash(&mut h);
        if !d.is_bunting() {
            (d.x.round() as i32).hash(&mut h);
            (d.y(ground_y).round() as i32).hash(&mut h);
        }
    }

    input.friends.list.len().hash(&mut h);
    for f in &input.friends.list {
        (f.species as u8).hash(&mut h);
        f.active_clip_name().hash(&mut h);
        if let Some(rect) = f.frame_rect() {
            rect.x.hash(&mut h);
            rect.y.hash(&mut h);
        }
        (f.x.round() as i32).hash(&mut h);
        (f.y().round() as i32).hash(&mut h);
        (f.w.round() as i32).hash(&mut h);
        (f.h.round() as i32).hash(&mut h);
        (f.dir).hash(&mut h);
        ((f.emote_timer * 10.0).round() as i32).hash(&mut h);
        (f.ground_y.round() as i32).hash(&mut h);
    }

    if let Some(ball) = input.ball {
        true.hash(&mut h);
        (ball.x.round() as i32).hash(&mut h);
        (ball.y.round() as i32).hash(&mut h);
        (ball.w().round() as i32).hash(&mut h);
        (ball.h().round() as i32).hash(&mut h);
        ((ball.angle * 50.0).round() as i32).hash(&mut h);
        ((ball.squash * 50.0).round() as i32).hash(&mut h);
        ball.held_by_pet.hash(&mut h);
    } else {
        false.hash(&mut h);
    }

    if let Some(fish) = input.fish {
        true.hash(&mut h);
        (fish.x.round() as i32).hash(&mut h);
        (fish.y.round() as i32).hash(&mut h);
        (fish.w().round() as i32).hash(&mut h);
        (fish.h().round() as i32).hash(&mut h);
    } else {
        false.hash(&mut h);
    }

    let pet = input.pet;
    ((pet.x * 4.0).round() as i32).hash(&mut h);
    ((pet.y * 4.0).round() as i32).hash(&mut h);
    pet.facing.hash(&mut h);
    pet.scale.hash(&mut h);
    pet.variant.hash(&mut h);
    pet.anim.clip_name().unwrap_or("idle").hash(&mut h);
    pet.anim.frame().hash(&mut h);
    ((pet.anim_transform.scale_x * 100.0).round() as i32).hash(&mut h);
    ((pet.anim_transform.scale_y * 100.0).round() as i32).hash(&mut h);
    ((pet.anim_transform.rotation * 100.0).round() as i32).hash(&mut h);
    ((pet.anim_transform.offset_y * 4.0).round() as i32).hash(&mut h);
    pet.equipped.len().hash(&mut h);
    for (slot, id) in &pet.equipped {
        (*slot as u8).hash(&mut h);
        id.hash(&mut h);
    }

    if let Some(particles) = input.particles {
        particles.list.len().hash(&mut h);
        for p in &particles.list {
            (p.kind as u8).hash(&mut h);
            (p.x.round() as i32).hash(&mut h);
            (p.y.round() as i32).hash(&mut h);
            ((p.alpha() * 20.0).round() as i32).hash(&mut h);
        }
    } else {
        0usize.hash(&mut h);
    }

    input.minigame.active.hash(&mut h);
    if input.minigame.active {
        (input.minigame.mode as u8).hash(&mut h);
        input.minigame.score.hash(&mut h);
        input.minigame.time.to_bits().hash(&mut h);
        input.minigame.items.len().hash(&mut h);
        for it in &input.minigame.items {
            (it.mode as u8).hash(&mut h);
            (it.x.round() as i32).hash(&mut h);
            (it.y.round() as i32).hash(&mut h);
            (it.w.round() as i32).hash(&mut h);
            (it.h.round() as i32).hash(&mut h);
            ((it.rot * 1000.0).round() as i32).hash(&mut h);
        }
    }

    h.finish()
}

fn compute_ui_fingerprint(
    delta: &egui::TexturesDelta,
    paint_jobs: &[egui::ClippedPrimitive],
    ppp: f32,
) -> u64 {
    if delta.set.is_empty() && paint_jobs.is_empty() {
        return 0;
    }
    let mut h = DefaultHasher::new();
    ppp.to_bits().hash(&mut h);
    delta.set.len().hash(&mut h);
    for (id, img_delta) in &delta.set {
        id.hash(&mut h);
        img_delta.pos.hash(&mut h);
        img_delta.image.size().hash(&mut h);
    }
    paint_jobs.len().hash(&mut h);
    for job in paint_jobs {
        job.clip_rect.min.x.to_bits().hash(&mut h);
        job.clip_rect.min.y.to_bits().hash(&mut h);
        job.clip_rect.max.x.to_bits().hash(&mut h);
        job.clip_rect.max.y.to_bits().hash(&mut h);
        if let egui::epaint::Primitive::Mesh(mesh) = &job.primitive {
            mesh.texture_id.hash(&mut h);
            mesh.indices.hash(&mut h);
            mesh.vertices.len().hash(&mut h);
            for v in &mesh.vertices {
                v.pos.x.to_bits().hash(&mut h);
                v.pos.y.to_bits().hash(&mut h);
                v.uv.x.to_bits().hash(&mut h);
                v.uv.y.to_bits().hash(&mut h);
                v.color.to_array().hash(&mut h);
            }
        }
    }
    h.finish() | 1
}

struct App {
    assets_dir: Option<PathBuf>,
    assets: Arc<SpriteAssets>,
    save_path: PathBuf,
    smoke: SmokeConfig,
    boot_at: Instant,

    window: Option<Arc<Window>>,
    hwnd: Option<HWND>,
    renderer: Option<Renderer>,
    egui_ctx: egui::Context,
    egui_state: Option<egui_winit::State>,
    tray: Option<TrayController>,
    logical_w: f64,
    logical_h: f64,
    scale_factor: f64,
    window_visible: bool,
    dnd: bool,
    autostart_enabled: bool,

    pet: Pet,
    ai: UtilityAi,
    friends: FriendsManager,
    decor: DecorManager,
    minigame: MiniGame,
    particles: ParticleSystem,
    ball: Option<Toy>,
    fish: Option<Toy>,
    audio: AudioPlayer,
    ambient: AmbientState,
    rng: ThreadRng,

    ui: UiState,
    input: InputController,
    feed_cooldown: f64,

    dev_store: DevStore,
    dev_config: DevConfig,
    dev_watcher: Option<Arc<DevWatcher>>,
    dev_server: Option<DevServer>,
    dev_queue: DevLinkQueue,
    shared_repo_state: Arc<Mutex<Option<RepoState>>>,
    dev_tx: mpsc::Sender<DevBridgeMsg>,
    dev_rx: mpsc::Receiver<DevBridgeMsg>,

    last_world_fp: Option<u64>,
    last_ui_fp: Option<u64>,
    last_ui_sig: Option<u64>,
    ui_dirty: bool,
    ui_was_active: bool,
    egui_configured: bool,
    next_ui_repaint: Option<Instant>,
    force_render: bool,

    last_tick: Instant,
    last_cursor_poll: Instant,
    last_ambient_poll: Instant,
    last_save: Instant,
    next_frame: Instant,
    exiting: bool,
    fatal_error: Option<String>,
}

impl App {
    fn new(assets_dir: Option<PathBuf>, assets: Arc<SpriteAssets>, smoke: SmokeConfig) -> Self {
        let wa = work_area();
        let w = f64::from(wa.width);
        let h = f64::from(wa.height);
        let save_file = save_path();

        let mut pet = Pet::new(assets.seal_atlas.clone());
        if let Some(saved) = read_save(&save_file) {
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

        let dev_file = dev_config_path();
        let default_repo = resolve_default_repo(assets_dir.as_deref());
        let mut dev_store = DevStore::new(&dev_file, default_repo);
        let dev_config = dev_store.load();

        let (dev_tx, dev_rx) = mpsc::channel();
        let shared_repo_state = Arc::new(Mutex::new(None));

        let mut ui = UiState::new();
        ui.dev.config = dev_config.clone();

        let egui_ctx = egui::Context::default();

        let autostart_enabled = is_autostart_enabled(AUTOSTART_SUBKEY, AUTOSTART_VALUE);

        let mut app = Self {
            assets_dir,
            assets,
            save_path: save_file,
            smoke,
            boot_at: now,
            window: None,
            hwnd: None,
            renderer: None,
            egui_ctx,
            egui_state: None,
            tray: None,
            logical_w: w,
            logical_h: h,
            scale_factor: 1.0,
            window_visible: true,
            dnd: false,
            autostart_enabled,
            pet,
            ai: UtilityAi::new(),
            friends,
            decor,
            minigame: MiniGame::new(),
            particles: ParticleSystem::new(),
            ball,
            fish: None,
            audio,
            ambient,
            rng,
            ui,
            input: InputController::new(),
            feed_cooldown: 0.0,
            dev_store,
            dev_config,
            dev_watcher: None,
            dev_server: None,
            dev_queue: DevLinkQueue::new(),
            shared_repo_state,
            dev_tx,
            dev_rx,
            last_world_fp: None,
            last_ui_fp: Some(0),
            last_ui_sig: None,
            ui_dirty: false,
            ui_was_active: false,
            egui_configured: false,
            next_ui_repaint: None,
            force_render: true,
            last_tick: now,
            last_cursor_poll: now,
            last_ambient_poll: now,
            last_save: now,
            next_frame: now,
            exiting: false,
            fatal_error: None,
        };
        app.setup_dev_watcher();
        app.apply_dev_mode();
        app
    }

    fn setup_dev_watcher(&mut self) {
        let tx_update = self.dev_tx.clone();
        let shared_state = Arc::clone(&self.shared_repo_state);
        let tx_event = self.dev_tx.clone();

        self.dev_watcher = Some(Arc::new(DevWatcher::new(DevWatcherConfig {
            repo: self.dev_config.repo.clone(),
            poll_ms: self.dev_config.poll_ms,
            on_update: Some(Arc::new(move |state| {
                if let Ok(mut guard) = shared_state.lock() {
                    *guard = Some(state.clone());
                }
                let _ = tx_update.send(DevBridgeMsg::WatcherUpdate(state.clone()));
            })),
            on_event: Some(Arc::new(move |ev| {
                let _ = tx_event.send(DevBridgeMsg::WatcherEvent(ev.clone()));
            })),
            ..DevWatcherConfig::default()
        })));
    }

    fn apply_dev_mode(&mut self) {
        self.ui.dev.config = self.dev_config.clone();
        if !self.dev_config.enabled {
            if let Some(watcher) = &self.dev_watcher {
                watcher.stop();
            }
            if let Some(mut srv) = self.dev_server.take() {
                srv.stop();
            }
            self.ui.dev.server = DevServerSnapshot::default();
            self.refresh_tray_dev();
            return;
        }

        if let Some(watcher) = &self.dev_watcher {
            watcher.start();
        }
        if self.dev_server.is_none() && !self.smoke.enabled {
            let tx_srv = self.dev_tx.clone();
            let shared_state = Arc::clone(&self.shared_repo_state);
            match DevServer::start(DevServerOptions {
                host: DEFAULT_HOST.to_owned(),
                port: self.dev_config.port,
                on_event: Some(Arc::new(move |ev| {
                    let _ = tx_srv.send(DevBridgeMsg::ServerEvent(ev));
                })),
                on_status: Some(Arc::new(move || {
                    shared_state.lock().ok().and_then(|g| g.clone())
                })),
                now: None,
            }) {
                Ok(srv) => {
                    let port = srv.port();
                    self.dev_server = Some(srv);
                    self.ui.dev.server = DevServerSnapshot {
                        started: true,
                        port: Some(port),
                        error: None,
                    };
                }
                Err(err) => {
                    self.ui.dev.server = DevServerSnapshot {
                        started: false,
                        port: None,
                        error: Some(err.to_string()),
                    };
                }
            }
        }
        self.refresh_tray_dev();
    }

    fn shutdown_dev(&mut self) {
        if let Some(watcher) = &self.dev_watcher {
            watcher.stop();
        }
        if let Some(mut srv) = self.dev_server.take() {
            srv.stop();
        }
    }

    fn refresh_tray_dev(&self) {
        if let Some(tray) = &self.tray {
            tray.set_dev_state(self.dev_config.enabled, self.ui.dev.state.as_ref());
        }
    }

    fn save_now(&mut self) {
        if self.smoke.enabled {
            return;
        }
        self.decor.write_to_pet(&mut self.pet);
        let _ = write_save(&self.save_path, &self.pet.serialize());
    }

    fn set_visible(&mut self, visible: bool) {
        self.window_visible = visible;
        if let Some(hwnd) = self.hwnd {
            set_overlay_visible(hwnd, visible);
        }
        if visible {
            self.force_render = true;
            if let Some(hwnd) = self.hwnd {
                set_always_on_top(hwnd, self.pet.settings.top);
            }
        } else {
            self.ui.hide_panels();
            self.input.cancel_drag(
                &mut self.pet,
                &mut self.decor,
                &mut self.ball,
                &mut self.fish,
            );
        }
    }

    fn update_interactive(&mut self) {
        let over_friend = self
            .friends
            .hit_test(self.input.mouse_x, self.input.mouse_y);
        let ui_hit = self.ui.contains(self.input.mouse_x, self.input.mouse_y);
        let over_other = seal_app::interaction::over_entity(
            self.input.mouse_x,
            self.input.mouse_y,
            self.logical_h,
            &self.pet,
            self.ball.as_ref(),
            self.fish.as_ref(),
            &self.decor,
        );
        let next = seal_app::interaction::should_be_interactive(
            self.input.is_dragging(),
            self.minigame.active,
            ui_hit,
            over_other || over_friend,
        );
        if let Some(active) = self.input.interactive.update(next) {
            if let Some(hwnd) = self.hwnd {
                set_click_through(hwnd, !active);
            }
        }
    }

    fn show_minigame_reward(&mut self, reward: seal_core::world::MiniGameReward, now: Instant) {
        reward.apply_to(&mut self.pet);
        let combo = if reward.best_combo > 1 {
            format!(" · kombo x{}", reward.best_combo)
        } else {
            String::new()
        };
        self.ui.toast(
            format!("Skor {}{} · +{} 🐟", reward.score, combo, reward.coins),
            DEFAULT_TOAST_DURATION,
            now,
        );
        self.save_now();
    }

    fn run_menu_command(&mut self, cmd: MenuCommand, event_loop: &ActiveEventLoop, now: Instant) {
        if !matches!(cmd, MenuCommand::Hide | MenuCommand::Quit)
            && !self.window_visible
            && !self.dnd
        {
            self.set_visible(true);
        }

        let w = self.logical_w;
        let h = self.logical_h;
        match cmd {
            MenuCommand::Feed => {
                if self.feed_cooldown > 0.0 {
                    self.ui.toast(
                        "Buz az önce yedi, biraz bekle 🐟",
                        DEFAULT_TOAST_DURATION,
                        now,
                    );
                } else if self.pet.needs.hunger > 92.0 {
                    self.ui
                        .toast("Buz tok, sonra besle 🐟", DEFAULT_TOAST_DURATION, now);
                } else if self.fish.is_some() {
                    self.ui
                        .toast("Yerde zaten bir balık var 🐟", DEFAULT_TOAST_DURATION, now);
                } else {
                    self.feed_cooldown = 12.0;
                    self.fish = Some(Toy::spawn_fish(&self.pet, w, &mut self.rng));
                    self.audio.play(SoundCue::Pop);
                }
            }
            MenuCommand::Pet => self.pet.pet_it(),
            MenuCommand::Wash => {
                if self.pet.wash() {
                    self.ui
                        .toast("Buz yıkandı, pırıl pırıl! 🫧", DEFAULT_TOAST_DURATION, now);
                } else {
                    self.ui
                        .toast("Buz yakında yıkandı 🫧", DEFAULT_TOAST_DURATION, now);
                }
            }
            MenuCommand::Play => {
                if self.pet.sleeping {
                    self.pet.wake();
                }
                if self.ball.is_none() {
                    self.ball = Some(Toy::spawn_ball(w, h, &mut self.rng));
                }
                if let Some(ball) = &mut self.ball {
                    ball.throw_from_pet(&self.pet, w, h, &mut self.rng);
                    self.pet.chase_ball = true;
                    self.pet.ball_rally = 0;
                    self.pet.play("jump", true, true);
                    self.particles.spawn_stars(
                        ball.center_x(),
                        ball.center_y(),
                        5,
                        &mut self.rng,
                    );
                    self.audio.play(SoundCue::Pop);
                }
            }
            MenuCommand::Dance => {
                if self.pet.sleeping {
                    self.pet.wake();
                }
                self.pet.needs.happiness = (self.pet.needs.happiness + 4.0).min(100.0);
                self.pet.add_xp(1);
                self.pet.play("dance", true, true);
                self.particles.spawn_confetti(
                    self.pet.center_x(),
                    self.pet.y + 12.0 * f64::from(self.pet.scale),
                    10,
                    &mut self.rng,
                );
                self.audio.play(SoundCue::Happy);
            }
            MenuCommand::Friend => {
                if let Some(f) = self.friends.spawn_random(w, h, &mut self.rng) {
                    self.ui.toast(
                        format!("{} geldi! ♥", f.species.display_name()),
                        DEFAULT_TOAST_DURATION,
                        now,
                    );
                    self.audio.play(SoundCue::Happy);
                } else {
                    self.ui.toast(
                        "Masaüstü zaten arkadaşlarla dolu 🐧",
                        DEFAULT_TOAST_DURATION,
                        now,
                    );
                }
            }
            MenuCommand::Sleep => {
                if self.pet.sleeping {
                    self.pet.wake();
                } else {
                    self.pet.sleep();
                }
            }
            MenuCommand::Shop => {
                self.ui.show_shop(w as f32, h as f32);
            }
            MenuCommand::GameFish => {
                if !self.minigame.active {
                    self.ui.hide_panels();
                    self.minigame.start(MiniGameMode::FishCatch, w, h);
                    self.ui
                        .toast("Zıplayan balıklara tıkla! 🐟", DEFAULT_TOAST_DURATION, now);
                }
            }
            MenuCommand::GameBubble => {
                if !self.minigame.active {
                    self.ui.hide_panels();
                    self.minigame.start(MiniGameMode::BubblePop, w, h);
                    self.ui
                        .toast("Köpükleri patlat! 🫧", DEFAULT_TOAST_DURATION, now);
                }
            }
            MenuCommand::Stats => {
                self.ui.show_stats(&self.pet, w as f32, now);
            }
            MenuCommand::Settings => {
                self.ui.show_settings(w as f32, h as f32);
            }
            MenuCommand::Dev => {
                self.ui.show_dev(w as f32, h as f32);
            }
            MenuCommand::Hide => {
                self.save_now();
                self.set_visible(false);
            }
            MenuCommand::Quit => {
                self.save_now();
                self.shutdown_dev();
                self.exiting = true;
                event_loop.exit();
            }
        }
        self.update_interactive();
    }

    fn apply_setting(&mut self, update: SettingUpdate) {
        match update {
            SettingUpdate::Scale(value) => {
                let next = value.clamp(2, 5);
                let ratio = self.pet.center_x() / self.logical_w.max(1.0);
                self.pet.set_scale(next);
                if let Some(ball) = &mut self.ball {
                    ball.scale = f64::from(next.min(4));
                }
                let max_x = (self.logical_w - self.pet.box_w()).max(0.0);
                self.pet.x = (ratio * self.logical_w - self.pet.box_w() * 0.5).clamp(0.0, max_x);
                self.pet.y = self
                    .pet
                    .y
                    .min(self.logical_h - 4.0 - FEET * f64::from(self.pet.scale));
            }
            SettingUpdate::AlwaysOnTop(on) => {
                self.pet.settings.top = on;
                if let Some(hwnd) = self.hwnd {
                    set_always_on_top(hwnd, on);
                }
            }
            SettingUpdate::Sound(on) => {
                self.pet.settings.sound = on;
                self.audio.set_muted(!on);
            }
            SettingUpdate::FollowCursor(on) => {
                self.pet.settings.follow = on;
            }
        }
        self.save_now();
    }

    fn run_dev_action(&mut self, action: DevPanelAction, now: Instant) {
        match action {
            DevPanelAction::Toggle => {
                let next = !self.dev_config.enabled;
                if let Ok(updated) = self.dev_store.set(&json!({ "enabled": next })) {
                    self.dev_config = updated;
                } else {
                    self.dev_config.enabled = next;
                }
                self.apply_dev_mode();
                let msg = if self.dev_config.enabled {
                    "Dev modu açık · repo izleniyor 💻"
                } else {
                    "Dev modu kapalı · repo izlenmiyor"
                };
                self.ui.toast(msg, Duration::from_millis(2800), now);
            }
            DevPanelAction::Refresh => {
                if let Some(watcher) = &self.dev_watcher {
                    if self.dev_config.enabled {
                        let watcher = Arc::clone(watcher);
                        let tx = self.dev_tx.clone();
                        thread::spawn(move || {
                            let state = watcher.refresh();
                            let _ = tx.send(DevBridgeMsg::RefreshDone(state));
                        });
                    }
                }
            }
            DevPanelAction::ChooseRepo => {
                let current_repo = self.dev_config.repo.clone();
                let tx = self.dev_tx.clone();
                thread::spawn(move || {
                    let mut dialog = rfd::FileDialog::new().set_title("Fok — Git deposu seç");
                    if !current_repo.is_empty() {
                        let p = Path::new(&current_repo);
                        if p.is_dir() {
                            dialog = dialog.set_directory(p);
                        }
                    }
                    let picked = dialog.pick_folder();
                    let _ = tx.send(DevBridgeMsg::PickedRepo(picked));
                });
            }
            DevPanelAction::OpenRepo => {
                if self.dev_config.repo.is_empty()
                    || open_folder(Path::new(&self.dev_config.repo)).is_err()
                {
                    self.ui
                        .toast("Klasör açılamadı", Duration::from_millis(2400), now);
                }
            }
        }
    }

    fn handle_tray_actions(&mut self, event_loop: &ActiveEventLoop, now: Instant) {
        let actions = match &self.tray {
            Some(tray) => tray.poll_actions(),
            None => return,
        };
        for action in actions {
            match action {
                TrayCommand::ToggleVisible => {
                    if self.window_visible {
                        self.save_now();
                        self.set_visible(false);
                    } else {
                        if self.dnd {
                            self.dnd = false;
                            if let Some(tray) = &self.tray {
                                tray.set_dnd(false);
                            }
                        }
                        self.set_visible(true);
                    }
                }
                TrayCommand::Command(mc) => self.run_menu_command(mc, event_loop, now),
                TrayCommand::DevToggle => self.run_dev_action(DevPanelAction::Toggle, now),
                TrayCommand::DevPanel => {
                    if !self.window_visible {
                        if self.dnd {
                            self.dnd = false;
                            if let Some(tray) = &self.tray {
                                tray.set_dnd(false);
                            }
                        }
                        self.set_visible(true);
                    }
                    self.ui
                        .show_dev(self.logical_w as f32, self.logical_h as f32);
                    self.update_interactive();
                }
                TrayCommand::DevChooseRepo => {
                    self.run_dev_action(DevPanelAction::ChooseRepo, now);
                }
                TrayCommand::DevOpenRepo => {
                    self.run_dev_action(DevPanelAction::OpenRepo, now);
                }
                TrayCommand::ToggleDnd => {
                    self.dnd = !self.dnd;
                    if let Some(tray) = &self.tray {
                        tray.set_dnd(self.dnd);
                    }
                    self.set_visible(!self.dnd);
                }
                TrayCommand::ToggleAutostart => {
                    let next = !self.autostart_enabled;
                    match std::env::current_exe() {
                        Ok(exe) => {
                            match set_autostart(AUTOSTART_SUBKEY, AUTOSTART_VALUE, &exe, next) {
                                Ok(()) => {
                                    self.autostart_enabled = next;
                                }
                                Err(err) => {
                                    self.ui.toast(
                                        format!("Başlangıç ayarı başarısız: {err}"),
                                        Duration::from_millis(3200),
                                        now,
                                    );
                                }
                            }
                        }
                        Err(err) => {
                            self.ui.toast(
                                format!("Uygulama yolu alınamadı: {err}"),
                                Duration::from_millis(3200),
                                now,
                            );
                        }
                    }
                    if let Some(tray) = &self.tray {
                        tray.set_autostart(self.autostart_enabled);
                    }
                }
            }
        }
    }

    fn drain_dev_messages(&mut self, now: Instant) {
        while let Ok(msg) = self.dev_rx.try_recv() {
            match msg {
                DevBridgeMsg::WatcherUpdate(state) => {
                    self.ui.dev.state = Some(state);
                    self.refresh_tray_dev();
                }
                DevBridgeMsg::RefreshDone(state) => {
                    let err_toast = (!state.ok).then(|| {
                        format!(
                            "Repo okunamadı: {}",
                            state.error.as_deref().unwrap_or("bilinmeyen hata")
                        )
                    });
                    if let Ok(mut guard) = self.shared_repo_state.lock() {
                        *guard = Some(state.clone());
                    }
                    self.ui.dev.state = Some(state);
                    self.refresh_tray_dev();
                    if let Some(msg) = err_toast {
                        self.ui.toast(msg, Duration::from_millis(3600), now);
                    }
                }
                DevBridgeMsg::WatcherEvent(ev) | DevBridgeMsg::ServerEvent(ev) => {
                    self.dev_queue.enqueue(ev, self.dev_config.enabled);
                }
                DevBridgeMsg::PickedRepo(Some(path)) => {
                    let repo_str = path.to_string_lossy().into_owned();
                    match probe_repo(&repo_str, &SystemGitRunner, GIT_PROBE_TIMEOUT) {
                        Ok(()) => {
                            if let Ok(updated) = self.dev_store.set(&json!({ "repo": repo_str })) {
                                self.dev_config = updated;
                            } else {
                                self.dev_config.repo = repo_str.clone();
                            }
                            self.ui.dev.config = self.dev_config.clone();
                            self.ui.dev.state = None;
                            if let Ok(mut guard) = self.shared_repo_state.lock() {
                                *guard = None;
                            }
                            if let Some(watcher) = &self.dev_watcher {
                                watcher.set_repo(&self.dev_config.repo);
                            }
                            self.ui.toast(
                                format!("Repo: {}", repo_basename(&self.dev_config.repo)),
                                Duration::from_millis(3000),
                                now,
                            );
                            self.refresh_tray_dev();
                        }
                        Err(err) => {
                            self.ui.toast(err, Duration::from_millis(3600), now);
                        }
                    }
                }
                DevBridgeMsg::PickedRepo(None) => {}
            }
        }

        if let Some(applied) = self.dev_queue.pump(now_unix_ms(), &mut self.pet) {
            self.audio.play(applied.reaction.sfx);
            self.ui
                .toast(applied.reaction.toast, Duration::from_millis(4200), now);
            self.ui.dev.last_event = Some(LastDevEventView {
                line: applied.line,
                time_hms: local_time_hms(),
            });
        }
    }

    fn ui_is_active(&self) -> bool {
        self.ui.has_open_panel() || self.ui.toast.is_some() || self.minigame.active
    }

    fn ui_state_signature(&self) -> u64 {
        let mut h = DefaultHasher::new();
        match &self.ui.active {
            ActivePanel::None => 0u8.hash(&mut h),
            ActivePanel::ContextMenu { x, y } => {
                1u8.hash(&mut h);
                x.to_bits().hash(&mut h);
                y.to_bits().hash(&mut h);
                self.pet.sleeping.hash(&mut h);
            }
            ActivePanel::Stats { .. } => {
                2u8.hash(&mut h);
                self.pet.name.hash(&mut h);
                self.pet.level().hash(&mut h);
                (self.pet.x.round() as i32).hash(&mut h);
                (self.pet.y.round() as i32).hash(&mut h);
                ((self.pet.needs.hunger * 2.0).round() as i32).hash(&mut h);
                ((self.pet.needs.happiness * 2.0).round() as i32).hash(&mut h);
                ((self.pet.needs.energy * 2.0).round() as i32).hash(&mut h);
                ((self.pet.needs.clean * 2.0).round() as i32).hash(&mut h);
                ((self.pet.needs.love * 2.0).round() as i32).hash(&mut h);
            }
            ActivePanel::Settings => {
                3u8.hash(&mut h);
                self.pet.scale.hash(&mut h);
                self.pet.settings.top.hash(&mut h);
                self.pet.settings.sound.hash(&mut h);
                self.pet.settings.follow.hash(&mut h);
            }
            ActivePanel::Shop { tab } => {
                4u8.hash(&mut h);
                (*tab as u8).hash(&mut h);
                self.ui.shop_ui_hash(&mut h);
                self.pet.coins.hash(&mut h);
                self.pet.variant.hash(&mut h);
                self.pet.owned_variants.hash(&mut h);
                self.pet.owned.hash(&mut h);
                for (slot, id) in &self.pet.equipped {
                    (*slot as u8).hash(&mut h);
                    id.hash(&mut h);
                }
                self.decor.list.len().hash(&mut h);
                for d in &self.decor.list {
                    d.id.hash(&mut h);
                }
            }
            ActivePanel::Dev => {
                5u8.hash(&mut h);
                self.ui.dev.config.enabled.hash(&mut h);
                self.ui.dev.config.repo.hash(&mut h);
                self.ui.dev.config.port.hash(&mut h);
                self.ui.dev.server.hash(&mut h);
                if let Some(ev) = &self.ui.dev.last_event {
                    ev.line.hash(&mut h);
                    ev.time_hms.hash(&mut h);
                }
                if let Some(st) = &self.ui.dev.state {
                    st.ok.hash(&mut h);
                    st.error.hash(&mut h);
                    st.status.branch.hash(&mut h);
                    st.status.ahead.hash(&mut h);
                    st.status.behind.hash(&mut h);
                    st.status.changes.hash(&mut h);
                    st.status.staged.hash(&mut h);
                    st.status.untracked.hash(&mut h);
                    st.status.conflicts.hash(&mut h);
                    if let Some(c) = &st.commit {
                        c.hash.hash(&mut h);
                        c.subject.hash(&mut h);
                    }
                }
            }
        }
        if let Some(toast) = &self.ui.toast {
            true.hash(&mut h);
            toast.text.hash(&mut h);
        } else {
            false.hash(&mut h);
        }
        self.minigame.active.hash(&mut h);
        if self.minigame.active {
            (self.minigame.mode as u8).hash(&mut h);
            self.minigame.score.hash(&mut h);
            (self.minigame.time.ceil() as i32).hash(&mut h);
            self.minigame.pops.len().hash(&mut h);
            for pop in &self.minigame.pops {
                (pop.x.round() as i32).hash(&mut h);
                (pop.y.round() as i32).hash(&mut h);
                pop.text.hash(&mut h);
                ((pop.life * 20.0).round() as i32).hash(&mut h);
            }
        }
        h.finish()
    }

    fn world_is_dirty(&self) -> bool {
        let Some(renderer) = &self.renderer else {
            return false;
        };
        let input = WorldRenderInput {
            width: self.logical_w as f32,
            height: self.logical_h as f32,
            pet: &self.pet,
            decor: &self.decor,
            friends: &self.friends,
            ball: self.ball.as_ref(),
            fish: self.fish.as_ref(),
            minigame: &self.minigame,
            particles: Some(&self.particles),
        };
        let fp = compute_world_fingerprint(&input, renderer.physical_size());
        self.last_world_fp != Some(fp)
    }

    fn process_ui_actions(&mut self, event_loop: &ActiveEventLoop, now: Instant) -> bool {
        let actions = self.ui.drain_actions();
        let had_actions = !actions.is_empty();
        for action in actions {
            match action {
                UiAction::Command(cmd) => self.run_menu_command(cmd, event_loop, now),
                UiAction::ShopBuyOrEquip { .. } | UiAction::DecorToggle { .. } => {
                    if let Some(toast) = apply_shop_action(
                        &action,
                        &self.assets.shop,
                        &mut self.pet,
                        &mut self.decor,
                        self.logical_w,
                        &mut self.rng,
                    ) {
                        self.ui.toast(toast, DEFAULT_TOAST_DURATION, now);
                        self.save_now();
                    }
                }
                UiAction::SettingChange(upd) => self.apply_setting(upd),
                UiAction::DevAction(act) => self.run_dev_action(act, now),
                UiAction::SelectTab(_) | UiAction::Dismiss => {}
            }
        }
        had_actions
    }

    fn step_simulation(&mut self, event_loop: &ActiveEventLoop, now: Instant) {
        let dt = now.duration_since(self.last_tick).as_secs_f64().min(0.05);
        self.last_tick = now;
        self.feed_cooldown = (self.feed_cooldown - dt).max(0.0);

        self.handle_tray_actions(event_loop, now);
        if self.exiting {
            return;
        }
        self.drain_dev_messages(now);

        if now.duration_since(self.last_ambient_poll) >= AMBIENT_POLL_INTERVAL {
            self.last_ambient_poll = now;
            self.ambient = ambient_snapshot();
        }

        if self.window_visible && now.duration_since(self.last_cursor_poll) >= CURSOR_POLL_INTERVAL
        {
            self.last_cursor_poll = now;
            if let Some(hwnd) = self.hwnd {
                if let Some((px, py)) = cursor_pos_relative(hwnd) {
                    let lx = f64::from(px) / self.scale_factor;
                    let ly = f64::from(py) / self.scale_factor;
                    if let Some(active) = self.input.cursor_moved(
                        lx,
                        ly,
                        now,
                        self.logical_w,
                        self.logical_h,
                        &mut self.pet,
                        &mut self.decor,
                        &mut self.ball,
                        &mut self.fish,
                        &self.minigame,
                        &self.ui,
                    ) {
                        set_click_through(hwnd, !active);
                    }
                }
            }
        }

        let w = self.logical_w;
        let h = self.logical_h;

        self.pet.update(dt, w, h);

        let world_hint = WorldHint {
            width: w,
            has_ball: self.ball.is_some(),
            ball_x: self.ball.as_ref().map_or(0.0, Toy::center_x),
            has_active_undragged_fish: self.fish.as_ref().is_some_and(|f| !f.dragging),
            follow_cursor: self.pet.settings.follow,
            mouse_x: self.input.mouse_x,
        };
        self.ai
            .update_with_rng(dt, &mut self.pet, &world_hint, &self.ambient, &mut self.rng);
        self.friends
            .update_with_rng(dt, w, h, Some(&mut self.pet), &mut self.rng);
        self.decor.update(dt, w, h);

        if let Some(reward) = self.minigame.update_with_rng(dt, w, h, &mut self.rng) {
            self.show_minigame_reward(reward, now);
        }

        if let Some(ball) = &mut self.ball {
            ball.update(dt, w, h - 4.0);
        }
        handle_ball_step(
            &mut self.ball,
            &mut self.pet,
            &mut self.friends,
            dt,
            w,
            h - 4.0,
            &mut self.rng,
        );
        if let Some(fish) = &mut self.fish {
            fish.update(dt, w, h - 4.0);
        }
        handle_fish_step(&mut self.fish, &mut self.pet);

        for ev in self.pet.drain_visual_events() {
            match ev {
                VisualEvent::Hearts { x, y, count } => {
                    self.particles.spawn_hearts(x, y, count, &mut self.rng);
                }
                VisualEvent::Stars { x, y, count } => {
                    self.particles.spawn_stars(x, y, count, &mut self.rng);
                }
                VisualEvent::Bubbles { x, y, count } => {
                    self.particles.spawn_bubbles(x, y, count, &mut self.rng);
                }
                VisualEvent::Dust { x, y, count } => {
                    self.particles.spawn_dust(x, y, count, &mut self.rng);
                }
                VisualEvent::Confetti { x, y, count } => {
                    self.particles.spawn_confetti(x, y, count, &mut self.rng);
                }
                VisualEvent::Sparkle { x, y, count } => {
                    self.particles.spawn_sparkle(x, y, count, &mut self.rng);
                }
                VisualEvent::Zzz { x, y } => {
                    self.particles.spawn_zzz(x, y);
                }
                VisualEvent::LevelUp { level } => {
                    self.ui.toast(
                        format!("Seviye {level}! 🎉"),
                        Duration::from_millis(3200),
                        now,
                    );
                    self.audio.play(SoundCue::Happy);
                }
            }
        }
        self.particles.update(dt);

        for cue in self.pet.drain_sounds() {
            self.audio.play(cue);
        }
        for cue in self.minigame.drain_sounds() {
            self.audio.play(cue);
        }

        self.ui.tick(now);
        self.update_interactive();

        if !self.smoke.enabled && now.duration_since(self.last_save) >= SAVE_INTERVAL {
            self.last_save = now;
            self.save_now();
        }
    }

    fn run_ui_frame(
        &mut self,
        now: Instant,
    ) -> Option<(egui::TexturesDelta, Vec<egui::ClippedPrimitive>, f32)> {
        let window = self.window.as_ref()?;
        let egui_state = self.egui_state.as_mut()?;
        if !self.egui_configured {
            configure_egui_style(&self.egui_ctx);
            self.egui_configured = true;
        }
        let raw_input = egui_state.take_egui_input(window);
        let viewport = (self.logical_w as f32, self.logical_h as f32);

        let full_output = self.egui_ctx.run(raw_input, |ctx| {
            self.ui.render(
                ctx,
                &self.assets,
                &self.pet,
                &self.decor,
                &self.minigame,
                viewport,
                now,
            );
        });
        egui_state.handle_platform_output(window, full_output.platform_output);

        let repaint_delay = full_output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map_or(Duration::MAX, |v| v.repaint_delay);
        self.next_ui_repaint = if repaint_delay == Duration::MAX {
            None
        } else if repaint_delay.is_zero() {
            Some(now)
        } else {
            now.checked_add(repaint_delay)
        };

        let paint_jobs = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        Some((
            full_output.textures_delta,
            paint_jobs,
            full_output.pixels_per_point,
        ))
    }

    fn render_frame(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let ui_active = self.ui_is_active();
        let ui_sig = self.ui_state_signature();
        if self.last_ui_sig != Some(ui_sig) {
            self.ui_dirty = true;
        }
        let need_ui = ui_active
            || self.ui_was_active
            || self.ui_dirty
            || self.next_ui_repaint.is_some_and(|t| now >= t);

        let mut ui_bundle = if need_ui {
            self.run_ui_frame(now)
        } else {
            None
        };

        let had_actions = self.process_ui_actions(event_loop, now);
        if self.exiting {
            return;
        }
        self.update_interactive();

        if had_actions {
            if let (Some(renderer), Some((delta, _, _))) = (&mut self.renderer, &ui_bundle) {
                if !delta.set.is_empty() || !delta.free.is_empty() {
                    renderer.apply_egui_textures(delta);
                }
            }
            if self.ui_is_active() || self.ui_was_active {
                ui_bundle = self.run_ui_frame(now);
            }
        }

        let Some(renderer) = &mut self.renderer else {
            return;
        };
        let input = WorldRenderInput {
            width: self.logical_w as f32,
            height: self.logical_h as f32,
            pet: &self.pet,
            decor: &self.decor,
            friends: &self.friends,
            ball: self.ball.as_ref(),
            fish: self.fish.as_ref(),
            minigame: &self.minigame,
            particles: Some(&self.particles),
        };
        let world_fp = compute_world_fingerprint(&input, renderer.physical_size());
        let ui_fp = ui_bundle.as_ref().map_or(0, |(delta, jobs, ppp)| {
            compute_ui_fingerprint(delta, jobs, *ppp)
        });
        let dirty = self.force_render
            || self.last_world_fp != Some(world_fp)
            || self.last_ui_fp != Some(ui_fp);

        let ui_frame = ui_bundle
            .as_ref()
            .map(|(textures_delta, jobs, ppp)| UiFrame {
                textures_delta,
                paint_jobs: jobs,
                pixels_per_point: *ppp,
            });

        match renderer.render_if_dirty(&input, ui_frame, dirty) {
            Ok(_) => {
                if dirty {
                    self.last_world_fp = Some(world_fp);
                    self.last_ui_fp = Some(ui_fp);
                    self.force_render = false;
                }
                self.last_ui_sig = Some(self.ui_state_signature());
                self.ui_was_active = self.ui_is_active();
                self.ui_dirty = false;
            }
            Err(err) => {
                self.fatal_error = Some(err);
                self.exiting = true;
                event_loop.exit();
            }
        }
    }

    fn open_smoke_panel_if_configured(&mut self, now: Instant) {
        let Some(panel) = self.smoke.panel.as_deref() else {
            return;
        };
        let vw = self.logical_w as f32;
        let vh = self.logical_h as f32;
        match panel {
            "menu" => self
                .ui
                .open_menu(self.pet.center_x() as f32, self.pet.y as f32, vw, vh),
            "stats" => self.ui.show_stats(&self.pet, vw, now),
            "settings" => self.ui.show_settings(vw, vh),
            "shop" => self.ui.show_shop(vw, vh),
            "dev" => self.ui.show_dev(vw, vh),
            _ => {}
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
            .with_transparent(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_visible(false)
            .with_drag_and_drop(false)
            .with_position(PhysicalPosition::new(wa.x, wa.y))
            .with_inner_size(PhysicalSize::new(wa.width as u32, wa.height as u32))
            .with_window_icon(load_window_icon(self.assets_dir.as_deref()));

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
            Arc::clone(&self.assets),
            (self.logical_w as f32, self.logical_h as f32),
            physical,
        ) {
            Ok(r) => r,
            Err(e) => {
                self.fatal_error = Some(e);
                event_loop.exit();
                return;
            }
        };

        let egui_state = egui_winit::State::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &*window,
            Some(scale_factor as f32),
            None,
            Some(1024),
        );

        if !self.smoke.enabled {
            match TrayController::new(
                self.assets_dir.as_deref(),
                self.dev_config.enabled,
                self.ui.dev.state.as_ref(),
                self.dnd,
                self.autostart_enabled,
            ) {
                Ok(tray) => self.tray = Some(tray),
                Err(err) => eprintln!("[tray] warning: {err}"),
            }
        }

        println!(
            "[boot] W={:.0} H={:.0} scale_factor={:.2} backend=layered_dib assets={} clips={}",
            self.logical_w,
            self.logical_h,
            self.scale_factor,
            if self.assets_dir.is_some() {
                "disk"
            } else {
                "embedded"
            },
            self.assets.seal.len(),
        );

        self.renderer = Some(renderer);
        self.egui_state = Some(egui_state);
        self.window = Some(window);
        let now = Instant::now();
        self.open_smoke_panel_if_configured(now);
        self.last_ui_sig = Some(self.ui_state_signature());
        self.ui_dirty = self.ui_is_active();
        self.last_tick = now;
        self.next_frame = now;

        if !self.smoke.enabled {
            self.render_frame(event_loop);
            if self.exiting {
                return;
            }
            if let Some(hwnd) = self.hwnd {
                set_overlay_visible(hwnd, true);
                set_always_on_top(hwnd, self.pet.settings.top);
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let egui_resp = match (&self.window, &mut self.egui_state) {
            (Some(w), Some(state)) => Some(state.on_window_event(w, &event)),
            _ => None,
        };
        let egui_consumed = egui_resp.as_ref().is_some_and(|r| r.consumed);
        if egui_resp.as_ref().is_some_and(|r| r.repaint)
            && (self.ui_is_active() || self.ui_was_active)
        {
            self.ui_dirty = true;
        }

        match event {
            WindowEvent::CloseRequested => {
                self.save_now();
                self.shutdown_dev();
                self.exiting = true;
                event_loop.exit();
            }
            WindowEvent::Moved(pos) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.set_position(pos.x, pos.y);
                }
            }
            WindowEvent::Resized(physical) => {
                if let Some(window) = &self.window {
                    self.scale_factor = window.scale_factor().max(1.0);
                }
                self.logical_w = f64::from(physical.width.max(1)) / self.scale_factor;
                self.logical_h = f64::from(physical.height.max(1)) / self.scale_factor;
                if let Some(renderer) = &mut self.renderer {
                    if let Err(err) =
                        renderer.resize(physical, (self.logical_w as f32, self.logical_h as f32))
                    {
                        self.fatal_error = Some(err);
                        self.exiting = true;
                        event_loop.exit();
                        return;
                    }
                    self.force_render = true;
                    if self.ui_is_active() || self.ui_was_active {
                        self.ui_dirty = true;
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale_factor = scale_factor.max(1.0);
                if let Some(window) = &self.window {
                    let physical = window.inner_size();
                    self.logical_w = f64::from(physical.width.max(1)) / self.scale_factor;
                    self.logical_h = f64::from(physical.height.max(1)) / self.scale_factor;
                    if let Some(renderer) = &mut self.renderer {
                        if let Err(err) = renderer
                            .resize(physical, (self.logical_w as f32, self.logical_h as f32))
                        {
                            self.fatal_error = Some(err);
                            self.exiting = true;
                            event_loop.exit();
                            return;
                        }
                        self.force_render = true;
                        if self.ui_is_active() || self.ui_was_active {
                            self.ui_dirty = true;
                        }
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let lx = position.x / self.scale_factor;
                let ly = position.y / self.scale_factor;
                if let Some(active) = self.input.cursor_moved(
                    lx,
                    ly,
                    Instant::now(),
                    self.logical_w,
                    self.logical_h,
                    &mut self.pet,
                    &mut self.decor,
                    &mut self.ball,
                    &mut self.fish,
                    &self.minigame,
                    &self.ui,
                ) {
                    if let Some(hwnd) = self.hwnd {
                        set_click_through(hwnd, !active);
                    }
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => {
                    let ui_hit = self.ui.contains(self.input.mouse_x, self.input.mouse_y);
                    if !egui_consumed && !ui_hit {
                        let outcome = self.input.on_left_down(
                            Instant::now(),
                            self.logical_h,
                            &mut self.pet,
                            &mut self.decor,
                            &mut self.ball,
                            &mut self.fish,
                            &mut self.minigame,
                            &mut self.ui,
                        );
                        if outcome.started_pet_drag {
                            self.audio.play(SoundCue::Blip);
                        } else if !outcome.celebrated
                            && !outcome.hit_minigame
                            && !outcome.consumed_by_ui
                            && !self.input.is_dragging()
                        {
                            if let Some(species) = self.friends.pet_friend(
                                self.input.mouse_x,
                                self.input.mouse_y,
                                &mut self.pet,
                            ) {
                                self.ui.toast(
                                    format!("{} çok mutlu! ♥", species.display_name()),
                                    Duration::from_millis(2000),
                                    Instant::now(),
                                );
                            }
                        }
                        self.update_interactive();
                    }
                }
                ElementState::Released => {
                    let outcome = self.input.on_left_up(
                        &mut self.pet,
                        &mut self.decor,
                        &mut self.ball,
                        &mut self.fish,
                    );
                    if outcome.save_needed {
                        self.save_now();
                    }
                    self.update_interactive();
                }
            },
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                if !egui_consumed
                    && self.input.on_right_down(
                        self.logical_w as f32,
                        self.logical_h as f32,
                        &self.pet,
                        &mut self.ui,
                    )
                {
                    self.update_interactive();
                }
            }
            WindowEvent::Focused(false) => {
                self.input.cancel_drag(
                    &mut self.pet,
                    &mut self.decor,
                    &mut self.ball,
                    &mut self.fish,
                );
                self.update_interactive();
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && event.logical_key == Key::Named(NamedKey::Escape) =>
            {
                let now = Instant::now();
                match self
                    .input
                    .on_escape(&mut self.pet, &mut self.minigame, &mut self.ui)
                {
                    EscapeOutcome::ClosedMinigame(reward) => {
                        self.show_minigame_reward(reward, now);
                        self.update_interactive();
                    }
                    EscapeOutcome::ClosedPanel => {
                        self.update_interactive();
                    }
                    EscapeOutcome::None => {}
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
            self.step_simulation(event_loop, now);
            if self.exiting {
                return;
            }
            let step = if self.window_visible {
                FRAME_INTERVAL
            } else {
                HIDDEN_POLL_INTERVAL
            };
            while self.next_frame <= now {
                self.next_frame += step;
            }
            if !self.smoke.enabled && self.window_visible {
                let ui_sig = self.ui_state_signature();
                if self.last_ui_sig != Some(ui_sig) {
                    self.ui_dirty = true;
                }
                let ui_repaint_due = self.next_ui_repaint.is_some_and(|t| now >= t);
                if self.force_render
                    || self.ui_dirty
                    || self.ui_was_active != self.ui_is_active()
                    || ui_repaint_due
                    || self.world_is_dirty()
                {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            }
        }

        if self.smoke.enabled && now.duration_since(self.boot_at) >= self.smoke.duration {
            if let Some(dump_path) = self.smoke.dump_path.clone() {
                let warmup = self.run_ui_frame(now);
                if let (Some(renderer), Some((delta, _, _))) = (&mut self.renderer, warmup) {
                    renderer.apply_egui_textures(&delta);
                }
                let ui_bundle = self.run_ui_frame(now);
                let input = WorldRenderInput {
                    width: self.logical_w as f32,
                    height: self.logical_h as f32,
                    pet: &self.pet,
                    decor: &self.decor,
                    friends: &self.friends,
                    ball: self.ball.as_ref(),
                    fish: self.fish.as_ref(),
                    minigame: &self.minigame,
                    particles: Some(&self.particles),
                };
                if let Some(renderer) = &mut self.renderer {
                    let ui_frame = ui_bundle
                        .as_ref()
                        .map(|(textures_delta, jobs, ppp)| UiFrame {
                            textures_delta,
                            paint_jobs: jobs,
                            pixels_per_point: *ppp,
                        });
                    if let Err(err) = renderer.render_to_png(&input, ui_frame, &dump_path) {
                        self.fatal_error = Some(err);
                    }
                }
            }
            println!("[smoke] ok, exiting");
            self.shutdown_dev();
            self.exiting = true;
            event_loop.exit();
            return;
        }

        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.shutdown_dev();
        self.save_now();
    }
}

fn main() -> ExitCode {
    let Some(_instance) = SingleInstance::acquire(SINGLE_INSTANCE_MUTEX) else {
        return ExitCode::SUCCESS;
    };

    let assets_dir = resolve_assets_dir();
    let assets = match SpriteAssets::load_or_embedded(assets_dir.as_deref()) {
        Ok(a) => Arc::new(a),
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
