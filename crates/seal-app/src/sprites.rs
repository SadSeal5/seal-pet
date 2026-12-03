use std::collections::HashMap;
use std::path::{Path, PathBuf};

use seal_core::world::FriendsAtlas;
use seal_core::{Atlas, ShopCatalog};
use winit::window::Icon;

#[derive(Debug, Clone)]
pub struct LoadedImage {
    pub width: u32,
    pub height: u32,
    pub premul_rgba: Vec<u8>,
}

pub fn premultiply_rgba(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else if a < 255 {
            px[0] = ((u16::from(px[0]) * a + 127) / 255) as u8;
            px[1] = ((u16::from(px[1]) * a + 127) / 255) as u8;
            px[2] = ((u16::from(px[2]) * a + 127) / 255) as u8;
        }
    }
}

pub fn load_png_premul(path: &Path) -> Result<LoadedImage, String> {
    let img = image::open(path)
        .map_err(|e| format!("failed to load {}: {e}", path.display()))?
        .into_rgba8();
    let (width, height) = img.dimensions();
    let mut premul_rgba = img.into_raw();
    premultiply_rgba(&mut premul_rgba);
    Ok(LoadedImage {
        width,
        height,
        premul_rgba,
    })
}

pub fn load_window_icon(assets_dir: &Path) -> Option<Icon> {
    for name in ["icon.png", "icon.ico", "tray.png"] {
        let path = assets_dir.join(name);
        if let Ok(img) = image::open(&path) {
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
        premul_rgba: vec![255, 255, 255, 255],
    }
}

pub fn generate_ellipse_mask(size: u32) -> LoadedImage {
    let dim = size.max(4);
    let mut rgba = Vec::with_capacity((dim * dim * 4) as usize);
    let edge = 2.0 / dim as f32;
    for py in 0..dim {
        let ny = ((py as f32 + 0.5) / dim as f32 - 0.5) * 2.0;
        for px in 0..dim {
            let nx = ((px as f32 + 0.5) / dim as f32 - 0.5) * 2.0;
            let dist = (nx * nx + ny * ny).sqrt();
            let alpha = ((1.0 - dist) / edge + 0.5).clamp(0.0, 1.0);
            let a = (alpha * 255.0).round() as u8;
            rgba.extend_from_slice(&[a, a, a, a]);
        }
    }
    LoadedImage {
        width: dim,
        height: dim,
        premul_rgba: rgba,
    }
}

pub fn resolve_assets_dir() -> Result<PathBuf, String> {
    if let Ok(custom) = std::env::var("FOK_ASSETS_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            if path.join("seal/atlas.json").is_file() {
                return Ok(path);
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

    candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"));

    for candidate in candidates {
        if candidate.join("seal/atlas.json").is_file() {
            return Ok(candidate);
        }
    }

    Err("assets directory containing seal/atlas.json not found".to_owned())
}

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
        let seal_atlas = Atlas::load(assets_dir.join("seal/atlas.json"))
            .map_err(|e| format!("failed to load seal/atlas.json: {e}"))?;
        let friends_atlas = FriendsAtlas::load(assets_dir.join("friends/friends.json"))
            .map_err(|e| format!("failed to load friends/friends.json: {e}"))?;
        let shop = ShopCatalog::load(assets_dir.join("shop.json"))
            .map_err(|e| format!("failed to load shop.json: {e}"))?;

        let mut seal = HashMap::new();
        for (name, clip) in &seal_atlas.clips {
            let img = load_png_premul(&assets_dir.join("seal").join(&clip.file))?;
            seal.insert(name.clone(), img);
        }

        let mut friends = HashMap::new();
        for (key, clip) in &friends_atlas.atlas.clips {
            let img = load_png_premul(&assets_dir.join("friends").join(&clip.file))?;
            friends.insert(key.clone(), img);
        }

        let mut props = HashMap::new();
        for name in ["ball", "fish", "bubble"] {
            let img = load_png_premul(&assets_dir.join("props").join(format!("{name}.png")))?;
            props.insert(name.to_owned(), img);
        }

        let mut accessories = HashMap::new();
        for item in &shop.accessories {
            let img = load_png_premul(
                &assets_dir
                    .join("accessories")
                    .join(format!("{}.png", item.id)),
            )?;
            accessories.insert(item.id.clone(), img);
        }

        let mut decor = HashMap::new();
        for item in &shop.decor {
            let img = load_png_premul(&assets_dir.join("decor").join(format!("{}.png", item.id)))?;
            decor.insert(item.id.clone(), img);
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
}
