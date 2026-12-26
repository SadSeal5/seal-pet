use std::f32::consts::FRAC_PI_2;
use std::path::Path;

use rand::rngs::StdRng;
use rand::SeedableRng;
use seal_app::cpu_renderer::{
    blit_sprite, collect_world_draws, CpuFramebuffer, CpuOffscreenBuffer, RectI32, SpriteSource,
    WorldDrawOp, WorldSpriteId,
};
use seal_app::interaction::{over_entity, should_be_interactive, InteractiveTracker};
use seal_app::renderer::WorldRenderInput;
use seal_app::sprites::{load_png_premul, load_window_icon, LoadedImage, SpriteAssets};
use seal_core::world::decor::{BUNTING_SCALE, BUNTING_Y, DECOR_SPRITE};
use seal_core::world::{
    DecorManager, FriendSpecies, FriendsAtlas, FriendsManager, MiniGame, MiniGameMode, Toy,
};
use seal_core::{Atlas, Pet, ShopCatalog, Slot};

fn asset_path(rel: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-5,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn interactive_state_hysteresis_transitions_only_on_change_and_holds_during_drag() {
    let atlas = Atlas::load(asset_path("../../assets/seal/atlas.json")).expect("load seal atlas");
    let mut pet = Pet::new(atlas);
    pet.x = 200.0;
    pet.y = 400.0;
    let ball = Toy::new(seal_core::world::ToyKind::Ball, 500.0, 500.0, 3.0);
    let decor = DecorManager::new();

    let mut tracker = InteractiveTracker::new();
    assert!(!tracker.is_interactive());

    let over_outside = over_entity(10.0, 10.0, 600.0, &pet, Some(&ball), None, &decor);
    assert!(!over_outside);
    assert_eq!(
        tracker.update(should_be_interactive(false, false, false, over_outside)),
        None
    );

    let over_pet = over_entity(250.0, 460.0, 600.0, &pet, Some(&ball), None, &decor);
    assert!(over_pet);
    assert_eq!(
        tracker.update(should_be_interactive(false, false, false, over_pet)),
        Some(true)
    );
    assert_eq!(
        tracker.update(should_be_interactive(false, false, false, over_pet)),
        None
    );

    assert_eq!(
        tracker.update(should_be_interactive(true, false, false, false)),
        None
    );
    assert!(tracker.is_interactive());

    assert_eq!(
        tracker.update(should_be_interactive(false, false, false, false)),
        Some(false)
    );
    assert_eq!(
        tracker.update(should_be_interactive(false, false, false, false)),
        None
    );

    assert_eq!(
        tracker.update(should_be_interactive(false, true, false, false)),
        Some(true)
    );
}

#[test]
fn collect_world_draws_matches_exact_draw_order_bunting_flip_and_rotation() {
    let assets = SpriteAssets::load(&asset_path("../../assets")).expect("load sprite assets");
    let atlas = Atlas::load(asset_path("../../assets/seal/atlas.json")).expect("load seal atlas");
    let friends_atlas =
        FriendsAtlas::load(asset_path("../../assets/friends/friends.json")).expect("load friends");
    let shop = ShopCatalog::load(asset_path("../../assets/shop.json")).expect("load shop");

    let mut pet = Pet::new(atlas);
    pet.x = 300.0;
    pet.y = 600.0 - 4.0 - 44.0 * 3.0;
    pet.facing = -1;
    pet.owned = vec!["crown".into(), "bowtie".into()];
    pet.toggle_equip("crown", Slot::Head);
    pet.toggle_equip("bowtie", Slot::Neck);

    let mut decor = DecorManager::from_catalog(&shop);
    decor.add_at("bunting", 0.0, 500.0, 0.0);
    decor.add_at("seaweed", 100.0, 500.0, 0.0);

    let mut rng = StdRng::seed_from_u64(42);
    let mut friends = FriendsManager::with_rng(friends_atlas, &mut rng);
    friends.spawn(FriendSpecies::Penguin, 500.0, 600.0, &mut rng);
    if let Some(f) = friends.list.first_mut() {
        f.dir = -1;
    }

    let ball = Toy::new(seal_core::world::ToyKind::Ball, 50.0, 540.0, 3.0);
    let fish = Toy::new(seal_core::world::ToyKind::Fish, 120.0, 550.0, 3.0);

    let mut minigame = MiniGame::new();
    minigame.start(MiniGameMode::FishCatch, 500.0, 600.0);
    minigame.spawn_with_rng(&mut rng);
    if let Some(item) = minigame.items.first_mut() {
        item.rot = 0.35;
    }

    let input = WorldRenderInput {
        width: 500.0,
        height: 600.0,
        pet: &pet,
        decor: &decor,
        friends: &friends,
        ball: Some(&ball),
        fish: Some(&fish),
        minigame: &minigame,
        particles: None,
    };

    let mut ops = Vec::new();
    collect_world_draws(&input, &assets, |op| ops.push(op));

    let tile_size = (DECOR_SPRITE * BUNTING_SCALE) as f32;
    let bunting_tiles = ((500.0 + tile_size) / tile_size).ceil() as usize;
    assert_eq!(bunting_tiles, 4);

    let mut tags = Vec::new();
    for op in &ops {
        match op {
            WorldDrawOp::Sprite { sprite, .. } => {
                let tag = match sprite {
                    WorldSpriteId::Decor(id) => format!("decor:{id}"),
                    WorldSpriteId::Ellipse => "ellipse".to_owned(),
                    WorldSpriteId::Friend(s, c) => format!("friend:{s}_{c}"),
                    WorldSpriteId::Prop(p) => format!("prop:{p}"),
                    WorldSpriteId::Seal(c) => format!("seal:{c}"),
                    WorldSpriteId::Accessory(a) => format!("acc:{a}"),
                };
                if tags.last() != Some(&tag) {
                    tags.push(tag);
                }
            }
            WorldDrawOp::SolidRect { .. } => {
                let tag = "hud:solid".to_owned();
                if tags.last() != Some(&tag) {
                    tags.push(tag);
                }
            }
        }
    }

    assert_eq!(
        tags,
        vec![
            "decor:bunting",
            "decor:seaweed",
            "ellipse",
            "friend:penguin_walk",
            "prop:ball",
            "prop:fish",
            "seal:idle",
            "acc:crown",
            "acc:bowtie",
            "prop:fish",
            "hud:solid",
        ]
    );

    match &ops[0] {
        WorldDrawOp::Sprite { dst, .. } => {
            assert_close(dst.0, 0.0);
            assert_close(dst.1, BUNTING_Y as f32);
            assert_close(dst.2, tile_size);
            assert_close(dst.3, tile_size);
        }
        _ => panic!("expected bunting sprite op"),
    }

    let pet_idx = bunting_tiles + 1 + 3 + 1 + 1 + 1;
    match &ops[pet_idx] {
        WorldDrawOp::Sprite {
            sprite,
            src_rect,
            flip_x,
            ..
        } => {
            assert_eq!(*sprite, WorldSpriteId::Seal("idle"));
            assert_eq!(src_rect.w, 48);
            assert_eq!(src_rect.h, 48);
            assert!(*flip_x);
        }
        _ => panic!("expected seal sprite op"),
    }
    match &ops[pet_idx + 1] {
        WorldDrawOp::Sprite { sprite, flip_x, .. } => {
            assert_eq!(*sprite, WorldSpriteId::Accessory("crown"));
            assert!(*flip_x);
        }
        _ => panic!("expected crown accessory op"),
    }
    match &ops[pet_idx + 3] {
        WorldDrawOp::Sprite {
            sprite, rotation, ..
        } => {
            assert_eq!(*sprite, WorldSpriteId::Prop("fish"));
            assert_close(*rotation, 0.35);
        }
        _ => panic!("expected rotated minigame fish op"),
    }

    let mut offscreen = CpuOffscreenBuffer::new(&assets, 500, 600);
    let dirty = offscreen
        .render_world_and_ui(&input, None, &[], 1.0)
        .expect("cpu render succeeds");
    assert!(!dirty.is_empty());
}

#[test]
fn cpu_blit_flips_and_rotates_bgra_sprites_cleanly() {
    let img = LoadedImage {
        width: 2,
        height: 1,
        premul_bgra: vec![
            0, 0, 255, 255, // red
            0, 255, 0, 255, // green
        ],
    };
    let mut fb = CpuFramebuffer::new(16, 16);
    fb.begin_frame();
    blit_sprite(
        &mut fb,
        SpriteSource::from(&img),
        RectI32::new(0, 0, 2, 1),
        (2.0, 2.0, 2.0, 1.0),
        true,
        0.0,
        [1.0, 1.0, 1.0, 1.0],
    );
    assert_eq!(fb.pixel_rgba_unpremul(2, 2), [0, 255, 0, 255]);
    assert_eq!(fb.pixel_rgba_unpremul(3, 2), [255, 0, 0, 255]);

    blit_sprite(
        &mut fb,
        SpriteSource::from(&img),
        RectI32::new(0, 0, 2, 1),
        (8.0, 8.0, 4.0, 2.0),
        false,
        FRAC_PI_2,
        [1.0, 1.0, 1.0, 1.0],
    );
    assert_eq!(fb.pixel_rgba_unpremul(10, 7), [255, 0, 0, 255]);
    assert_eq!(fb.pixel_rgba_unpremul(10, 10), [0, 255, 0, 255]);
    assert!(fb.end_frame().is_some());
}

#[test]
fn sprite_assets_load_all_manifests_and_pngs() {
    let assets = SpriteAssets::load(&asset_path("../../assets")).expect("load all sprite assets");
    assert_eq!(assets.seal.len(), assets.seal_atlas.len());
    assert_eq!(assets.friends.len(), assets.friends_atlas.len());
    assert_eq!(assets.props.len(), 5);
    assert_eq!(assets.accessories.len(), assets.shop.accessories.len());
    assert_eq!(assets.decor.len(), assets.shop.decor.len());
    assert_eq!(assets.white.width, 1);
    assert_eq!(assets.white.premul_bgra, vec![255, 255, 255, 255]);
    assert_eq!(assets.ellipse.width, 64);
    assert_eq!(assets.ellipse.premul_bgra.len(), 64 * 64 * 4);
}

#[test]
fn embedded_assets_load_identically_without_disk_dir() {
    let disk = SpriteAssets::load(&asset_path("../../assets")).expect("load disk assets");
    let embedded = SpriteAssets::load_embedded().expect("load embedded assets");

    assert!(seal_app::embedded_assets::ASSET_KEYS.len() >= 62);
    assert!(seal_app::embedded_assets::get("tray.png").is_some());
    assert!(seal_app::embedded_assets::get("icon.ico").is_some());
    assert!(seal_app::embedded_assets::get("shop.json").is_some());
    assert!(seal_app::embedded_assets::get("seal/atlas.json").is_some());
    assert!(seal_app::embedded_assets::get("friends/friends.json").is_some());
    assert!(load_window_icon(None).is_some());

    let embedded_idle = load_png_premul(None, "seal/idle.png").expect("embedded idle.png");
    let disk_idle = &disk.seal["idle"];
    assert_eq!(embedded_idle.width, disk_idle.width);
    assert_eq!(embedded_idle.height, disk_idle.height);
    assert_eq!(embedded_idle.premul_bgra, disk_idle.premul_bgra);

    assert_eq!(embedded.seal_atlas, disk.seal_atlas);
    assert_eq!(embedded.friends_atlas, disk.friends_atlas);
    assert_eq!(embedded.shop, disk.shop);
    assert_eq!(embedded.seal.len(), disk.seal.len());
    assert_eq!(embedded.friends.len(), disk.friends.len());
    assert_eq!(embedded.props.len(), disk.props.len());
    assert_eq!(embedded.accessories.len(), disk.accessories.len());
    assert_eq!(embedded.decor.len(), disk.decor.len());
}
