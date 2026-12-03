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
    apply_shop_action, configure_egui_style, repo_basename, DevPanelAction, DevServerSnapshot,
    LastDevEventView, MenuCommand, SettingUpdate, UiAction, UiState, DEFAULT_TOAST_DURATION,
};
use seal_audio::AudioPlayer;
use seal_core::dev::{DevConfig, DevEvent, DevLinkQueue, DevStore, RepoState};
use seal_core::pet::FEET;
use seal_core::world::{
    handle_fish_step, DecorManager, FriendsManager, MiniGame, MiniGameMode, Toy,
};
use seal_core::{read_save, write_save, AmbientState, Pet, SoundCue, UtilityAi, WorldHint};
use seal_platform::{
    ambient_snapshot, configure_overlay_window, cursor_pos_relative, dev_config_path,
    hwnd_from_window, is_autostart_enabled, local_time_hms, open_folder, probe_repo, save_path,
    set_always_on_top, set_autostart, set_click_through, work_area, DevServer, DevServerOptions,
    DevWatcher, DevWatcherConfig, SingleInstance, SystemGitRunner, AUTOSTART_SUBKEY,
    AUTOSTART_VALUE, DEFAULT_HOST, HWND,
};
use serde_json::json;
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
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

fn resolve_default_repo(assets_dir: &Path) -> String {
    if let Some(root) = assets_dir.parent() {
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

struct App {
    assets_dir: PathBuf,
    assets: SpriteAssets,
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
        let default_repo = resolve_default_repo(&assets_dir);
        let mut dev_store = DevStore::new(&dev_file, default_repo);
        let dev_config = dev_store.load();

        let (dev_tx, dev_rx) = mpsc::channel();
        let shared_repo_state = Arc::new(Mutex::new(None));

        let mut ui = UiState::new();
        ui.dev.config = dev_config.clone();

        let egui_ctx = egui::Context::default();
        configure_egui_style(&egui_ctx);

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
        if let Some(window) = &self.window {
            window.set_visible(visible);
        }
        if visible {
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
        if let Some(active) = self.input.update_interactive(
            self.logical_h,
            &self.pet,
            self.ball.as_ref(),
            self.fish.as_ref(),
            &self.decor,
            &self.minigame,
            &self.ui,
        ) {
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
                if self.ball.is_none() {
                    self.ball = Some(Toy::spawn_ball(w, h, &mut self.rng));
                }
                if let Some(ball) = &mut self.ball {
                    ball.throw_from_pet(&self.pet, w, h, &mut self.rng);
                    self.audio.play(SoundCue::Pop);
                }
            }
            MenuCommand::Friend => {
                self.friends.spawn_random(w, h, &mut self.rng);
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

    fn process_ui_actions(&mut self, event_loop: &ActiveEventLoop, now: Instant) {
        let actions = self.ui.drain_actions();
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
            ball_x: self.ball.as_ref().map_or(0.0, |b| b.x),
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
    ) -> Option<(
        egui::TexturesDelta,
        Vec<egui::ClippedPrimitive>,
        egui_wgpu::ScreenDescriptor,
    )> {
        let window = self.window.as_ref()?;
        let egui_state = self.egui_state.as_mut()?;
        let physical = window.inner_size();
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

        let paint_jobs = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [physical.width.max(1), physical.height.max(1)],
            pixels_per_point: full_output.pixels_per_point,
        };
        Some((full_output.textures_delta, paint_jobs, screen_descriptor))
    }

    fn render_frame(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let ui_bundle = self.run_ui_frame(now);
        self.process_ui_actions(event_loop, now);
        self.update_interactive();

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
        let ui_frame = ui_bundle
            .as_ref()
            .map(|(textures_delta, jobs, desc)| UiFrame {
                textures_delta,
                paint_jobs: jobs,
                screen_descriptor: desc,
            });

        match renderer.render(&input, ui_frame) {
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

        let egui_state = egui_winit::State::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &*window,
            Some(scale_factor as f32),
            None,
            None,
        );

        if !self.smoke.enabled {
            match TrayController::new(
                &self.assets_dir,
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
            "[boot] W={:.0} H={:.0} scale_factor={:.2} alpha_mode={:?} clips={}",
            self.logical_w,
            self.logical_h,
            self.scale_factor,
            renderer.alpha_mode(),
            self.assets.seal.len(),
        );

        self.renderer = Some(renderer);
        self.egui_state = Some(egui_state);
        self.window = Some(window);
        let now = Instant::now();
        self.open_smoke_panel_if_configured(now);
        self.last_tick = now;
        self.next_frame = now;
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let egui_consumed = match (&self.window, &mut self.egui_state) {
            (Some(w), Some(state)) => state.on_window_event(w, &event).consumed,
            _ => false,
        };

        match event {
            WindowEvent::CloseRequested => {
                self.save_now();
                self.shutdown_dev();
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
                if let Some(window) = &self.window {
                    window.request_redraw();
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
                };
                if let Some(renderer) = &mut self.renderer {
                    let ui_frame = ui_bundle
                        .as_ref()
                        .map(|(textures_delta, jobs, desc)| UiFrame {
                            textures_delta,
                            paint_jobs: jobs,
                            screen_descriptor: desc,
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
