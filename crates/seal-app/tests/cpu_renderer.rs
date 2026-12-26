use std::f32::consts::FRAC_PI_2;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rand::rngs::StdRng;
use rand::SeedableRng;
use seal_app::cpu_renderer::{
    bgra_to_straight_rgba, blit_sprite, CpuEguiRasterizer, CpuFramebuffer, CpuOffscreenBuffer,
    CpuWorldRenderer, RectI32, SpriteSource,
};
use seal_app::renderer::WorldRenderInput;
use seal_app::sprites::{LoadedImage, SpriteAssets};
use seal_app::ui::{configure_egui_style, DevSnapshot, UiState};
use seal_core::world::{
    DecorManager, FriendSpecies, FriendsAtlas, FriendsManager, MiniGame, MiniGameMode, Toy, ToyKind,
};
use seal_core::{Atlas, Pet, ShopCatalog, Slot};
use seal_platform::{set_layered_style, HiddenLayeredWindow, LayeredSurface, RectPx};

fn asset_path(rel: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

fn load_assets() -> SpriteAssets {
    SpriteAssets::load(&asset_path("../../assets")).expect("load sprite assets")
}

fn make_pet() -> Pet {
    let atlas = Atlas::load(asset_path("../../assets/seal/atlas.json")).expect("load seal atlas");
    let mut pet = Pet::new(atlas);
    pet.x = 240.0;
    pet.y = 600.0 - 4.0 - 44.0 * 3.0;
    pet
}

fn count_non_zero_pixels(fb: &CpuFramebuffer, rect: RectI32) -> usize {
    let c = rect.clamp(fb.width as i32, fb.height as i32);
    let mut count = 0usize;
    for y in c.y as u32..c.bottom() as u32 {
        for x in c.x as u32..c.right() as u32 {
            if fb.pixel_bgra(x, y)[3] > 0 {
                count += 1;
            }
        }
    }
    count
}

struct EguiTestHarness {
    ctx: egui::Context,
    ui: UiState,
    assets: SpriteAssets,
    pet: Pet,
    decor: DecorManager,
    minigame: MiniGame,
    rasterizer: CpuEguiRasterizer,
    fb: CpuFramebuffer,
    vw: f32,
    vh: f32,
    now: Instant,
}

impl EguiTestHarness {
    fn run_two_frames(&mut self) {
        for _ in 0..2 {
            let raw_input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::Vec2::new(self.vw, self.vh),
                )),
                viewports: std::iter::once((
                    egui::ViewportId::ROOT,
                    egui::ViewportInfo {
                        native_pixels_per_point: Some(1.0),
                        ..Default::default()
                    },
                ))
                .collect(),
                ..Default::default()
            };
            let full_output = self.ctx.run(raw_input, |ctx| {
                self.ui.render(
                    ctx,
                    &self.assets,
                    &self.pet,
                    &self.decor,
                    &self.minigame,
                    (self.vw, self.vh),
                    self.now,
                );
            });
            let paint_jobs = self
                .ctx
                .tessellate(full_output.shapes, full_output.pixels_per_point);
            self.fb.begin_frame();
            self.rasterizer.rasterize(
                &mut self.fb,
                Some(&full_output.textures_delta),
                &paint_jobs,
                full_output.pixels_per_point,
            );
            let _ = self.fb.end_frame();
        }
    }
}

#[test]
fn rect_i32_operations_work_correctly() {
    let a = RectI32::new(10, 20, 30, 40);
    let b = RectI32::new(25, 35, 30, 40);
    assert_eq!(a.union(b), RectI32::new(10, 20, 45, 55));
    assert_eq!(a.intersect(b), RectI32::new(25, 35, 15, 25));
    assert_eq!(
        RectI32::new(-5, -10, 50, 50).clamp(30, 30),
        RectI32::new(0, 0, 30, 30)
    );
    let empty = RectI32::new(0, 0, 0, 10);
    assert!(empty.is_empty());
    assert_eq!(a.union(empty), a);
    assert_eq!(empty.union(a), a);
    assert!(a.intersect(RectI32::new(100, 100, 10, 10)).is_empty());
}

#[test]
fn blit_sprite_handles_crop_flip_rotation_and_premul_alpha() {
    // 4x2 premultiplied BGRA sprite:
    // Row 0: [R, G, B, W]
    // Row 1: [half-transparent red (0,0,128,128), empty, empty, blue]
    let sprite = LoadedImage {
        width: 4,
        height: 2,
        premul_bgra: vec![
            0, 0, 255, 255, // (0,0) red
            0, 255, 0, 255, // (1,0) green
            255, 0, 0, 255, // (2,0) blue
            255, 255, 255, 255, // (3,0) white
            0, 0, 128, 128, // (0,1) 50% premul red
            0, 0, 0, 0, // (1,1) transparent
            0, 0, 0, 0, // (2,1) transparent
            255, 0, 0, 255, // (3,1) blue
        ],
    };

    let mut fb = CpuFramebuffer::new(32, 32);
    fb.begin_frame();

    // Crop columns 1..3 (green, blue) and flip horizontally -> (blue, green), scaled 2x at (4, 4).
    blit_sprite(
        &mut fb,
        SpriteSource::from(&sprite),
        RectI32::new(1, 0, 2, 1),
        (4.0, 4.0, 4.0, 2.0),
        true,
        0.0,
        [1.0, 1.0, 1.0, 1.0],
    );
    assert_eq!(fb.pixel_rgba_unpremul(4, 4), [0, 0, 255, 255]);
    assert_eq!(fb.pixel_rgba_unpremul(5, 4), [0, 0, 255, 255]);
    assert_eq!(fb.pixel_rgba_unpremul(6, 4), [0, 255, 0, 255]);
    assert_eq!(fb.pixel_rgba_unpremul(7, 4), [0, 255, 0, 255]);

    // Premultiplied src_over blending: opaque green background at (16, 4), over-blend 50% red.
    blit_sprite(
        &mut fb,
        SpriteSource::from(&sprite),
        RectI32::new(1, 0, 1, 1),
        (16.0, 4.0, 2.0, 2.0),
        false,
        0.0,
        [1.0, 1.0, 1.0, 1.0],
    );
    blit_sprite(
        &mut fb,
        SpriteSource::from(&sprite),
        RectI32::new(0, 1, 1, 1),
        (16.0, 4.0, 2.0, 2.0),
        false,
        0.0,
        [1.0, 1.0, 1.0, 1.0],
    );
    // out = src(128, 0, 0, 128) + dst(0, 255, 0, 255) * (255 - 128)/255 = (128, 127, 0, 255)
    assert_eq!(fb.pixel_bgra(16, 4), [0, 127, 128, 255]);

    // Rotation +90 deg clockwise around center of 4x2 at (10, 14) => becomes 2x4 spanning x=11..13, y=13..17.
    // Source pixel (0,0) [red] at local (-1.5, -0.5) rotates (+0.5, -1.5) around center (12, 15) => (12, 13).
    // Also test PremulBgra input directly.
    let bgra_2x1 = vec![0, 0, 255, 255, 0, 255, 0, 255]; // (red, green) in BGRA
    blit_sprite(
        &mut fb,
        SpriteSource::from_bgra(2, 1, &bgra_2x1),
        RectI32::new(0, 0, 2, 1),
        (10.0, 14.0, 4.0, 2.0),
        false,
        FRAC_PI_2,
        [1.0, 1.0, 1.0, 1.0],
    );
    // Top half of rotated bar (y = 13..15) should be red, bottom half (y = 15..17) should be green.
    assert_eq!(fb.pixel_rgba_unpremul(12, 13), [255, 0, 0, 255]);
    assert_eq!(fb.pixel_rgba_unpremul(12, 16), [0, 255, 0, 255]);
    assert_eq!(fb.pixel_rgba_unpremul(10, 15), [0, 0, 0, 0]);
    let dirty = fb.end_frame().expect("dirty rect recorded");
    assert!(!dirty.is_empty());
}

#[test]
fn dirty_rect_clearing_leaves_zero_ghost_trails_when_pet_moves() {
    let assets = load_assets();
    let mut renderer = CpuOffscreenBuffer::new(&assets, 800, 600);
    let mut pet = make_pet();
    pet.x = 100.0;
    pet.y = 600.0 - 4.0 - 44.0 * 3.0;
    let decor = DecorManager::new();
    let friends = FriendsManager::new(assets.friends_atlas.clone());
    let minigame = MiniGame::new();

    let input1 = WorldRenderInput {
        width: 800.0,
        height: 600.0,
        pet: &pet,
        decor: &decor,
        friends: &friends,
        ball: None,
        fish: None,
        minigame: &minigame,
        particles: None,
    };
    let d1 = renderer
        .render_world_and_ui(&input1, None, &[], 1.0)
        .expect("frame 1 dirty rect");
    assert!(!d1.is_empty());

    let old_pet_rect = RectI32::new(
        pet.x.round() as i32,
        pet.y.round() as i32,
        pet.box_w() as i32,
        pet.box_w() as i32,
    );
    let old_non_zero = count_non_zero_pixels(renderer.framebuffer(), old_pet_rect);
    assert!(old_non_zero > 100, "pet should have visible pixels");

    // Move pet 200px right (completely disjoint from old 144px box).
    pet.x += 200.0;
    let input2 = WorldRenderInput {
        width: 800.0,
        height: 600.0,
        pet: &pet,
        decor: &decor,
        friends: &friends,
        ball: None,
        fish: None,
        minigame: &minigame,
        particles: None,
    };
    let d2 = renderer
        .render_world_and_ui(&input2, None, &[], 1.0)
        .expect("frame 2 dirty rect");
    // Dirty rect covers both old cleared position and new position.
    assert!(d2.x <= old_pet_rect.x);
    assert!(d2.right() >= pet.x.round() as i32 + pet.box_w() as i32);

    // Every single pixel in old pet + shadow area must be cleared to (0, 0, 0, 0).
    let cleared_check = RectI32::new(old_pet_rect.x - 10, old_pet_rect.y - 10, 170, 170);
    assert_eq!(
        count_non_zero_pixels(renderer.framebuffer(), cleared_check),
        0,
        "old pet rect must have zero ghost pixels"
    );

    let new_pet_rect = RectI32::new(
        pet.x.round() as i32,
        pet.y.round() as i32,
        pet.box_w() as i32,
        pet.box_w() as i32,
    );
    assert_eq!(
        count_non_zero_pixels(renderer.framebuffer(), new_pet_rect),
        old_non_zero
    );
}

#[test]
fn cpu_world_renderer_renders_full_scene_with_flipped_accessories_decor_and_minigame() {
    let assets = load_assets();
    let shop = ShopCatalog::load(asset_path("../../assets/shop.json")).expect("load shop");
    let friends_atlas =
        FriendsAtlas::load(asset_path("../../assets/friends/friends.json")).expect("load friends");

    let mut pet = make_pet();
    pet.x = 320.0;
    pet.y = 600.0 - 4.0 - 44.0 * 3.0;
    pet.facing = -1;
    pet.owned = vec![
        "crown".into(),
        "sunglasses".into(),
        "scarf".into(),
        "backpack".into(),
    ];
    pet.toggle_equip("crown", Slot::Head);
    pet.toggle_equip("sunglasses", Slot::Face);
    pet.toggle_equip("scarf", Slot::Neck);
    pet.toggle_equip("backpack", Slot::Back);

    let mut decor = DecorManager::from_catalog(&shop);
    decor.add_at("bunting", 0.0, 900.0, 0.0);
    decor.add_at("ice_block", 80.0, 900.0, 0.0);

    let mut rng = StdRng::seed_from_u64(11);
    let mut friends = FriendsManager::with_rng(friends_atlas, &mut rng);
    friends.spawn(FriendSpecies::Penguin, 900.0, 600.0, &mut rng);
    if let Some(f) = friends.list.first_mut() {
        f.x = 600.0;
        f.dir = -1;
    }

    let ball = Toy::new(ToyKind::Ball, 520.0, 540.0, 3.0);
    let mut minigame = MiniGame::new();
    minigame.start(MiniGameMode::FishCatch, 900.0, 600.0);
    minigame.spawn_with_rng(&mut rng);
    if let Some(fish_item) = minigame.items.first_mut() {
        fish_item.x = 220.0;
        fish_item.y = 140.0;
        fish_item.rot = 0.45;
    }
    minigame.mode = MiniGameMode::BubblePop;
    minigame.spawn_with_rng(&mut rng);
    if let Some(bubble_item) = minigame.items.get_mut(1) {
        bubble_item.x = 420.0;
        bubble_item.y = 180.0;
    }

    let mut renderer = CpuOffscreenBuffer::new(&assets, 900, 600);
    let input = WorldRenderInput {
        width: 900.0,
        height: 600.0,
        pet: &pet,
        decor: &decor,
        friends: &friends,
        ball: Some(&ball),
        fish: None,
        minigame: &minigame,
        particles: None,
    };

    let dirty = renderer
        .render_world_and_ui(&input, None, &[], 1.0)
        .expect("full scene dirty rect");
    assert!(!dirty.is_empty());

    let fb = renderer.framebuffer();
    // Bunting at y=18..210 across width
    assert!(count_non_zero_pixels(fb, RectI32::new(0, 18, 900, 192)) > 500);
    // Ice block decor at x=80
    assert!(count_non_zero_pixels(fb, RectI32::new(80, 450, 144, 144)) > 200);
    // Pet + shadow + 4 flipped accessories
    assert!(count_non_zero_pixels(fb, RectI32::new(320, 464, 144, 136)) > 500);
    // Ground shadow under pet at ground_y = 596 (near center_x = 392)
    let shadow_px = fb.pixel_bgra(392, 594);
    assert!(shadow_px[3] > 0, "pet shadow ellipse should be rendered");
    // Friend penguin at x=600
    assert!(count_non_zero_pixels(fb, RectI32::new(600, 490, 96, 110)) > 100);
    // Minigame rotated fish & bubble & HUD bar
    assert!(count_non_zero_pixels(fb, RectI32::new(200, 120, 90, 90)) > 50);
    assert!(count_non_zero_pixels(fb, RectI32::new(415, 175, 60, 60)) > 30);
    assert!(count_non_zero_pixels(fb, RectI32::new(330, 14, 240, 26)) > 500);

    let straight = renderer.to_straight_rgba();
    assert_eq!(straight.len(), 900 * 600 * 4);
}

#[test]
fn cpu_egui_rasterizer_renders_shop_menu_stats_and_dev_panels() {
    let assets = load_assets();
    let mut pet = make_pet();
    pet.coins = 120;
    let decor = DecorManager::new();
    let minigame = MiniGame::new();

    let (vw, vh) = (1280.0_f32, 720.0_f32);
    let now = Instant::now();
    let ctx = egui::Context::default();
    configure_egui_style(&ctx);

    let mut ui = UiState::new();
    ui.dev = DevSnapshot::default();
    let mut h = EguiTestHarness {
        ctx,
        ui,
        assets,
        pet,
        decor,
        minigame,
        rasterizer: CpuEguiRasterizer::new(),
        fb: CpuFramebuffer::new(vw as u32, vh as u32),
        vw,
        vh,
        now,
    };

    // 1. ShopPanel (2 frames)
    h.ui.show_shop(vw, vh);
    h.run_two_frames();

    // Check ShopPanel background pixel near center equals #1b2433 with alpha == 255
    let cx = (vw * 0.5) as u32;
    let cy = (vh * 0.5) as u32;
    let mut found_panel_bg = false;
    for dy in -8..=8_i32 {
        for dx in -8..=8_i32 {
            let px =
                h.fb.pixel_rgba_unpremul((cx as i32 + dx) as u32, (cy as i32 + dy) as u32);
            if px == [0x1b, 0x24, 0x33, 255] {
                found_panel_bg = true;
            }
        }
    }
    assert!(found_panel_bg, "ShopPanel center area must render #1b2433");
    let center_px = h.fb.pixel_rgba_unpremul(cx, cy);
    assert_eq!(center_px[3], 255, "ShopPanel center pixel must be opaque");
    assert_eq!(
        center_px,
        [0x1b, 0x24, 0x33, 255],
        "ShopPanel exact center pixel should equal #1b2433"
    );

    // Verify shop thumbnails loaded into rasterizer and painted non-empty rows inside ShopPanel.
    assert!(
        h.rasterizer.texture_count() >= 1 + h.assets.accessories.len() + h.assets.decor.len(),
        "font + all shop textures must be uploaded"
    );
    let shop_left = ((vw - seal_app::ui::SHOP_WIDTH) * 0.5) as i32;
    let shop_top = ((vh - 520.0) * 0.5).max(0.0) as i32;
    let thumb_col = RectI32::new(shop_left + 12, shop_top + 60, 48, 360);
    assert!(
        count_non_zero_pixels(&h.fb, thumb_col) > 1000,
        "shop thumbnail column must be non-empty"
    );

    // 2. ContextMenu (2 frames)
    h.ui.open_menu(100.0, 100.0, vw, vh);
    h.run_two_frames();
    assert!(count_non_zero_pixels(&h.fb, RectI32::new(100, 100, 180, 420)) > 5000);

    // 3. StatsPanel (2 frames)
    h.ui.show_stats(&h.pet, vw, now);
    h.run_two_frames();
    let stats_x = (h.pet.center_x() as f32 - seal_app::ui::STATS_WIDTH * 0.5).max(4.0) as i32;
    let stats_y = (h.pet.y as f32 - 200.0).max(4.0) as i32;
    assert!(count_non_zero_pixels(&h.fb, RectI32::new(stats_x, stats_y, 240, 220)) > 5000);

    // 4. DevPanel (2 frames)
    h.ui.show_dev(vw, vh);
    h.run_two_frames();
    assert!(
        count_non_zero_pixels(
            &h.fb,
            RectI32::new(
                (vw * 0.5 - 170.0) as i32,
                (vh * 0.5 - 140.0) as i32,
                340,
                280
            )
        ) > 5000
    );

    // 5. SettingsPanel (2 frames, exercises rounded slider handle & checkboxes)
    h.ui.show_settings(vw, vh);
    h.run_two_frames();
    assert!(
        count_non_zero_pixels(
            &h.fb,
            RectI32::new(
                (vw * 0.5 - 130.0) as i32,
                (vh * 0.5 - 110.0) as i32,
                260,
                220
            )
        ) > 5000
    );
}

#[test]
fn cpu_egui_rasterizer_handles_arbitrary_triangles_clip_and_hidpi() {
    let mut rasterizer = CpuEguiRasterizer::new();
    let mut fb = CpuFramebuffer::new(60, 60);

    let mut tex_pixels = Vec::new();
    for y in 0..2 {
        for x in 0..2 {
            let color = match (x, y) {
                (0, 0) => egui::Color32::from_rgb(255, 0, 0),
                (1, 0) => egui::Color32::from_rgb(0, 255, 0),
                (0, 1) => egui::Color32::from_rgb(0, 0, 255),
                _ => egui::Color32::WHITE,
            };
            tex_pixels.push(color);
        }
    }
    let delta = egui::TexturesDelta {
        set: vec![(
            egui::TextureId::Managed(1),
            egui::epaint::ImageDelta::full(
                egui::ColorImage {
                    size: [2, 2],
                    pixels: tex_pixels,
                },
                egui::TextureOptions::NEAREST,
            ),
        )],
        free: vec![],
    };

    // Single textured non-quad triangle with CCW winding & 1.5x pixels_per_point, clipped to x >= 15.
    let mesh = egui::Mesh {
        indices: vec![0, 2, 1],
        vertices: vec![
            egui::epaint::Vertex {
                pos: egui::pos2(0.0, 0.0),
                uv: egui::pos2(0.0, 0.0),
                color: egui::Color32::WHITE,
            },
            egui::epaint::Vertex {
                pos: egui::pos2(20.0, 0.0),
                uv: egui::pos2(0.99, 0.0),
                color: egui::Color32::WHITE,
            },
            egui::epaint::Vertex {
                pos: egui::pos2(0.0, 20.0),
                uv: egui::pos2(0.0, 0.99),
                color: egui::Color32::WHITE,
            },
        ],
        texture_id: egui::TextureId::Managed(1),
    };
    let job = egui::ClippedPrimitive {
        clip_rect: egui::Rect::from_min_max(egui::pos2(10.0, 0.0), egui::pos2(40.0, 40.0)),
        primitive: egui::epaint::Primitive::Mesh(mesh),
    };

    fb.begin_frame();
    rasterizer.rasterize(&mut fb, Some(&delta), &[job], 1.5);
    let dirty = fb.end_frame().expect("triangle dirty rect");
    assert!(!dirty.is_empty());

    // Clip min x = 10 * 1.5 = 15, so x=14 must stay transparent while (16, 2) is green.
    assert_eq!(fb.pixel_bgra(14, 2), [0, 0, 0, 0]);
    assert_eq!(fb.pixel_rgba_unpremul(16, 2), [0, 255, 0, 255]);
    // Outside triangle hypotenuse (x=28, y=28) must be transparent.
    assert_eq!(fb.pixel_bgra(28, 28), [0, 0, 0, 0]);
}

#[test]
fn cpu_world_renderer_save_png_writes_valid_rgba_image() {
    let assets = load_assets();
    let mut renderer = CpuOffscreenBuffer::new(&assets, 320, 240);
    let mut pet = make_pet();
    pet.x = 80.0;
    pet.y = 240.0 - 4.0 - 44.0 * 3.0;
    let decor = DecorManager::new();
    let friends = FriendsManager::new(assets.friends_atlas.clone());
    let minigame = MiniGame::new();

    let input = WorldRenderInput {
        width: 320.0,
        height: 240.0,
        pet: &pet,
        decor: &decor,
        friends: &friends,
        ball: None,
        fish: None,
        minigame: &minigame,
        particles: None,
    };
    let _ = renderer.render_world_and_ui(&input, None, &[], 1.0);

    let path = std::env::temp_dir().join(format!("fok_cpu_test_{}.png", std::process::id()));
    renderer.save_png(&path).expect("save PNG");
    let decoded = image::open(&path).expect("decode saved PNG").into_rgba8();
    assert_eq!(decoded.dimensions(), (320, 240));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn layered_surface_presents_dib_to_hidden_win32_window() {
    let win = HiddenLayeredWindow::new(128, 128).expect("create hidden WS_EX_LAYERED window");
    set_layered_style(win.hwnd(), false);
    set_layered_style(win.hwnd(), true);

    let mut surface = LayeredSurface::new(128, 128).expect("create 128x128 DIB surface");
    assert_eq!(surface.width(), 128);
    assert_eq!(surface.height(), 128);

    for px in surface.pixels_mut().as_chunks_mut::<4>().0 {
        *px = [0x33, 0x24, 0x1b, 0xff];
    }
    surface
        .present(win.hwnd(), 0, 0, None)
        .expect("initial UpdateLayeredWindowIndirect succeeds");

    // Partial dirty rect update
    surface
        .present(
            win.hwnd(),
            0,
            0,
            Some(RectPx {
                x: 16,
                y: 16,
                width: 48,
                height: 48,
            }),
        )
        .expect("partial dirty UpdateLayeredWindowIndirect succeeds");

    // Resize and re-present
    surface.resize(256, 192).expect("resize DIB surface");
    assert_eq!(surface.pixels().len(), 256 * 192 * 4);
    surface
        .present(win.hwnd(), 0, 0, None)
        .expect("post-resize UpdateLayeredWindowIndirect succeeds");
}

#[test]
fn cpu_world_renderer_renders_directly_into_external_slice() {
    let assets = Arc::new(load_assets());
    let mut renderer = CpuWorldRenderer::new(Arc::clone(&assets));
    let mut pet = make_pet();
    pet.x = 64.0;
    pet.y = 320.0 - 4.0 - 44.0 * 3.0;
    let decor = DecorManager::new();
    let friends = FriendsManager::new(assets.friends_atlas.clone());
    let minigame = MiniGame::new();

    let (w, h) = (480u32, 320u32);
    let mut external_bgra = vec![0u8; w as usize * h as usize * 4];

    let input1 = WorldRenderInput {
        width: w as f32,
        height: h as f32,
        pet: &pet,
        decor: &decor,
        friends: &friends,
        ball: None,
        fish: None,
        minigame: &minigame,
        particles: None,
    };
    let d1 = renderer
        .render_into(w, h, &mut external_bgra, &input1, None, &[], 1.0)
        .expect("frame 1 dirty rect");
    assert!(!d1.is_empty());

    let rgba1 = bgra_to_straight_rgba(&external_bgra);
    let count_rect_alpha = |buf: &[u8], rx: i32, ry: i32, rw: i32, rh: i32| -> usize {
        let mut count = 0usize;
        let x0 = rx.max(0);
        let y0 = ry.max(0);
        let x1 = (rx + rw).min(w as i32);
        let y1 = (ry + rh).min(h as i32);
        for y in y0..y1 {
            for x in x0..x1 {
                let off = (y as usize * w as usize + x as usize) * 4;
                if buf[off + 3] > 0 {
                    count += 1;
                }
            }
        }
        count
    };
    let old_count = count_rect_alpha(&rgba1, 64, pet.y.round() as i32, 144, 144);
    assert!(old_count > 100);

    pet.x = 264.0;
    let input2 = WorldRenderInput {
        width: w as f32,
        height: h as f32,
        pet: &pet,
        decor: &decor,
        friends: &friends,
        ball: None,
        fish: None,
        minigame: &minigame,
        particles: None,
    };
    let _ = renderer
        .render_into(w, h, &mut external_bgra, &input2, None, &[], 1.0)
        .expect("frame 2 dirty rect");
    let rgba2 = bgra_to_straight_rgba(&external_bgra);
    assert_eq!(
        count_rect_alpha(&rgba2, 56, pet.y.round() as i32 - 8, 160, 165),
        0
    );
    assert_eq!(
        count_rect_alpha(&rgba2, 264, pet.y.round() as i32, 144, 144),
        old_count
    );
}

#[test]
#[ignore]
fn bench_cpu_frame() {
    let assets = load_assets();
    let shop = ShopCatalog::load(asset_path("../../assets/shop.json")).expect("load shop");
    let friends_atlas =
        FriendsAtlas::load(asset_path("../../assets/friends/friends.json")).expect("load friends");

    let (w, h) = (1920u32, 1140u32);
    let (vw, vh) = (w as f32, h as f32);

    let mut pet = make_pet();
    pet.x = 600.0;
    pet.y = f64::from(vh) - 4.0 - 44.0 * 3.0;
    pet.owned = vec!["crown".into(), "scarf".into()];
    pet.toggle_equip("crown", Slot::Head);
    pet.toggle_equip("scarf", Slot::Neck);

    let mut decor = DecorManager::from_catalog(&shop);
    decor.add_at("bunting", 0.0, f64::from(vw), 0.0);
    decor.add_at("ice_block", 120.0, f64::from(vw), 0.0);

    let mut rng = StdRng::seed_from_u64(7);
    let mut friends = FriendsManager::with_rng(friends_atlas, &mut rng);
    friends.spawn(
        FriendSpecies::Penguin,
        f64::from(vw),
        f64::from(vh),
        &mut rng,
    );
    if let Some(f) = friends.list.first_mut() {
        f.x = 950.0;
    }

    let ball = Toy::new(ToyKind::Ball, 450.0, f64::from(vh) - 52.0, 3.0);
    let minigame = MiniGame::new();

    let ctx = egui::Context::default();
    configure_egui_style(&ctx);
    let mut ui = UiState::new();
    ui.show_shop(vw, vh);

    let mut renderer = CpuOffscreenBuffer::new(&assets, w, h);
    let now = Instant::now();

    let make_raw_input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::Vec2::new(vw, vh),
        )),
        viewports: std::iter::once((
            egui::ViewportId::ROOT,
            egui::ViewportInfo {
                native_pixels_per_point: Some(1.0),
                ..Default::default()
            },
        ))
        .collect(),
        ..Default::default()
    };

    // Warmup 2 frames so egui layout and shop textures settle.
    for _ in 0..2 {
        let out = ctx.run(make_raw_input(), |ctx| {
            ui.render(ctx, &assets, &pet, &decor, &minigame, (vw, vh), now);
        });
        let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
        let input = WorldRenderInput {
            width: vw,
            height: vh,
            pet: &pet,
            decor: &decor,
            friends: &friends,
            ball: Some(&ball),
            fish: None,
            minigame: &minigame,
            particles: None,
        };
        let _ = renderer.render_world_and_ui(&input, Some(&out.textures_delta), &jobs, 1.0);
    }

    let iters = 100u32;
    let start = Instant::now();
    for _ in 0..iters {
        let out = ctx.run(make_raw_input(), |ctx| {
            ui.render(ctx, &assets, &pet, &decor, &minigame, (vw, vh), now);
        });
        let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
        let input = WorldRenderInput {
            width: vw,
            height: vh,
            pet: &pet,
            decor: &decor,
            friends: &friends,
            ball: Some(&ball),
            fish: None,
            minigame: &minigame,
        particles: None,
        };
        let _ = renderer.render_world_and_ui(&input, Some(&out.textures_delta), &jobs, 1.0);
    }
    let elapsed = start.elapsed();
    let ms_per_frame = elapsed.as_secs_f64() * 1000.0 / f64::from(iters);
    println!("bench_cpu_frame (1920x1140 world + open ShopPanel, full egui + raster): {ms_per_frame:.3} ms/frame");
    let _ = Duration::from_secs(0);
}
