use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::CoreError;

const MAX_UPDATE_STEPS: u32 = 600;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AtlasClip {
    pub file: String,
    #[serde(rename = "frameW")]
    pub frame_w: u32,
    #[serde(rename = "frameH")]
    pub frame_h: u32,
    pub frames: u32,
    pub fps: f64,
    #[serde(rename = "loop")]
    pub looped: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Atlas {
    pub clips: BTreeMap<String, AtlasClip>,
}

impl Atlas {
    pub fn new(clips: BTreeMap<String, AtlasClip>) -> Self {
        Self { clips }
    }

    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, CoreError> {
        let text = fs::read_to_string(path)?;
        Ok(Self::from_json(&text)?)
    }

    pub fn get(&self, name: &str) -> Option<&AtlasClip> {
        self.clips.get(name)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.clips.contains_key(name)
    }

    pub fn len(&self) -> usize {
        self.clips.len()
    }

    pub fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone)]
pub struct Animator {
    atlas: Atlas,
    name: Option<String>,
    frame: u32,
    t: f64,
    ended: bool,
    on_end: bool,
}

impl Animator {
    pub fn new(atlas: Atlas) -> Self {
        Self {
            atlas,
            name: None,
            frame: 0,
            t: 0.0,
            ended: false,
            on_end: false,
        }
    }

    pub fn atlas(&self) -> &Atlas {
        &self.atlas
    }

    pub fn has_clip(&self, name: &str) -> bool {
        self.atlas.contains(name)
    }

    pub fn clip_name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    pub fn current_clip(&self) -> Option<&AtlasClip> {
        self.name.as_deref().and_then(|name| self.atlas.get(name))
    }

    pub fn frame(&self) -> u32 {
        self.frame
    }

    pub fn ended(&self) -> bool {
        self.ended
    }

    pub fn play(&mut self, name: &str, restart: bool, with_end_callback: bool) -> bool {
        if !self.atlas.contains(name) {
            return false;
        }
        if self.name.as_deref() == Some(name) && !restart {
            if with_end_callback {
                self.on_end = true;
            }
            return true;
        }
        self.name = Some(name.to_owned());
        self.frame = 0;
        self.t = 0.0;
        self.ended = false;
        self.on_end = with_end_callback;
        true
    }

    /// Advances the animation by `dt` seconds.
    /// Returns `true` on the tick where a pending `on_end` callback fires.
    pub fn update(&mut self, dt: f64) -> bool {
        let Some(clip) = self.current_clip() else {
            return false;
        };
        if self.ended {
            return false;
        }

        let frames = clip.frames.max(1);
        let fps = if clip.fps > 0.0 && clip.fps.is_finite() {
            clip.fps
        } else {
            1.0
        };
        let frame_time = 1.0 / fps;
        let looped = clip.looped;

        if dt.is_finite() && dt > 0.0 {
            self.t += dt;
        }

        let mut steps = 0;
        while self.t >= frame_time && steps < MAX_UPDATE_STEPS {
            steps += 1;
            self.t -= frame_time;
            if self.frame + 1 >= frames {
                if looped && !self.on_end {
                    self.frame = 0;
                } else {
                    self.frame = frames - 1;
                    self.ended = true;
                    let fired = self.on_end;
                    self.on_end = false;
                    return fired;
                }
            } else {
                self.frame += 1;
            }
        }
        if self.frame >= frames {
            self.frame = frames - 1;
        }
        false
    }

    pub fn frame_rect(&self) -> Option<FrameRect> {
        let clip = self.current_clip()?;
        let frames = clip.frames.max(1);
        let frame = self.frame.min(frames - 1);
        Some(FrameRect {
            x: frame * clip.frame_w,
            y: 0,
            w: clip.frame_w,
            h: clip.frame_h,
        })
    }
}
