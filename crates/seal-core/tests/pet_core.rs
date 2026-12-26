use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use rand::rngs::StdRng;
use rand::SeedableRng;
use seal_core::{
    read_save, write_save, AiAction, AmbientState, Animator, Atlas, AtlasClip, DecorPlacement,
    FrameRect, Needs, Pet, PetSettings, SaveData, ShopCatalog, Slot, SoundCue, UtilityAi,
    WorldHint,
};
use serde_json::json;

const W: f64 = 800.0;
const H: f64 = 600.0;

fn minimal_atlas() -> Atlas {
    let clips = [
        ("idle", "idle.png", 4, 4.0, true),
        ("slide", "slide.png", 6, 10.0, true),
        ("fall", "fall.png", 3, 8.0, true),
        ("land", "land.png", 3, 14.0, false),
        ("sleep", "sleep.png", 4, 3.0, true),
        ("wake", "wake.png", 3, 8.0, false),
        ("sad", "sad.png", 3, 4.0, true),
        ("hearts", "hearts.png", 5, 10.0, false),
        ("bubble", "bubble.png", 6, 10.0, false),
        ("eat", "eat.png", 6, 10.0, false),
        ("celebrate", "celebrate.png", 8, 12.0, false),
        ("dangle", "dangle.png", 2, 6.0, true),
        ("dizzy", "dizzy.png", 4, 8.0, false),
        ("balance_ball", "balance_ball.png", 4, 8.0, false),
        ("blink", "blink.png", 4, 12.0, false),
        ("look_right", "look_right.png", 2, 6.0, false),
        ("look_left", "look_left.png", 2, 6.0, false),
        ("yawn", "yawn.png", 5, 8.0, false),
        ("happy", "happy.png", 6, 12.0, false),
        ("annoyed", "annoyed.png", 3, 8.0, false),
        ("spin", "spin.png", 6, 14.0, false),
        ("clap", "clap.png", 4, 12.0, false),
        ("wave", "wave.png", 4, 8.0, false),
        ("roll", "roll.png", 6, 12.0, false),
        ("boop", "boop.png", 4, 12.0, false),
        ("sneeze", "sneeze.png", 5, 10.0, false),
        ("dance", "dance.png", 6, 10.0, false),
    ]
    .into_iter()
    .map(|(name, file, frames, fps, looped)| {
        (
            name.to_owned(),
            AtlasClip {
                file: file.to_owned(),
                frame_w: 48,
                frame_h: 48,
                frames,
                fps,
                looped,
            },
        )
    })
    .collect();
    Atlas::new(clips)
}

fn make_pet() -> Pet {
    let mut pet = Pet::new(minimal_atlas());
    pet.y = H - 4.0 - 44.0 * pet.scale as f64;
    pet
}

fn run(pet: &mut Pet, seconds: f64, step: f64) {
    let mut t = 0.0;
    while t < seconds {
        pet.update(step, W, H);
        t += step;
    }
}

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "expected {expected}, got {actual}"
    );
}

fn asset_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "seal_core_test_{}_{}_{}",
            label,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn balance_ball_once_clears_busy_and_returns_to_idle() {
    let mut pet = make_pet();
    pet.play("balance_ball", true, false);
    assert!(pet.busy);

    run(&mut pet, 1.0, 1.0 / 60.0);

    assert!(!pet.busy);
    assert_eq!(pet.state, "idle");
}

#[test]
fn looped_clip_with_end_callback_ends_after_one_cycle() {
    let mut clips = BTreeMap::new();
    clips.insert(
        "spin".to_owned(),
        AtlasClip {
            file: "spin.png".to_owned(),
            frame_w: 48,
            frame_h: 48,
            frames: 2,
            fps: 10.0,
            looped: true,
        },
    );
    let mut anim = Animator::new(Atlas::new(clips));
    assert!(anim.play("spin", false, true));

    let ended = anim.update(0.3);
    assert!(ended);
    assert!(anim.ended());
    assert_eq!(anim.frame(), 1);
    assert_eq!(
        anim.frame_rect(),
        Some(FrameRect {
            x: 48,
            y: 0,
            w: 48,
            h: 48,
        })
    );
    assert!(!anim.update(0.3));
}

#[test]
fn atlas_json_loads_28_clips_and_balance_ball_not_looping() {
    let atlas = Atlas::load(asset_path("../../assets/seal/atlas.json")).expect("load atlas.json");
    assert_eq!(atlas.len(), 28);
    let balance = atlas.get("balance_ball").expect("balance_ball clip");
    assert!(!balance.looped);
    for clip in ["wave", "roll", "boop", "sneeze", "dance"] {
        assert!(atlas.contains(clip), "missing clip {clip}");
    }
}

#[test]
fn left_out_of_bounds_target_does_not_stick() {
    let mut pet = make_pet();
    pet.target_x = Some(-36.0);

    run(&mut pet, 5.0, 1.0 / 60.0);

    assert!(pet.x <= 3.0, "x stayed far from left wall: {}", pet.x);
    assert_eq!(pet.target_x, None);
    assert_eq!(pet.state, "idle");
}

#[test]
fn right_out_of_bounds_target_clamped_and_cleared() {
    let mut pet = make_pet();
    pet.target_x = Some(99999.0);

    run(&mut pet, 8.0, 1.0 / 60.0);

    assert!(pet.x <= W - 48.0 * pet.scale as f64);
    assert_eq!(pet.target_x, None);
    assert_ne!(pet.state, "slide");
}

#[test]
fn apply_sanitizes_corrupt_values() {
    let mut pet = make_pet();
    let x0 = pet.x;

    pet.apply_json(&json!({
        "needs": { "hunger": 999, "happiness": -5, "energy": "x" },
        "scale": 99,
        "x": null,
        "coins": -4,
        "owned": ["a", "a", 3],
        "settings": { "sound": false, "follow": true, "top": "x" },
        "decor": [{ "id": "starfish", "x": "bad" }]
    }));

    assert_close(pet.needs.hunger, 100.0);
    assert_close(pet.needs.happiness, 0.0);
    assert_close(pet.needs.energy, 85.0);
    assert_eq!(pet.scale, 5);
    assert_close(pet.x, x0);
    assert_eq!(pet.coins, 0);
    assert_eq!(pet.owned, vec!["a"]);
    assert!(!pet.settings.sound);
    assert!(pet.settings.follow);
    assert!(pet.settings.top);
    assert_eq!(
        pet.decor,
        vec![DecorPlacement {
            id: "starfish".to_owned(),
            x: 0.0,
        }]
    );

    let mut typed_pet = make_pet();
    let x_typed0 = typed_pet.x;
    let corrupt_save = SaveData {
        name: "   ".to_owned(),
        needs: Needs {
            hunger: 999.0,
            happiness: -5.0,
            energy: f64::NAN,
            clean: 50.0,
            love: 120.0,
        },
        xp: -10,
        scale: 99,
        x: f64::NAN,
        coins: -4,
        owned: vec!["a".to_owned(), "a".to_owned()],
        equipped: BTreeMap::from([(Slot::Head, "unowned".to_owned())]),
        decor: vec![DecorPlacement {
            id: "starfish".to_owned(),
            x: f64::INFINITY,
        }],
        settings: PetSettings {
            top: false,
            sound: false,
            follow: true,
        },
        last_seen: None,
        ..SaveData::default()
    };
    typed_pet.apply_at(&corrupt_save, 1_000_000);
    assert_eq!(typed_pet.name, "Buz");
    assert_close(typed_pet.needs.hunger, 100.0);
    assert_close(typed_pet.needs.happiness, 0.0);
    assert_close(typed_pet.needs.energy, 85.0);
    assert_close(typed_pet.needs.love, 100.0);
    assert_eq!(typed_pet.xp, 0);
    assert_eq!(typed_pet.scale, 5);
    assert_close(typed_pet.x, x_typed0);
    assert_eq!(typed_pet.coins, 0);
    assert_eq!(typed_pet.owned, vec!["a"]);
    assert!(typed_pet.equipped.is_empty());
    assert_eq!(
        typed_pet.decor,
        vec![DecorPlacement {
            id: "starfish".to_owned(),
            x: 0.0,
        }]
    );
}

#[test]
fn rapid_petting_limited_by_cooldown() {
    let mut pet = make_pet();
    let coins = pet.coins;
    let xp = pet.xp;

    pet.pet_it();
    pet.pet_it();

    assert_eq!(pet.coins, coins + 1);
    assert_eq!(pet.xp, xp + 2);

    run(&mut pet, 2.1, 1.0 / 60.0);
    pet.pet_it();

    assert_eq!(pet.coins, coins + 2);
    assert_eq!(pet.xp, xp + 4);
}

#[test]
fn wash_restores_clean_and_applies_cooldown() {
    let mut pet = make_pet();
    pet.needs.clean = 10.0;

    assert!(pet.wash());
    assert_close(pet.needs.clean, 100.0);
    assert!(!pet.wash());

    run(&mut pet, 20.1, 1.0 / 60.0);
    assert!(pet.wash());
}

#[test]
fn settings_roundtrip_serialize_and_apply() {
    let mut pet = make_pet();
    pet.settings = PetSettings {
        top: false,
        sound: false,
        follow: true,
    };

    let data = pet.serialize_at(1_700_000_000_000);
    assert_eq!(
        data.settings,
        PetSettings {
            top: false,
            sound: false,
            follow: true,
        }
    );

    let json = serde_json::to_string(&data).expect("serialize camelCase json");
    assert!(json.contains("\"lastSeen\":1700000000000"));

    let mut other = make_pet();
    other.apply_at(&data, 1_700_000_000_000);
    assert_eq!(
        other.settings,
        PetSettings {
            top: false,
            sound: false,
            follow: true,
        }
    );
}

#[test]
fn shop_catalog_loads_assets_shop_json() {
    let shop = ShopCatalog::load(asset_path("../../assets/shop.json")).expect("load shop.json");
    assert_eq!(shop.accessories.len(), 30);
    assert_eq!(shop.decor.len(), 8);
    assert_eq!(
        shop.find_accessory("crown").map(|a| a.slot),
        Some(Slot::Head)
    );
    assert_eq!(
        shop.find_accessory("sunglasses").map(|a| a.slot),
        Some(Slot::Face)
    );
    assert_eq!(
        shop.find_accessory("scarf").map(|a| a.slot),
        Some(Slot::Neck)
    );
    assert_eq!(
        shop.find_accessory("backpack").map(|a| a.slot),
        Some(Slot::Back)
    );
}

#[test]
fn utility_ai_cadence_and_sleep_wake_triggers() {
    let mut rng = StdRng::seed_from_u64(42);
    let mut ai = UtilityAi::new();
    assert_close(ai.timer(), 2.0);

    let mut pet = make_pet();
    let world = WorldHint::default();
    let day = AmbientState {
        idle: 0.0,
        on_battery: false,
        hour: 14,
    };

    for _ in 0..100 {
        ai.update_with_rng(4.1, &mut pet, &world, &day, &mut rng);
        assert!(
            (1.5..=4.0).contains(&ai.timer()),
            "timer out of range: {}",
            ai.timer()
        );
        pet.busy = false;
    }

    let mut pet_idle = make_pet();
    let mut ai_idle = UtilityAi::new();
    let away = AmbientState {
        idle: 601.0,
        on_battery: false,
        hour: 14,
    };
    ai_idle.update_with_rng(2.0, &mut pet_idle, &world, &away, &mut rng);
    assert!(pet_idle.sleeping);
    assert_eq!(pet_idle.state, "sleep");

    let mut pet_tired = make_pet();
    pet_tired.needs.energy = 15.0;
    let mut ai_tired = UtilityAi::new();
    ai_tired.update_with_rng(2.0, &mut pet_tired, &world, &day, &mut rng);
    assert!(pet_tired.sleeping);

    pet_tired.needs.energy = 89.0;
    ai_tired.update_with_rng(4.0, &mut pet_tired, &world, &day, &mut rng);
    assert!(!pet_tired.sleeping);
    assert_eq!(pet_tired.state, "wake");

    let mut pet_fish = make_pet();
    let mut ai_fish = UtilityAi::new();
    let fish_world = WorldHint {
        has_active_undragged_fish: true,
        ..WorldHint::default()
    };
    ai_fish.update_with_rng(2.0, &mut pet_fish, &fish_world, &away, &mut rng);
    assert!(!pet_fish.sleeping);
    assert_eq!(pet_fish.state, "idle");
}

#[test]
fn utility_ai_night_battery_and_all_15_actions() {
    let mut pet = make_pet();
    pet.needs.energy = 40.0;
    pet.needs.hunger = 20.0;
    pet.needs.happiness = 25.0;

    let world = WorldHint {
        width: 800.0,
        has_ball: true,
        ball_x: 500.0,
        has_active_undragged_fish: false,
        follow_cursor: true,
        mouse_x: 600.0,
    };
    let night_battery = AmbientState {
        idle: 0.0,
        on_battery: true,
        hour: 23,
    };

    let weights = UtilityAi::compute_weights(&pet, &world, &night_battery);
    assert_eq!(weights.len(), 15);
    let weight_of = |target: AiAction| {
        weights
            .iter()
            .find(|(action, _)| *action == target)
            .map(|(_, w)| *w)
            .unwrap()
    };
    assert!((weight_of(AiAction::Yawn) - 5.5).abs() < 1e-9);
    assert!((weight_of(AiAction::Annoyed) - 5.5).abs() < 1e-9);
    assert!((weight_of(AiAction::Sleep) - 2.0).abs() < 1e-9);
    assert!((weight_of(AiAction::Sad) - 5.0).abs() < 1e-9);
    assert!((weight_of(AiAction::Happy) - 0.0).abs() < 1e-9);
    assert!((weight_of(AiAction::Chase) - 2.0).abs() < 1e-9);
    assert!((weight_of(AiAction::Follow) - 2.5).abs() < 1e-9);

    let mut rng = StdRng::seed_from_u64(7);
    let mut chase_pet = make_pet();
    UtilityAi::run_action(AiAction::Chase, &mut chase_pet, &world, &mut rng);
    assert!(chase_pet.chase_ball);
    assert_close(chase_pet.target_x.expect("chase target_x"), 464.0);

    let mut follow_pet = make_pet();
    UtilityAi::run_action(AiAction::Follow, &mut follow_pet, &world, &mut rng);
    assert!(!follow_pet.chase_ball);
    assert_close(follow_pet.target_x.expect("follow target_x"), 480.0);
}

#[test]
fn save_bak_recovery() {
    let dir = TempDir::new("save_bak");
    let save_path = dir.path().join("save.json");
    let bak_path = dir.path().join("save.json.bak");

    let first = SaveData {
        coins: 42,
        name: "First".to_owned(),
        ..SaveData::default()
    };
    write_save(&save_path, &first).expect("write first");
    assert!(save_path.exists());
    assert!(!bak_path.exists());

    let mut second = first.clone();
    second.coins = 99;
    second.name = "Second".to_owned();
    write_save(&save_path, &second).expect("write second");
    assert!(bak_path.exists());

    let current = read_save(&save_path).expect("read primary");
    assert_eq!(current.coins, 99);

    fs::write(&save_path, "{corrupt json").expect("corrupt primary");
    let recovered = read_save(&save_path).expect("recover from bak");
    assert_eq!(recovered.coins, 42);
    assert_eq!(recovered.name, "First");

    // Writing over corrupt primary must not clobber valid .bak before replacement.
    let mut third = second.clone();
    third.coins = 123;
    write_save(&save_path, &third).expect("write third over corrupt");
    let bak_after = read_save(&bak_path).expect("read bak directly");
    assert_eq!(bak_after.coins, 42);

    fs::remove_file(&save_path).expect("remove primary");
    let from_missing = read_save(&save_path).expect("fallback to bak when primary missing");
    assert_eq!(from_missing.coins, 42);
}

#[test]
fn concurrent_write_save() {
    let dir = TempDir::new("concurrent_write");
    let save_path = Arc::new(dir.path().join("save.json"));

    let handles: Vec<_> = (0..8)
        .map(|tid| {
            let path = Arc::clone(&save_path);
            thread::spawn(move || {
                for step in 0..25 {
                    let data = SaveData {
                        name: format!("Seal-{tid}"),
                        coins: (tid * 100 + step) as i64,
                        last_seen: Some(1_700_000_000_000 + step as u64),
                        ..SaveData::default()
                    };
                    write_save(path.as_ref(), &data).expect("concurrent write_save");
                    if step % 5 == 0 {
                        let _ = read_save(path.as_ref()).expect("concurrent read_save");
                    }
                }
            })
        })
        .collect();

    for handle in handles {
        handle.join().expect("thread join");
    }

    let final_save = read_save(save_path.as_ref()).expect("valid final save");
    assert!(final_save.name.starts_with("Seal-"));
}

#[test]
fn offline_decay_capped_at_3600s() {
    let now_ms = 1_700_050_000_000_u64;

    let mut pet_1h = make_pet();
    let save_1h = SaveData {
        last_seen: Some(now_ms - 3_600 * 1000),
        ..SaveData::default()
    };
    pet_1h.apply_at(&save_1h, now_ms);

    let mut pet_10h = make_pet();
    let save_10h = SaveData {
        last_seen: Some(now_ms - 36_000 * 1000),
        ..SaveData::default()
    };
    pet_10h.apply_at(&save_10h, now_ms);

    assert!((pet_1h.needs.hunger - 10.0).abs() < 1e-9);
    assert!((pet_1h.needs.energy - 13.0).abs() < 1e-9);
    assert!((pet_1h.needs.happiness - (78.0 - 43.2)).abs() < 1e-9);
    assert!((pet_1h.needs.clean - (92.0 - 18.0)).abs() < 1e-9);
    assert_eq!(pet_1h.needs, pet_10h.needs);
}

#[test]
fn throw_wall_bounce_and_dizzy() {
    let mut pet = make_pet();
    pet.x = 10.0;
    pet.y = 200.0;

    pet.start_drag(20.0, 220.0);
    assert!(pet.dragging);
    assert_eq!(pet.state, "dangle");

    pet.drag_to(15.0, 150.0, W, H);
    pet.end_drag(-900.0, 700.0);
    assert!(!pet.dragging);
    assert!(pet.thrown);
    assert_eq!(pet.state, "fall");

    // Step until wall bounce and landing.
    let mut saw_bounce = false;
    for _ in 0..120 {
        let prev_vx = pet.vx;
        pet.update(1.0 / 60.0, W, H);
        if prev_vx < 0.0 && pet.vx > 0.0 {
            saw_bounce = true;
        }
        if pet.state == "dizzy" {
            break;
        }
    }

    assert!(saw_bounce, "expected left wall bounce");
    assert_eq!(pet.state, "dizzy");
    assert!(!pet.thrown);
    assert!(pet.drain_sounds().contains(&SoundCue::Thud));
}

#[test]
fn animator_600_step_guard_and_frame_rect() {
    let mut anim = Animator::new(minimal_atlas());
    assert!(anim.play("idle", false, false));
    assert!(!anim.update(10_000.0));
    assert!(!anim.ended());
    let rect = anim.frame_rect().expect("frame rect");
    assert_eq!(rect.w, 48);
    assert_eq!(rect.h, 48);
    assert_eq!(rect.y, 0);
    assert!(rect.x <= 3 * 48);
}

#[test]
fn pet_economy_and_hit_test() {
    let mut pet = make_pet();
    assert!(!pet.buy("crown", 60));
    assert!(pet.buy("party_hat", 15));
    assert_eq!(pet.coins, 15);
    assert!(pet.toggle_equip("party_hat", Slot::Head));
    assert!(!pet.toggle_equip("party_hat", Slot::Head));

    let cx = pet.center_x();
    let cy = pet.y + 20.0 * pet.scale as f64;
    assert!(pet.hit_test(cx, cy));
    assert!(!pet.hit_test(0.0, 0.0));
}

#[test]
#[ignore]
fn bench_100k_ticks() {
    let mut pet = make_pet();
    let mut ai = UtilityAi::new();
    let world = WorldHint {
        width: W,
        has_ball: true,
        ball_x: 420.0,
        has_active_undragged_fish: false,
        follow_cursor: false,
        mouse_x: 300.0,
    };
    let ambient = AmbientState::default();
    let mut rng = StdRng::seed_from_u64(12345);

    let start = Instant::now();
    for _ in 0..100_000 {
        pet.update(1.0 / 60.0, W, H);
        ai.update_with_rng(1.0 / 60.0, &mut pet, &world, &ambient, &mut rng);
        if !pet.pending_sounds().is_empty() {
            let _ = pet.drain_sounds();
        }
    }
    let elapsed = start.elapsed();
    println!(
        "[bench] 100k ticks: {:.3} ms",
        elapsed.as_secs_f64() * 1000.0
    );
}
