use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;
use std::path::Path;

use rand::rngs::StdRng;
use rand::SeedableRng;
use seal_app::interaction::{over_entity, should_be_interactive, InteractiveTracker};
use seal_app::renderer::{
    build_sprite_quad, collect_world_quads, ortho_projection, uv_subrect, QuadBatch, QuadSpec,
    SpriteKey, TexId, TextureLookup, WorldRenderInput,
};
use seal_app::sprites::SpriteAssets;
use seal_core::world::decor::{BUNTING_SCALE, BUNTING_Y, DECOR_SPRITE};
use seal_core::world::{
    DecorManager, FriendSpecies, FriendsAtlas, FriendsManager, MiniGame, MiniGameMode, Toy,
};
use seal_core::{Atlas, FrameRect, Pet, ShopCatalog, Slot};

fn asset_path(rel: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-5,
        "expected {expected}, got {actual}"
    );
}

struct MockLookup {
    ids: HashMap<String, (TexId, u32, u32)>,
}

impl MockLookup {
    fn new() -> Self {
        let mut ids = HashMap::new();
        ids.insert("white".into(), (TexId(1), 1, 1));
        ids.insert("ellipse".into(), (TexId(2), 64, 64));
        ids.insert("decor:bunting".into(), (TexId(3), 48, 48));
        ids.insert("decor:seaweed".into(), (TexId(4), 48, 48));
        ids.insert("friend:penguin_walk".into(), (TexId(5), 128, 32));
        ids.insert("prop:ball".into(), (TexId(6), 16, 16));
        ids.insert("prop:fish".into(), (TexId(7), 16, 12));
        ids.insert("prop:bubble".into(), (TexId(8), 10, 10));
        ids.insert("seal:idle".into(), (TexId(9), 192, 48));
        ids.insert("acc:crown".into(), (TexId(10), 48, 48));
        ids.insert("acc:bowtie".into(), (TexId(11), 48, 48));
        Self { ids }
    }
}

impl TextureLookup for MockLookup {
    fn lookup(&self, key: SpriteKey<'_>) -> Option<(TexId, u32, u32)> {
        let name = match key {
            SpriteKey::White => "white".to_owned(),
            SpriteKey::Ellipse => "ellipse".to_owned(),
            SpriteKey::Seal(s) => format!("seal:{s}"),
            SpriteKey::Friend(s) => format!("friend:{s}"),
            SpriteKey::Prop(s) => format!("prop:{s}"),
            SpriteKey::Accessory(s) => format!("acc:{s}"),
            SpriteKey::Decor(s) => format!("decor:{s}"),
        };
        self.ids.get(&name).copied()
    }
}

#[test]
fn uv_subrect_computes_normalized_frame_coordinates() {
    let rect = FrameRect {
        x: 96,
        y: 0,
        w: 48,
        h: 48,
    };
    let uv = uv_subrect(rect, 192, 48);
    assert_close(uv[0], 0.5);
    assert_close(uv[1], 0.0);
    assert_close(uv[2], 0.75);
    assert_close(uv[3], 1.0);

    let friend_rect = FrameRect {
        x: 32,
        y: 0,
        w: 32,
        h: 32,
    };
    let fuv = uv_subrect(friend_rect, 128, 32);
    assert_close(fuv[0], 0.25);
    assert_close(fuv[1], 0.0);
    assert_close(fuv[2], 0.5);
    assert_close(fuv[3], 1.0);
}

#[test]
fn build_sprite_quad_handles_horizontal_flip() {
    let mut spec = QuadSpec::new(100.0, 200.0, 144.0, 144.0);
    spec.uv = [0.25, 0.0, 0.5, 1.0];
    let normal = build_sprite_quad(spec);
    assert_close(normal[0].pos[0], 100.0);
    assert_close(normal[0].pos[1], 200.0);
    assert_close(normal[0].uv[0], 0.25);
    assert_close(normal[1].uv[0], 0.5);
    assert_close(normal[2].uv[0], 0.5);
    assert_close(normal[3].uv[0], 0.25);

    spec.flip_x = true;
    let flipped = build_sprite_quad(spec);
    assert_close(flipped[0].pos[0], 100.0);
    assert_close(flipped[1].pos[0], 244.0);
    assert_close(flipped[0].uv[0], 0.5);
    assert_close(flipped[1].uv[0], 0.25);
    assert_close(flipped[2].uv[0], 0.25);
    assert_close(flipped[3].uv[0], 0.5);
    assert_close(flipped[0].uv[1], 0.0);
    assert_close(flipped[2].uv[1], 1.0);
}

#[test]
fn build_sprite_quad_rotates_clockwise_around_center() {
    let mut spec = QuadSpec::new(90.0, 95.0, 20.0, 10.0);
    spec.rotation = FRAC_PI_2;
    let verts = build_sprite_quad(spec);

    // Center is (100, 100); half-extents (10, 5).
    // Local TL (-10, -5) rotated +90 deg clockwise in Y-down -> (+5, -10) => (105, 90).
    assert_close(verts[0].pos[0], 105.0);
    assert_close(verts[0].pos[1], 90.0);
    // Local TR (+10, -5) -> (+5, +10) => (105, 110).
    assert_close(verts[1].pos[0], 105.0);
    assert_close(verts[1].pos[1], 110.0);
    // Local BR (+10, +5) -> (-5, +10) => (95, 110).
    assert_close(verts[2].pos[0], 95.0);
    assert_close(verts[2].pos[1], 110.0);
    // Local BL (-10, +5) -> (-5, -10) => (95, 90).
    assert_close(verts[3].pos[0], 95.0);
    assert_close(verts[3].pos[1], 90.0);
}

#[test]
fn ortho_projection_maps_logical_bounds_to_ndc() {
    let m = ortho_projection(1920.0, 1080.0);
    let transform = |x: f32, y: f32| -> (f32, f32) {
        (
            m[0][0] * x + m[1][0] * y + m[3][0],
            m[0][1] * x + m[1][1] * y + m[3][1],
        )
    };
    let (lx, ty) = transform(0.0, 0.0);
    assert_close(lx, -1.0);
    assert_close(ty, 1.0);
    let (rx, by) = transform(1920.0, 1080.0);
    assert_close(rx, 1.0);
    assert_close(by, -1.0);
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

    // Cursor outside all hitboxes: stays non-interactive (no transition).
    let over_outside = over_entity(10.0, 10.0, 600.0, &pet, Some(&ball), None, &decor);
    assert!(!over_outside);
    assert_eq!(
        tracker.update(should_be_interactive(false, false, false, over_outside)),
        None
    );

    // Cursor enters pet hitbox: transitions false -> true once.
    let over_pet = over_entity(250.0, 460.0, 600.0, &pet, Some(&ball), None, &decor);
    assert!(over_pet);
    assert_eq!(
        tracker.update(should_be_interactive(false, false, false, over_pet)),
        Some(true)
    );
    // Repeated polls inside hitbox emit no duplicate transitions.
    assert_eq!(
        tracker.update(should_be_interactive(false, false, false, over_pet)),
        None
    );

    // Dragging keeps interactive=true even if cursor moves outside hitboxes.
    assert_eq!(
        tracker.update(should_be_interactive(true, false, false, false)),
        None
    );
    assert!(tracker.is_interactive());

    // Releasing drag outside hitbox transitions true -> false once.
    assert_eq!(
        tracker.update(should_be_interactive(false, false, false, false)),
        Some(false)
    );
    assert_eq!(
        tracker.update(should_be_interactive(false, false, false, false)),
        None
    );

    // Minigame active keeps window interactive everywhere.
    assert_eq!(
        tracker.update(should_be_interactive(false, true, false, false)),
        Some(true)
    );
}

#[test]
fn collect_world_quads_matches_exact_draw_order_and_bunting_tiling() {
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

    let ball = Toy::new(seal_core::world::ToyKind::Ball, 50.0, 540.0, 3.0);
    let fish = Toy::new(seal_core::world::ToyKind::Fish, 120.0, 550.0, 3.0);

    let mut minigame = MiniGame::new();
    minigame.start(MiniGameMode::BubblePop, 500.0, 600.0);
    minigame.spawn_with_rng(&mut rng);

    let lookup = MockLookup::new();
    let mut batch = QuadBatch::new();
    let input = WorldRenderInput {
        width: 500.0,
        height: 600.0,
        pet: &pet,
        decor: &decor,
        friends: &friends,
        ball: Some(&ball),
        fish: Some(&fish),
        minigame: &minigame,
    };

    collect_world_quads(&input, &lookup, &mut batch);

    let tile_size = (DECOR_SPRITE * BUNTING_SCALE) as f32;
    let bunting_tiles = ((500.0 + tile_size) / tile_size).ceil() as usize;
    assert_eq!(bunting_tiles, 4);

    // Run order:
    // 1. decor: bunting (4 tiles coalesced into 1 run), seaweed (1)
    // 2. shadows: pet + friend (2 ellipses coalesced into 1 run)
    // 3. friend sprite (1)
    // 4. toys: ball (1), fish (1)
    // 5. pet (1) + accessories in Slot order (Head=crown, Neck=bowtie)
    // 6. minigame: bubble item (1) + HUD white quads (7 coalesced into 1 run)
    let run_tex_ids: Vec<TexId> = batch.runs().iter().map(|r| r.tex_id).collect();
    assert_eq!(
        run_tex_ids,
        vec![
            TexId(3),  // decor:bunting
            TexId(4),  // decor:seaweed
            TexId(2),  // shadows (pet + penguin)
            TexId(5),  // friend:penguin_walk
            TexId(6),  // prop:ball
            TexId(7),  // prop:fish
            TexId(9),  // seal:idle
            TexId(10), // acc:crown (Slot::Head)
            TexId(11), // acc:bowtie (Slot::Neck)
            TexId(8),  // minigame bubble
            TexId(1),  // minigame HUD bars
        ]
    );

    // First bunting tile sits at y = 18.0 with size 48 * 4 = 192.
    assert_close(batch.vertices()[0].pos[0], 0.0);
    assert_close(batch.vertices()[0].pos[1], BUNTING_Y as f32);
    assert_close(batch.vertices()[2].pos[0], tile_size);
    assert_close(batch.vertices()[2].pos[1], BUNTING_Y as f32 + tile_size);

    // Pet + accessories flipped horizontally when facing < 0.
    let pet_start = (bunting_tiles + 1 + 2 + 1 + 1 + 1) * 4;
    assert!(batch.vertices()[pet_start].uv[0] > batch.vertices()[pet_start + 1].uv[0]);
    let crown_start = pet_start + 4;
    assert_close(batch.vertices()[crown_start].uv[0], 1.0);
    assert_close(batch.vertices()[crown_start + 1].uv[0], 0.0);
}

#[test]
fn sprite_assets_load_all_manifests_and_pngs() {
    let assets = SpriteAssets::load(&asset_path("../../assets")).expect("load all sprite assets");
    assert_eq!(assets.seal.len(), assets.seal_atlas.len());
    assert_eq!(assets.friends.len(), assets.friends_atlas.len());
    assert_eq!(assets.props.len(), 3);
    assert_eq!(assets.accessories.len(), assets.shop.accessories.len());
    assert_eq!(assets.decor.len(), assets.shop.decor.len());
    assert_eq!(assets.white.width, 1);
    assert_eq!(assets.ellipse.width, 64);
}
