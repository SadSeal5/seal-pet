pub mod decor;
pub mod friends;
pub mod minigame;
pub mod toys;

pub use decor::{DecorEntity, DecorManager};
pub use friends::{Friend, FriendSpecies, FriendState, FriendsAtlas, FriendsManager};
pub use minigame::{MiniGame, MiniGameItem, MiniGameMode, MiniGameReward, ScorePopup};
pub use toys::{handle_fish_step, FishOutcome, Toy, ToyKind};
