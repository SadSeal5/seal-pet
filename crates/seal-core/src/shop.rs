use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::CoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Slot {
    Head,
    Face,
    Neck,
    Back,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessoryItem {
    pub id: String,
    pub name: String,
    pub price: u32,
    pub slot: Slot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecorItem {
    pub id: String,
    pub name: String,
    pub price: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopCatalog {
    pub accessories: Vec<AccessoryItem>,
    pub decor: Vec<DecorItem>,
}

impl ShopCatalog {
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, CoreError> {
        let text = fs::read_to_string(path)?;
        Ok(Self::from_json(&text)?)
    }

    pub fn find_accessory(&self, id: &str) -> Option<&AccessoryItem> {
        self.accessories.iter().find(|item| item.id == id)
    }

    pub fn find_decor(&self, id: &str) -> Option<&DecorItem> {
        self.decor.iter().find(|item| item.id == id)
    }
}
