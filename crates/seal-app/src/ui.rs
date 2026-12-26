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
pub const SHOP_WIDTH: f32 = 620.0;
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
    Dance,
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
    Variant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ShopTab {
    #[default]
    All,
    Variants,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ShopSlotFilter {
    #[default]
    All,
    Head,
    Face,
    Neck,
    Back,
}

impl ShopSlotFilter {
    pub fn matches(self, slot: Slot) -> bool {
        match self {
            Self::All => true,
            Self::Head => slot == Slot::Head,
            Self::Face => slot == Slot::Face,
            Self::Neck => slot == Slot::Neck,
            Self::Back => slot == Slot::Back,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ShopOwnedFilter {
    #[default]
    All,
    Owned,
    Available,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ShopPreviewItem {
    pub kind: ShopItemKind,
    pub id: String,
}

/// Folds Turkish diacritics & case so e.g. "tac", "Taç", "GOZLUK", "gözlük" all match seamlessly.
pub fn fold_turkish_search(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let mapped = match ch {
            'İ' | 'I' | 'ı' | 'i' => 'i',
            'Ş' | 'ş' => 's',
            'Ğ' | 'ğ' => 'g',
            'Ü' | 'ü' => 'u',
            'Ö' | 'ö' => 'o',
            'Ç' | 'ç' => 'c',
            other => other.to_ascii_lowercase(),
        };
        out.push(mapped);
    }
    out
}

pub fn matches_shop_query(query_folded: &str, name: &str, id: &str, extra: &str) -> bool {
    if query_folded.is_empty() {
        return true;
    }
    let hay_name = fold_turkish_search(name);
    let hay_id = fold_turkish_search(id);
    let hay_extra = fold_turkish_search(extra);
    hay_name.contains(query_folded)
        || hay_id.contains(query_folded)
        || hay_extra.contains(query_folded)
}

#[derive(Default)]
pub struct ShopTextureCache {
    loaded: bool,
    accessories: HashMap<String, TextureHandle>,
    accessory_thumbs: HashMap<String, TextureHandle>,
    decor: HashMap<String, TextureHandle>,
    variants: HashMap<String, TextureHandle>,
    heart: Option<TextureHandle>,
    star: Option<TextureHandle>,
    preview_pose_key: Option<(String, String)>,
    preview_pose_tex: Option<TextureHandle>,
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

            let thumb = crate::sprites::crop_square_thumbnail(img, 2);
            let thumb_handle = ctx.load_texture(
                format!("shop_acc_thumb_{id}"),
                premul_bgra_to_color_image(&thumb),
                TextureOptions::NEAREST,
            );
            self.accessory_thumbs.insert(id.clone(), thumb_handle);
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
        if let Some(idle) = assets.seal.get("idle") {
            for var in seal_core::SEAL_VARIANTS {
                let preview = crate::sprites::seal_variant_preview(idle, var);
                let color_image = premul_bgra_to_color_image(&preview);
                let handle = ctx.load_texture(
                    format!("shop_var_{}", var.id),
                    color_image,
                    TextureOptions::NEAREST,
                );
                self.variants.insert(var.id.to_owned(), handle);
            }
        }
        if let Some(heart) = assets.props.get("heart") {
            self.heart = Some(ctx.load_texture(
                "shop_prop_heart",
                premul_bgra_to_color_image(heart),
                TextureOptions::NEAREST,
            ));
        }
        if let Some(star) = assets.props.get("star") {
            self.star = Some(ctx.load_texture(
                "shop_prop_star",
                premul_bgra_to_color_image(star),
                TextureOptions::NEAREST,
            ));
        }
    }

    pub fn accessory(&self, id: &str) -> Option<TextureId> {
        self.accessories.get(id).map(TextureHandle::id)
    }

    pub fn accessory_thumb(&self, id: &str) -> Option<TextureId> {
        self.accessory_thumbs
            .get(id)
            .or_else(|| self.accessories.get(id))
            .map(TextureHandle::id)
    }

    pub fn decor(&self, id: &str) -> Option<TextureId> {
        self.decor.get(id).map(TextureHandle::id)
    }

    pub fn variant(&self, id: &str) -> Option<TextureId> {
        self.variants.get(id).map(TextureHandle::id)
    }

    pub fn heart(&self) -> Option<TextureId> {
        self.heart.as_ref().map(TextureHandle::id)
    }

    pub fn star(&self) -> Option<TextureId> {
        self.star.as_ref().map(TextureHandle::id)
    }

    /// Lazily recolors & caches a single 48x48 pose frame for the live preview stage.
    pub fn ensure_preview_pose(
        &mut self,
        ctx: &Context,
        assets: &SpriteAssets,
        variant_id: &str,
        clip_name: &str,
    ) -> Option<TextureId> {
        let key = (variant_id.to_owned(), clip_name.to_owned());
        if self.preview_pose_key.as_ref() == Some(&key) {
            return self.preview_pose_tex.as_ref().map(TextureHandle::id);
        }
        let strip = assets
            .seal
            .get(clip_name)
            .or_else(|| assets.seal.get("idle"))?;
        let var = seal_core::variant_or_classic(variant_id);
        let frame = crate::sprites::seal_variant_preview(strip, var);
        let handle = ctx.load_texture(
            "shop_preview_pose",
            premul_bgra_to_color_image(&frame),
            TextureOptions::NEAREST,
        );
        let id = handle.id();
        self.preview_pose_key = Some(key);
        self.preview_pose_tex = Some(handle);
        Some(id)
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
    pub shop_search: String,
    pub shop_slot_filter: ShopSlotFilter,
    pub shop_owned_filter: ShopOwnedFilter,
    pub shop_preview: Option<ShopPreviewItem>,
    shop_hover_preview: Option<ShopPreviewItem>,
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
            shop_search: String::new(),
            shop_slot_filter: ShopSlotFilter::All,
            shop_owned_filter: ShopOwnedFilter::All,
            shop_preview: None,
            shop_hover_preview: None,
            panel_rects: Vec::new(),
            last_menu_size: Vec2::new(MENU_WIDTH, 380.0),
            last_stats_size: Vec2::new(STATS_WIDTH, 165.0),
            shop_textures: ShopTextureCache::default(),
        }
    }

    pub fn shop_ui_hash(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        self.shop_search.hash(h);
        (self.shop_slot_filter as u8).hash(h);
        (self.shop_owned_filter as u8).hash(h);
        if let Some(p) = &self.shop_preview {
            1u8.hash(h);
            (p.kind as u8).hash(h);
            p.id.hash(h);
        } else {
            0u8.hash(h);
        }
        if let Some(p) = &self.shop_hover_preview {
            1u8.hash(h);
            (p.kind as u8).hash(h);
            p.id.hash(h);
        } else {
            0u8.hash(h);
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
        self.shop_hover_preview = None;
        let w = SHOP_WIDTH.min((viewport_w - 24.0).max(320.0));
        let h = (viewport_h * 0.78).clamp(320.0, 560.0);
        let size = Vec2::new(w, h);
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
                self.render_shop_panel(ctx, assets, pet, decor, tab, viewport);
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
                (MenuCommand::Dance, "♪  Dans et"),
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
        assets: &SpriteAssets,
        pet: &Pet,
        decor: &DecorManager,
        active_tab: ShopTab,
        viewport: (f32, f32),
    ) {
        let catalog = &assets.shop;
        let panel_w = SHOP_WIDTH.min((viewport.0 - 24.0).max(360.0));
        let inner_w = panel_w - 28.0;
        let max_body_h = ((viewport.1 * 0.78) - 122.0).clamp(190.0, 420.0);
        let preview_col_w = if inner_w >= 510.0 { 208.0 } else { 156.0 };
        let grid_col_w = (inner_w - preview_col_w - 14.0).max(160.0);

        let query_folded = fold_turkish_search(self.shop_search.trim());
        let total_items =
            seal_core::SEAL_VARIANTS.len() + catalog.accessories.len() + catalog.decor.len();
        let owned_total = seal_core::SEAL_VARIANTS
            .iter()
            .filter(|v| pet.owns_variant(v.id))
            .count()
            + catalog
                .accessories
                .iter()
                .filter(|a| pet.owns(&a.id))
                .count()
            + catalog.decor.iter().filter(|d| pet.owns(&d.id)).count();

        let owned_filter_match = |owned: bool| match self.shop_owned_filter {
            ShopOwnedFilter::All => true,
            ShopOwnedFilter::Owned => owned,
            ShopOwnedFilter::Available => !owned,
        };

        struct CardEntry {
            kind: ShopItemKind,
            id: String,
            name: String,
            sub: String,
            owned: bool,
            active: bool,
            enabled: bool,
            action_label: String,
            tex: Option<TextureId>,
        }

        let mut cards: Vec<CardEntry> = Vec::new();
        let show_var = matches!(active_tab, ShopTab::All | ShopTab::Variants);
        let show_acc = matches!(active_tab, ShopTab::All | ShopTab::Accessories);
        let show_dec = matches!(active_tab, ShopTab::All | ShopTab::Decor);

        if show_var {
            for var in seal_core::SEAL_VARIANTS {
                let owned = pet.owns_variant(var.id);
                if !owned_filter_match(owned) {
                    continue;
                }
                if !matches_shop_query(&query_folded, var.name, var.id, "fok kurk varyasyon renk") {
                    continue;
                }
                let selected = pet.variant == var.id;
                cards.push(CardEntry {
                    kind: ShopItemKind::Variant,
                    id: var.id.to_owned(),
                    name: var.name.to_owned(),
                    sub: if selected {
                        "Seçili kürk".to_owned()
                    } else if owned {
                        "Açık · Kürk".to_owned()
                    } else {
                        "Özel kürk".to_owned()
                    },
                    owned,
                    active: selected,
                    enabled: !selected && (owned || pet.coins >= u64::from(var.price)),
                    action_label: if selected {
                        "Seçili".to_owned()
                    } else if owned {
                        "Seç".to_owned()
                    } else {
                        format!("{} 🐟", var.price)
                    },
                    tex: self.shop_textures.variant(var.id),
                });
            }
        }

        if show_acc {
            for item in &catalog.accessories {
                if active_tab == ShopTab::Accessories && !self.shop_slot_filter.matches(item.slot) {
                    continue;
                }
                let owned = pet.owns(&item.id);
                if !owned_filter_match(owned) {
                    continue;
                }
                let slot_txt = slot_label(item.slot);
                if !matches_shop_query(
                    &query_folded,
                    &item.name,
                    &item.id,
                    &format!("aksesuar {slot_txt} sapka"),
                ) {
                    continue;
                }
                let equipped = pet.equipped.get(&item.slot).is_some_and(|e| e == &item.id);
                cards.push(CardEntry {
                    kind: ShopItemKind::Accessory,
                    id: item.id.clone(),
                    name: item.name.clone(),
                    sub: if equipped {
                        format!("{slot_txt} · Takılı")
                    } else if owned {
                        format!("{slot_txt} · Dolapta")
                    } else {
                        slot_txt.to_owned()
                    },
                    owned,
                    active: equipped,
                    enabled: owned || pet.coins >= u64::from(item.price),
                    action_label: if owned {
                        if equipped {
                            "Çıkar".to_owned()
                        } else {
                            "Tak".to_owned()
                        }
                    } else {
                        format!("{} 🐟", item.price)
                    },
                    tex: self.shop_textures.accessory(&item.id),
                });
            }
        }

        if show_dec {
            for item in &catalog.decor {
                let owned = pet.owns(&item.id);
                if !owned_filter_match(owned) {
                    continue;
                }
                if !matches_shop_query(&query_folded, &item.name, &item.id, "sus dekor masaustu") {
                    continue;
                }
                let placed = decor.has(&item.id);
                cards.push(CardEntry {
                    kind: ShopItemKind::Decor,
                    id: item.id.clone(),
                    name: item.name.clone(),
                    sub: if placed {
                        "Masaüstünde".to_owned()
                    } else if owned {
                        "Dolapta".to_owned()
                    } else {
                        "Masaüstü süsü".to_owned()
                    },
                    owned,
                    active: placed,
                    enabled: owned || pet.coins >= u64::from(item.price),
                    action_label: if owned {
                        if placed {
                            "Kaldır".to_owned()
                        } else {
                            "Koy".to_owned()
                        }
                    } else {
                        format!("{} 🐟", item.price)
                    },
                    tex: self.shop_textures.decor(&item.id),
                });
            }
        }

        // Resolve which item is currently showcased in the live preview stage.
        let mut hovered_this_frame: Option<ShopPreviewItem> = None;
        let preview_target: Option<ShopPreviewItem> = self
            .shop_hover_preview
            .clone()
            .or_else(|| self.shop_preview.clone())
            .or_else(|| {
                cards.first().map(|c| ShopPreviewItem {
                    kind: c.kind,
                    id: c.id.clone(),
                })
            });

        let preview_meta = preview_target.as_ref().and_then(|target| match target.kind {
            ShopItemKind::Variant => seal_core::find_variant(&target.id).map(|v| {
                let owned = pet.owns_variant(v.id);
                let active = pet.variant == v.id;
                (
                    ShopItemKind::Variant,
                    v.id.to_owned(),
                    v.name.to_owned(),
                    "Kürk varyasyonu".to_owned(),
                    v.price,
                    owned,
                    active,
                    !active && (owned || pet.coins >= u64::from(v.price)),
                    if active {
                        "Seçili".to_owned()
                    } else if owned {
                        "Seç".to_owned()
                    } else {
                        format!("Satın al · {} 🐟", v.price)
                    },
                    None,
                )
            }),
            ShopItemKind::Accessory => catalog.find_accessory(&target.id).map(|a| {
                let owned = pet.owns(&a.id);
                let active = pet.equipped.get(&a.slot).is_some_and(|e| e == &a.id);
                (
                    ShopItemKind::Accessory,
                    a.id.clone(),
                    a.name.clone(),
                    format!("Aksesuar · {}", slot_label(a.slot)),
                    a.price,
                    owned,
                    active,
                    owned || pet.coins >= u64::from(a.price),
                    if owned {
                        if active {
                            "Çıkar".to_owned()
                        } else {
                            "Tak".to_owned()
                        }
                    } else {
                        format!("Satın al · {} 🐟", a.price)
                    },
                    Some(a.slot),
                )
            }),
            ShopItemKind::Decor => catalog.find_decor(&target.id).map(|d| {
                let owned = pet.owns(&d.id);
                let active = decor.has(&d.id);
                (
                    ShopItemKind::Decor,
                    d.id.clone(),
                    d.name.clone(),
                    "Masaüstü süsü".to_owned(),
                    d.price,
                    owned,
                    active,
                    owned || pet.coins >= u64::from(d.price),
                    if owned {
                        if active {
                            "Kaldır".to_owned()
                        } else {
                            "Masaüstüne koy".to_owned()
                        }
                    } else {
                        format!("Satın al · {} 🐟", d.price)
                    },
                    None,
                )
            }),
        });

        let anim_time = ctx.input(|i| i.time) as f32;
        let mut close_clicked = false;
        let mut next_tab = None;
        let mut triggered_action: Option<UiAction> = None;

        // Pre-warm the single preview pose texture before drawing.
        let preview_variant_id = match preview_meta.as_ref().map(|m| (m.0, m.1.as_str())) {
            Some((ShopItemKind::Variant, id)) => id.to_owned(),
            _ => pet.variant.clone(),
        };
        let preview_clip = match preview_meta.as_ref().map(|m| m.0) {
            Some(ShopItemKind::Decor) => "wave",
            Some(ShopItemKind::Variant | ShopItemKind::Accessory) | None => "idle",
        };
        let preview_seal_tex = self.shop_textures.ensure_preview_pose(
            ctx,
            assets,
            &preview_variant_id,
            preview_clip,
        );

        let area_resp = Area::new(Id::new("fok_shop_panel"))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .order(Order::Foreground)
            .fade_in(false)
            .show(ctx, |ui| {
                show_pixel_panel(ui, Margin::symmetric(12.0, 10.0), |ui| {
                    ui.set_width(inner_w);

                    // ── Header Bar ─────────────────────────────────────────────
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("MAĞAZA").color(FG_TITLE).size(13.0));
                        Frame::none()
                            .fill(SHADOW_RING)
                            .stroke(Stroke::new(1.0_f32, TRACK_BORDER))
                            .inner_margin(Margin::symmetric(5.0, 1.0))
                            .rounding(Rounding::ZERO)
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("{owned_total}/{total_items}"))
                                        .color(FG_MUTED)
                                        .size(10.0),
                                );
                            });

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    Button::new(RichText::new("✕").color(FG_MUTED).size(14.0))
                                        .frame(false),
                                )
                                .clicked()
                            {
                                close_clicked = true;
                            }
                            Frame::none()
                                .fill(Color32::from_rgb(0x28, 0x22, 0x16))
                                .stroke(Stroke::new(1.0_f32, FG_GOLD))
                                .inner_margin(Margin::symmetric(7.0, 2.0))
                                .rounding(Rounding::ZERO)
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!("{} 🐟", pet.coins))
                                            .color(FG_GOLD)
                                            .size(11.0),
                                    );
                                });
                        });
                    });

                    ui.add_space(6.0);

                    // ── Row 1: Search Bar + Ownership Toggle ───────────────────
                    ui.horizontal(|ui| {
                        let search_w = (inner_w - 196.0).clamp(160.0, 380.0);
                        Frame::none()
                            .fill(SHADOW_RING)
                            .stroke(Stroke::new(1.0_f32, BORDER_COLOR))
                            .inner_margin(Margin::symmetric(7.0, 3.0))
                            .rounding(Rounding::ZERO)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("⌕").color(FG_TITLE).size(11.5));
                                    let edit = egui::TextEdit::singleline(&mut self.shop_search)
                                        .hint_text("Ara: taç, pembe, pelerin, buz...")
                                        .desired_width(search_w - 38.0)
                                        .frame(false)
                                        .font(FontId::new(11.0, FontFamily::Monospace));
                                    ui.add(edit);
                                    if !self.shop_search.is_empty()
                                        && ui
                                            .add(
                                                Button::new(
                                                    RichText::new("✕").color(FG_MUTED).size(10.0),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                    {
                                        self.shop_search.clear();
                                    }
                                });
                            });

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            for (of, label) in [
                                (ShopOwnedFilter::Available, "Alınabilir"),
                                (ShopOwnedFilter::Owned, "Sahip"),
                                (ShopOwnedFilter::All, "Hepsi"),
                            ] {
                                let sel = self.shop_owned_filter == of;
                                let btn = Button::new(
                                    RichText::new(label)
                                        .color(if sel { FG_GOLD } else { FG_HINT })
                                        .size(9.5),
                                )
                                .fill(if sel { ROW_HOVER } else { BG_PANEL })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if sel { FG_GOLD } else { TRACK_BORDER },
                                ))
                                .min_size(Vec2::new(0.0, 22.0));
                                if ui.add(btn).clicked() {
                                    self.shop_owned_filter = of;
                                }
                            }
                        });
                    });

                    // ── Row 2: Category Tabs + Accessory Slot Pills ────────────
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        for (tab, label, count) in [
                            (ShopTab::All, "Tümü", total_items),
                            (ShopTab::Variants, "Foklar", seal_core::SEAL_VARIANTS.len()),
                            (ShopTab::Accessories, "Aksesuar", catalog.accessories.len()),
                            (ShopTab::Decor, "Süsler", catalog.decor.len()),
                        ] {
                            let selected = active_tab == tab;
                            let stroke_col = if selected { FG_TITLE } else { TRACK_BORDER };
                            let text_col = if selected { FG_TITLE } else { FG_MUTED };
                            let fill_col = if selected {
                                Color32::from_rgb(0x24, 0x38, 0x4e)
                            } else {
                                BG_PANEL
                            };
                            let btn = Button::new(
                                RichText::new(format!("{label} ({count})"))
                                    .color(text_col)
                                    .size(9.5),
                            )
                            .fill(fill_col)
                            .stroke(Stroke::new(1.0_f32, stroke_col))
                            .min_size(Vec2::new(0.0, 21.0));
                            if ui.add(btn).clicked() {
                                next_tab = Some(tab);
                            }
                        }

                        if active_tab == ShopTab::Accessories {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                for (sf, label) in [
                                    (ShopSlotFilter::Back, "Sırt"),
                                    (ShopSlotFilter::Neck, "Boyun"),
                                    (ShopSlotFilter::Face, "Yüz"),
                                    (ShopSlotFilter::Head, "Kafa"),
                                    (ShopSlotFilter::All, "Tümü"),
                                ] {
                                    let sel = self.shop_slot_filter == sf;
                                    let btn = Button::new(
                                        RichText::new(label)
                                            .color(if sel { Color32::WHITE } else { FG_HINT })
                                            .size(9.5),
                                    )
                                    .fill(if sel { BTN_BG } else { BG_PANEL })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if sel { FG_TITLE } else { TRACK_BORDER },
                                    ))
                                    .min_size(Vec2::new(0.0, 21.0));
                                    if ui.add(btn).clicked() {
                                        self.shop_slot_filter = sf;
                                    }
                                }
                            });
                        }
                    });

                    ui.add_space(6.0);
                    let (sep_rect, _) =
                        ui.allocate_exact_size(Vec2::new(inner_w, 1.0), Sense::hover());
                    ui.painter()
                        .rect_filled(sep_rect, Rounding::ZERO, TRACK_BORDER);
                    ui.add_space(6.0);

                    // ── Main Two-Column Split: Preview Stage | Item Grid ───────
                    ui.horizontal_top(|ui| {
                        // Left Column: Live Interactive Preview Stage
                        ui.vertical(|ui| {
                            ui.set_width(preview_col_w);
                            let stage_h = (preview_col_w * 0.78).clamp(132.0, 168.0);
                            render_shop_preview_stage(
                                ui,
                                preview_col_w,
                                stage_h,
                                &self.shop_textures,
                                preview_seal_tex,
                                pet,
                                preview_meta.as_ref().map(|m| (m.0, m.1.as_str(), m.9)),
                                anim_time,
                            );

                            ui.add_space(6.0);
                            if let Some((kind, id, name, sub, price, owned, active, enabled, label, _)) =
                                &preview_meta
                            {
                                Frame::none()
                                    .fill(ROW_HOVER)
                                    .stroke(Stroke::new(1.0_f32, TRACK_BORDER))
                                    .inner_margin(Margin::same(8.0))
                                    .rounding(Rounding::ZERO)
                                    .show(ui, |ui| {
                                        ui.set_width(preview_col_w - 18.0);
                                        ui.label(
                                            RichText::new(name).color(Color32::WHITE).size(12.0),
                                        );
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(sub).color(FG_HINT).size(9.5));
                                            if !*owned {
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(format!("{price} 🐟"))
                                                                .color(FG_GOLD)
                                                                .size(10.0),
                                                        );
                                                    },
                                                );
                                            }
                                        });

                                        let hint = match kind {
                                            ShopItemKind::Variant => {
                                                "Fok bu kürkle dans ediyor ✨"
                                            }
                                            ShopItemKind::Accessory => {
                                                "Mevcut kombininle önizleniyor"
                                            }
                                            ShopItemKind::Decor => {
                                                "Masaüstü sahnesi önizlemesi"
                                            }
                                        };
                                        ui.label(RichText::new(hint).color(FG_TITLE).size(9.0));
                                        ui.add_space(6.0);

                                        let (stroke_c, text_c, fill_c) = if *active {
                                            (GREEN_ON, GREEN_ON, Color32::from_rgb(0x1f, 0x35, 0x2c))
                                        } else if *owned {
                                            (FG_TITLE, Color32::WHITE, BTN_BG)
                                        } else if *enabled {
                                            (FG_GOLD, FG_GOLD, Color32::from_rgb(0x31, 0x2a, 0x1b))
                                        } else {
                                            (TRACK_BORDER, FG_HINT, SHADOW_RING)
                                        };
                                        let btn = Button::new(
                                            RichText::new(label).color(text_c).size(11.0),
                                        )
                                        .fill(fill_col_or(fill_c, *enabled))
                                        .stroke(Stroke::new(2.0_f32, stroke_c))
                                        .min_size(Vec2::new(ui.available_width(), 26.0));
                                        if ui.add_enabled(*enabled, btn).clicked() {
                                            if *kind == ShopItemKind::Decor && *owned {
                                                triggered_action =
                                                    Some(UiAction::DecorToggle { id: id.clone() });
                                            } else {
                                                triggered_action = Some(UiAction::ShopBuyOrEquip {
                                                    kind: *kind,
                                                    id: id.clone(),
                                                });
                                            }
                                        }
                                    });
                            }
                        });

                        ui.add_space(8.0);

                        // Right Column: Spacious 2-Column Card Grid
                        ui.vertical(|ui| {
                            ui.set_width(grid_col_w);
                            ScrollArea::vertical()
                                .id_salt("fok_shop_grid_scroll")
                                .max_height(max_body_h)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    if cards.is_empty() {
                                        ui.add_space(40.0);
                                        ui.vertical_centered(|ui| {
                                            ui.label(
                                                RichText::new("Aramayla eşleşen ürün yok")
                                                    .color(FG_MUTED)
                                                    .size(11.0),
                                            );
                                            ui.add_space(6.0);
                                            if ui
                                                .add(Button::new(
                                                    RichText::new("Filtreleri temizle")
                                                        .color(FG_TITLE)
                                                        .size(10.0),
                                                ))
                                                .clicked()
                                            {
                                                self.shop_search.clear();
                                                self.shop_slot_filter = ShopSlotFilter::All;
                                                self.shop_owned_filter = ShopOwnedFilter::All;
                                            }
                                        });
                                        return;
                                    }

                                    let card_gap = 6.0;
                                    let card_w = ((grid_col_w - card_gap - 12.0) * 0.5).max(118.0);

                                    for pair in cards.chunks(2) {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(card_gap, card_gap);
                                            for card in pair {
                                                let is_previewed = preview_meta
                                                    .as_ref()
                                                    .is_some_and(|m| m.0 == card.kind && m.1 == card.id);
                                                let resp = render_shop_card(
                                                    ui,
                                                    card_w,
                                                    card.tex,
                                                    &card.name,
                                                    &card.sub,
                                                    &card.action_label,
                                                    card.owned,
                                                    card.active,
                                                    card.enabled,
                                                    is_previewed,
                                                );
                                                if resp.hovered {
                                                    hovered_this_frame = Some(ShopPreviewItem {
                                                        kind: card.kind,
                                                        id: card.id.clone(),
                                                    });
                                                }
                                                if resp.select_clicked {
                                                    self.shop_preview = Some(ShopPreviewItem {
                                                        kind: card.kind,
                                                        id: card.id.clone(),
                                                    });
                                                }
                                                if resp.action_clicked {
                                                    self.shop_preview = Some(ShopPreviewItem {
                                                        kind: card.kind,
                                                        id: card.id.clone(),
                                                    });
                                                    if card.kind == ShopItemKind::Decor && card.owned
                                                    {
                                                        triggered_action =
                                                            Some(UiAction::DecorToggle {
                                                                id: card.id.clone(),
                                                            });
                                                    } else {
                                                        triggered_action =
                                                            Some(UiAction::ShopBuyOrEquip {
                                                                kind: card.kind,
                                                                id: card.id.clone(),
                                                            });
                                                    }
                                                }
                                            }
                                        });
                                        ui.add_space(card_gap);
                                    }
                                });
                        });
                    });
                });
            });

        self.shop_hover_preview = hovered_this_frame;
        self.panel_rects.push(area_resp.response.rect);

        // Request smooth subtle animation while the shop preview stage is visible.
        ctx.request_repaint_after(Duration::from_millis(80));

        if let Some(action) = triggered_action {
            self.pending_actions.push(action);
        }
        if let Some(tab) = next_tab {
            self.active = ActivePanel::Shop { tab };
            self.shop_slot_filter = ShopSlotFilter::All;
            self.pending_actions.push(UiAction::SelectTab(tab));
        }
        if close_clicked {
            self.shop_hover_preview = None;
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

fn fill_col_or(color: Color32, enabled: bool) -> Color32 {
    if enabled {
        color
    } else {
        SHADOW_RING
    }
}

struct ShopCardResponse {
    hovered: bool,
    select_clicked: bool,
    action_clicked: bool,
}

#[allow(clippy::too_many_arguments)]
fn render_shop_preview_stage(
    ui: &mut egui::Ui,
    w: f32,
    h: f32,
    textures: &ShopTextureCache,
    seal_pose_tex: Option<TextureId>,
    pet: &Pet,
    preview: Option<(ShopItemKind, &str, Option<Slot>)>,
    anim_time: f32,
) {
    let (stage_rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let painter = ui.painter_at(stage_rect);

    // Night-ice arctic mini-stage backdrop
    let sky_top = Color32::from_rgb(0x10, 0x19, 0x28);
    let sky_mid = Color32::from_rgb(0x17, 0x25, 0x3b);
    let floor_top = Color32::from_rgb(0x28, 0x3d, 0x56);
    let floor_body = Color32::from_rgb(0x1c, 0x2b, 0x3e);

    painter.rect_filled(stage_rect, Rounding::ZERO, sky_top);
    let mid_rect = Rect::from_min_max(
        Pos2::new(stage_rect.left(), stage_rect.top() + h * 0.42),
        Pos2::new(stage_rect.right(), stage_rect.bottom()),
    );
    painter.rect_filled(mid_rect, Rounding::ZERO, sky_mid);

    let floor_y = stage_rect.bottom() - 28.0;
    let floor_rect = Rect::from_min_max(
        Pos2::new(stage_rect.left(), floor_y),
        stage_rect.max,
    );
    painter.rect_filled(floor_rect, Rounding::ZERO, floor_body);
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(stage_rect.left(), floor_y), Vec2::new(w, 3.0)),
        Rounding::ZERO,
        floor_top,
    );

    // Crisp outer border frame
    painter.rect_stroke(
        stage_rect,
        Rounding::ZERO,
        Stroke::new(2.0_f32, BORDER_COLOR),
    );

    // Gentle drifting arctic snow specks
    for i in 0..8 {
        let fi = i as f32;
        let sx = stage_rect.left() + ((fi * 29.0 + anim_time * (8.0 + fi * 1.5)) % (w - 8.0)) + 4.0;
        let sy = stage_rect.top() + ((fi * 21.0 + anim_time * (14.0 + (i % 3) as f32 * 5.0)) % (floor_y - stage_rect.top() - 4.0)) + 2.0;
        let sz = if i % 3 == 0 { 3.0 } else { 2.0 };
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(sx, sy), Vec2::splat(sz)),
            Rounding::ZERO,
            Color32::from_rgba_unmultiplied(0xdf, 0xed, 0xf8, 130),
        );
    }

    // Subtle preview tag badge
    painter.text(
        Pos2::new(stage_rect.left() + 7.0, stage_rect.top() + 8.0),
        Align2::LEFT_TOP,
        "ÖNİZLEME",
        FontId::new(8.5, FontFamily::Monospace),
        FG_TITLE,
    );

    let full_uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    let is_decor = matches!(preview, Some((ShopItemKind::Decor, _, _)));
    let decor_id = match preview {
        Some((ShopItemKind::Decor, id, _)) => Some(id),
        _ => None,
    };

    // If previewing bunting, drape it across the top of the mini-stage!
    if decor_id == Some("bunting") {
        if let Some(dtex) = textures.decor("bunting") {
            let tile = 84.0_f32;
            let mut bx = stage_rect.left() - 6.0;
            while bx < stage_rect.right() {
                painter.image(
                    dtex,
                    Rect::from_min_size(Pos2::new(bx, stage_rect.top() + 4.0), Vec2::splat(tile)),
                    full_uv,
                    Color32::WHITE,
                );
                bx += tile - 8.0;
            }
        }
    }

    // Seal placement (nudged left if previewing a grounded decor beside it!)
    let seal_size = if is_decor && decor_id != Some("bunting") {
        92.0_f32
    } else {
        112.0_f32
    };
    let bob = match preview.map(|p| p.0) {
        Some(ShopItemKind::Variant) => -(anim_time * 7.5).sin().abs() * 6.0,
        Some(ShopItemKind::Accessory) => -(anim_time * 4.5).sin().abs() * 3.0,
        Some(ShopItemKind::Decor) => -(anim_time * 3.2).sin().abs() * 2.5,
        None => -(anim_time * 2.2).sin() * 1.5,
    };
    let seal_cx = if is_decor && decor_id != Some("bunting") {
        stage_rect.center().x - 32.0
    } else {
        stage_rect.center().x
    };
    let foot_y = floor_y + 10.0;
    let seal_rect = Rect::from_min_size(
        Pos2::new(
            seal_cx - seal_size * 0.5,
            foot_y - seal_size * (44.0 / 48.0) + bob,
        ),
        Vec2::splat(seal_size),
    );

    // Shadow under seal
    let sh_w = (seal_size * 0.62 + bob * 1.2).max(32.0);
    painter.rect_filled(
        Rect::from_center_size(Pos2::new(seal_cx, floor_y + 8.0), Vec2::new(sh_w, 7.0)),
        Rounding::same(4.0),
        Color32::from_rgba_unmultiplied(0x0b, 0x12, 0x20, 110),
    );

    // Draw grounded decor right beside the seal!
    if let Some(did) = decor_id.filter(|id| *id != "bunting") {
        if let Some(dtex) = textures.decor(did) {
            let dsz = 82.0_f32;
            let dbob = (anim_time * 2.2).sin() * 1.5;
            let dcx = stage_rect.center().x + 42.0;
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(dcx, floor_y + 8.0), Vec2::new(46.0, 6.0)),
                Rounding::same(3.0),
                Color32::from_rgba_unmultiplied(0x0b, 0x12, 0x20, 90),
            );
            painter.image(
                dtex,
                Rect::from_min_size(Pos2::new(dcx - dsz * 0.5, foot_y - dsz + dbob), Vec2::splat(dsz)),
                full_uv,
                Color32::WHITE,
            );
        }
    }

    // Draw the live seal pose
    if let Some(stex) = seal_pose_tex {
        painter.image(stex, seal_rect, full_uv, Color32::WHITE);
    }

    // Draw equipped accessories + previewed accessory replacing its slot
    let preview_acc = match preview {
        Some((ShopItemKind::Accessory, id, Some(slot))) => Some((slot, id)),
        _ => None,
    };
    for slot in [Slot::Back, Slot::Neck, Slot::Face, Slot::Head] {
        let acc_id = match preview_acc {
            Some((ps, pid)) if ps == slot => Some(pid),
            _ => pet.equipped.get(&slot).map(String::as_str),
        };
        if let Some(id) = acc_id {
            if let Some(atex) = textures.accessory(id) {
                painter.image(atex, seal_rect, full_uv, Color32::WHITE);
            }
        }
    }

    // Floating heart/star interaction particles in the stage!
    if preview.is_some() {
        let p_t = anim_time * 2.2;
        if let Some(htex) = textures.heart() {
            let hy = seal_rect.top() + 6.0 - (p_t.sin().abs() * 10.0);
            let hx = seal_rect.right() - 18.0 + (p_t * 0.7).cos() * 4.0;
            painter.image(
                htex,
                Rect::from_center_size(Pos2::new(hx, hy), Vec2::splat(16.0)),
                full_uv,
                Color32::WHITE,
            );
        }
        if let Some(stex) = textures.star() {
            let sa = ((anim_time * 4.0).sin() * 0.4 + 0.6).clamp(0.2, 1.0);
            let sc = Color32::from_rgba_unmultiplied(255, 255, 255, (sa * 255.0) as u8);
            let sx = seal_rect.left() + 14.0;
            let sy = seal_rect.top() + 24.0 + (anim_time * 3.0).cos() * 5.0;
            painter.image(
                stex,
                Rect::from_center_size(Pos2::new(sx, sy), Vec2::splat(14.0)),
                full_uv,
                sc,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_shop_card(
    ui: &mut egui::Ui,
    card_w: f32,
    tex_id: Option<TextureId>,
    name: &str,
    sub: &str,
    action_label: &str,
    owned: bool,
    active: bool,
    enabled: bool,
    is_previewed: bool,
) -> ShopCardResponse {
    let mut action_clicked = false;
    let border_col = if is_previewed {
        FG_TITLE
    } else if active {
        GREEN_ON
    } else {
        TRACK_BORDER
    };
    let bg_col = if is_previewed {
        Color32::from_rgb(0x22, 0x33, 0x48)
    } else {
        ROW_HOVER
    };

    let frame_resp = Frame::none()
        .fill(bg_col)
        .stroke(Stroke::new(if is_previewed { 2.0_f32 } else { 1.0_f32 }, border_col))
        .inner_margin(Margin::same(6.0))
        .rounding(Rounding::ZERO)
        .show(ui, |ui| {
            ui.set_width((card_w - 14.0).max(96.0));
            ui.horizontal(|ui| {
                // Thumbnail pedestal
                let (thumb_rect, _) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(thumb_rect, Rounding::ZERO, SHADOW_RING);
                p.rect_stroke(thumb_rect, Rounding::ZERO, Stroke::new(1.0_f32, TRACK_BORDER));
   Rounding::ZERO, Stroke::new(1.0_f32, TRACK_BORDER));
                if let Some(id) = tex_id {
                    p.image(
                        id,
                        thumb_rect.shrink(2.0),
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                if active {
                    p.rect_filled(
                        Rect::from_min_size(
                            Pos2::new(thumb_rect.right() - 10.0, thumb_rect.top()),
                            Vec2::splat(10.0),
                        ),
                        Rounding::ZERO,
                        GREEN_ON,
                    );
                    p.text(
                        Pos2::new(thumb_rect.right() - 5.0, thumb_rect.top() + 5.0),
                        Align2::CENTER_CENTER,
                        "✓",
                        FontId::new(8.0, FontFamily::Monospace),
                        SHADOW_RING,
                    );
                }

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(name)
                                .color(if is_previewed { Color32::WHITE } else { FG_TEXT })
                                .size(10.5),
                        )
                        .truncate(),
                    );
                    ui.add(
                        egui::Label::new(RichText::new(sub).color(FG_HINT).size(9.0)).truncate(),
                    );
                    ui.add_space(2.0);
                    let (btn_border, btn_text) = if active {
                        (GREEN_ON, GREEN_ON)
                    } else if owned {
                        (BORDER_COLOR, FG_TEXT)
                    } else if enabled {
                        (FG_GOLD, FG_GOLD)
                    } else {
                        (TRACK_BORDER, FG_HINT)
                    };
                    let btn = Button::new(RichText::new(action_label).color(btn_text).size(9.5))
                        .stroke(Stroke::new(1.0_f32, btn_border))
                        .fill(if active {
                            Color32::from_rgb(0x1f, 0x35, 0x2c)
                        } else {
                            BTN_BG
                        })
                        .min_size(Vec2::new(ui.available_width().max(52.0), 19.0));
                    if ui.add_enabled(enabled, btn).clicked() {
                        action_clicked = true;
                    }
                });
            });
        });

    let card_resp = frame_resp.response.interact(Sense::click());
    ShopCardResponse {
        hovered: card_resp.hovered(),
        select_clicked: card_resp.clicked() && !action_clicked,
        action_clicked,
    }
}
