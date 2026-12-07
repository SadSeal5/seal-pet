use std::path::Path;
use std::time::{Duration, Instant};

use rand::rngs::StdRng;
use rand::SeedableRng;
use seal_app::input::{EscapeOutcome, InputController};
use seal_app::interaction::VelocityTracker;
use seal_app::ui::{
    apply_shop_action, clamp_menu_pos, clamp_stats_pos, ShopItemKind, UiAction, UiState,
    DEFAULT_TOAST_DURATION,
};
use seal_core::world::{DecorManager, MiniGame, MiniGameMode, Toy, ToyKind};
use seal_core::{Atlas, Pet, ShopCatalog, Slot};

fn asset_path(rel: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

fn make_pet() -> Pet {
    let atlas = Atlas::load(asset_path("../../assets/seal/atlas.json")).expect("load seal atlas");
    let mut pet = Pet::new(atlas);
    pet.x = 200.0;
    pet.y = 400.0;
    pet
}

#[test]
fn velocity_tracker_uses_120ms_window_and_drops_stale_samples() {
    let mut tracker = VelocityTracker::default();
    let t0 = Instant::now();

    assert_eq!(tracker.velocity(), (0.0, 0.0));
    tracker.push(t0, 0.0, 0.0);
    assert_eq!(tracker.velocity(), (0.0, 0.0));

    // Sample outside 120ms window relative to the final sample at t0 + 280ms.
    tracker.push(t0 + Duration::from_millis(200), 100.0, 50.0);
    tracker.push(t0 + Duration::from_millis(280), 180.0, 90.0);

    let (vx, vy) = tracker.velocity();
    // Over the 80ms window: dx = 80, dy = 40 => vx = 1000 px/s, vy = 500 px/s.
    assert!((vx - 1000.0).abs() < 1e-3, "vx={vx}");
    assert!((vy - 500.0).abs() < 1e-3, "vy={vy}");

    tracker.clear();
    assert_eq!(tracker.velocity(), (0.0, 0.0));
}

#[test]
fn context_menu_and_stats_positions_clamp_within_viewport() {
    // Bottom-right overflow clamps with 6px margin.
    let (px, py) = clamp_menu_pos(1250.0, 700.0, 166.0, 380.0, 1280.0, 720.0);
    assert!((px - (1280.0 - 166.0 - 6.0)).abs() < 1e-4);
    assert!((py - (720.0 - 380.0 - 6.0)).abs() < 1e-4);

    // Top-left underflow clamps to 4px.
    let (lx, ty) = clamp_menu_pos(-20.0, -10.0, 166.0, 380.0, 1280.0, 720.0);
    assert!((lx - 4.0).abs() < 1e-4);
    assert!((ty - 4.0).abs() < 1e-4);

    // Stats panel stays above pet and inside horizontal bounds.
    let (sx, sy) = clamp_stats_pos(30.0, 80.0, 210.0, 165.0, 1280.0);
    assert!((sx - 4.0).abs() < 1e-4);
    assert!((sy - 4.0).abs() < 1e-4);

    let (sx2, sy2) = clamp_stats_pos(1260.0, 500.0, 210.0, 165.0, 1280.0);
    assert!((sx2 - (1280.0 - 210.0 - 6.0)).abs() < 1e-4);
    assert!((sy2 - (500.0 - 165.0 - 12.0)).abs() < 1e-4);
}

#[test]
fn shop_panel_coin_deduction_equip_and_decor_state_transitions() {
    let catalog = ShopCatalog::load(asset_path("../../assets/shop.json")).expect("load shop.json");
    let mut pet = make_pet();
    pet.coins = 30;
    let mut decor = DecorManager::from_catalog(&catalog);
    let mut rng = StdRng::seed_from_u64(7);

    // Buying crown (60 coins) with 30 coins fails without deducting coins.
    let fail_toast = apply_shop_action(
        &UiAction::ShopBuyOrEquip {
            kind: ShopItemKind::Accessory,
            id: "crown".to_owned(),
        },
        &catalog,
        &mut pet,
        &mut decor,
        1280.0,
        &mut rng,
    );
    assert_eq!(fail_toast.as_deref(), Some("Yeterli balık paran yok 🐟"));
    assert_eq!(pet.coins, 30);
    assert!(!pet.owns("crown"));

    // Grant coins, buy crown (60) -> auto-equips on Head slot and deducts 60.
    pet.coins = 100;
    let buy_toast = apply_shop_action(
        &UiAction::ShopBuyOrEquip {
            kind: ShopItemKind::Accessory,
            id: "crown".to_owned(),
        },
        &catalog,
        &mut pet,
        &mut decor,
        1280.0,
        &mut rng,
    );
    assert_eq!(buy_toast.as_deref(), Some("Taç alındı ve takıldı!"));
    assert_eq!(pet.coins, 40);
    assert!(pet.owns("crown"));
    assert_eq!(
        pet.equipped.get(&Slot::Head).map(String::as_str),
        Some("crown")
    );

    // Clicking owned equipped crown unequips it without spending coins.
    let unequip_toast = apply_shop_action(
        &UiAction::ShopBuyOrEquip {
            kind: ShopItemKind::Accessory,
            id: "crown".to_owned(),
        },
        &catalog,
        &mut pet,
        &mut decor,
        1280.0,
        &mut rng,
    );
    assert_eq!(unequip_toast.as_deref(), Some("Taç çıkarıldı"));
    assert_eq!(pet.coins, 40);
    assert!(!pet.equipped.contains_key(&Slot::Head));

    // Buy party_hat (15) -> equips Head slot, coins = 25.
    let _ = apply_shop_action(
        &UiAction::ShopBuyOrEquip {
            kind: ShopItemKind::Accessory,
            id: "party_hat".to_owned(),
        },
        &catalog,
        &mut pet,
        &mut decor,
        1280.0,
        &mut rng,
    );
    assert_eq!(pet.coins, 25);
    assert_eq!(
        pet.equipped.get(&Slot::Head).map(String::as_str),
        Some("party_hat")
    );

    // Buy ice_block decor (20) -> places on desktop, coins = 5, syncs to pet.decor.
    let buy_decor = apply_shop_action(
        &UiAction::ShopBuyOrEquip {
            kind: ShopItemKind::Decor,
            id: "ice_block".to_owned(),
        },
        &catalog,
        &mut pet,
        &mut decor,
        1280.0,
        &mut rng,
    );
    assert_eq!(buy_decor.as_deref(), Some("Buz kütlesi masaüstüne kondu!"));
    assert_eq!(pet.coins, 5);
    assert!(decor.has("ice_block"));
    assert_eq!(pet.decor.len(), 1);

    // Toggle owned decor removes and re-places without charging coins.
    let remove_decor = apply_shop_action(
        &UiAction::DecorToggle {
            id: "ice_block".to_owned(),
        },
        &catalog,
        &mut pet,
        &mut decor,
        1280.0,
        &mut rng,
    );
    assert_eq!(remove_decor.as_deref(), Some("Buz kütlesi kaldırıldı"));
    assert!(!decor.has("ice_block"));
    assert!(pet.decor.is_empty());
    assert_eq!(pet.coins, 5);

    let place_decor = apply_shop_action(
        &UiAction::DecorToggle {
            id: "ice_block".to_owned(),
        },
        &catalog,
        &mut pet,
        &mut decor,
        1280.0,
        &mut rng,
    );
    assert_eq!(place_decor.as_deref(), Some("Buz kütlesi yerleştirildi"));
    assert!(decor.has("ice_block"));
    assert_eq!(pet.decor.len(), 1);
}

#[test]
fn escape_dismissal_prioritizes_minigame_over_open_panels() {
    let mut pet = make_pet();
    let mut minigame = MiniGame::new();
    let mut ui = UiState::new();
    let mut input = InputController::new();

    minigame.start(MiniGameMode::BubblePop, 1280.0, 720.0);
    minigame.score = 4;
    ui.show_settings(1280.0, 720.0);
    assert!(minigame.active);
    assert!(ui.has_open_panel());

    // First Esc finishes minigame before touching open panels.
    let first = input.on_escape(&mut pet, &mut minigame, &mut ui);
    assert!(matches!(
        first,
        EscapeOutcome::ClosedMinigame(r) if r.score == 4 && r.coins == 4
    ));
    assert!(!minigame.active);
    assert_eq!(pet.coins, 34);
    assert!(ui.has_open_panel());

    // Second Esc closes the open panel.
    let second = input.on_escape(&mut pet, &mut minigame, &mut ui);
    assert_eq!(second, EscapeOutcome::ClosedPanel);
    assert!(!ui.has_open_panel());

    // Third Esc is a no-op.
    let third = input.on_escape(&mut pet, &mut minigame, &mut ui);
    assert_eq!(third, EscapeOutcome::None);
}

#[test]
fn ui_contains_hit_testing_and_input_interaction_transitions() {
    let mut pet = make_pet();
    let mut decor = DecorManager::new();
    let mut ball = Some(Toy::new(ToyKind::Ball, 700.0, 500.0, 3.0));
    let mut fish = None;
    let mut minigame = MiniGame::new();
    let mut ui = UiState::new();
    let mut input = InputController::new();
    let now = Instant::now();

    // Toast alone is non-interactive (pointer-events: none).
    ui.toast("merhaba", DEFAULT_TOAST_DURATION, now);
    assert!(!ui.contains(640.0, 660.0));

    // Opening context menu makes its rect (plus 4px pad) hit-test positive.
    ui.open_menu(100.0, 100.0, 1280.0, 720.0);
    assert!(ui.is_menu_open());
    assert!(ui.contains(120.0, 140.0));
    assert!(ui.contains(97.0, 97.0));
    assert!(!ui.contains(50.0, 50.0));

    // Moving cursor onto open UI menu activates window interactivity even off pet.
    let transition = input.cursor_moved(
        120.0, 140.0, now, 1280.0, 720.0, &mut pet, &mut decor, &mut ball, &mut fish, &minigame,
        &ui,
    );
    assert_eq!(transition, Some(true));

    // Moving cursor away from menu and entities turns interactivity off.
    let transition_off = input.cursor_moved(
        20.0,
        20.0,
        now + Duration::from_millis(16),
        1280.0,
        720.0,
        &mut pet,
        &mut decor,
        &mut ball,
        &mut fish,
        &minigame,
        &ui,
    );
    assert_eq!(transition_off, Some(false));

    // Right-click over pet opens context menu; right-click outside pet does not.
    ui.hide_panels();
    assert!(!input.on_right_down(1280.0, 720.0, &pet, &mut ui));
    assert!(!ui.is_menu_open());

    input.mouse_x = pet.center_x();
    input.mouse_y = pet.y + 60.0;
    assert!(input.on_right_down(1280.0, 720.0, &pet, &mut ui));
    assert!(ui.is_menu_open());

    // Stats panel auto-hides after 9 seconds.
    ui.show_stats(&pet, 1280.0, now);
    assert!(ui.has_open_panel());
    ui.tick(now + Duration::from_secs(8));
    assert!(ui.has_open_panel());
    ui.tick(now + Duration::from_secs(10));
    assert!(!ui.has_open_panel());

    // Double-click over pet triggers celebrate.
    let _ = input.on_left_down(
        now,
        720.0,
        &mut pet,
        &mut decor,
        &mut ball,
        &mut fish,
        &mut minigame,
        &mut ui,
    );
    let _ = input.on_left_up(&mut pet, &mut decor, &mut ball, &mut fish);
    let dbl = input.on_left_down(
        now + Duration::from_millis(120),
        720.0,
        &mut pet,
        &mut decor,
        &mut ball,
        &mut fish,
        &mut minigame,
        &mut ui,
    );
    assert!(dbl.celebrated);
    assert_eq!(pet.state, "celebrate");
}
