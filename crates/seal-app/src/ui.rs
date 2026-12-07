use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Area, Button, Checkbox, Color32, ColorImage, Context, FontData, FontDefinitions,
    FontFamily, FontId, Frame, Id, Layout, Margin, Order, Pos2, Rect, RichText, Rounding,
    ScrollArea, Sense, Shadow, Slider, Stroke, TextStyle, TextureHandle, TextureId, TextureOptions,
    Vec2, Visuals,
};
use seal_core::dev::{DevConfig, RepoState};
use seal_core::world::{DecorManager, MiniGame, MiniGameMode};
use seal_core::{Pet, ShopCatalog, Slot};

use crate::sprites::{LoadedImage, SpriteAssets};

pub const STATS_AUTO_HIDE: Duration = Duration::from_secs(9);
pub const DEFAULT_TOAST_DURATION: Duration = Duration::from_millis(2600);
pub const SHOP_WIDTH: f32 = 340.0;
pub const DEV_WIDTH: f32 = 340.0;
pub const SETTINGS_WIDTH: f32 = 240.0;
pub const STATS_WIDTH: f32 = 210.0;
pub const MENU_WIDTH: f32 = 166.0;

const BG_PANEL: Color32 = Color32::from_rgb(0x1b, 0x24, 0x33);
const FG_TEXT: Color32 = Color32::from_rgb(0xdb, 0xe9, 0xf6);
const FG_TITLE: Color32 = Color32::from_rgb(0x8f, 0xd6, 0xf2);
const FG_GOLD: Color32 = Color32::from_rgb(0xff, 0xd1, 0x66);
const FG_MUTED: Color32 = Color32::from_rgb(0x9d, 0xb4, 0xcb);
const FG_HINT: Color32 = Color32::from_rgb(0x6d, 0x8a, 0xa8);
const BORDER_COLOR: Color32 = Color32::from_rgb(0x6d, 0x8a, 0xa8);
const SHADOW_RING: Color32 = Color32::from_rgb(0x10, 0x16, 0x1f);
const BTN_BG: Color32 = Color32::from_rgb(0x2f, 0x42, 0x58);
const BTN_HOVER: Color32 = Color32::from_rgb(0x3d, 0x56, 0x72);
const ROW_HOVER: Color32 = Color32::from_rgb(0x24, 0x32, 0x44);
const TRACK_BORDER: Color32 = Color32::from_rgb(0x33, 0x46, 0x5c);
const GREEN_ON: Color32 = Color32::from_rgb(0x9e, 0xe6, 0xa8);
const RED_OFF: Color32 = Color32::from_rgb(0xff, 0x8a, 0xa8);

const BAR_HUNGER: Color32 = Color32::from_rgb(0xff, 0xb2, 0x6b);
const BAR_HAPPINESS: Color32 = Color32::from_rgb(0xff, 0x8a, 0xa8);
const BAR_ENERGY: Color32 = Color32::from_rgb(0x8f, 0xd6, 0xf2);
const BAR_CLEAN: Color32 = Color32::from_rgb(0x9e, 0xe6, 0xa8);
const BAR_LOVE: Color32 = Color32::from_rgb(0xff, 0xd1, 0x66);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuCommand {
    Feed,
    Pet,
    Wash,
    Play,
    Friend,
    Sleep,
    Shop,
    GameFish,
    GameBubble,
    Stats,
    Settings,
    Dev,
    Hide,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShopItemKind {
    Accessory,
    Decor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ShopTab {
    #[default]
    All,
    Accessories,
    Decor,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SettingUpdate {
    Scale(i32),
    AlwaysOnTop(bool),
    Sound(bool),
    FollowCursor(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DevPanelAction {
    Toggle,
    Refresh,
    ChooseRepo,
    OpenRepo,
}

#[derive(Debug, Clone, PartialEq)]
pub enum UiAction {
    Command(MenuCommand),
    ShopBuyOrEquip { kind: ShopItemKind, id: String },
    DecorToggle { id: String },
    SettingChange(SettingUpdate),
    DevAction(DevPanelAction),
    SelectTab(ShopTab),
    Dismiss,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct DevServerSnapshot {
    pub started: bool,
    pub port: Option<u16>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastDevEventView {
    pub line: String,
    pub time_hms: String,
}

#[derive(Debug, Clone, Default)]
pub struct DevSnapshot {
    pub config: DevConfig,
    pub state: Option<RepoState>,
    pub server: DevServerSnapshot,
    pub last_event: Option<LastDevEventView>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ActivePanel {
    None,
    ContextMenu { x: f32, y: f32 },
    Stats { expires_at: Instant },
    Settings,
    Shop { tab: ShopTab },
    Dev,
}

#[derive(Debug, Clone)]
pub struct ToastMessage {
    pub text: String,
    pub expires_at: Instant,
}

#[derive(Default)]
pub struct ShopTextureCache {
    loaded: bool,
    accessories: HashMap<String, TextureHandle>,
    decor: HashMap<String, TextureHandle>,
}

fn premul_bgra_to_color_image(img: &LoadedImage) -> ColorImage {
    let pixels = img
        .premul_bgra
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[b, g, r, a]| Color32::from_rgba_premultiplied(r, g, b, a))
        .collect();
    ColorImage {
        size: [img.width as usize, img.height as usize],
        pixels,
    }
}

impl ShopTextureCache {
    pub fn ensure_loaded(&mut self, ctx: &Context, assets: &SpriteAssets) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        for (id, img) in &assets.accessories {
            let color_image = premul_bgra_to_color_image(img);
            let handle = ctx.load_texture(
                format!("shop_acc_{id}"),
                color_image,
                TextureOptions::NEAREST,
            );
            self.accessories.insert(id.clone(), handle);
        }
        for (id, img) in &assets.decor {
            let color_image = premul_bgra_to_color_image(img);
            let handle = ctx.load_texture(
                format!("shop_dec_{id}"),
                color_image,
                TextureOptions::NEAREST,
            );
            self.decor.insert(id.clone(), handle);
        }
    }

    pub fn accessory(&self, id: &str) -> Option<TextureId> {
        self.accessories.get(id).map(TextureHandle::id)
    }

    pub fn decor(&self, id: &str) -> Option<TextureId> {
        self.decor.get(id).map(TextureHandle::id)
    }
}

pub fn slot_label(slot: Slot) -> &'static str {
    match slot {
        Slot::Head => "Kafa",
        Slot::Face => "Yüz",
        Slot::Neck => "Boyun",
        Slot::Back => "Sırt",
    }
}

pub fn clamp_menu_pos(
    anchor_x: f32,
    anchor_y: f32,
    menu_w: f32,
    menu_h: f32,
    viewport_w: f32,
    viewport_h: f32,
) -> (f32, f32) {
    let max_x = (viewport_w - menu_w - 6.0).max(4.0);
    let max_y = (viewport_h - menu_h - 6.0).max(4.0);
    (anchor_x.clamp(4.0, max_x), anchor_y.clamp(4.0, max_y))
}

pub fn clamp_stats_pos(
    pet_center_x: f32,
    pet_y: f32,
    panel_w: f32,
    panel_h: f32,
    viewport_w: f32,
) -> (f32, f32) {
    let max_x = (viewport_w - panel_w - 6.0).max(4.0);
    let px = (pet_center_x - panel_w * 0.5).clamp(4.0, max_x);
    let py = (pet_y - panel_h - 12.0).max(4.0);
    (px, py)
}

pub fn repo_basename(repo: &str) -> String {
    let trimmed = repo.trim();
    if trimmed.is_empty() {
        return "—".to_owned();
    }
    Path::new(trimmed)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            trimmed
                .split(['/', '\\'])
                .rfind(|part| !part.is_empty())
                .unwrap_or("—")
                .to_owned()
        })
}

pub fn format_dev_branch(state: Option<&RepoState>) -> String {
    let Some(state) = state.filter(|s| s.ok) else {
        return "—".to_owned();
    };
    let mut out = if !state.status.branch.is_empty() {
        state.status.branch.clone()
    } else if state.status.detached {
        "detached".to_owned()
    } else {
        "repo".to_owned()
    };
    if state.status.ahead > 0 {
        out.push_str(&format!(" · ↑{}", state.status.ahead));
    }
    if state.status.behind > 0 {
        out.push_str(&format!(" · ↓{}", state.status.behind));
    }
    out
}

pub fn format_dev_dirty(state: Option<&RepoState>) -> String {
    let Some(state) = state else {
        return "—".to_owned();
    };
    if !state.ok {
        return state
            .error
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "—".to_owned());
    }
    if state.status.changes == 0 {
        return "temiz ✨".to_owned();
    }
    let mut parts = vec![format!("{} dosya", state.status.changes)];
    if state.status.staged > 0 {
        parts.push(format!("{} sahne", state.status.staged));
    }
    if state.status.untracked > 0 {
        parts.push(format!("{} yeni", state.status.untracked));
    }
    if state.status.conflicts > 0 {
        parts.push(format!("{} çakışma", state.status.conflicts));
    }
    parts.join(" · ")
}

pub fn format_dev_commit(state: Option<&RepoState>) -> String {
    let Some(commit) = state.and_then(|s| s.commit.as_ref()) else {
        return "—".to_owned();
    };
    let subject = if commit.subject.is_empty() {
        "isimsiz"
    } else {
        commit.subject.as_str()
    };
    format!("{} · {}", commit.hash, subject)
}

pub fn format_dev_server(snapshot: &DevSnapshot) -> String {
    if snapshot.server.started {
        let port = snapshot.server.port.unwrap_or(snapshot.config.port);
        format!("127.0.0.1:{port}")
    } else {
        snapshot
            .server
            .error
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "kapalı".to_owned())
    }
}

pub fn apply_shop_action(
    action: &UiAction,
    catalog: &ShopCatalog,
    pet: &mut Pet,
    decor: &mut DecorManager,
    world_w: f64,
    rng: &mut impl rand::Rng,
) -> Option<String> {
    match action {
        UiAction::ShopBuyOrEquip {
            kind: ShopItemKind::Accessory,
            id,
        } => {
            let item = catalog.find_accessory(id)?;
            if !pet.owns(id) {
                if !pet.buy(id, u64::from(item.price)) {
                    return Some("Yeterli balık paran yok 🐟".to_owned());
                }
                pet.toggle_equip(id, item.slot);
                return Some(format!("{} alındı ve takıldı!", item.name));
            }
            let equipped = pet.toggle_equip(id, item.slot);
            Some(if equipped {
                format!("{} takıldı", item.name)
            } else {
                format!("{} çıkarıldı", item.name)
            })
        }
        UiAction::ShopBuyOrEquip {
            kind: ShopItemKind::Decor,
            id,
        }
        | UiAction::DecorToggle { id } => {
            let item = catalog.find_decor(id)?;
            let toast = if !pet.owns(id) {
                if !pet.buy(id, u64::from(item.price)) {
                    return Some("Yeterli balık paran yok 🐟".to_owned());
                }
                let placed = decor.add(id, None, world_w, rng).is_some();
                if placed {
                    format!("{} masaüstüne kondu!", item.name)
                } else {
                    format!("{} alındı", item.name)
                }
            } else {
                let placed = decor.toggle(id, world_w, rng);
                if placed {
                    format!("{} yerleştirildi", item.name)
                } else {
                    format!("{} kaldırıldı", item.name)
                }
            };
            decor.write_to_pet(pet);
            Some(toast)
        }
        _ => None,
    }
}

fn find_windows_mono_font_bytes() -> Option<Vec<u8>> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(windir) = std::env::var_os("WINDIR").filter(|v| !v.is_empty()) {
        let fonts = PathBuf::from(windir).join("Fonts");
        candidates.push(fonts.join("CascadiaMono.ttf"));
        candidates.push(fonts.join("consola.ttf"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        candidates.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts")
                .join("CascadiaMono.ttf"),
        );
    }
    candidates.push(PathBuf::from("C:\\Windows\\Fonts\\CascadiaMono.ttf"));
    candidates.push(PathBuf::from("C:\\Windows\\Fonts\\consola.ttf"));

    for path in candidates {
        if let Ok(bytes) = std::fs::read(&path) {
            if !bytes.is_empty() {
                return Some(bytes);
            }
        }
    }
    None
}

fn find_windows_symbol_font_bytes() -> Option<Vec<u8>> {
    if let Some(windir) = std::env::var_os("WINDIR").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(windir).join("Fonts").join("seguisym.ttf");
        if let Ok(bytes) = std::fs::read(path) {
            if !bytes.is_empty() {
                return Some(bytes);
            }
        }
    }
    None
}

pub fn build_font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    if let Some(bytes) = find_windows_mono_font_bytes() {
        fonts.font_data.insert(
            "seal_mono".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
            fam.insert(0, "seal_mono".to_owned());
        }
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
            fam.insert(0, "seal_mono".to_owned());
        }
    }
    if let Some(sym_bytes) = find_windows_symbol_font_bytes() {
        fonts.font_data.insert(
            "segoe_sym".to_owned(),
            Arc::new(FontData::from_owned(sym_bytes)),
        );
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
            fam.push("segoe_sym".to_owned());
        }
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
            fam.push("segoe_sym".to_owned());
        }
    }
    fonts
}

pub fn seal_visuals() -> Visuals {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG_PANEL;
    visuals.window_fill = BG_PANEL;
    visuals.extreme_bg_color = SHADOW_RING;
    visuals.faint_bg_color = ROW_HOVER;
    visuals.window_stroke = Stroke::new(2.0_f32, BORDER_COLOR);
    visuals.window_rounding = Rounding::ZERO;
    visuals.menu_rounding = Rounding::ZERO;
    visuals.window_shadow = Shadow {
        offset: Vec2::new(6.0, 6.0),
        blur: 0.0,
        spread: 0.0,
        color: Color32::from_rgba_unmultiplied(0, 0, 0, 89),
    };
    visuals.popup_shadow = visuals.window_shadow;
    visuals.override_text_color = Some(FG_TEXT);

    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.weak_bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, TRACK_BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, FG_TEXT);
    visuals.widgets.noninteractive.rounding = Rounding::ZERO;

    visuals.widgets.inactive.bg_fill = BTN_BG;
    visuals.widgets.inactive.weak_bg_fill = BTN_BG;
    visuals.widgets.inactive.bg_stroke = Stroke::new(2.0_f32, BORDER_COLOR);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, FG_TEXT);
    visuals.widgets.inactive.rounding = Rounding::ZERO;

    visuals.widgets.hovered.bg_fill = BTN_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BTN_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(2.0_f32, BORDER_COLOR);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.rounding = Rounding::ZERO;

    visuals.widgets.active.bg_fill = BTN_HOVER;
    visuals.widgets.active.weak_bg_fill = BTN_HOVER;
    visuals.widgets.active.bg_stroke = Stroke::new(2.0_f32, FG_TITLE);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.rounding = Rounding::ZERO;

    visuals.selection.bg_fill = BTN_BG;
    visuals.selection.stroke = Stroke::new(1.0_f32, FG_TITLE);
    visuals
}

pub fn configure_egui_style(ctx: &Context) {
    ctx.options_mut(|o| o.preload_font_glyphs = false);
    ctx.set_fonts(build_font_definitions());
    ctx.set_visuals(seal_visuals());
    ctx.style_mut(|style| {
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(12.0, FontFamily::Monospace));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::new(12.0, FontFamily::Monospace));
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::new(12.0, FontFamily::Monospace));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::new(10.0, FontFamily::Monospace));
        style.spacing.item_spacing = Vec2::new(6.0, 5.0);
    });
}

fn show_pixel_panel(ui: &mut egui::Ui, margin: Margin, ui_add: impl FnOnce(&mut egui::Ui)) {
    let outer = Frame::none()
        .fill(SHADOW_RING)
        .inner_margin(Margin::same(2.0))
        .rounding(Rounding::ZERO)
        .shadow(Shadow {
            offset: Vec2::new(6.0, 6.0),
            blur: 0.0,
            spread: 0.0,
            color: Color32::from_rgba_unmultiplied(0, 0, 0, 89),
        });
    outer.show(ui, |ui| {
        let inner = Frame::none()
            .fill(BG_PANEL)
            .stroke(Stroke::new(2.0_f32, BORDER_COLOR))
            .rounding(Rounding::ZERO)
            .inner_margin(margin);
        inner.show(ui, ui_add);
    });
}

pub struct UiState {
    pub active: ActivePanel,
    pub toast: Option<ToastMessage>,
    pub dev: DevSnapshot,
    pub pending_actions: Vec<UiAction>,
    panel_rects: Vec<Rect>,
    last_menu_size: Vec2,
    last_stats_size: Vec2,
    shop_textures: ShopTextureCache,
}

impl Default for UiState {
    fn default() -> Self {
        Self::new()
    }
}

impl UiState {
    pub fn new() -> Self {
        Self {
            active: ActivePanel::None,
            toast: None,
            dev: DevSnapshot::default(),
            pending_actions: Vec::new(),
            panel_rects: Vec::new(),
            last_menu_size: Vec2::new(MENU_WIDTH, 380.0),
            last_stats_size: Vec2::new(STATS_WIDTH, 165.0),
            shop_textures: ShopTextureCache::default(),
        }
    }

    pub fn has_open_panel(&self) -> bool {
        !matches!(self.active, ActivePanel::None)
    }

    pub fn is_menu_open(&self) -> bool {
        matches!(self.active, ActivePanel::ContextMenu { .. })
    }

    pub fn is_shop_open(&self) -> bool {
        matches!(self.active, ActivePanel::Shop { .. })
    }

    pub fn open_menu(&mut self, x: f32, y: f32, viewport_w: f32, viewport_h: f32) {
        let (px, py) = clamp_menu_pos(
            x,
            y,
            self.last_menu_size.x,
            self.last_menu_size.y,
            viewport_w,
            viewport_h,
        );
        self.active = ActivePanel::ContextMenu { x: px, y: py };
        self.panel_rects = vec![Rect::from_min_size(Pos2::new(px, py), self.last_menu_size)];
    }

    pub fn show_stats(&mut self, pet: &Pet, viewport_w: f32, now: Instant) {
        let (px, py) = clamp_stats_pos(
            pet.center_x() as f32,
            pet.y as f32,
            self.last_stats_size.x,
            self.last_stats_size.y,
            viewport_w,
        );
        self.active = ActivePanel::Stats {
            expires_at: now + STATS_AUTO_HIDE,
        };
        self.panel_rects = vec![Rect::from_min_size(Pos2::new(px, py), self.last_stats_size)];
    }

    pub fn show_settings(&mut self, viewport_w: f32, viewport_h: f32) {
        self.active = ActivePanel::Settings;
        let size = Vec2::new(SETTINGS_WIDTH, 200.0);
        let min = Pos2::new(
            ((viewport_w - size.x) * 0.5).max(8.0),
            ((viewport_h - size.y) * 0.5).max(8.0),
        );
        self.panel_rects = vec![Rect::from_min_size(min, size)];
    }

    pub fn show_shop(&mut self, viewport_w: f32, viewport_h: f32) {
        self.active = ActivePanel::Shop { tab: ShopTab::All };
        let h = (viewport_h * 0.72).clamp(240.0, 520.0);
        let size = Vec2::new(SHOP_WIDTH, h);
        let min = Pos2::new(
            ((viewport_w - size.x) * 0.5).max(8.0),
            ((viewport_h - size.y) * 0.5).max(8.0),
        );
        self.panel_rects = vec![Rect::from_min_size(min, size)];
    }

    pub fn show_dev(&mut self, viewport_w: f32, viewport_h: f32) {
        self.active = ActivePanel::Dev;
        let size = Vec2::new(DEV_WIDTH, 280.0);
        let min = Pos2::new(
            ((viewport_w - size.x) * 0.5).max(8.0),
            ((viewport_h - size.y) * 0.5).max(8.0),
        );
        self.panel_rects = vec![Rect::from_min_size(min, size)];
    }

    pub fn hide_panels(&mut self) {
        self.active = ActivePanel::None;
        self.panel_rects.clear();
    }

    pub fn toast(&mut self, text: impl Into<String>, duration: Duration, now: Instant) {
        self.toast = Some(ToastMessage {
            text: text.into(),
            expires_at: now + duration,
        });
    }

    pub fn tick(&mut self, now: Instant) {
        if let ActivePanel::Stats { expires_at } = self.active {
            if now >= expires_at {
                self.hide_panels();
            }
        }
        if let Some(toast) = &self.toast {
            if now >= toast.expires_at {
                self.toast = None;
            }
        }
    }

    pub fn contains(&self, x: f64, y: f64) -> bool {
        if !self.has_open_panel() {
            return false;
        }
        let pos = Pos2::new(x as f32, y as f32);
        self.panel_rects.iter().any(|r| r.expand(4.0).contains(pos))
    }

    pub fn drain_actions(&mut self) -> Vec<UiAction> {
        std::mem::take(&mut self.pending_actions)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        ctx: &Context,
        assets: &SpriteAssets,
        pet: &Pet,
        decor: &DecorManager,
        minigame: &MiniGame,
        viewport: (f32, f32),
        now: Instant,
    ) {
        self.tick(now);
        self.panel_rects.clear();

        if minigame.active {
            self.render_minigame_overlay(ctx, minigame, viewport);
        }

        let active_snapshot = self.active.clone();
        match active_snapshot {
            ActivePanel::None => {}
            ActivePanel::ContextMenu { x, y } => {
                self.render_context_menu(ctx, pet, x, y, viewport);
            }
            ActivePanel::Stats { .. } => {
                self.render_stats_panel(ctx, pet, viewport);
            }
            ActivePanel::Settings => {
                self.render_settings_panel(ctx, pet);
            }
            ActivePanel::Shop { tab } => {
                self.shop_textures.ensure_loaded(ctx, assets);
                self.render_shop_panel(ctx, &assets.shop, pet, decor, tab, viewport);
            }
            ActivePanel::Dev => {
                self.render_dev_panel(ctx, viewport);
            }
        }

        if let Some(toast) = self.toast.clone() {
            self.render_toast(ctx, &toast.text, viewport);
        }
    }

    fn render_context_menu(
        &mut self,
        ctx: &Context,
        pet: &Pet,
        anchor_x: f32,
        anchor_y: f32,
        viewport: (f32, f32),
    ) {
        let (px, py) = clamp_menu_pos(
            anchor_x,
            anchor_y,
            self.last_menu_size.x,
            self.last_menu_size.y,
            viewport.0,
            viewport.1,
        );

        let sleep_label = if pet.sleeping {
            "☀  Uyandır"
        } else {
            "☾  Uyut"
        };

        let groups: [&[(MenuCommand, &str)]; 4] = [
            &[
                (MenuCommand::Feed, "🐟  Besle"),
                (MenuCommand::Pet, "♥  Sev"),
                (MenuCommand::Wash, "🛁  Yıka"),
                (MenuCommand::Play, "⚽  Oyna"),
                (MenuCommand::Friend, "🐧  Arkadaş çağır"),
                (MenuCommand::Sleep, sleep_label),
            ],
            &[
                (MenuCommand::Shop, "🛍  Mağaza"),
                (MenuCommand::GameFish, "🐟  Balık yakala"),
                (MenuCommand::GameBubble, "◎  Köpük patlat"),
            ],
            &[
                (MenuCommand::Stats, "📊  Durum"),
                (MenuCommand::Settings, "⚙  Ayarlar"),
                (MenuCommand::Dev, "💻  Geliştirici"),
            ],
            &[
                (MenuCommand::Hide, "👁  Gizle"),
                (MenuCommand::Quit, "✖  Çıkış"),
            ],
        ];

        let mut clicked_cmd = None;
        let area_resp = Area::new(Id::new("fok_context_menu"))
            .fixed_pos(Pos2::new(px, py))
            .order(Order::Foreground)
            .fade_in(false)
            .show(ctx, |ui| {
                show_pixel_panel(ui, Margin::same(4.0), |ui| {
                    ui.set_min_width(132.0);
                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
                    for (g_idx, group) in groups.iter().enumerate() {
                        if g_idx > 0 {
                            ui.add_space(2.0);
                            let (sep_rect, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width().max(120.0), 2.0),
                                Sense::hover(),
                            );
                            let inner = sep_rect.shrink2(Vec2::new(6.0, 0.0));
                            ui.painter()
                                .rect_filled(inner, Rounding::ZERO, TRACK_BORDER);
                            ui.add_space(2.0);
                        }
                        for &(cmd, label) in *group {
                            let row_w = ui.available_width().max(132.0);
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(row_w, 24.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(rect, Rounding::ZERO, BTN_BG);
                                let stroke = Stroke::new(2.0_f32, BORDER_COLOR);
                                let inset = rect.shrink(1.0);
                                ui.painter()
                                    .line_segment([inset.left_top(), inset.right_top()], stroke);
                                ui.painter().line_segment(
                                    [inset.right_top(), inset.right_bottom()],
                                    stroke,
                                );
                                ui.painter().line_segment(
                                    [inset.right_bottom(), inset.left_bottom()],
                                    stroke,
                                );
                                ui.painter()
                                    .line_segment([inset.left_bottom(), inset.left_top()], stroke);
                            }
                            let text_color = if resp.hovered() {
                                Color32::WHITE
                            } else {
                                FG_TEXT
                            };
                            ui.painter().text(
                                Pos2::new(rect.left() + 9.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                label,
                                FontId::new(12.0, FontFamily::Monospace),
                                text_color,
                            );
                            if resp.clicked() {
                                clicked_cmd = Some(cmd);
                            }
                        }
                    }
                });
            });

        self.last_menu_size = area_resp.response.rect.size();
        self.panel_rects.push(area_resp.response.rect);

        if let Some(cmd) = clicked_cmd {
            self.hide_panels();
            self.pending_actions.push(UiAction::Command(cmd));
        }
    }

    fn render_stats_panel(&mut self, ctx: &Context, pet: &Pet, viewport: (f32, f32)) {
        let (px, py) = clamp_stats_pos(
            pet.center_x() as f32,
            pet.y as f32,
            self.last_stats_size.x,
            self.last_stats_size.y,
            viewport.0,
        );

        let area_resp = Area::new(Id::new("fok_stats_panel"))
            .fixed_pos(Pos2::new(px, py))
            .order(Order::Foreground)
            .fade_in(false)
            .show(ctx, |ui| {
                show_pixel_panel(ui, Margin::symmetric(10.0, 8.0), |ui| {
                    ui.set_min_width(186.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(pet.name.to_uppercase())
                                .color(FG_TITLE)
                                .size(12.0),
                        );
                        ui.label(
                            RichText::new(format!("Sv.{}", pet.level()))
                                .color(FG_GOLD)
                                .size(11.0),
                        );
                    });
                    ui.add_space(3.0);

                    let bars = [
                        ("Tokluk", pet.needs.hunger, BAR_HUNGER),
                        ("Mutluluk", pet.needs.happiness, BAR_HAPPINESS),
                        ("Enerji", pet.needs.energy, BAR_ENERGY),
                        ("Temizlik", pet.needs.clean, BAR_CLEAN),
                        ("Sevgi", pet.needs.love, BAR_LOVE),
                    ];
                    for (label, val, fill) in bars {
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [62.0, 12.0],
                                egui::Label::new(RichText::new(label).color(FG_MUTED).size(11.0)),
                            );
                            let (track_rect, _) =
                                ui.allocate_exact_size(Vec2::new(104.0, 9.0), Sense::hover());
                            ui.painter()
                                .rect_filled(track_rect, Rounding::ZERO, TRACK_BORDER);
                            let inner = track_rect.shrink(1.0);
                            ui.painter().rect_filled(inner, Rounding::ZERO, SHADOW_RING);
                            let pct = (val / 100.0).clamp(0.0, 1.0) as f32;
                            if pct > 0.0 {
                                let fill_rect = Rect::from_min_size(
                                    inner.min,
                                    Vec2::new(inner.width() * pct, inner.height()),
                                );
                                ui.painter().rect_filled(fill_rect, Rounding::ZERO, fill);
                            }
                        });
                    }

                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Sağ tık: menü · Sürükle: taşı")
                            .color(FG_HINT)
                            .size(10.0),
                    );
                });
            });

        self.last_stats_size = area_resp.response.rect.size();
        self.panel_rects.push(area_resp.response.rect);
    }

    fn render_settings_panel(&mut self, ctx: &Context, pet: &Pet) {
        let mut scale = pet.scale as i32;
        let mut top = pet.settings.top;
        let mut sound = pet.settings.sound;
        let mut follow = pet.settings.follow;
        let mut close_clicked = false;

        let area_resp = Area::new(Id::new("fok_settings_panel"))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .order(Order::Foreground)
            .fade_in(false)
            .show(ctx, |ui| {
                show_pixel_panel(ui, Margin::symmetric(10.0, 8.0), |ui| {
                    ui.set_min_width(210.0);
                    ui.label(RichText::new("AYARLAR").color(FG_TITLE).size(12.0));
                    ui.add_space(4.0);

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Boyut").color(FG_TEXT).size(12.0));
                        let slider = Slider::new(&mut scale, 2..=5).step_by(1.0).show_value(true);
                        if ui.add(slider).changed() {
                            self.pending_actions
                                .push(UiAction::SettingChange(SettingUpdate::Scale(scale)));
                        }
                    });

                    if ui
                        .add(Checkbox::new(
                            &mut top,
                            RichText::new("Hep üstte").color(FG_TEXT).size(12.0),
                        ))
                        .changed()
                    {
                        self.pending_actions
                            .push(UiAction::SettingChange(SettingUpdate::AlwaysOnTop(top)));
                    }

                    if ui
                        .add(Checkbox::new(
                            &mut sound,
                            RichText::new("Ses").color(FG_TEXT).size(12.0),
                        ))
                        .changed()
                    {
                        self.pending_actions
                            .push(UiAction::SettingChange(SettingUpdate::Sound(sound)));
                    }

                    if ui
                        .add(Checkbox::new(
                            &mut follow,
                            RichText::new("Fareyi takip et").color(FG_TEXT).size(12.0),
                        ))
                        .changed()
                    {
                        self.pending_actions
                            .push(UiAction::SettingChange(SettingUpdate::FollowCursor(follow)));
                    }

                    ui.add_space(6.0);
                    if ui
                        .add_sized(
                            [ui.available_width().max(180.0), 26.0],
                            Button::new(RichText::new("Kapat").color(FG_TEXT).size(12.0)),
                        )
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });

        self.panel_rects.push(area_resp.response.rect);

        if close_clicked {
            self.hide_panels();
            self.pending_actions.push(UiAction::Dismiss);
        }
    }

    fn render_shop_panel(
        &mut self,
        ctx: &Context,
        catalog: &ShopCatalog,
        pet: &Pet,
        decor: &DecorManager,
        active_tab: ShopTab,
        viewport: (f32, f32),
    ) {
        let max_body_h = ((viewport.1 * 0.72) - 68.0).clamp(160.0, 460.0);
        let mut close_clicked = false;
        let mut next_tab = None;

        let area_resp = Area::new(Id::new("fok_shop_panel"))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .order(Order::Foreground)
            .fade_in(false)
            .show(ctx, |ui| {
                show_pixel_panel(ui, Margin::symmetric(10.0, 8.0), |ui| {
                    ui.set_width(SHOP_WIDTH - 24.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("MAĞAZA").color(FG_TITLE).size(12.0));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    Button::new(RichText::new("✕").color(FG_MUTED).size(13.0))
                                        .frame(false),
                                )
                                .clicked()
                            {
                                close_clicked = true;
                            }
                            ui.label(
                                RichText::new(format!("{} 🐟", pet.coins))
                                    .color(FG_GOLD)
                                    .size(11.0),
                            );
                        });
                    });

                    ui.horizontal(|ui| {
                        for (tab, label) in [
                            (ShopTab::All, "Tümü"),
                            (ShopTab::Accessories, "Aksesuarlar"),
                            (ShopTab::Decor, "Süsler"),
                        ] {
                            let selected = active_tab == tab;
                            let stroke_col = if selected { FG_TITLE } else { TRACK_BORDER };
                            let text_col = if selected { FG_TITLE } else { FG_MUTED };
                            let btn = Button::new(RichText::new(label).color(text_col).size(10.0))
                                .fill(if selected { ROW_HOVER } else { BG_PANEL })
                                .stroke(Stroke::new(1.0_f32, stroke_col));
                            if ui.add(btn).clicked() {
                                next_tab = Some(tab);
                            }
                        }
                    });

                    ui.add_space(4.0);

                    ScrollArea::vertical()
                        .id_salt("fok_shop_scroll")
                        .max_height(max_body_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let show_acc =
                                matches!(active_tab, ShopTab::All | ShopTab::Accessories);
                            let show_dec = matches!(active_tab, ShopTab::All | ShopTab::Decor);

                            if show_acc {
                                ui.label(RichText::new("AKSESUARLAR").color(FG_TITLE).size(10.0));
                                for item in &catalog.accessories {
                                    let owned = pet.owns(&item.id);
                                    let equipped =
                                        pet.equipped.get(&item.slot).is_some_and(|e| e == &item.id);
                                    let action_label = if owned {
                                        if equipped {
                                            "Çıkar".to_owned()
                                        } else {
                                            "Tak".to_owned()
                                        }
                                    } else {
                                        format!("{} 🐟", item.price)
                                    };
                                    let enabled = owned || pet.coins >= u64::from(item.price);
                                    let tex = self.shop_textures.accessory(&item.id);
                                    if render_shop_row(
                                        ui,
                                        tex,
                                        &item.name,
                                        slot_label(item.slot),
                                        &action_label,
                                        owned,
                                        equipped,
                                        enabled,
                                    ) {
                                        self.pending_actions.push(UiAction::ShopBuyOrEquip {
                                            kind: ShopItemKind::Accessory,
                                            id: item.id.clone(),
                                        });
                                    }
                                }
                            }

                            if show_dec {
                                if show_acc {
                                    ui.add_space(6.0);
                                }
                                ui.label(RichText::new("SÜSLER").color(FG_TITLE).size(10.0));
                                for item in &catalog.decor {
                                    let owned = pet.owns(&item.id);
                                    let placed = decor.has(&item.id);
                                    let sub = if placed {
                                        "Masaüstünde"
                                    } else if owned {
                                        "Dolapta"
                                    } else {
                                        "Satın alınmadı"
                                    };
                                    let action_label = if owned {
                                        if placed {
                                            "Kaldır".to_owned()
                                        } else {
                                            "Koy".to_owned()
                                        }
                                    } else {
                                        format!("{} 🐟", item.price)
                                    };
                                    let enabled = owned || pet.coins >= u64::from(item.price);
                                    let tex = self.shop_textures.decor(&item.id);
                                    if render_shop_row(
                                        ui,
                                        tex,
                                        &item.name,
                                        sub,
                                        &action_label,
                                        owned,
                                        placed,
                                        enabled,
                                    ) {
                                        if owned {
                                            self.pending_actions.push(UiAction::DecorToggle {
                                                id: item.id.clone(),
                                            });
                                        } else {
                                            self.pending_actions.push(UiAction::ShopBuyOrEquip {
                                                kind: ShopItemKind::Decor,
                                                id: item.id.clone(),
                                            });
                                        }
                                    }
                                }
                            }
                        });
                });
            });

        self.panel_rects.push(area_resp.response.rect);

        if let Some(tab) = next_tab {
            self.active = ActivePanel::Shop { tab };
            self.pending_actions.push(UiAction::SelectTab(tab));
        }
        if close_clicked {
            self.hide_panels();
            self.pending_actions.push(UiAction::Dismiss);
        }
    }

    fn render_dev_panel(&mut self, ctx: &Context, viewport: (f32, f32)) {
        let max_h = (viewport.1 * 0.80).clamp(200.0, 520.0);
        let enabled = self.dev.config.enabled;
        let state = self.dev.state.as_ref();
        let repo_label = repo_basename(&self.dev.config.repo);
        let branch_label = format_dev_branch(state);
        let dirty_label = format_dev_dirty(state);
        let commit_label = format_dev_commit(state);
        let server_label = format_dev_server(&self.dev);
        let event_label = self
            .dev
            .last_event
            .as_ref()
            .map(|e| format!("{} · {}", e.line, e.time_hms))
            .unwrap_or_else(|| "—".to_owned());

        let mut close_clicked = false;
        let mut dev_action = None;

        let area_resp = Area::new(Id::new("fok_dev_panel"))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .order(Order::Foreground)
            .fade_in(false)
            .show(ctx, |ui| {
                show_pixel_panel(ui, Margin::symmetric(10.0, 8.0), |ui| {
                    ui.set_width((DEV_WIDTH - 24.0).min(viewport.0 - 48.0).max(200.0));
                    ui.set_max_height(max_h);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("GELİŞTİRİCİ").color(FG_TITLE).size(12.0));
                        let badge_color = if enabled { GREEN_ON } else { RED_OFF };
                        let badge_text = if enabled { "AÇIK" } else { "KAPALI" };
                        Frame::none()
                            .stroke(Stroke::new(1.0_f32, badge_color))
                            .inner_margin(Margin::symmetric(4.0, 0.0))
                            .rounding(Rounding::ZERO)
                            .show(ui, |ui| {
                                ui.label(RichText::new(badge_text).color(badge_color).size(10.0));
                            });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    Button::new(RichText::new("✕").color(FG_MUTED).size(13.0))
                                        .frame(false),
                                )
                                .clicked()
                            {
                                close_clicked = true;
                            }
                        });
                    });

                    ui.add_space(4.0);
                    for (k, v) in [
                        ("Repo", repo_label),
                        ("Dal", branch_label),
                        ("Değişiklik", dirty_label),
                        ("Son commit", commit_label),
                        ("Bildirim", server_label),
                        ("Son olay", event_label),
                    ] {
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [84.0, 14.0],
                                egui::Label::new(RichText::new(k).color(FG_HINT).size(11.0)),
                            );
                            ui.add(
                                egui::Label::new(RichText::new(v).color(FG_TEXT).size(11.0))
                                    .truncate(),
                            );
                        });
                        let (sep_rect, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width().max(120.0), 1.0),
                            Sense::hover(),
                        );
                        ui.painter()
                            .rect_filled(sep_rect, Rounding::ZERO, ROW_HOVER);
                    }

                    ui.add_space(8.0);
                    let col_w = ((ui.available_width() - 6.0) * 0.5).max(80.0);
                    ui.horizontal(|ui| {
                        let toggle_label = if enabled {
                            "Dev modu: Kapat"
                        } else {
                            "Dev modu: Aç"
                        };
                        if ui
                            .add_sized(
                                [col_w, 26.0],
                                Button::new(RichText::new(toggle_label).color(FG_TEXT).size(11.0)),
                            )
                            .clicked()
                        {
                            dev_action = Some(DevPanelAction::Toggle);
                        }
                        if ui
                            .add_enabled(
                                enabled,
                                Button::new(RichText::new("Yenile").color(FG_TEXT).size(11.0))
                                    .min_size(Vec2::new(col_w, 26.0)),
                            )
                            .clicked()
                        {
                            dev_action = Some(DevPanelAction::Refresh);
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [col_w, 26.0],
                                Button::new(RichText::new("Repo seç…").color(FG_TEXT).size(11.0)),
                            )
                            .clicked()
                        {
                            dev_action = Some(DevPanelAction::ChooseRepo);
                        }
                        if ui
                            .add_sized(
                                [col_w, 26.0],
                                Button::new(RichText::new("Klasörü aç").color(FG_TEXT).size(11.0)),
                            )
                            .clicked()
                        {
                            dev_action = Some(DevPanelAction::OpenRepo);
                        }
                    });

                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("CLI:").color(FG_HINT).size(10.0));
                        ui.label(
                            RichText::new("fok-notify test pass")
                                .color(FG_GOLD)
                                .size(9.5),
                        );
                    });
                });
            });

        self.panel_rects.push(area_resp.response.rect);

        if let Some(action) = dev_action {
            self.pending_actions.push(UiAction::DevAction(action));
        }
        if close_clicked {
            self.hide_panels();
            self.pending_actions.push(UiAction::Dismiss);
        }
    }

    fn render_toast(&self, ctx: &Context, text: &str, viewport: (f32, f32)) {
        let max_w = (viewport.0 * 0.82).clamp(140.0, 560.0);
        Area::new(Id::new("fok_toast"))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -42.0))
            .order(Order::Tooltip)
            .interactable(false)
            .fade_in(false)
            .show(ctx, |ui| {
                show_pixel_panel(ui, Margin::symmetric(14.0, 7.0), |ui| {
                    ui.set_max_width(max_w);
                    ui.add(egui::Label::new(RichText::new(text).color(FG_TEXT).size(12.0)).wrap());
                });
            });
    }

    fn render_minigame_overlay(&self, ctx: &Context, minigame: &MiniGame, viewport: (f32, f32)) {
        let hud_w = 240.0_f32.min((viewport.0 - 24.0).max(40.0));
        let hud_x = ((viewport.0 - hud_w) * 0.5).round();
        let hud_y = 14.0_f32;
        let title = match minigame.mode {
            MiniGameMode::FishCatch => "🐟 Balık",
            MiniGameMode::BubblePop => "◎ Köpük",
        };
        let painter = ctx.layer_painter(egui::LayerId::new(
            Order::Foreground,
            Id::new("fok_minigame_hud"),
        ));
        painter.text(
            Pos2::new(hud_x + 8.0, hud_y + 11.0),
            Align2::LEFT_CENTER,
            format!("{title}  Skor: {}", minigame.score),
            FontId::new(11.0, FontFamily::Monospace),
            FG_TEXT,
        );
        painter.text(
            Pos2::new(hud_x + hud_w - 8.0, hud_y + 11.0),
            Align2::RIGHT_CENTER,
            format!("{:.0}s", minigame.time.ceil()),
            FontId::new(11.0, FontFamily::Monospace),
            FG_GOLD,
        );

        for pop in &minigame.pops {
            let alpha = ((pop.life / 0.8).clamp(0.0, 1.0) * 255.0) as u8;
            painter.text(
                Pos2::new(pop.x as f32, pop.y as f32),
                Align2::CENTER_CENTER,
                &pop.text,
                FontId::new(12.0, FontFamily::Monospace),
                Color32::from_rgba_unmultiplied(0xff, 0xd1, 0x66, alpha),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_shop_row(
    ui: &mut egui::Ui,
    tex_id: Option<TextureId>,
    name: &str,
    sub: &str,
    action_label: &str,
    owned: bool,
    active: bool,
    enabled: bool,
) -> bool {
    let mut clicked = false;
    let row_frame = Frame::none()
        .inner_margin(Margin::symmetric(4.0, 4.0))
        .rounding(Rounding::ZERO);
    row_frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            Frame::none()
                .fill(SHADOW_RING)
                .stroke(Stroke::new(1.0_f32, TRACK_BORDER))
                .rounding(Rounding::ZERO)
                .inner_margin(Margin::same(1.0))
                .show(ui, |ui| {
                    if let Some(id) = tex_id {
                        ui.image((id, Vec2::splat(36.0)));
                    } else {
                        ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    }
                });

            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 72.0).max(80.0));
                ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
                ui.label(RichText::new(name).color(FG_TEXT).size(11.0));
                ui.label(RichText::new(sub).color(FG_HINT).size(9.5));
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (border_col, text_col) = if active {
                    (GREEN_ON, GREEN_ON)
                } else if owned {
                    (TRACK_BORDER, FG_MUTED)
                } else {
                    (BORDER_COLOR, FG_TEXT)
                };
                let btn = Button::new(RichText::new(action_label).color(text_col).size(10.0))
                    .stroke(Stroke::new(2.0_f32, border_col))
                    .min_size(Vec2::new(62.0, 22.0));
                if ui.add_enabled(enabled, btn).clicked() {
                    clicked = true;
                }
            });
        });
    });
    clicked
}
