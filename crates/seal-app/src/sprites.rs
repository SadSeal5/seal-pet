use std::borrow::Cow;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use seal_core::world::FriendsAtlas;
use seal_core::{Atlas, ShopCatalog};
use winit::window::Icon;

use crate::embedded_assets;

#[derive(Debug, Clone)]
pub struct LoadedImage {
    pub width: u32,
    pub height: u32,
    pub premul_bgra: Vec<u8>,
}

pub fn premultiply_rgba_to_bgra(pixels: &mut [u8]) {
    for px in pixels.as_chunks_mut::<4>().0 {
        let r = px[0];
        let g = px[1];
        let b = px[2];
        let a = u16::from(px[3]);
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else if a < 255 {
            px[0] = ((u16::from(b) * a + 127) / 255) as u8;
            px[1] = ((u16::from(g) * a + 127) / 255) as u8;
            px[2] = ((u16::from(r) * a + 127) / 255) as u8;
        } else {
            px[0] = b;
            px[2] = r;
        }
    }
}

pub fn load_asset_bytes(
    assets_dir: Option<&Path>,
    rel_path: &str,
) -> Result<Cow<'static, [u8]>, String> {
    if let Some(dir) = assets_dir {
        if !dir.is_dir() {
            return Err(format!("assets directory not found: {}", dir.display()));
        }
        let disk_path = dir.join(rel_path);
        if disk_path.is_file() {
            let bytes = fs::read(&disk_path)
                .map_err(|e| format!("failed to load {}: {e}", disk_path.display()))?;
            return Ok(Cow::Owned(bytes));
        }
    }
    embedded_assets::get(rel_path)
        .map(Cow::Borrowed)
        .ok_or_else(|| format!("missing asset: {rel_path}"))
}

fn load_asset_text(assets_dir: Option<&Path>, rel_path: &str) -> Result<String, String> {
    let bytes = load_asset_bytes(assets_dir, rel_path)?;
    let text =
        std::str::from_utf8(&bytes).map_err(|e| format!("invalid utf-8 in {rel_path}: {e}"))?;
    Ok(text.strip_prefix('\u{FEFF}').unwrap_or(text).to_owned())
}

pub fn decode_png_premul(bytes: &[u8], label: &str) -> Result<LoadedImage, String> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| format!("failed to load {label}: {e}"))?
        .into_rgba8();
    let (width, height) = img.dimensions();
    let mut premul_bgra = img.into_raw();
    premultiply_rgba_to_bgra(&mut premul_bgra);
    Ok(LoadedImage {
        width,
        height,
        premul_bgra,
    })
}

pub fn load_png_premul(assets_dir: Option<&Path>, rel_path: &str) -> Result<LoadedImage, String> {
    let bytes = load_asset_bytes(assets_dir, rel_path)?;
    decode_png_premul(&bytes, rel_path)
}

pub fn load_window_icon(assets_dir: Option<&Path>) -> Option<Icon> {
    for name in ["icon.png", "icon.ico", "tray.png"] {
        let Ok(bytes) = load_asset_bytes(assets_dir, name) else {
            continue;
        };
        if let Ok(img) = image::load_from_memory(&bytes) {
            let rgba = img.into_rgba8();
            let (w, h) = rgba.dimensions();
            if let Ok(icon) = Icon::from_rgba(rgba.into_raw(), w, h) {
                return Some(icon);
            }
        }
    }
    None
}

pub fn generate_white_pixel() -> LoadedImage {
    LoadedImage {
        width: 1,
        height: 1,
        premul_bgra: vec![255, 255, 255, 255],
    }
}

pub fn generate_ellipse_mask(size: u32) -> LoadedImage {
    let dim = size.max(4);
    let mut bgra = Vec::with_capacity((dim * dim * 4) as usize);
    let edge = 2.0 / dim as f32;
    for py in 0..dim {
        let ny = ((py as f32 + 0.5) / dim as f32 - 0.5) * 2.0;
        for px in 0..dim {
            let nx = ((px as f32 + 0.5) / dim as f32 - 0.5) * 2.0;
            let dist = (nx * nx + ny * ny).sqrt();
            let alpha = ((1.0 - dist) / edge + 0.5).clamp(0.0, 1.0);
            let a = (alpha * 255.0).round() as u8;
            bgra.extend_from_slice(&[a, a, a, a]);
        }
    }
    LoadedImage {
        width: dim,
        height: dim,
        premul_bgra: bgra,
    }
}

pub fn resolve_assets_dir() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("FOK_ASSETS_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            if path.join("seal/atlas.json").is_file() {
                return Some(path);
            }
        }
    }

    let mut candidates = Vec::new();
    candidates.push(PathBuf::from("assets"));

    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent();
        for _ in 0..4 {
            if let Some(d) = dir {
                candidates.push(d.join("assets"));
                dir = d.parent();
            }
        }
    }

    #[cfg(debug_assertions)]
    candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"));

    candidates
        .into_iter()
        .find(|candidate| candidate.join("seal/atlas.json").is_file())
}

#[derive(Debug, Clone)]
pub struct SpriteAssets {
    pub seal_atlas: Atlas,
    pub friends_atlas: FriendsAtlas,
    pub shop: ShopCatalog,
    pub seal: HashMap<String, LoadedImage>,
    pub friends: HashMap<String, LoadedImage>,
    pub props: HashMap<String, LoadedImage>,
    pub accessories: HashMap<String, LoadedImage>,
    pub decor: HashMap<String, LoadedImage>,
    pub white: LoadedImage,
    pub ellipse: LoadedImage,
}

impl SpriteAssets {
    pub fn load(assets_dir: &Path) -> Result<Self, String> {
        Self::load_or_embedded(Some(assets_dir))
    }

    pub fn load_embedded() -> Result<Self, String> {
        Self::load_or_embedded(None)
    }

    pub fn load_or_embedded(assets_dir: Option<&Path>) -> Result<Self, String> {
        let seal_json = load_asset_text(assets_dir, "seal/atlas.json")?;
        let seal_atlas = Atlas::from_json(&seal_json)
            .map_err(|e| format!("failed to parse seal/atlas.json: {e}"))?;

        let friends_json = load_asset_text(assets_dir, "friends/friends.json")?;
        let friends_atlas = FriendsAtlas::from_json(&friends_json)
            .map_err(|e| format!("failed to parse friends/friends.json: {e}"))?;

        let shop_json = load_asset_text(assets_dir, "shop.json")?;
        let shop = ShopCatalog::from_json(&shop_json)
            .map_err(|e| format!("failed to parse shop.json: {e}"))?;

        let mut seal = HashMap::new();
        for (name, clip) in &seal_atlas.clips {
            let rel = format!("seal/{}", clip.file);
            seal.insert(name.clone(), load_png_premul(assets_dir, &rel)?);
        }

        let mut friends = HashMap::new();
        for (key, clip) in &friends_atlas.atlas.clips {
            let rel = format!("friends/{}", clip.file);
            friends.insert(key.clone(), load_png_premul(assets_dir, &rel)?);
        }

        let mut props = HashMap::new();
        for name in ["ball", "fish", "bubble"] {
            let rel = format!("props/{name}.png");
            props.insert(name.to_owned(), load_png_premul(assets_dir, &rel)?);
        }

        let mut accessories = HashMap::new();
        for item in &shop.accessories {
            let rel = format!("accessories/{}.png", item.id);
            accessories.insert(item.id.clone(), load_png_premul(assets_dir, &rel)?);
        }

        let mut decor = HashMap::new();
        for item in &shop.decor {
            let rel = format!("decor/{}.png", item.id);
            decor.insert(item.id.clone(), load_png_premul(assets_dir, &rel)?);
        }

        Ok(Self {
            seal_atlas,
            friends_atlas,
            shop,
            seal,
            friends,
            props,
            accessories,
            decor,
            white: generate_white_pixel(),
            ellipse: generate_ellipse_mask(64),
        })
    }

    pub fn friend_image(&self, species: &str, clip: &str) -> Option<&LoadedImage> {
        let static_key = match (species, clip) {
            ("penguin", "idle") => Some("penguin_idle"),
            ("penguin", "walk") => Some("penguin_walk"),
            ("otter", "idle") => Some("otter_idle"),
            ("otter", "walk") => Some("otter_walk"),
            ("seagull", "idle") => Some("seagull_idle"),
            ("seagull", "walk") => Some("seagull_walk"),
            ("crab", "idle") => Some("crab_idle"),
            ("crab", "walk") => Some("crab_walk"),
            ("fish", "idle") => Some("fish_idle"),
            ("fish", "walk") => Some("fish_walk"),
            _ => None,
        };
        if let Some(k) = static_key {
            self.friends.get(k)
        } else {
            let key = format!("{species}_{clip}");
            self.friends.get(&key)
        }
    }
}
