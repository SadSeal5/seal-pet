pub mod ai;
pub mod atlas;
pub mod dev;
pub mod pet;
pub mod save;
pub mod shop;
pub mod variants;
pub mod world;

pub use ai::{AiAction, AmbientState, UtilityAi, WorldHint};
pub use atlas::{Animator, Atlas, AtlasClip, FrameRect};
pub use pet::{AnimTransform, DecorPlacement, Needs, Pet, PetSettings, SaveData, SoundCue, VisualEvent};
pub use save::{read_save, write_save};
pub use shop::{AccessoryItem, DecorItem, ShopCatalog, Slot};
pub use variants::{find_variant, variant_or_classic, SealPalette, SealVariant, SEAL_VARIANTS};

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}
