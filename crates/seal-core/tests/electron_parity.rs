use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use seal_core::dev::{load_dev_config, normalize_config, DevConfig, DevStore};
use seal_core::{
    read_save, write_save, Atlas, AtlasClip, DecorPlacement, Needs, Pet, PetSettings, SaveData,
    Slot,
};
use serde_json::{json, Value};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "seal_parity_test_{}_{}_{}",
            label,
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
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

fn load_real_atlas() -> Atlas {
    let atlas_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/seal/atlas.json");
    if atlas_path.is_file() {
        return Atlas::load(&atlas_path).expect("load real seal atlas");
    }
    Atlas::new(BTreeMap::from([(
        "idle".to_owned(),
        AtlasClip {
            file: "idle.png".to_owned(),
            frame_w: 48,
            frame_h: 48,
            frames: 4,
            fps: 4.0,
            looped: true,
        },
    )]))
}

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn electron_v022_save_json_bidirectional_roundtrip_preserves_all_fields() {
    let dir = TempDir::new("save_roundtrip");
    let save_file = dir.path().join("save.json");

    let t0: u64 = 1_765_000_000_000;
    let electron_v022_json = format!(
        r#"{{
  "name": "Buzcuk",
  "needs": {{
    "hunger": 74.5,
    "happiness": 86.25,
    "energy": 61.0,
    "clean": 95.5,
    "love": 19.0
  }},
  "xp": 148,
  "scale": 4,
  "x": 512,
  "coins": 215,
  "owned": [
    "crown",
    "sunglasses",
    "scarf",
    "backpack",
    "bunting",
    "ice_block"
  ],
  "equipped": {{
    "head": "crown",
    "face": "sunglasses",
    "neck": "scarf",
    "back": "backpack"
  }},
  "decor": [
    {{
      "id": "bunting",
      "x": 0
    }},
    {{
      "id": "ice_block",
      "x": 320
    }}
  ],
  "settings": {{
    "top": false,
    "sound": true,
    "follow": true
  }},
  "lastSeen": {t0}
}}"#
    );
    fs::write(&save_file, &electron_v022_json).expect("write electron fixture");

    let loaded = read_save(&save_file).expect("read electron v0.2.2 save.json");
    let mut pet = Pet::new(load_real_atlas());
    pet.apply_at(&loaded, t0);

    assert_eq!(pet.name, "Buzcuk");
    assert_close(pet.needs.hunger, 74.5);
    assert_close(pet.needs.happiness, 86.25);
    assert_close(pet.needs.energy, 61.0);
    assert_close(pet.needs.clean, 95.5);
    assert_close(pet.needs.love, 19.0);
    assert_eq!(pet.xp, 148);
    assert_eq!(pet.scale, 4);
    assert_close(pet.x, 512.0);
    assert_eq!(pet.coins, 215);
    assert_eq!(
        pet.owned,
        vec![
            "crown",
            "sunglasses",
            "scarf",
            "backpack",
            "bunting",
            "ice_block"
        ]
    );
    assert_eq!(
        pet.equipped,
        BTreeMap::from([
            (Slot::Head, "crown".to_owned()),
            (Slot::Face, "sunglasses".to_owned()),
            (Slot::Neck, "scarf".to_owned()),
            (Slot::Back, "backpack".to_owned()),
        ])
    );
    assert_eq!(
        pet.decor,
        vec![
            DecorPlacement {
                id: "bunting".to_owned(),
                x: 0.0,
            },
            DecorPlacement {
                id: "ice_block".to_owned(),
                x: 320.0,
            },
        ]
    );
    assert_eq!(
        pet.settings,
        PetSettings {
            top: false,
            sound: true,
            follow: true,
        }
    );

    // Serialize back out in Rust and verify exact Electron v0.2.2 JSON contract.
    let t1 = t0 + 10_000;
    let serialized = pet.serialize_at(t1);
    write_save(&save_file, &serialized).expect("write rust save");

    let raw_out = fs::read_to_string(&save_file).expect("read serialized save.json");
    let val: Value = serde_json::from_str(&raw_out).expect("parse serialized json");
    let obj = val.as_object().expect("top-level json object");
    assert!(obj.contains_key("lastSeen"));
    assert!(!obj.contains_key("last_seen"));
    assert_eq!(obj["name"], json!("Buzcuk"));
    assert_eq!(obj["xp"], json!(148));
    assert_eq!(obj["scale"], json!(4));
    assert_eq!(obj["x"], json!(512.0));
    assert_eq!(obj["coins"], json!(215));
    assert_eq!(obj["lastSeen"], json!(t1));
    assert_eq!(
        obj["equipped"],
        json!({
            "head": "crown",
            "face": "sunglasses",
            "neck": "scarf",
            "back": "backpack"
        })
    );
    assert_eq!(
        obj["settings"],
        json!({
            "top": false,
            "sound": true,
            "follow": true
        })
    );
    assert_eq!(
        obj["decor"],
        json!([
            { "id": "bunting", "x": 0.0 },
            { "id": "ice_block", "x": 320.0 }
        ])
    );

    // Apply Rust-serialized JSON back through dynamic apply_json_at (Electron-style JS object input)
    // and typed read_save + apply_at to confirm full bidirectional fidelity.
    let mut from_json = Pet::new(load_real_atlas());
    from_json.apply_json_at(&val, t1);
    assert_eq!(from_json.serialize_at(t1), serialized);

    let reloaded = read_save(&save_file).expect("re-read rust save");
    let mut from_typed = Pet::new(load_real_atlas());
    from_typed.apply_at(&reloaded, t1);
    assert_eq!(from_typed.serialize_at(t1), serialized);
}

#[test]
fn electron_v022_save_json_offline_decay_and_unowned_equip_filter_parity() {
    let atlas = load_real_atlas();
    let t0: u64 = 1_765_000_000_000;

    let electron_payload = json!({
        "name": "  Mırmır  ",
        "needs": { "hunger": 80.0, "happiness": 70.0, "energy": 90.0, "clean": 60.0, "love": 25.0 },
        "xp": 50,
        "scale": 3,
        "x": 200.4,
        "coins": 40,
        "owned": ["crown", "crown"],
        "equipped": { "head": "crown", "neck": "scarf" },
        "decor": [{ "id": "shell", "x": 144.6 }],
        "settings": { "top": true, "sound": false, "follow": false },
        "lastSeen": t0
    });

    // 1800s elapsed -> matches pet.js offline decay rates exactly.
    let mut pet = Pet::new(atlas.clone());
    pet.apply_json_at(&electron_payload, t0 + 1_800_000);
    assert_eq!(pet.name, "Mırmır");
    assert_eq!(pet.owned, vec!["crown"]);
    assert_eq!(
        pet.equipped,
        BTreeMap::from([(Slot::Head, "crown".to_owned())])
    );
    assert_close(pet.needs.hunger, 80.0 - 1800.0 * 0.02);
    assert_close(pet.needs.energy, 90.0 - 1800.0 * 0.02);
    assert_close(pet.needs.happiness, 70.0 - 1800.0 * 0.012);
    assert_close(pet.needs.clean, 60.0 - 1800.0 * 0.005);
    assert_close(pet.needs.love, 25.0);

    // Typed SaveData apply_at produces identical state.
    let typed: SaveData = serde_json::from_value(electron_payload).expect("deserialize SaveData");
    let mut pet_typed = Pet::new(atlas);
    pet_typed.apply_at(&typed, t0 + 1_800_000);
    assert_eq!(
        pet_typed.serialize_at(t0 + 1_800_000),
        pet.serialize_at(t0 + 1_800_000)
    );
}

#[test]
fn electron_v022_save_bak_fallback_and_bom_recovery() {
    let dir = TempDir::new("bak_fallback");
    let save_file = dir.path().join("save.json");
    let bak_file = dir.path().join("save.json.bak");

    let bak_payload = SaveData {
        name: "YedekFok".to_owned(),
        needs: Needs {
            hunger: 65.0,
            happiness: 72.0,
            energy: 88.0,
            clean: 91.0,
            love: 14.0,
        },
        xp: 77,
        scale: 3,
        x: 310.0,
        coins: 84,
        owned: vec!["party_hat".to_owned()],
        equipped: BTreeMap::from([(Slot::Head, "party_hat".to_owned())]),
        decor: vec![DecorPlacement {
            id: "starfish".to_owned(),
            x: 96.0,
        }],
        settings: PetSettings {
            top: true,
            sound: false,
            follow: true,
        },
        last_seen: Some(1_765_000_123_000),
        ..SaveData::default()
    };
    fs::write(
        &bak_file,
        serde_json::to_string_pretty(&bak_payload).expect("serialize bak"),
    )
    .expect("write electron .bak");

    // 1. Corrupt primary falls back to Electron .bak.
    fs::write(&save_file, "{ \"name\": \"broken\",").expect("write corrupt save.json");
    let recovered = read_save(&save_file).expect("recover from .bak on corrupt primary");
    assert_eq!(recovered, bak_payload);

    // 2. Writing a new valid save over corrupt primary must preserve the valid .bak.
    let updated = SaveData {
        coins: 199,
        ..bak_payload.clone()
    };
    write_save(&save_file, &updated).expect("write updated save");
    assert_eq!(read_save(&save_file), Some(updated.clone()));
    assert_eq!(read_save(&bak_file), Some(bak_payload.clone()));

    // 3. Missing primary falls back to .bak.
    fs::remove_file(&save_file).expect("remove primary");
    assert_eq!(read_save(&save_file), Some(bak_payload));

    // 4. UTF-8 BOM prefixed save.json parses cleanly.
    let bom_json = format!(
        "\u{FEFF}{}",
        serde_json::to_string(&updated).expect("serialize updated")
    );
    fs::write(&save_file, bom_json).expect("write bom save.json");
    assert_eq!(read_save(&save_file), Some(updated));
}

#[test]
fn electron_v022_dev_json_utf8_bom_roundtrip_and_normalization() {
    let dir = TempDir::new("dev_bom_roundtrip");
    let dev_file = dir.path().join("dev.json");
    let default_repo = "D:/default/repo";

    // Real Electron v0.2.2 dev.json written with UTF-8 BOM.
    let bom_electron_dev = "\u{FEFF}{\n  \"enabled\": true,\n  \"repo\": \" D:/projects/seal-pet \",\n  \"port\": 48123,\n  \"pollMs\": 12000\n}\n";
    fs::write(&dev_file, bom_electron_dev).expect("write BOM dev.json");

    let mut store = DevStore::new(&dev_file, default_repo);
    let loaded = store.load();
    assert_eq!(
        loaded,
        DevConfig {
            enabled: true,
            repo: "D:/projects/seal-pet".to_owned(),
            port: 48123,
            poll_ms: 12000,
        }
    );

    // Partial update preserves existing fields and writes camelCase dev.json without .tmp residue.
    let updated = store
        .set(&json!({ "enabled": false, "pollMs": 15000 }))
        .expect("dev store set");
    assert_eq!(
        updated,
        DevConfig {
            enabled: false,
            repo: "D:/projects/seal-pet".to_owned(),
            port: 48123,
            poll_ms: 15000,
        }
    );
    assert!(!dir.path().join("dev.json.tmp").exists());

    let raw_written = fs::read_to_string(&dev_file).expect("read written dev.json");
    let parsed_val: Value = serde_json::from_str(&raw_written).expect("valid json");
    assert_eq!(parsed_val["enabled"], json!(false));
    assert_eq!(parsed_val["repo"], json!("D:/projects/seal-pet"));
    assert_eq!(parsed_val["port"], json!(48123));
    assert_eq!(parsed_val["pollMs"], json!(15000));
    assert!(parsed_val.get("poll_ms").is_none());

    // Simulate Electron dev-store.js reading back after BOM re-addition.
    fs::write(&dev_file, format!("\u{FEFF}{raw_written}")).expect("rewrite with BOM");
    let reloaded = load_dev_config(&dev_file, default_repo);
    assert_eq!(reloaded, updated);

    // Corrupt values normalize identically to electron/dev-store.js normalizeConfig.
    assert_eq!(
        normalize_config(
            Some(&json!({
                "enabled": "yes",
                "repo": "   ",
                "port": 80,
                "pollMs": 999999
            })),
            default_repo
        ),
        DevConfig {
            enabled: false,
            repo: default_repo.to_owned(),
            port: 47654,
            poll_ms: 8000,
        }
    );
}
