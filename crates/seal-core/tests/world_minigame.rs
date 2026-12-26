use std::path::{Path, PathBuf};
use std::time::Instant;

use rand::rngs::StdRng;
use rand::SeedableRng;
use seal_core::world::decor::{
    BUNTING_SCALE, BUNTING_Y, DECOR_GROUND_ROW, DECOR_SCALE, DECOR_SPRITE,
};
use seal_core::world::friends::{
    DEFAULT_MAX_ALIVE, DEFAULT_MAX_DELAY, DEFAULT_MIN_DELAY, DEFAULT_NEAR_RADIUS,
    INITIAL_DELAY_MAX, INITIAL_DELAY_MIN,
};
use seal_core::world::minigame::{
    BUBBLE_SCALE, CLICK_PAD, DURATION, FISH_SCALE, GRAVITY, MIN_SPAWN_INTERVAL, POPUP_LIFE,
    POPUP_RISE_SPEED,
};
use seal_core::world::toys::{FISH_EXPIRY_SECS, TOY_SCALE};
use seal_core::world::{
    handle_fish_step, DecorManager, FishOutcome, FriendSpecies, FriendState, FriendsAtlas,
    FriendsManager, MiniGame, MiniGameItem, MiniGameMode, MiniGameReward, Toy, ToyKind,
};
use seal_core::{Atlas, DecorPlacement, Pet, ShopCatalog, SoundCue};

const W: f64 = 800.0;
const H: f64 = 600.0;
const GROUND_Y: f64 = H - 4.0;

fn asset_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

fn make_pet() -> Pet {
    let atlas = Atlas::load(asset_path("../../assets/seal/atlas.json")).expect("load seal atlas");
    let mut pet = Pet::new(atlas);
    pet.y = GROUND_Y - 44.0 * pet.scale as f64;
    pet
}

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-6,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn toy_ball_and_fish_physics_bounces_friction_and_hitbox() {
    let mut ball = Toy::new(ToyKind::Ball, 100.0, GROUND_Y - 48.0, TOY_SCALE);
    assert_close(ball.w(), 48.0);
    assert_close(ball.h(), 48.0);

    // Hitbox has 4px pad on all sides.
    assert!(ball.hit_test(96.0, GROUND_Y - 52.0));
    assert!(ball.hit_test(152.0, GROUND_Y + 4.0));
    assert!(!ball.hit_test(95.9, GROUND_Y - 24.0));

    // High-speed impact bounces with -0.45 vy and 0.92 vx damping.
    ball.y = GROUND_Y - ball.h() + 1.0;
    ball.vx = 200.0;
    ball.vy = 500.0;
    let dt = 0.001;
    let expected_vy_before = 500.0 + 1900.0 * dt;
    ball.update(dt, W, GROUND_Y);
    assert!(ball.grounded);
    assert_close(ball.y, GROUND_Y - ball.h());
    assert_close(ball.vy, -expected_vy_before * 0.45);
    assert_close(ball.vx, 200.0 * 0.92);

    // Low-speed ground slide decays by 0.05^dt and zeroes below 4.0.
    let mut fish = Toy::new(ToyKind::Fish, 10.0, GROUND_Y - 36.0, TOY_SCALE);
    assert_close(fish.w(), 48.0);
    assert_close(fish.h(), 36.0);
    fish.vx = 20.0;
    fish.vy = 10.0;
    fish.update(0.016, W, GROUND_Y);
    assert!(fish.grounded);
    assert_close(fish.vy, 0.0);
    assert_close(fish.vx, 20.0 * 0.05_f64.powf(0.016));

    fish.vx = 3.9;
    fish.vy = 0.0;
    fish.update(0.016, W, GROUND_Y);
    assert_close(fish.vx, 0.0);

    // Wall bounce uses 0.6 restitution.
    ball.x = 1.0;
    ball.vx = -250.0;
    ball.vy = 0.0;
    ball.y = 200.0;
    ball.update(0.05, W, GROUND_Y);
    assert_close(ball.x, 0.0);
    assert_close(ball.vx, 150.0);

    ball.x = W - ball.w() - 1.0;
    ball.vx = 300.0;
    ball.update(0.05, W, GROUND_Y);
    assert_close(ball.x, W - ball.w());
    assert_close(ball.vx, -180.0);

    // Dragging pauses physics integration.
    let saved_y = ball.y;
    ball.dragging = true;
    ball.vy = 400.0;
    ball.update(0.5, W, GROUND_Y);
    assert_close(ball.y, saved_y);
}

#[test]
fn fish_expires_at_45s_and_pet_walks_to_eat() {
    let mut pet = make_pet();
    pet.x = 50.0;
    pet.needs.hunger = 50.0;
    pet.sleep();
    assert!(pet.sleeping);

    let mut fish_opt = Some(Toy::new(ToyKind::Fish, 450.0, GROUND_Y - 36.0, TOY_SCALE));
    if let Some(f) = fish_opt.as_mut() {
        f.grounded = true;
    }

    // First step wakes sleeping pet and sets target_x to fish.x - 10*scale.
    let outcome = handle_fish_step(&mut fish_opt, &mut pet);
    assert_eq!(outcome, FishOutcome::Chasing);
    assert!(!pet.sleeping);
    assert_eq!(pet.target_x, Some((450.0_f64 - 10.0 * 3.0).round()));

    // Step until pet finishes waking, slides to fish, and eats it.
    let mut eaten = false;
    for _ in 0..600 {
        if let Some(f) = fish_opt.as_mut() {
            f.update(1.0 / 60.0, W, GROUND_Y);
        }
        pet.update(1.0 / 60.0, W, H);
        if handle_fish_step(&mut fish_opt, &mut pet) == FishOutcome::Eaten {
            eaten = true;
            break;
        }
    }
    assert!(eaten, "pet should reach and eat fish");
    assert!(fish_opt.is_none());
    assert!(pet.needs.hunger > 80.0);
    assert!(pet.drain_sounds().contains(&SoundCue::Eat));

    // Unreached fish expires after 45s.
    let mut stale_fish = Some(Toy::new(ToyKind::Fish, 300.0, GROUND_Y - 36.0, TOY_SCALE));
    if let Some(f) = stale_fish.as_mut() {
        f.grounded = true;
        f.age = FISH_EXPIRY_SECS - 0.1;
    }
    assert_ne!(
        handle_fish_step(&mut stale_fish, &mut pet),
        FishOutcome::Expired
    );
    if let Some(f) = stale_fish.as_mut() {
        f.update(0.15, W, GROUND_Y);
    }
    assert_eq!(
        handle_fish_step(&mut stale_fish, &mut pet),
        FishOutcome::Expired
    );
    assert!(stale_fish.is_none());
}

#[test]
fn friends_cap_fsm_and_proximity_happiness() {
    let atlas = FriendsAtlas::load(asset_path("../../assets/friends/friends.json"))
        .expect("load friends.json");
    assert_eq!(atlas.len(), 16);
    for species in FriendSpecies::ALL {
        assert!(atlas.has_species(species));
    }

    let mut rng = StdRng::seed_from_u64(123);
    let mut mgr = FriendsManager::with_rng(atlas, &mut rng);
    assert_eq!(mgr.max_alive, DEFAULT_MAX_ALIVE);
    assert_eq!(mgr.max_alive, 3);
    assert_close(mgr.min_delay, DEFAULT_MIN_DELAY);
    assert_close(mgr.max_delay, DEFAULT_MAX_DELAY);
    assert!((INITIAL_DELAY_MIN..=INITIAL_DELAY_MAX).contains(&mgr.timer));

    assert!(mgr.spawn(FriendSpecies::Penguin, W, H, &mut rng).is_some());
    assert!(mgr.spawn(FriendSpecies::Otter, W, H, &mut rng).is_some());
    assert!(mgr.spawn(FriendSpecies::Narwhal, W, H, &mut rng).is_some());
    assert!(mgr.spawn(FriendSpecies::Crab, W, H, &mut rng).is_none());
    assert_eq!(mgr.list.len(), 3);

    // Stepping manager never exceeds max_alive = 3.
    mgr.timer = 0.0;
    mgr.update_with_rng(0.1, W, H, None, &mut rng);
    assert!(mgr.list.len() <= 3);

    // Verify Enter -> Idle -> Play -> Leave -> dead lifecycle.
    let mut pet = make_pet();
    pet.x = 300.0;
    let f = &mut mgr.list[0];
    assert_eq!(f.state, FriendState::Enter);
    let mut saw_idle = false;
    for _ in 0..1200 {
        f.update(1.0 / 60.0, W, Some(&pet), &mut rng);
        if f.state == FriendState::Idle {
            saw_idle = true;
            break;
        }
    }
    assert!(saw_idle, "friend should reach Idle state");

    // Force play state and verify it returns to Idle.
    f.set_state(FriendState::Play, 0.2);
    f.target_x = Some(f.x + 20.0);
    f.update(0.3, W, Some(&pet), &mut rng);
    assert_eq!(f.state, FriendState::Idle);

    // Exhaust max_life to trigger Leave and eventual removal.
    f.life = f.max_life + 1.0;
    f.update(0.016, W, Some(&pet), &mut rng);
    assert_eq!(f.state, FriendState::Leave);
    for _ in 0..1500 {
        mgr.update_with_rng(1.0 / 60.0, W, H, None, &mut rng);
        if mgr.list.len() < 3 {
            break;
        }
    }
    assert!(mgr.list.len() < 3, "leaving friend should despawn");

    // Verify near_pet(95.0) and proximity happiness gain.
    let fw = mgr
        .list
        .first()
        .expect("second friend should still exist")
        .w;
    mgr.list[0].x = pet.center_x() - fw / 2.0 + 40.0;
    assert!(mgr.near_pet(&pet, DEFAULT_NEAR_RADIUS));
    for f in &mut mgr.list {
        f.x = pet.center_x() + 150.0;
    }
    assert!(!mgr.near_pet(&pet, DEFAULT_NEAR_RADIUS));

    mgr.list[0].x = pet.center_x() - fw / 2.0 + 20.0;
    assert!(mgr.near_pet(&pet, DEFAULT_NEAR_RADIUS));
    pet.needs.happiness = 50.0;
    pet.busy = false;
    pet.sleeping = false;
    let mut gained = false;
    for _ in 0..3000 {
        pet.update(1.0 / 60.0, W, H);
        if mgr.apply_proximity_happiness(1.0 / 60.0, &mut pet, &mut rng) {
            gained = true;
            break;
        }
    }
    assert!(gained);
    assert!(pet.needs.happiness > 50.0);
    assert_eq!(pet.state, "happy");
}

#[test]
fn decor_bunting_hit_test_bob_drag_and_pet_sync() {
    let shop = ShopCatalog::load(asset_path("../../assets/shop.json")).expect("load shop.json");
    let mut mgr = DecorManager::from_catalog(&shop);
    let mut rng = StdRng::seed_from_u64(99);

    assert!(mgr.add_at("unknown_decor", 100.0, W, 0.0).is_none());
    assert!(mgr.add_at("bunting", 50.0, W, 0.0).is_some());
    assert!(mgr.add_at("starfish", 220.0, W, 0.0).is_some());

    mgr.update(1.0, W, H);
    let bunting = mgr.get("bunting").expect("bunting");
    assert_close(bunting.y(GROUND_Y), BUNTING_Y);
    assert_close(bunting.bob, 0.0);
    let tiles = bunting.bunting_tiles(W);
    let tile_size = DECOR_SPRITE * BUNTING_SCALE;
    assert_close(tile_size, 192.0);
    assert!(tiles.len() >= 5);
    assert_close(tiles[1].0, 192.0);
    assert!(!bunting.hit_test(100.0, BUNTING_Y + 20.0, GROUND_Y));
    assert!(mgr.hit_test(100.0, BUNTING_Y + 20.0, H).is_none());

    let starfish = mgr.get("starfish").expect("starfish");
    assert_close(starfish.w(), DECOR_SPRITE * DECOR_SCALE);
    assert_close(starfish.bob, (1.0 * 1.2_f64).sin() * 0.6);
    let base_y = GROUND_Y - DECOR_GROUND_ROW * DECOR_SCALE;
    assert_close(starfish.y(GROUND_Y), base_y + starfish.bob);

    // Hit-test finds starfish with 6px pad, ignoring bunting.
    let hit = mgr.hit_test(220.0 - 5.0, base_y + 10.0, H).expect("hit");
    assert_eq!(hit.id, "starfish");

    // Drag horizontally and clamp within window bounds.
    let star_mut = mgr.hit_test_mut(250.0, base_y + 20.0, H).expect("hit mut");
    star_mut.start_drag(250.0);
    star_mut.drag_to(9000.0, W);
    assert_close(star_mut.x, W - DECOR_SPRITE * DECOR_SCALE);
    star_mut.drag_to(-500.0, W);
    assert_close(star_mut.x, 0.0);
    star_mut.end_drag();

    // Sync to and from Pet.
    let mut pet = make_pet();
    mgr.write_to_pet(&mut pet);
    assert_eq!(
        pet.decor,
        vec![
            DecorPlacement {
                id: "bunting".to_owned(),
                x: 50.0,
            },
            DecorPlacement {
                id: "starfish".to_owned(),
                x: 0.0,
            },
        ]
    );

    let mut mgr2 = DecorManager::from_catalog(&shop);
    mgr2.sync_from_pet(&pet, W);
    assert!(mgr2.has("bunting"));
    assert!(mgr2.has("starfish"));
    assert!(!mgr2.toggle("starfish", W, &mut rng));
    assert!(!mgr2.has("starfish"));
}

#[test]
fn minigame_fish_bubble_combo_popups_and_rewards() {
    let mut game = MiniGame::new();
    let mut rng = StdRng::seed_from_u64(2026);

    assert!(game.start(MiniGameMode::FishCatch, W, H));
    assert!(!game.start(MiniGameMode::BubblePop, W, H));
    assert_close(game.time, DURATION);
    assert_eq!(game.drain_sounds(), vec![SoundCue::Blip]);

    // Ramp-down interval is always >= 0.22.
    assert_close(
        MiniGame::base_spawn_interval(MiniGameMode::FishCatch, DURATION),
        0.85,
    );
    assert!(MiniGame::base_spawn_interval(MiniGameMode::BubblePop, 0.0) >= MIN_SPAWN_INTERVAL);
    assert_close(
        MiniGame::base_spawn_interval(MiniGameMode::BubblePop, 0.0),
        0.22,
    );

    // Top-to-bottom hit test with 8px pad + combo popup formatting.
    game.items = vec![
        MiniGameItem {
            mode: MiniGameMode::FishCatch,
            x: 100.0,
            y: 200.0,
            vx: 0.0,
            vy: -100.0,
            w: 16.0 * FISH_SCALE,
            h: 12.0 * FISH_SCALE,
            scale: FISH_SCALE,
            rot: 0.0,
            sway: 0.0,
            phase: 0.0,
            born: 0.0,
        },
        MiniGameItem {
            mode: MiniGameMode::FishCatch,
            x: 105.0,
            y: 205.0,
            vx: 10.0,
            vy: -100.0,
            w: 16.0 * FISH_SCALE,
            h: 12.0 * FISH_SCALE,
            scale: FISH_SCALE,
            rot: 0.0,
            sway: 0.0,
            phase: 0.0,
            born: 0.0,
        },
        MiniGameItem {
            mode: MiniGameMode::FishCatch,
            x: 300.0,
            y: 250.0,
            vx: 0.0,
            vy: -100.0,
            w: 16.0 * FISH_SCALE,
            h: 12.0 * FISH_SCALE,
            scale: FISH_SCALE,
            rot: 0.0,
            sway: 0.0,
            phase: 0.0,
            born: 0.0,
        },
    ];

    // Click inside overlap + 8px pad pops top-most item (index 1, vx=10).
    assert!(game.click(105.0 - CLICK_PAD, 205.0));
    assert_eq!(game.items.len(), 2);
    assert_close(game.items[0].x, 100.0);
    assert_eq!(game.score, 1);
    assert_eq!(game.combo, 1);
    assert_eq!(game.pops[0].text, "+1");
    assert_close(game.pops[0].life, POPUP_LIFE);

    assert!(game.click(110.0, 210.0));
    assert_eq!(game.combo, 2);
    assert_eq!(game.pops[1].text, "+1");

    assert!(game.click(310.0, 260.0));
    assert_eq!(game.combo, 3);
    assert_eq!(game.best_combo, 3);
    assert_eq!(game.pops[2].text, "+1 x3");

    // Miss resets current combo but preserves best_combo.
    assert!(!game.click(700.0, 50.0));
    assert_eq!(game.combo, 0);
    assert_eq!(game.best_combo, 3);
    assert_eq!(
        game.drain_sounds(),
        vec![SoundCue::Pop, SoundCue::Pop, SoundCue::Pop]
    );

    // Popups rise at 42 px/s and fish items obey 1250 px/s^2 gravity.
    let pop_y0 = game.pops[0].y;
    game.spawn_with_rng(&mut rng);
    let spawned_vy0 = game.items[0].vy;
    let dt = 0.1;
    let reward_early = game.update_with_rng(dt, W, H, &mut rng);
    assert!(reward_early.is_none());
    assert_close(game.pops[0].y, pop_y0 - POPUP_RISE_SPEED * dt);
    assert_close(game.pops[0].life, POPUP_LIFE - dt);
    assert_close(game.items[0].vy, spawned_vy0 + GRAVITY * dt);

    // Finish returns exact rewards and clears active state.
    let reward = game.finish().expect("finish reward");
    assert!(!game.active);
    assert_eq!(reward.score, 3);
    assert_eq!(reward.coins, 3);
    assert_eq!(reward.xp, 3);
    assert_eq!(reward.happiness, 3);
    assert_eq!(reward.love, 1);
    assert_eq!(game.drain_sounds(), vec![SoundCue::Happy]);

    // BubblePop mode spawns rising bubbles and finishes on timer expiration.
    assert!(game.start(MiniGameMode::BubblePop, W, H));
    game.spawn_with_rng(&mut rng);
    assert_eq!(game.items.len(), 1);
    assert_close(game.items[0].w, 10.0 * game.items[0].scale);
    assert!((BUBBLE_SCALE * 0.8..=BUBBLE_SCALE * 1.35).contains(&game.items[0].scale));
    let mut finished = None;
    for _ in 0..1300 {
        if let Some(r) = game.update_with_rng(1.0 / 60.0, W, H, &mut rng) {
            finished = Some(r);
            break;
        }
    }
    assert!(finished.is_some());
    assert!(!game.active);

    // Reward clamping math: +score coins, +min(20, score) xp, +min(15, score) happiness, +min(5, score / 3) love.
    let big = MiniGameReward::from_score(MiniGameMode::BubblePop, 24, 10);
    assert_eq!(big.coins, 24);
    assert_eq!(big.xp, 20);
    assert_eq!(big.happiness, 15);
    assert_eq!(big.love, 5);

    let mut pet = make_pet();
    pet.coins = 10;
    pet.xp = 5;
    pet.needs.happiness = 90.0;
    pet.needs.love = 98.0;
    big.apply_to(&mut pet);
    assert_eq!(pet.coins, 34);
    assert_eq!(pet.xp, 25);
    assert_close(pet.needs.happiness, 100.0);
    assert_close(pet.needs.love, 100.0);
}

#[test]
fn seal_variants_buy_select_palette_and_save_roundtrip() {
    let mut pet = make_pet();
    assert_eq!(pet.variant, "classic");
    assert!(pet.owns_variant("classic"));
    assert!(!pet.owns_variant("golden"));

    // Classic variant is omitted from JSON to keep Electron v0.2.2 parity.
    let classic_json = serde_json::to_value(pet.serialize_at(1_000)).expect("serialize classic");
    assert!(classic_json.get("variant").is_none());
    assert!(classic_json.get("ownedVariants").is_none());

    // Cannot buy golden (90) with 30 coins.
    assert!(!pet.buy_variant("golden"));
    assert_eq!(pet.variant, "classic");

    // Buy snow (25) -> deducts coins, adds owned, selects automatically.
    assert!(pet.buy_variant("snow"));
    assert_eq!(pet.coins, 5);
    assert!(pet.owns_variant("snow"));
    assert_eq!(pet.variant, "snow");

    // Palette remap leaves unrelated colors alone and maps body/outline cleanly.
    let snow = seal_core::find_variant("snow").expect("snow variant");
    assert_eq!(
        snow.remap_rgb(seal_core::variants::SOURCE_PALETTE.body),
        snow.palette.body
    );
    assert_eq!(snow.remap_rgb([0x12, 0x34, 0x56]), [0x12, 0x34, 0x56]);

    // Save + reload preserves variant & ownedVariants.
    let saved = pet.serialize_at(2_000);
    let mut restored = make_pet();
    restored.apply_at(&saved, 2_000);
    assert_eq!(restored.variant, "snow");
    assert!(restored.owns_variant("snow"));
    assert!(restored.select_variant("classic"));
    assert_eq!(restored.variant, "classic");
    assert!(restored.select_variant("snow"));
    assert_eq!(restored.variant, "snow");
}

#[test]
fn ball_play_rotation_kick_juggle_balance_and_friend_pass() {
    use seal_core::world::{handle_ball_step, BallOutcome};

    let mut rng = StdRng::seed_from_u64(314);
    let atlas = FriendsAtlas::load(asset_path("../../assets/friends/friends.json"))
        .expect("load friends.json");
    let mut friends = FriendsManager::with_rng(atlas, &mut rng);
    let mut pet = make_pet();
    pet.x = 200.0;
    pet.y = GROUND_Y - 44.0 * 3.0;
    pet.on_ground = true;

    // 1. Ball rolls & rotates proportionally to horizontal velocity.
    let mut ball_opt = Some(Toy::new(ToyKind::Ball, 260.0, GROUND_Y - 48.0, TOY_SCALE));
    if let Some(b) = ball_opt.as_mut() {
        b.vx = 240.0;
        b.vy = 0.0;
        b.grounded = true;
        b.update(0.1, W, GROUND_Y);
        assert!(b.angle > 0.5, "ball should rotate when rolling: {}", b.angle);
    }

    // 2. Chase continuously updates target and triggers either kick or balance.
    pet.chase_ball = true;
    pet.busy = false;
    let mut saw_play = false;
    for _ in 0..300 {
        if let Some(b) = ball_opt.as_mut() {
            b.update(1.0 / 60.0, W, GROUND_Y);
        }
        pet.update(1.0 / 60.0, W, H);
        let outcome = handle_ball_step(
            &mut ball_opt,
            &mut pet,
            &mut friends,
            1.0 / 60.0,
            W,
            GROUND_Y,
            &mut rng,
        );
        if matches!(outcome, BallOutcome::Kicked | BallOutcome::Balancing) {
            saw_play = true;
            break;
        }
    }
    assert!(saw_play, "seal should kick or balance the real ball");

    // 3. Airborne ball hitting near the seal triggers header/juggle!
    pet.busy = false;
    pet.balancing_ball = false;
    pet.ball_rally = 0;
    pet.x = 300.0;
    pet.y = GROUND_Y - 44.0 * 3.0;
    let (nx, ny) = pet.nose_pos();
    ball_opt = Some(Toy::new(ToyKind::Ball, nx - 24.0, ny - 24.0, TOY_SCALE));
    if let Some(b) = ball_opt.as_mut() {
        b.vy = 180.0;
        b.grounded = false;
        b.hit_cooldown = 0.0;
    }
    let jug = handle_ball_step(
        &mut ball_opt,
        &mut pet,
        &mut friends,
        1.0 / 60.0,
        W,
        GROUND_Y,
        &mut rng,
    );
    assert_eq!(jug, BallOutcome::Juggled);
    assert!(ball_opt.as_ref().unwrap().vy < -400.0);
    assert_eq!(pet.ball_rally, 1);

    // 4. Friend nudges grounded ball back toward the seal!
    friends.spawn(FriendSpecies::Walrus, W, H, &mut rng);
    if let Some(f) = friends.list.first_mut() {
        f.x = 600.0;
        f.state = FriendState::Idle;
    }
    pet.chase_ball = false;
    ball_opt = Some(Toy::new(ToyKind::Ball, 620.0, GROUND_Y - 48.0, TOY_SCALE));
    if let Some(b) = ball_opt.as_mut() {
        b.grounded = true;
        b.hit_cooldown = 0.0;
    }
    let pass = handle_ball_step(
        &mut ball_opt,
        &mut pet,
        &mut friends,
        1.0 / 60.0,
        W,
        GROUND_Y,
        &mut rng,
    );
    assert_eq!(pass, BallOutcome::FriendPassed);
    assert!(ball_opt.as_ref().unwrap().vx < 0.0);
}

#[test]
fn friends_petting_and_greeting_wave() {
    let mut rng = StdRng::seed_from_u64(55);
    let atlas = FriendsAtlas::load(asset_path("../../assets/friends/friends.json"))
        .expect("load friends.json");
    let mut mgr = FriendsManager::with_rng(atlas, &mut rng);
    let mut pet = make_pet();
    pet.x = 300.0;
    pet.coins = 10;
    pet.needs.happiness = 60.0;

    assert!(mgr.spawn(FriendSpecies::Jellyfish, W, H, &mut rng).is_some());
    let f = &mut mgr.list[0];
    f.x = 420.0;
    f.state = FriendState::Idle;
    f.greeted = false;

    // Arrival greeting makes the seal wave and emit hearts!
    mgr.update_with_rng(0.016, W, H, Some(&mut pet), &mut rng);
    assert_eq!(pet.state, "wave");
    assert!(!pet.drain_visual_events().is_empty());

    // Clicking the friend pets them, grants +1 coin and +1 xp!
    let fx = mgr.list[0].center_x();
    let fy = mgr.list[0].y() + mgr.list[0].h * 0.5;
    let petted = mgr.pet_friend(fx, fy, &mut pet);
    assert_eq!(petted, Some(FriendSpecies::Jellyfish));
    assert_eq!(pet.coins, 11);
    assert!(mgr.list[0].emote_timer > 0.0);
    assert!(pet.needs.happiness > 60.0);
}

#[test]
fn procedural_anim_transform_and_particles() {
    use seal_core::world::particles::MAX_PARTICLES;
    use seal_core::world::ParticleSystem;

    let mut pet = make_pet();
    pet.update(0.25, W, H);
    assert!(
        (pet.anim_transform.scale_y - 1.0).abs() > 0.001,
        "idle breathing should subtly animate scale_y"
    );

    // High-speed landing triggers squash!
    pet.y = 100.0;
    pet.vy = 700.0;
    pet.update(0.7, W, H);
    assert!(pet.anim_transform.scale_x > 1.02 || !pet.drain_visual_events().is_empty());

    // Particle system enforces max cap and expires old particles.
    let mut rng = StdRng::seed_from_u64(999);
    let mut ps = ParticleSystem::new();
    ps.spawn_confetti(400.0, 300.0, 60, &mut rng);
    ps.spawn_hearts(400.0, 300.0, 40, &mut rng);
    assert!(ps.list.len() <= MAX_PARTICLES);
    ps.update(2.5);
    assert!(ps.list.is_empty());
}

#[test]
#[ignore]
fn bench_world() {
    let mut rng = StdRng::seed_from_u64(42);
    let mut pet = make_pet();
    let atlas = FriendsAtlas::load(asset_path("../../assets/friends/friends.json")).expect("atlas");
    let mut friends = FriendsManager::with_rng(atlas, &mut rng);
    friends.spawn(FriendSpecies::Penguin, W, H, &mut rng);
    friends.spawn(FriendSpecies::Seagull, W, H, &mut rng);

    let mut decor = DecorManager::new();
    decor.add_at("bunting", 0.0, W, 0.0);
    decor.add_at("starfish", 150.0, W, 0.4);
    decor.add_at("ice_block", 400.0, W, 1.1);

    let mut ball = Toy::spawn_ball(W, H, &mut rng);
    let mut game = MiniGame::new();
    game.start(MiniGameMode::BubblePop, W, H);

    let start = Instant::now();
    for _ in 0..50_000 {
        ball.update(1.0 / 60.0, W, GROUND_Y);
        decor.update(1.0 / 60.0, W, H);
        friends.update_with_rng(1.0 / 60.0, W, H, Some(&mut pet), &mut rng);
        if game.update_with_rng(1.0 / 60.0, W, H, &mut rng).is_some() {
            game.start(MiniGameMode::BubblePop, W, H);
            let _ = game.drain_sounds();
        }
    }
    let elapsed = start.elapsed();
    println!(
        "[bench] world 50k ticks: {:.3} ms",
        elapsed.as_secs_f64() * 1000.0
    );
}
