use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use egui::epaint::{Mesh, Primitive, Vertex, WHITE_UV};
use egui::{
    ClippedPrimitive, Color32, ImageData, TextureFilter, TextureId, TextureOptions,
    TextureWrapMode, TexturesDelta,
};
use seal_core::pet::FEET;
use seal_core::world::minigame::{MiniGameMode, DURATION as MINIGAME_DURATION};
use seal_platform::RectPx;

use crate::renderer::WorldRenderInput;
use crate::sprites::{LoadedImage, SpriteAssets};

const SHADOW_R: f32 = 0x0b as f32 / 255.0;
const SHADOW_G: f32 = 0x12 as f32 / 255.0;
const SHADOW_B: f32 = 0x20 as f32 / 255.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RectI32 {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl RectI32 {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    pub const fn right(&self) -> i32 {
        self.x.saturating_add(self.w)
    }

    pub const fn bottom(&self) -> i32 {
        self.y.saturating_add(self.h)
    }

    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let r = self.right().max(other.right());
        let b = self.bottom().max(other.bottom());
        Self {
            x,
            y,
            w: r - x,
            h: b - y,
        }
    }

    pub fn intersect(self, other: Self) -> Self {
        if self.is_empty() || other.is_empty() {
            return Self::default();
        }
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let r = self.right().min(other.right());
        let b = self.bottom().min(other.bottom());
        if r <= x || b <= y {
            Self::default()
        } else {
            Self {
                x,
                y,
                w: r - x,
                h: b - y,
            }
        }
    }

    pub fn clamp(self, max_w: i32, max_h: i32) -> Self {
        self.intersect(Self::new(0, 0, max_w, max_h))
    }

    pub const fn to_rect_px(self) -> RectPx {
        RectPx {
            x: self.x,
            y: self.y,
            width: self.w,
            height: self.h,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    PremulRgba,
    PremulBgra,
}

#[derive(Debug, Clone, Copy)]
pub struct SpriteSource<'a> {
    pub width: u32,
    pub height: u32,
    pub pixels: &'a [u8],
    pub format: PixelFormat,
}

impl<'a> SpriteSource<'a> {
    pub fn from_loaded_image(img: &'a LoadedImage) -> Self {
        Self {
            width: img.width,
            height: img.height,
            pixels: &img.premul_bgra,
            format: PixelFormat::PremulBgra,
        }
    }

    pub fn from_bgra(width: u32, height: u32, pixels: &'a [u8]) -> Self {
        Self {
            width,
            height,
            pixels,
            format: PixelFormat::PremulBgra,
        }
    }
}

impl<'a> From<&'a LoadedImage> for SpriteSource<'a> {
    fn from(img: &'a LoadedImage) -> Self {
        Self::from_loaded_image(img)
    }
}

#[derive(Debug, Default, Clone)]
pub struct CpuDirtyState {
    pub prev_dirty: Vec<RectI32>,
    pub cur_dirty: Vec<RectI32>,
}

impl CpuDirtyState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.prev_dirty.clear();
        self.cur_dirty.clear();
    }

    pub fn begin_frame(&mut self, width: u32, height: u32, bgra: &mut [u8]) {
        let w = width as i32;
        let h = height as i32;
        let stride = width as usize * 4;
        let required = height as usize * stride;
        if bgra.len() < required {
            self.cur_dirty.clear();
            return;
        }
        for rect in &self.prev_dirty {
            let c = rect.clamp(w, h);
            if c.is_empty() {
                continue;
            }
            let x0 = c.x as usize * 4;
            let x1 = c.right() as usize * 4;
            for y in c.y as usize..c.bottom() as usize {
                let row = y * stride;
                bgra[row + x0..row + x1].fill(0);
            }
        }
        self.cur_dirty.clear();
    }

    pub fn mark_dirty(&mut self, width: u32, height: u32, rect: RectI32) {
        let c = rect.clamp(width as i32, height as i32);
        if !c.is_empty() {
            self.cur_dirty.push(c);
        }
    }

    pub fn end_frame(&mut self, width: u32, height: u32) -> Option<RectI32> {
        let w = width as i32;
        let h = height as i32;
        let mut bounds = RectI32::default();
        for r in self.prev_dirty.iter().chain(self.cur_dirty.iter()) {
            bounds = bounds.union(r.clamp(w, h));
        }
        self.prev_dirty.clear();
        std::mem::swap(&mut self.prev_dirty, &mut self.cur_dirty);
        if bounds.is_empty() {
            None
        } else {
            Some(bounds)
        }
    }
}

pub struct CpuCanvas<'a> {
    pub width: u32,
    pub height: u32,
    pub bgra: &'a mut [u8],
    pub dirty: &'a mut CpuDirtyState,
}

impl<'a> CpuCanvas<'a> {
    pub fn new(width: u32, height: u32, bgra: &'a mut [u8], dirty: &'a mut CpuDirtyState) -> Self {
        Self {
            width,
            height,
            bgra,
            dirty,
        }
    }

    pub fn begin_frame(&mut self) {
        self.dirty.begin_frame(self.width, self.height, self.bgra);
    }

    pub fn mark_dirty(&mut self, rect: RectI32) {
        self.dirty.mark_dirty(self.width, self.height, rect);
    }

    pub fn end_frame(&mut self) -> Option<RectI32> {
        self.dirty.end_frame(self.width, self.height)
    }

    fn fill_solid_bgra_clipped(&mut self, rect: RectI32, bgra: [u8; 4]) {
        let c = rect.clamp(self.width as i32, self.height as i32);
        if c.is_empty() || bgra[3] == 0 {
            return;
        }
        let stride = self.width as usize * 4;
        if self.bgra.len() < self.height as usize * stride {
            return;
        }
        let x0 = c.x as usize * 4;
        let x1 = c.right() as usize * 4;
        if bgra[3] == 255 {
            for y in c.y as usize..c.bottom() as usize {
                let row = y * stride;
                for px in self.bgra[row + x0..row + x1].as_chunks_mut::<4>().0 {
                    *px = bgra;
                }
            }
        } else {
            let [sb, sg, sr, sa] = bgra;
            let inv_a = 255 - u16::from(sa);
            for y in c.y as usize..c.bottom() as usize {
                let row = y * stride;
                for px in self.bgra[row + x0..row + x1].as_chunks_mut::<4>().0 {
                    px[0] = sb.saturating_add(((u16::from(px[0]) * inv_a + 127) / 255) as u8);
                    px[1] = sg.saturating_add(((u16::from(px[1]) * inv_a + 127) / 255) as u8);
                    px[2] = sr.saturating_add(((u16::from(px[2]) * inv_a + 127) / 255) as u8);
                    px[3] = sa.saturating_add(((u16::from(px[3]) * inv_a + 127) / 255) as u8);
                }
            }
        }
    }
}

pub struct CpuFramebuffer {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub dirty: CpuDirtyState,
}

impl<'a> From<&'a mut CpuFramebuffer> for CpuCanvas<'a> {
    fn from(fb: &'a mut CpuFramebuffer) -> Self {
        fb.as_canvas()
    }
}

impl CpuFramebuffer {
    pub fn new(width: u32, height: u32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        Self {
            width: w,
            height: h,
            bgra: vec![0; w as usize * h as usize * 4],
            dirty: CpuDirtyState::new(),
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.width == w && self.height == h {
            return;
        }
        self.width = w;
        self.height = h;
        self.bgra.clear();
        self.bgra.resize(w as usize * h as usize * 4, 0);
        self.dirty.clear();
    }

    pub fn as_canvas(&mut self) -> CpuCanvas<'_> {
        CpuCanvas::new(self.width, self.height, &mut self.bgra, &mut self.dirty)
    }

    pub fn begin_frame(&mut self) {
        self.dirty
            .begin_frame(self.width, self.height, &mut self.bgra);
    }

    pub fn end_frame(&mut self) -> Option<RectI32> {
        self.dirty.end_frame(self.width, self.height)
    }

    pub fn mark_dirty(&mut self, rect: RectI32) {
        self.dirty.mark_dirty(self.width, self.height, rect);
    }

    pub fn copy_to_bgra(&self, dst: &mut [u8], dirty: Option<RectI32>) {
        if dst.len() < self.bgra.len() {
            return;
        }
        match dirty {
            None => dst[..self.bgra.len()].copy_from_slice(&self.bgra),
            Some(rect) => {
                let c = rect.clamp(self.width as i32, self.height as i32);
                if c.is_empty() {
                    return;
                }
                let stride = self.width as usize * 4;
                let x0 = c.x as usize * 4;
                let x1 = c.right() as usize * 4;
                for y in c.y as usize..c.bottom() as usize {
                    let row = y * stride;
                    dst[row + x0..row + x1].copy_from_slice(&self.bgra[row + x0..row + x1]);
                }
            }
        }
    }

    pub fn pixel_bgra(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0, 0, 0, 0];
        }
        let off = (y as usize * self.width as usize + x as usize) * 4;
        [
            self.bgra[off],
            self.bgra[off + 1],
            self.bgra[off + 2],
            self.bgra[off + 3],
        ]
    }

    pub fn pixel_rgba_unpremul(&self, x: u32, y: u32) -> [u8; 4] {
        let [b, g, r, a] = self.pixel_bgra(x, y);
        unpremul_bgra_pixel(b, g, r, a)
    }

    pub fn to_straight_rgba(&self) -> Vec<u8> {
        bgra_to_straight_rgba(&self.bgra)
    }

    pub fn save_png(&self, path: &Path) -> Result<(), String> {
        save_bgra_png(&self.bgra, self.width, self.height, path)
    }
}

pub fn bgra_to_straight_rgba(bgra: &[u8]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(bgra.len());
    for &[b, g, r, a] in bgra.as_chunks::<4>().0 {
        rgba.extend_from_slice(&unpremul_bgra_pixel(b, g, r, a));
    }
    rgba
}

pub fn save_bgra_png(bgra: &[u8], width: u32, height: u32, path: &Path) -> Result<(), String> {
    let expected = width as usize * height as usize * 4;
    if bgra.len() < expected {
        return Err(format!(
            "BGRA buffer too small ({} < {}) for {}x{}",
            bgra.len(),
            expected,
            width,
            height
        ));
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create PNG parent dir: {e}"))?;
    }
    let rgba = bgra_to_straight_rgba(&bgra[..expected]);
    image::save_buffer(path, &rgba, width, height, image::ColorType::Rgba8)
        .map_err(|e| format!("failed to save PNG {}: {e}", path.display()))
}

#[inline(always)]
fn unpremul_bgra_pixel(b: u8, g: u8, r: u8, a: u8) -> [u8; 4] {
    if a == 0 {
        [0, 0, 0, 0]
    } else if a == 255 {
        [r, g, b, 255]
    } else {
        let a_u16 = u16::from(a);
        let unpremul = |c: u8| -> u8 { ((u16::from(c) * 255 + a_u16 / 2) / a_u16).min(255) as u8 };
        [unpremul(r), unpremul(g), unpremul(b), a]
    }
}

#[inline(always)]
fn blend_premul_bgra(dst: &mut [u8], sb: u8, sg: u8, sr: u8, sa: u8) {
    if sa == 0 {
        return;
    }
    if sa == 255 {
        dst[0] = sb;
        dst[1] = sg;
        dst[2] = sr;
        dst[3] = 255;
        return;
    }
    let inv_a = 255 - u16::from(sa);
    dst[0] = sb.saturating_add(((u16::from(dst[0]) * inv_a + 127) / 255) as u8);
    dst[1] = sg.saturating_add(((u16::from(dst[1]) * inv_a + 127) / 255) as u8);
    dst[2] = sr.saturating_add(((u16::from(dst[2]) * inv_a + 127) / 255) as u8);
    dst[3] = sa.saturating_add(((u16::from(dst[3]) * inv_a + 127) / 255) as u8);
}

#[inline(always)]
fn load_src_bgra(pixels: &[u8], off: usize, format: PixelFormat) -> [u8; 4] {
    match format {
        PixelFormat::PremulBgra => [
            pixels[off],
            pixels[off + 1],
            pixels[off + 2],
            pixels[off + 3],
        ],
        PixelFormat::PremulRgba => [
            pixels[off + 2],
            pixels[off + 1],
            pixels[off],
            pixels[off + 3],
        ],
    }
}

#[inline(always)]
fn tint_scales(tint_rgba: [f32; 4]) -> [u32; 4] {
    let ta = tint_rgba[3].clamp(0.0, 1.0);
    [
        (tint_rgba[2].clamp(0.0, 1.0) * ta * 65535.0).round() as u32,
        (tint_rgba[1].clamp(0.0, 1.0) * ta * 65535.0).round() as u32,
        (tint_rgba[0].clamp(0.0, 1.0) * ta * 65535.0).round() as u32,
        (ta * 65535.0).round() as u32,
    ]
}

#[inline(always)]
fn apply_tint_bgra(px: [u8; 4], scales: [u32; 4]) -> [u8; 4] {
    [
        ((u32::from(px[0]) * scales[0] + 32767) / 65535) as u8,
        ((u32::from(px[1]) * scales[1] + 32767) / 65535) as u8,
        ((u32::from(px[2]) * scales[2] + 32767) / 65535) as u8,
        ((u32::from(px[3]) * scales[3] + 32767) / 65535) as u8,
    ]
}

pub fn blit_sprite<'a>(
    target: impl Into<CpuCanvas<'a>>,
    src: SpriteSource<'_>,
    src_rect: RectI32,
    dst: (f32, f32, f32, f32),
    flip_x: bool,
    rotation: f32,
    tint_rgba: [f32; 4],
) {
    let mut fb = target.into();
    let (_, _, dw, dh) = dst;
    if src.width == 0 || src.height == 0 || dw <= 0.0 || dh <= 0.0 || tint_rgba[3] <= 0.0 {
        return;
    }
    let required = src.width as usize * src.height as usize * 4;
    let dst_required = fb.height as usize * fb.width as usize * 4;
    if src.pixels.len() < required || fb.bgra.len() < dst_required {
        return;
    }
    let sr = src_rect.clamp(src.width as i32, src.height as i32);
    if sr.is_empty() {
        return;
    }

    let untinted = (tint_rgba[0] - 1.0).abs() < 1e-6
        && (tint_rgba[1] - 1.0).abs() < 1e-6
        && (tint_rgba[2] - 1.0).abs() < 1e-6
        && (tint_rgba[3] - 1.0).abs() < 1e-6;

    if rotation.abs() <= 1e-6 {
        blit_sprite_unrotated(&mut fb, src, sr, dst, flip_x, untinted, tint_rgba);
    } else {
        blit_sprite_rotated(&mut fb, src, sr, dst, flip_x, rotation, untinted, tint_rgba);
    }
}

fn blit_sprite_unrotated(
    fb: &mut CpuCanvas<'_>,
    src: SpriteSource<'_>,
    sr: RectI32,
    dst: (f32, f32, f32, f32),
    flip_x: bool,
    untinted: bool,
    tint_rgba: [f32; 4],
) {
    let (dx, dy, dw, dh) = dst;
    let x0 = ((dx - 0.5).ceil() as i32).max(0);
    let x1 = ((dx + dw - 0.5).ceil() as i32).min(fb.width as i32);
    let y0 = ((dy - 0.5).ceil() as i32).max(0);
    let y1 = ((dy + dh - 0.5).ceil() as i32).min(fb.height as i32);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let sw = sr.w;
    let sh = sr.h;
    let count_x = (x1 - x0) as usize;
    let mut stack_lut = [0usize; 512];
    let mut heap_lut = Vec::new();
    let x_lut: &mut [usize] = if count_x <= stack_lut.len() {
        &mut stack_lut[..count_x]
    } else {
        heap_lut.resize(count_x, 0);
        &mut heap_lut
    };

    for (i, slot) in x_lut.iter_mut().enumerate() {
        let px = x0 + i as i32;
        let u = ((px as f32 + 0.5) - dx) / dw;
        let mut tx = ((u * sw as f32).floor() as i32).clamp(0, sw - 1);
        if flip_x {
            tx = sw - 1 - tx;
        }
        *slot = (sr.x + tx) as usize * 4;
    }

    let src_stride = src.width as usize * 4;
    let dst_stride = fb.width as usize * 4;
    let scales = tint_scales(tint_rgba);

    for py in y0..y1 {
        let v = ((py as f32 + 0.5) - dy) / dh;
        let ty = ((v * sh as f32).floor() as i32).clamp(0, sh - 1);
        let src_row = (sr.y + ty) as usize * src_stride;
        let dst_row = py as usize * dst_stride + x0 as usize * 4;

        let dst_slice = &mut fb.bgra[dst_row..dst_row + count_x * 4];
        match (src.format, untinted) {
            (PixelFormat::PremulBgra, true) => {
                for (dst_px, &sx_off) in dst_slice
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(x_lut.iter())
                {
                    let off = src_row + sx_off;
                    blend_premul_bgra(
                        dst_px,
                        src.pixels[off],
                        src.pixels[off + 1],
                        src.pixels[off + 2],
                        src.pixels[off + 3],
                    );
                }
            }
            (PixelFormat::PremulRgba, true) => {
                for (dst_px, &sx_off) in dst_slice
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(x_lut.iter())
                {
                    let off = src_row + sx_off;
                    blend_premul_bgra(
                        dst_px,
                        src.pixels[off + 2],
                        src.pixels[off + 1],
                        src.pixels[off],
                        src.pixels[off + 3],
                    );
                }
            }
            (_, false) => {
                for (dst_px, &sx_off) in dst_slice
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(x_lut.iter())
                {
                    let raw = load_src_bgra(src.pixels, src_row + sx_off, src.format);
                    let [sb, sg, sr_c, sa] = apply_tint_bgra(raw, scales);
                    blend_premul_bgra(dst_px, sb, sg, sr_c, sa);
                }
            }
        }
    }

    fb.mark_dirty(RectI32::new(x0, y0, x1 - x0, y1 - y0));
}

#[allow(clippy::too_many_arguments)]
fn blit_sprite_rotated(
    fb: &mut CpuCanvas<'_>,
    src: SpriteSource<'_>,
    sr: RectI32,
    dst: (f32, f32, f32, f32),
    flip_x: bool,
    rotation: f32,
    untinted: bool,
    tint_rgba: [f32; 4],
) {
    let (dx, dy, dw, dh) = dst;
    let hw = dw * 0.5;
    let hh = dh * 0.5;
    let cx = dx + hw;
    let cy = dy + hh;
    let (sin, cos) = rotation.sin_cos();

    let rx = hw * cos.abs() + hh * sin.abs();
    let ry = hw * sin.abs() + hh * cos.abs();

    let x0 = ((cx - rx).floor() as i32).max(0);
    let x1 = ((cx + rx).ceil() as i32).min(fb.width as i32);
    let y0 = ((cy - ry).floor() as i32).max(0);
    let y1 = ((cy + ry).ceil() as i32).min(fb.height as i32);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let sw = sr.w;
    let sh = sr.h;
    let src_stride = src.width as usize * 4;
    let dst_stride = fb.width as usize * 4;
    let scales = tint_scales(tint_rgba);

    for py in y0..y1 {
        let dy_c = (py as f32 + 0.5) - cy;
        let dst_row = py as usize * dst_stride;
        for px in x0..x1 {
            let dx_c = (px as f32 + 0.5) - cx;
            let lx = dx_c * cos + dy_c * sin;
            let ly = -dx_c * sin + dy_c * cos;
            let u = (lx + hw) / dw;
            let v = (ly + hh) / dh;
            if u < 0.0 || u >= 1.0 || v < 0.0 || v >= 1.0 {
                continue;
            }
            let mut tx = ((u * sw as f32).floor() as i32).clamp(0, sw - 1);
            if flip_x {
                tx = sw - 1 - tx;
            }
            let ty = ((v * sh as f32).floor() as i32).clamp(0, sh - 1);
            let off = (sr.y + ty) as usize * src_stride + (sr.x + tx) as usize * 4;
            let raw = load_src_bgra(src.pixels, off, src.format);
            let [sb, sg, sr_c, sa] = if untinted {
                raw
            } else {
                apply_tint_bgra(raw, scales)
            };
            let dst_off = dst_row + px as usize * 4;
            blend_premul_bgra(&mut fb.bgra[dst_off..dst_off + 4], sb, sg, sr_c, sa);
        }
    }

    fb.mark_dirty(RectI32::new(x0, y0, x1 - x0, y1 - y0));
}

struct CpuUiTexture {
    width: u32,
    height: u32,
    premul_bgra: Vec<u8>,
    options: TextureOptions,
}

impl CpuUiTexture {
    fn from_image_data(data: &ImageData, options: TextureOptions) -> Self {
        let [w, h] = data.size();
        let mut premul_bgra = Vec::with_capacity(w * h * 4);
        encode_image_data_bgra(data, &mut premul_bgra);
        Self {
            width: w as u32,
            height: h as u32,
            premul_bgra,
            options,
        }
    }

    fn update_region(&mut self, pos: [usize; 2], data: &ImageData, options: TextureOptions) {
        self.options = options;
        let [pw, ph] = data.size();
        let [px, py] = pos;
        if px + pw > self.width as usize || py + ph > self.height as usize {
            return;
        }
        let mut patch = Vec::with_capacity(pw * ph * 4);
        encode_image_data_bgra(data, &mut patch);
        let dst_stride = self.width as usize * 4;
        let src_stride = pw * 4;
        for row in 0..ph {
            let dst_off = (py + row) * dst_stride + px * 4;
            let src_off = row * src_stride;
            self.premul_bgra[dst_off..dst_off + src_stride]
                .copy_from_slice(&patch[src_off..src_off + src_stride]);
        }
    }
}

fn encode_image_data_bgra(data: &ImageData, out: &mut Vec<u8>) {
    match data {
        ImageData::Font(font) => {
            for c in font.srgba_pixels(None) {
                out.extend_from_slice(&[c.b(), c.g(), c.r(), c.a()]);
            }
        }
        ImageData::Color(color) => {
            for c in &color.pixels {
                out.extend_from_slice(&[c.b(), c.g(), c.r(), c.a()]);
            }
        }
    }
}

#[derive(Default)]
pub struct CpuEguiRasterizer {
    textures: HashMap<TextureId, CpuUiTexture>,
}

impl CpuEguiRasterizer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn texture_count(&self) -> usize {
        self.textures.len()
    }

    pub fn apply_textures_set(&mut self, delta: &TexturesDelta) {
        for (id, image_delta) in &delta.set {
            match image_delta.pos {
                None => {
                    let tex =
                        CpuUiTexture::from_image_data(&image_delta.image, image_delta.options);
                    self.textures.insert(*id, tex);
                }
                Some(pos) => {
                    if let Some(existing) = self.textures.get_mut(id) {
                        existing.update_region(pos, &image_delta.image, image_delta.options);
                    } else {
                        let tex =
                            CpuUiTexture::from_image_data(&image_delta.image, image_delta.options);
                        self.textures.insert(*id, tex);
                    }
                }
            }
        }
    }

    pub fn free_textures(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    pub fn rasterize<'a>(
        &mut self,
        target: impl Into<CpuCanvas<'a>>,
        textures_delta: Option<&TexturesDelta>,
        paint_jobs: &[ClippedPrimitive],
        pixels_per_point: f32,
    ) {
        let mut fb = target.into();
        if let Some(delta) = textures_delta {
            self.apply_textures_set(delta);
        }

        let required = fb.height as usize * fb.width as usize * 4;
        if fb.bgra.len() < required {
            if let Some(delta) = textures_delta {
                self.free_textures(delta);
            }
            return;
        }

        let ppp = pixels_per_point.max(0.01);
        let fb_w = fb.width as f32;
        let fb_h = fb.height as f32;

        for ClippedPrimitive {
            clip_rect,
            primitive,
        } in paint_jobs
        {
            let Primitive::Mesh(mesh) = primitive else {
                continue;
            };
            if mesh.indices.is_empty() || mesh.vertices.is_empty() {
                continue;
            }

            let cx0 = (clip_rect.min.x * ppp).floor().clamp(0.0, fb_w) as i32;
            let cy0 = (clip_rect.min.y * ppp).floor().clamp(0.0, fb_h) as i32;
            let cx1 = (clip_rect.max.x * ppp).ceil().clamp(0.0, fb_w) as i32;
            let cy1 = (clip_rect.max.y * ppp).ceil().clamp(0.0, fb_h) as i32;
            let clip = RectI32::new(cx0, cy0, cx1 - cx0, cy1 - cy0);
            if clip.is_empty() {
                continue;
            }

            let mesh_bounds = compute_mesh_bounds(mesh, ppp).intersect(clip);
            if mesh_bounds.is_empty() {
                continue;
            }

            self.rasterize_mesh(&mut fb, mesh, clip, ppp);
            fb.mark_dirty(mesh_bounds);
        }

        if let Some(delta) = textures_delta {
            self.free_textures(delta);
        }
    }

    fn rasterize_mesh(&self, fb: &mut CpuCanvas<'_>, mesh: &Mesh, clip: RectI32, ppp: f32) {
        let tex = self.textures.get(&mesh.texture_id);
        let is_default_tex = mesh.texture_id == TextureId::default();
        let verts = &mesh.vertices;
        let indices = &mesh.indices;

        let mut i = 0usize;
        while i + 2 < indices.len() {
            if i + 5 < indices.len() {
                let quad_indices = [
                    indices[i] as usize,
                    indices[i + 1] as usize,
                    indices[i + 2] as usize,
                    indices[i + 3] as usize,
                    indices[i + 4] as usize,
                    indices[i + 5] as usize,
                ];
                if quad_indices.iter().all(|&idx| idx < verts.len()) {
                    let qv = quad_indices.map(|idx| verts[idx]);
                    if is_default_tex && try_fast_solid_quad(fb, &qv, clip, ppp) {
                        i += 6;
                        continue;
                    }
                    if let Some(tex) = tex {
                        if try_fast_textured_quad(fb, &quad_indices, verts, tex, clip, ppp) {
                            i += 6;
                            continue;
                        }
                    }
                }
            }

            let (i0, i1, i2) = (
                indices[i] as usize,
                indices[i + 1] as usize,
                indices[i + 2] as usize,
            );
            i += 3;
            if i0 >= verts.len() || i1 >= verts.len() || i2 >= verts.len() {
                continue;
            }

            let v0 = verts[i0];
            let v1 = verts[i1];
            let v2 = verts[i2];
            if v0.color == Color32::TRANSPARENT
                && v1.color == Color32::TRANSPARENT
                && v2.color == Color32::TRANSPARENT
            {
                continue;
            }

            if is_default_tex && is_white_uv(v0.uv) && is_white_uv(v1.uv) && is_white_uv(v2.uv) {
                rasterize_triangle_untextured(fb, v0, v1, v2, clip, ppp);
            } else if let Some(tex) = tex {
                rasterize_triangle_textured(fb, v0, v1, v2, tex, clip, ppp);
            }
        }
    }
}

fn compute_mesh_bounds(mesh: &Mesh, ppp: f32) -> RectI32 {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for v in &mesh.vertices {
        let px = v.pos.x * ppp;
        let py = v.pos.y * ppp;
        min_x = min_x.min(px);
        min_y = min_y.min(py);
        max_x = max_x.max(px);
        max_y = max_y.max(py);
    }
    if !min_x.is_finite() || !max_x.is_finite() {
        return RectI32::default();
    }
    let x0 = (min_x - 0.5).floor() as i32;
    let y0 = (min_y - 0.5).floor() as i32;
    let x1 = (max_x + 0.5).ceil() as i32;
    let y1 = (max_y + 0.5).ceil() as i32;
    RectI32::new(x0, y0, x1 - x0, y1 - y0)
}

#[inline(always)]
fn is_white_uv(uv: egui::Pos2) -> bool {
    (uv.x - WHITE_UV.x).abs() <= 1e-4 && (uv.y - WHITE_UV.y).abs() <= 1e-4
}

#[inline(always)]
fn tri_area2(ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32) -> f32 {
    (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)
}

fn try_fast_solid_quad(fb: &mut CpuCanvas<'_>, qv: &[Vertex; 6], clip: RectI32, ppp: f32) -> bool {
    let c = qv[0].color;
    if qv.iter().any(|v| v.color != c || !is_white_uv(v.uv)) {
        return false;
    }

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut pts = [(0.0_f32, 0.0_f32); 6];
    for (idx, v) in qv.iter().enumerate() {
        let px = v.pos.x * ppp;
        let py = v.pos.y * ppp;
        pts[idx] = (px, py);
        min_x = min_x.min(px);
        min_y = min_y.min(py);
        max_x = max_x.max(px);
        max_y = max_y.max(py);
    }

    let w = max_x - min_x;
    let h = max_y - min_y;
    if w <= 0.0 || h <= 0.0 {
        return false;
    }

    for &(px, py) in &pts {
        let on_x = (px - min_x).abs() < 1e-3 || (px - max_x).abs() < 1e-3;
        let on_y = (py - min_y).abs() < 1e-3 || (py - max_y).abs() < 1e-3;
        if !on_x || !on_y {
            return false;
        }
    }

    let area0 = tri_area2(pts[0].0, pts[0].1, pts[1].0, pts[1].1, pts[2].0, pts[2].1).abs() * 0.5;
    let area1 = tri_area2(pts[3].0, pts[3].1, pts[4].0, pts[4].1, pts[5].0, pts[5].1).abs() * 0.5;
    let rect_area = w * h;
    if area0 <= 0.25 * rect_area
        || area1 <= 0.25 * rect_area
        || (area0 + area1 - rect_area).abs() > 1e-2 * rect_area + 1e-3
    {
        return false;
    }

    let c0x = (pts[0].0 + pts[1].0 + pts[2].0) / 3.0;
    let c0y = (pts[0].1 + pts[1].1 + pts[2].1) / 3.0;
    let c1x = (pts[3].0 + pts[4].0 + pts[5].0) / 3.0;
    let c1y = (pts[3].1 + pts[4].1 + pts[5].1) / 3.0;
    if (c0x - c1x).abs() + (c0y - c1y).abs() <= 0.1 * (w + h) {
        return false;
    }

    let x0 = ((min_x - 0.5).ceil() as i32).max(clip.x);
    let x1 = ((max_x - 0.5).ceil() as i32).min(clip.right());
    let y0 = ((min_y - 0.5).ceil() as i32).max(clip.y);
    let y1 = ((max_y - 0.5).ceil() as i32).min(clip.bottom());
    fb.fill_solid_bgra_clipped(
        RectI32::new(x0, y0, x1 - x0, y1 - y0),
        [c.b(), c.g(), c.r(), c.a()],
    );
    true
}

fn try_fast_textured_quad(
    fb: &mut CpuCanvas<'_>,
    qi: &[usize; 6],
    verts: &[Vertex],
    tex: &CpuUiTexture,
    clip: RectI32,
    ppp: f32,
) -> bool {
    // Match `Mesh::add_rect_with_uv`: [i0, i1, i2, i2, i1, i3]
    if qi[3] != qi[2] || qi[4] != qi[1] {
        return false;
    }
    let tl = verts[qi[0]];
    let tr = verts[qi[1]];
    let bl = verts[qi[2]];
    let br = verts[qi[5]];

    let c = tl.color;
    if tr.color != c || bl.color != c || br.color != c {
        return false;
    }
    if c == Color32::TRANSPARENT || tex.width == 0 || tex.height == 0 {
        return true;
    }

    let x0f = tl.pos.x * ppp;
    let y0f = tl.pos.y * ppp;
    let x1f = br.pos.x * ppp;
    let y1f = br.pos.y * ppp;
    let dw = x1f - x0f;
    let dh = y1f - y0f;
    if dw <= 0.0 || dh <= 0.0 {
        return false;
    }

    if (tr.pos.y * ppp - y0f).abs() > 1e-3
        || (bl.pos.y * ppp - y1f).abs() > 1e-3
        || (bl.pos.x * ppp - x0f).abs() > 1e-3
        || (tr.pos.x * ppp - x1f).abs() > 1e-3
    {
        return false;
    }
    if (tr.uv.y - tl.uv.y).abs() > 1e-5
        || (bl.uv.y - br.uv.y).abs() > 1e-5
        || (bl.uv.x - tl.uv.x).abs() > 1e-5
        || (tr.uv.x - br.uv.x).abs() > 1e-5
    {
        return false;
    }

    let x0 = ((x0f - 0.5).ceil() as i32).max(clip.x);
    let x1 = ((x1f - 0.5).ceil() as i32).min(clip.right());
    let y0 = ((y0f - 0.5).ceil() as i32).max(clip.y);
    let y1 = ((y1f - 0.5).ceil() as i32).min(clip.bottom());
    if x0 >= x1 || y0 >= y1 {
        return true;
    }

    let u0 = tl.uv.x;
    let v0 = tl.uv.y;
    let du = tr.uv.x - tl.uv.x;
    let dv = bl.uv.y - tl.uv.y;
    let filter = pick_filter(
        tex.options,
        dw,
        dh,
        du * tex.width as f32,
        dv * tex.height as f32,
    );
    let tint = [c.b(), c.g(), c.r(), c.a()];
    let white_tint = tint == [255, 255, 255, 255];
    let stride = fb.width as usize * 4;

    for py in y0..y1 {
        let v = v0 + dv * (((py as f32 + 0.5) - y0f) / dh);
        let dst_row = py as usize * stride;
        for px in x0..x1 {
            let u = u0 + du * (((px as f32 + 0.5) - x0f) / dw);
            let sample = sample_texture(tex, u, v, filter);
            if sample[3] == 0 {
                continue;
            }
            let [sb, sg, sr, sa] = if white_tint {
                sample
            } else {
                mul_premul_bgra(sample, tint)
            };
            let dst_off = dst_row + px as usize * 4;
            blend_premul_bgra(&mut fb.bgra[dst_off..dst_off + 4], sb, sg, sr, sa);
        }
    }
    true
}

#[inline(always)]
fn is_top_left_edge(ax: f32, ay: f32, bx: f32, by: f32) -> bool {
    by < ay || ((by - ay).abs() <= 1e-6 && bx > ax)
}

fn rasterize_triangle_untextured(
    fb: &mut CpuCanvas<'_>,
    v0: Vertex,
    mut v1: Vertex,
    mut v2: Vertex,
    clip: RectI32,
    ppp: f32,
) {
    let p0x = v0.pos.x * ppp;
    let p0y = v0.pos.y * ppp;
    let mut p1x = v1.pos.x * ppp;
    let mut p1y = v1.pos.y * ppp;
    let mut p2x = v2.pos.x * ppp;
    let mut p2y = v2.pos.y * ppp;

    let mut area = tri_area2(p0x, p0y, p1x, p1y, p2x, p2y);
    if area.abs() < 1e-4 {
        return;
    }
    if area < 0.0 {
        std::mem::swap(&mut p1x, &mut p2x);
        std::mem::swap(&mut p1y, &mut p2y);
        std::mem::swap(&mut v1, &mut v2);
        area = -area;
    }

    let x0 = (p0x.min(p1x).min(p2x).floor() as i32).max(clip.x);
    let x1 = (p0x.max(p1x).max(p2x).ceil() as i32).min(clip.right());
    let y0 = (p0y.min(p1y).min(p2y).floor() as i32).max(clip.y);
    let y1 = (p0y.max(p1y).max(p2y).ceil() as i32).min(clip.bottom());
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let tl0 = is_top_left_edge(p1x, p1y, p2x, p2y);
    let tl1 = is_top_left_edge(p2x, p2y, p0x, p0y);
    let tl2 = is_top_left_edge(p0x, p0y, p1x, p1y);

    let dx0 = p2x - p1x;
    let dy0 = p2y - p1y;
    let dx1 = p0x - p2x;
    let dy1 = p0y - p2y;
    let dx2 = p1x - p0x;
    let dy2 = p1y - p0y;

    let start_x = x0 as f32 + 0.5;
    let start_y = y0 as f32 + 0.5;
    let mut row_e0 = tri_area2(p1x, p1y, p2x, p2y, start_x, start_y);
    let mut row_e1 = tri_area2(p2x, p2y, p0x, p0y, start_x, start_y);
    let mut row_e2 = tri_area2(p0x, p0y, p1x, p1y, start_x, start_y);

    let uniform_color = v0.color == v1.color && v1.color == v2.color;
    let solid = [v0.color.b(), v0.color.g(), v0.color.r(), v0.color.a()];
    let inv_area = 1.0 / area;
    let stride = fb.width as usize * 4;

    for py in y0..y1 {
        let mut e0 = row_e0;
        let mut e1 = row_e1;
        let mut e2 = row_e2;
        let dst_row = py as usize * stride;

        for px in x0..x1 {
            let inside = (e0 > 0.0 || (tl0 && e0 >= 0.0))
                && (e1 > 0.0 || (tl1 && e1 >= 0.0))
                && (e2 > 0.0 || (tl2 && e2 >= 0.0));
            if inside {
                let dst_off = dst_row + px as usize * 4;
                if uniform_color {
                    blend_premul_bgra(
                        &mut fb.bgra[dst_off..dst_off + 4],
                        solid[0],
                        solid[1],
                        solid[2],
                        solid[3],
                    );
                } else {
                    let w0 = e0 * inv_area;
                    let w1 = e1 * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    let sb = interp_u8(v0.color.b(), v1.color.b(), v2.color.b(), w0, w1, w2);
                    let sg = interp_u8(v0.color.g(), v1.color.g(), v2.color.g(), w0, w1, w2);
                    let sr = interp_u8(v0.color.r(), v1.color.r(), v2.color.r(), w0, w1, w2);
                    let sa = interp_u8(v0.color.a(), v1.color.a(), v2.color.a(), w0, w1, w2);
                    blend_premul_bgra(&mut fb.bgra[dst_off..dst_off + 4], sb, sg, sr, sa);
                }
            }
            e0 -= dy0;
            e1 -= dy1;
            e2 -= dy2;
        }
        row_e0 += dx0;
        row_e1 += dx1;
        row_e2 += dx2;
    }
}

fn rasterize_triangle_textured(
    fb: &mut CpuCanvas<'_>,
    v0: Vertex,
    mut v1: Vertex,
    mut v2: Vertex,
    tex: &CpuUiTexture,
    clip: RectI32,
    ppp: f32,
) {
    if tex.width == 0 || tex.height == 0 {
        return;
    }
    let p0x = v0.pos.x * ppp;
    let p0y = v0.pos.y * ppp;
    let mut p1x = v1.pos.x * ppp;
    let mut p1y = v1.pos.y * ppp;
    let mut p2x = v2.pos.x * ppp;
    let mut p2y = v2.pos.y * ppp;

    let mut area = tri_area2(p0x, p0y, p1x, p1y, p2x, p2y);
    if area.abs() < 1e-4 {
        return;
    }
    if area < 0.0 {
        std::mem::swap(&mut p1x, &mut p2x);
        std::mem::swap(&mut p1y, &mut p2y);
        std::mem::swap(&mut v1, &mut v2);
        area = -area;
    }

    let x0 = (p0x.min(p1x).min(p2x).floor() as i32).max(clip.x);
    let x1 = (p0x.max(p1x).max(p2x).ceil() as i32).min(clip.right());
    let y0 = (p0y.min(p1y).min(p2y).floor() as i32).max(clip.y);
    let y1 = (p0y.max(p1y).max(p2y).ceil() as i32).min(clip.bottom());
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let uv_area = tri_area2(
        v0.uv.x * tex.width as f32,
        v0.uv.y * tex.height as f32,
        v1.uv.x * tex.width as f32,
        v1.uv.y * tex.height as f32,
        v2.uv.x * tex.width as f32,
        v2.uv.y * tex.height as f32,
    )
    .abs();
    let filter = if uv_area > area {
        tex.options.minification
    } else {
        tex.options.magnification
    };

    let tl0 = is_top_left_edge(p1x, p1y, p2x, p2y);
    let tl1 = is_top_left_edge(p2x, p2y, p0x, p0y);
    let tl2 = is_top_left_edge(p0x, p0y, p1x, p1y);

    let dx0 = p2x - p1x;
    let dy0 = p2y - p1y;
    let dx1 = p0x - p2x;
    let dy1 = p0y - p2y;
    let dx2 = p1x - p0x;
    let dy2 = p1y - p0y;

    let start_x = x0 as f32 + 0.5;
    let start_y = y0 as f32 + 0.5;
    let mut row_e0 = tri_area2(p1x, p1y, p2x, p2y, start_x, start_y);
    let mut row_e1 = tri_area2(p2x, p2y, p0x, p0y, start_x, start_y);
    let mut row_e2 = tri_area2(p0x, p0y, p1x, p1y, start_x, start_y);

    let uniform_color = v0.color == v1.color && v1.color == v2.color;
    let solid = [v0.color.b(), v0.color.g(), v0.color.r(), v0.color.a()];
    let inv_area = 1.0 / area;
    let stride = fb.width as usize * 4;

    for py in y0..y1 {
        let mut e0 = row_e0;
        let mut e1 = row_e1;
        let mut e2 = row_e2;
        let dst_row = py as usize * stride;

        for px in x0..x1 {
            let inside = (e0 > 0.0 || (tl0 && e0 >= 0.0))
                && (e1 > 0.0 || (tl1 && e1 >= 0.0))
                && (e2 > 0.0 || (tl2 && e2 >= 0.0));
            if inside {
                let w0 = e0 * inv_area;
                let w1 = e1 * inv_area;
                let w2 = 1.0 - w0 - w1;
                let u = v0.uv.x * w0 + v1.uv.x * w1 + v2.uv.x * w2;
                let v = v0.uv.y * w0 + v1.uv.y * w1 + v2.uv.y * w2;
                let sample = sample_texture(tex, u, v, filter);
                if sample[3] > 0 {
                    let tint = if uniform_color {
                        solid
                    } else {
                        [
                            interp_u8(v0.color.b(), v1.color.b(), v2.color.b(), w0, w1, w2),
                            interp_u8(v0.color.g(), v1.color.g(), v2.color.g(), w0, w1, w2),
                            interp_u8(v0.color.r(), v1.color.r(), v2.color.r(), w0, w1, w2),
                            interp_u8(v0.color.a(), v1.color.a(), v2.color.a(), w0, w1, w2),
                        ]
                    };
                    let [sb, sg, sr, sa] = mul_premul_bgra(sample, tint);
                    let dst_off = dst_row + px as usize * 4;
                    blend_premul_bgra(&mut fb.bgra[dst_off..dst_off + 4], sb, sg, sr, sa);
                }
            }
            e0 -= dy0;
            e1 -= dy1;
            e2 -= dy2;
        }
        row_e0 += dx0;
        row_e1 += dx1;
        row_e2 += dx2;
    }
}

#[inline(always)]
fn pick_filter(
    options: TextureOptions,
    dst_w: f32,
    dst_h: f32,
    tex_w: f32,
    tex_h: f32,
) -> TextureFilter {
    if tex_w.abs() > dst_w || tex_h.abs() > dst_h {
        options.minification
    } else {
        options.magnification
    }
}

#[inline(always)]
fn interp_u8(c0: u8, c1: u8, c2: u8, w0: f32, w1: f32, w2: f32) -> u8 {
    let val = f32::from(c0) * w0 + f32::from(c1) * w1 + f32::from(c2) * w2;
    val.round().clamp(0.0, 255.0) as u8
}

#[inline(always)]
fn mul_premul_bgra(sample: [u8; 4], tint: [u8; 4]) -> [u8; 4] {
    if tint == [255, 255, 255, 255] {
        return sample;
    }
    [
        ((u16::from(sample[0]) * u16::from(tint[0]) + 127) / 255) as u8,
        ((u16::from(sample[1]) * u16::from(tint[1]) + 127) / 255) as u8,
        ((u16::from(sample[2]) * u16::from(tint[2]) + 127) / 255) as u8,
        ((u16::from(sample[3]) * u16::from(tint[3]) + 127) / 255) as u8,
    ]
}

#[inline(always)]
fn wrap_coord(u: f32, mode: TextureWrapMode) -> f32 {
    match mode {
        TextureWrapMode::ClampToEdge => u.clamp(0.0, 1.0),
        TextureWrapMode::Repeat => u.rem_euclid(1.0),
        TextureWrapMode::MirroredRepeat => {
            let t = u.rem_euclid(2.0);
            if t > 1.0 {
                2.0 - t
            } else {
                t
            }
        }
    }
}

#[inline(always)]
fn wrap_texel_index(i: i32, dim: i32, mode: TextureWrapMode) -> usize {
    match mode {
        TextureWrapMode::ClampToEdge => i.clamp(0, dim - 1) as usize,
        TextureWrapMode::Repeat => i.rem_euclid(dim) as usize,
        TextureWrapMode::MirroredRepeat => {
            let period = dim * 2;
            let m = i.rem_euclid(period);
            if m >= dim {
                (period - 1 - m) as usize
            } else {
                m as usize
            }
        }
    }
}

fn sample_texture(tex: &CpuUiTexture, u: f32, v: f32, filter: TextureFilter) -> [u8; 4] {
    let w = tex.width as i32;
    let h = tex.height as i32;
    let mode = tex.options.wrap_mode;

    match filter {
        TextureFilter::Nearest => {
            let wu = wrap_coord(u, mode);
            let wv = wrap_coord(v, mode);
            let ix = ((wu * w as f32).floor() as i32).clamp(0, w - 1) as usize;
            let iy = ((wv * h as f32).floor() as i32).clamp(0, h - 1) as usize;
            let off = (iy * tex.width as usize + ix) * 4;
            [
                tex.premul_bgra[off],
                tex.premul_bgra[off + 1],
                tex.premul_bgra[off + 2],
                tex.premul_bgra[off + 3],
            ]
        }
        TextureFilter::Linear => {
            let wu = wrap_coord(u, mode);
            let wv = wrap_coord(v, mode);
            let fx = wu * w as f32 - 0.5;
            let fy = wv * h as f32 - 0.5;
            let x0i = fx.floor() as i32;
            let y0i = fy.floor() as i32;
            let tx = fx - x0i as f32;
            let ty = fy - y0i as f32;

            let x0 = wrap_texel_index(x0i, w, mode);
            let x1 = wrap_texel_index(x0i + 1, w, mode);
            let y0 = wrap_texel_index(y0i, h, mode);
            let y1 = wrap_texel_index(y0i + 1, h, mode);

            let stride = tex.width as usize;
            let o00 = (y0 * stride + x0) * 4;
            let o10 = (y0 * stride + x1) * 4;
            let o01 = (y1 * stride + x0) * 4;
            let o11 = (y1 * stride + x1) * 4;

            let w00 = (1.0 - tx) * (1.0 - ty);
            let w10 = tx * (1.0 - ty);
            let w01 = (1.0 - tx) * ty;
            let w11 = tx * ty;

            let p = &tex.premul_bgra;
            let bilerp = |c: usize| -> u8 {
                let val = f32::from(p[o00 + c]) * w00
                    + f32::from(p[o10 + c]) * w10
                    + f32::from(p[o01 + c]) * w01
                    + f32::from(p[o11 + c]) * w11;
                val.round().clamp(0.0, 255.0) as u8
            };
            [bilerp(0), bilerp(1), bilerp(2), bilerp(3)]
        }
    }
}

use seal_core::world::particles::ParticleKind;
use seal_core::variant_or_classic;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldSpriteId<'a> {
    Decor(&'a str),
    Ellipse,
    Friend(&'static str, &'static str),
    Prop(&'static str),
    Seal(&'a str),
    Accessory(&'a str),
}

#[derive(Debug, Clone, PartialEq)]
pub enum WorldDrawOp<'a> {
    Sprite {
        sprite: WorldSpriteId<'a>,
        src_rect: RectI32,
        dst: (f32, f32, f32, f32),
        flip_x: bool,
        rotation: f32,
        tint_rgba: [f32; 4],
    },
    SolidRect {
        dst: (f32, f32, f32, f32),
        bgra: [u8; 4],
    },
}

pub fn lookup_world_sprite<'a>(
    assets: &'a SpriteAssets,
    id: WorldSpriteId<'_>,
) -> Option<&'a LoadedImage> {
    match id {
        WorldSpriteId::Decor(name) => assets.decor.get(name),
        WorldSpriteId::Ellipse => Some(&assets.ellipse),
        WorldSpriteId::Friend(species, clip) => assets.friend_image(species, clip),
        WorldSpriteId::Prop(name) => assets.props.get(name),
        WorldSpriteId::Seal(clip) => assets.seal.get(clip),
        WorldSpriteId::Accessory(name) => assets.accessories.get(name),
    }
}

pub fn collect_world_draws<'a>(
    input: &WorldRenderInput<'a>,
    assets: &'a SpriteAssets,
    mut emit: impl FnMut(WorldDrawOp<'a>),
) {
    let ground_y = f64::from(input.height) - 4.0;

    // 1. Decor
    for d in &input.decor.list {
        let Some(sprite) = assets.decor.get(&d.id) else {
            continue;
        };
        let full = RectI32::new(0, 0, sprite.width as i32, sprite.height as i32);
        if d.is_bunting() {
            for (tx, ty, tile) in d.bunting_tiles(f64::from(input.width)) {
                emit(WorldDrawOp::Sprite {
                    sprite: WorldSpriteId::Decor(&d.id),
                    src_rect: full,
                    dst: (tx as f32, ty as f32, tile as f32, tile as f32),
                    flip_x: false,
                    rotation: 0.0,
                    tint_rgba: [1.0, 1.0, 1.0, 1.0],
                });
            }
        } else {
            let y = d.y(ground_y);
            emit(WorldDrawOp::Sprite {
                sprite: WorldSpriteId::Decor(&d.id),
                src_rect: full,
                dst: (
                    d.x.round() as f32,
                    y.round() as f32,
                    d.w() as f32,
                    d.h() as f32,
                ),
                flip_x: false,
                rotation: 0.0,
                tint_rgba: [1.0, 1.0, 1.0, 1.0],
            });
        }
    }

    // 2. Ground shadow ellipses (pet + friends + ball)
    let ellipse_full = RectI32::new(
        0,
        0,
        assets.ellipse.width as i32,
        assets.ellipse.height as i32,
    );
    {
        let s = f64::from(input.pet.scale);
        let feet = input.pet.y + FEET * s;
        let lift = (ground_y - feet).max(0.0);
        let alpha = (0.26 - lift / 900.0).max(0.06) as f32;
        let rx = (15.0 * s * (1.0 - lift / 700.0).max(0.45)) as f32;
        let ry = (3.0 * s) as f32;
        let cx = input.pet.center_x() as f32;
        let cy = (ground_y - 2.0) as f32;
        emit(WorldDrawOp::Sprite {
            sprite: WorldSpriteId::Ellipse,
            src_rect: ellipse_full,
            dst: (cx - rx, cy - ry, rx * 2.0, ry * 2.0),
            flip_x: false,
            rotation: 0.0,
            tint_rgba: [SHADOW_R, SHADOW_G, SHADOW_B, alpha],
        });

        for friend in &input.friends.list {
            let float_lift = friend.species.config().float_y + (-friend.bob).max(0.0);
            let falpha = (0.18 - float_lift / 420.0).max(0.05) as f32;
            let frx = (friend.w * 0.3 * (1.0 - float_lift / 280.0).max(0.55)) as f32;
            let fry = 3.0_f32;
            let fcx = friend.center_x() as f32;
            let fcy = (friend.ground_y - 1.0) as f32;
            emit(WorldDrawOp::Sprite {
                sprite: WorldSpriteId::Ellipse,
                src_rect: ellipse_full,
                dst: (fcx - frx, fcy - fry, frx * 2.0, fry * 2.0),
                flip_x: false,
                rotation: 0.0,
                tint_rgba: [SHADOW_R, SHADOW_G, SHADOW_B, falpha],
            });
        }

        if let Some(ball) = input.ball {
            let blift = (ground_y - (ball.y + ball.h())).max(0.0);
            let balpha = (0.24 - blift / 900.0).max(0.05) as f32;
            let brx = (ball.w() * 0.42 * (1.0 - blift / 700.0).max(0.4)) as f32;
            let bry = (ball.w() * 0.11).max(2.0) as f32;
            let bcx = ball.center_x() as f32;
            let bcy = (ground_y - 1.5) as f32;
            emit(WorldDrawOp::Sprite {
                sprite: WorldSpriteId::Ellipse,
                src_rect: ellipse_full,
                dst: (bcx - brx, bcy - bry, brx * 2.0, bry * 2.0),
                flip_x: false,
                rotation: 0.0,
                tint_rgba: [SHADOW_R, SHADOW_G, SHADOW_B, balpha],
            });
        }
    }

    // 3. Friends sprites + happy heart emote when excited/petted/greeting
    for friend in &input.friends.list {
        let species = friend.species.as_str();
        let clip = friend.active_clip_name();
        if assets.friend_image(species, clip).is_none() {
            continue;
        }
        let Some(rect) = friend.frame_rect() else {
            continue;
        };
        emit(WorldDrawOp::Sprite {
            sprite: WorldSpriteId::Friend(species, clip),
            src_rect: RectI32::new(rect.x as i32, rect.y as i32, rect.w as i32, rect.h as i32),
            dst: (
                friend.x.round() as f32,
                friend.y().round() as f32,
                friend.w as f32,
                friend.h as f32,
            ),
            flip_x: friend.dir < 0,
            rotation: 0.0,
            tint_rgba: [1.0, 1.0, 1.0, 1.0],
        });
        if friend.emote_timer > 0.0 {
            if let Some(heart) = assets.props.get("heart") {
                let hfull = RectI32::new(0, 0, heart.width as i32, heart.height as i32);
                let bob = ((friend.emote_timer * 6.0).sin() * 3.0) as f32;
                let a = (friend.emote_timer.min(0.5) * 2.0) as f32;
                let hs = 18.0_f32;
                emit(WorldDrawOp::Sprite {
                    sprite: WorldSpriteId::Prop("heart"),
                    src_rect: hfull,
                    dst: (
                        friend.center_x() as f32 - hs * 0.5,
                        friend.y() as f32 - hs * 0.6 + bob,
                        hs,
                        hs,
                    ),
                    flip_x: false,
                    rotation: 0.0,
                    tint_rgba: [1.0, 1.0, 1.0, a],
                });
            }
        }
    }

    // 4. Ball & Fish toys (ball rendered after seal if balanced on nose!)
    let draw_ball = |emit: &mut dyn FnMut(WorldDrawOp<'a>)| {
        if let Some(ball) = input.ball {
            if let Some(sprite) = assets.props.get("ball") {
                let full = RectI32::new(0, 0, sprite.width as i32, sprite.height as i32);
                let bw = ball.w() as f32;
                let bh = ball.h() as f32;
                let sq = ball.squash.clamp(0.0, 0.35) as f32;
                let dw = bw * (1.0 + sq * 0.8);
                let dh = bh * (1.0 - sq * 0.65);
                let dx = ball.x as f32 - (dw - bw) * 0.5;
                let dy = ball.y as f32 + (bh - dh);
                emit(WorldDrawOp::Sprite {
                    sprite: WorldSpriteId::Prop("ball"),
                    src_rect: full,
                    dst: (dx, dy, dw, dh),
                    flip_x: false,
                    rotation: ball.angle as f32,
                    tint_rgba: [1.0, 1.0, 1.0, 1.0],
                });
            }
        }
    };
    let ball_on_nose = input.ball.is_some_and(|b| b.held_by_pet);
    if !ball_on_nose {
        draw_ball(&mut emit);
    }

    if let Some(fish) = input.fish {
        if let Some(sprite) = assets.props.get("fish") {
            let full = RectI32::new(0, 0, sprite.width as i32, sprite.height as i32);
            emit(WorldDrawOp::Sprite {
                sprite: WorldSpriteId::Prop("fish"),
                src_rect: full,
                dst: (
                    fish.x.round() as f32,
                    fish.y.round() as f32,
                    fish.w() as f32,
                    fish.h() as f32,
                ),
                flip_x: false,
                rotation: 0.0,
                tint_rgba: [1.0, 1.0, 1.0, 1.0],
            });
        }
    }

    // 5 & 6. Pet clip frame + equipped accessories in slot order (sharing procedural squash/stretch/tilt!)
    let fx = input.pet.anim_transform;
    let base_x = input.pet.x as f32;
    let base_y = input.pet.y as f32;
    let size = input.pet.box_w() as f32;
    let foot_ratio = (FEET / 48.0) as f32;
    let dw = size * fx.scale_x;
    let dh = size * fx.scale_y;
    let px = (base_x + (size - dw) * 0.5).round();
    let py = (base_y + (size - dh) * foot_ratio + fx.offset_y).round();
    let pet_dst = (px, py, dw, dh);
    let flip_x = input.pet.facing < 0;
    let clip_name = input.pet.anim.clip_name().unwrap_or("idle");
    if let (true, Some(rect)) = (
        assets.seal.contains_key(clip_name),
        input.pet.anim.frame_rect(),
    ) {
        emit(WorldDrawOp::Sprite {
            sprite: WorldSpriteId::Seal(clip_name),
            src_rect: RectI32::new(rect.x as i32, rect.y as i32, rect.w as i32, rect.h as i32),
            dst: pet_dst,
            flip_x,
            rotation: fx.rotation,
            tint_rgba: [1.0, 1.0, 1.0, 1.0],
        });
    }

    for acc_id in input.pet.equipped.values() {
        if let Some(sprite) = assets.accessories.get(acc_id) {
            let full = RectI32::new(0, 0, sprite.width as i32, sprite.height as i32);
            emit(WorldDrawOp::Sprite {
                sprite: WorldSpriteId::Accessory(acc_id),
                src_rect: full,
                dst: pet_dst,
                flip_x,
                rotation: fx.rotation,
                tint_rgba: [1.0, 1.0, 1.0, 1.0],
            });
        }
    }

    if ball_on_nose {
        draw_ball(&mut emit);
    }

    // 6b. Particle effects (hearts, stars, bubbles, dust, confetti, sparkles, Zzz)
    if let Some(particles) = input.particles {
        for p in &particles.list {
            let a = p.alpha();
            if a <= 0.01 {
                continue;
            }
            let sz = p.size as f32;
            let px = p.x as f32 - sz * 0.5;
            let py = p.y as f32 - sz * 0.5;
            match p.kind {
                ParticleKind::Heart => {
                    if let Some(sp) = assets.props.get("heart") {
                        emit(WorldDrawOp::Sprite {
                            sprite: WorldSpriteId::Prop("heart"),
                            src_rect: RectI32::new(0, 0, sp.width as i32, sp.height as i32),
                            dst: (px, py, sz, sz),
                            flip_x: false,
                            rotation: 0.0,
                            tint_rgba: [1.0, 1.0, 1.0, a],
                        });
                    }
                }
                ParticleKind::Star => {
                    if let Some(sp) = assets.props.get("star") {
                        emit(WorldDrawOp::Sprite {
                            sprite: WorldSpriteId::Prop("star"),
                            src_rect: RectI32::new(0, 0, sp.width as i32, sp.height as i32),
                            dst: (px, py, sz, sz),
                            flip_x: false,
                            rotation: p.rot as f32,
                            tint_rgba: [1.0, 1.0, 1.0, a],
                        });
                    }
                }
                ParticleKind::Bubble => {
                    if let Some(sp) = assets.props.get("bubble") {
                        emit(WorldDrawOp::Sprite {
                            sprite: WorldSpriteId::Prop("bubble"),
                            src_rect: RectI32::new(0, 0, sp.width as i32, sp.height as i32),
                            dst: (px, py, sz, sz),
                            flip_x: false,
                            rotation: 0.0,
                            tint_rgba: [1.0, 1.0, 1.0, a * 0.9],
                        });
                    }
                }
                ParticleKind::Dust | ParticleKind::Confetti | ParticleKind::Sparkle => {
                    let ua = (a * 255.0).round() as u8;
                    let pm = |c: u8| ((u16::from(c) * u16::from(ua) + 127) / 255) as u8;
                    let bgra = [pm(p.color[2]), pm(p.color[1]), pm(p.color[0]), ua];
                    let h_sz = if p.kind == ParticleKind::Confetti {
                        sz * 0.65
                    } else {
                        sz
                    };
                    emit(WorldDrawOp::SolidRect {
                        dst: (px, py, sz, h_sz),
                        bgra,
                    });
                }
                ParticleKind::Zzz => {
                    let ua = (a * 255.0).round() as u8;
                    let pm = |c: u8| ((u16::from(c) * u16::from(ua) + 127) / 255) as u8;
                    let bgra = [pm(p.color[2]), pm(p.color[1]), pm(p.color[0]), ua];
                    // Crisp tiny pixel "Z" glyph
                    let s = (sz * 0.18).max(1.5);
                    emit(WorldDrawOp::SolidRect { dst: (px, py, s * 4.0, s), bgra });
                    emit(WorldDrawOp::SolidRect { dst: (px + s * 2.5, py + s, s, s), bgra });
                    emit(WorldDrawOp::SolidRect { dst: (px + s * 1.5, py + s * 2.0, s, s), bgra });
                    emit(WorldDrawOp::SolidRect { dst: (px + s * 0.5, py + s * 3.0, s, s), bgra });
                    emit(WorldDrawOp::SolidRect { dst: (px, py + s * 4.0, s * 4.0, s), bgra });
                }
            }
        }
    }

    // 7. Minigame items & HUD bar
    if input.minigame.active {
        for item in &input.minigame.items {
            match item.mode {
                MiniGameMode::FishCatch => {
                    if let Some(sprite) = assets.props.get("fish") {
                        let full = RectI32::new(0, 0, sprite.width as i32, sprite.height as i32);
                        emit(WorldDrawOp::Sprite {
                            sprite: WorldSpriteId::Prop("fish"),
                            src_rect: full,
                            dst: (item.x as f32, item.y as f32, item.w as f32, item.h as f32),
                            flip_x: false,
                            rotation: item.rot as f32,
                            tint_rgba: [1.0, 1.0, 1.0, 1.0],
                        });
                    }
                }
                MiniGameMode::BubblePop => {
                    if let Some(sprite) = assets.props.get("bubble") {
                        let full = RectI32::new(0, 0, sprite.width as i32, sprite.height as i32);
                        emit(WorldDrawOp::Sprite {
                            sprite: WorldSpriteId::Prop("bubble"),
                            src_rect: full,
                            dst: (
                                item.x.round() as f32,
                                item.y.round() as f32,
                                item.w as f32,
                                item.h as f32,
                            ),
                            flip_x: false,
                            rotation: 0.0,
                            tint_rgba: [1.0, 1.0, 1.0, 0.9],
                        });
                    }
                }
            }
        }

        let hud_w = 240.0_f32.min((input.width - 24.0).max(40.0));
        let hud_x = ((input.width - hud_w) * 0.5).round();
        let hud_y = 14.0_f32;
        let hud_h = 26.0_f32;

        let bg_a = (0.82_f32 * 255.0).round() as u8;
        let premul_c = |c: u8| -> u8 { ((u16::from(c) * u16::from(bg_a) + 127) / 255) as u8 };
        emit(WorldDrawOp::SolidRect {
            dst: (hud_x, hud_y, hud_w, hud_h),
            bgra: [premul_c(31), premul_c(22), premul_c(16), bg_a],
        });

        let border = [0xa8, 0x8a, 0x6d, 255];
        for (bx, by, bw, bh) in [
            (hud_x, hud_y, hud_w, 2.0),
            (hud_x, hud_y + hud_h - 2.0, hud_w, 2.0),
            (hud_x, hud_y + 2.0, 2.0, hud_h - 4.0),
            (hud_x + hud_w - 2.0, hud_y + 2.0, 2.0, hud_h - 4.0),
        ] {
            emit(WorldDrawOp::SolidRect {
                dst: (bx, by, bw, bh),
                bgra: border,
            });
        }

        let bar_w = (hud_w - 12.0).max(1.0);
        emit(WorldDrawOp::SolidRect {
            dst: (hud_x + 6.0, hud_y + 22.0, bar_w, 3.0),
            bgra: [0x5c, 0x46, 0x33, 255],
        });

        let pct = (input.minigame.time / MINIGAME_DURATION).clamp(0.0, 1.0) as f32;
        let fill_bgra = if input.minigame.time < 6.0 {
            [0xa8, 0x8a, 0xff, 255]
        } else {
            [0x66, 0xd1, 0xff, 255]
        };
        emit(WorldDrawOp::SolidRect {
            dst: (hud_x + 6.0, hud_y + 22.0, bar_w * pct, 3.0),
            bgra: fill_bgra,
        });
    }
}

pub struct CpuWorldRenderer {
    pub egui: CpuEguiRasterizer,
    pub dirty: CpuDirtyState,
    assets: Arc<SpriteAssets>,
    cached_variant_id: String,
    cached_variant_seal: HashMap<String, LoadedImage>,
}

impl CpuWorldRenderer {
    pub fn new(assets: Arc<SpriteAssets>) -> Self {
        Self {
            egui: CpuEguiRasterizer::new(),
            dirty: CpuDirtyState::new(),
            assets,
            cached_variant_id: "classic".to_owned(),
            cached_variant_seal: HashMap::new(),
        }
    }

    pub fn from_assets(assets: &SpriteAssets) -> Self {
        Self::new(Arc::new(assets.clone()))
    }

    pub fn assets(&self) -> &SpriteAssets {
        &self.assets
    }

    pub fn reset_dirty(&mut self) {
        self.dirty.clear();
    }

    pub fn apply_egui_textures(&mut self, delta: &TexturesDelta) {
        self.egui.apply_textures_set(delta);
        self.egui.free_textures(delta);
    }

    fn ensure_variant_cache(&mut self, variant_id: &str) {
        let variant = variant_or_classic(variant_id);
        if self.cached_variant_id == variant.id {
            return;
        }
        self.cached_variant_id = variant.id.to_owned();
        self.cached_variant_seal.clear();
        if !variant.is_classic() {
            for (clip, img) in &self.assets.seal {
                self.cached_variant_seal
                    .insert(clip.clone(), crate::sprites::recolor_seal_image(img, variant));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_into(
        &mut self,
        width: u32,
        height: u32,
        bgra: &mut [u8],
        input: &WorldRenderInput<'_>,
        textures_delta: Option<&TexturesDelta>,
        paint_jobs: &[ClippedPrimitive],
        pixels_per_point: f32,
    ) -> Option<RectI32> {
        let mut dirty = std::mem::take(&mut self.dirty);
        let res = {
            let mut canvas = CpuCanvas::new(width, height, bgra, &mut dirty);
            self.render_to_canvas(
                &mut canvas,
                input,
                textures_delta,
                paint_jobs,
                pixels_per_point,
            )
        };
        self.dirty = dirty;
        res
    }

    pub fn render_to_canvas(
        &mut self,
        canvas: &mut CpuCanvas<'_>,
        input: &WorldRenderInput<'_>,
        textures_delta: Option<&TexturesDelta>,
        paint_jobs: &[ClippedPrimitive],
        pixels_per_point: f32,
    ) -> Option<RectI32> {
        self.ensure_variant_cache(&input.pet.variant);
        canvas.begin_frame();
        self.draw_world_canvas(canvas, input);
        if textures_delta.is_some() || !paint_jobs.is_empty() {
            let sub = CpuCanvas::new(canvas.width, canvas.height, canvas.bgra, canvas.dirty);
            self.egui
                .rasterize(sub, textures_delta, paint_jobs, pixels_per_point);
        }
        canvas.end_frame()
    }

    fn draw_world_canvas(&self, canvas: &mut CpuCanvas<'_>, input: &WorldRenderInput<'_>) {
        let sx = canvas.width as f32 / input.width.max(1.0);
        let sy = canvas.height as f32 / input.height.max(1.0);
        let scale_rect = |(x, y, w, h): (f32, f32, f32, f32)| (x * sx, y * sy, w * sx, h * sy);

        collect_world_draws(input, &self.assets, |op| match op {
            WorldDrawOp::Sprite {
                sprite,
                src_rect,
                dst,
                flip_x,
                rotation,
                tint_rgba,
            } => {
                let resolved = match sprite {
                    WorldSpriteId::Seal(clip) if !self.cached_variant_seal.is_empty() => {
                        self.cached_variant_seal
                            .get(clip)
                            .or_else(|| self.assets.seal.get(clip))
                    }
                    other => lookup_world_sprite(&self.assets, other),
                };
                if let Some(img) = resolved {
                    let sub =
                        CpuCanvas::new(canvas.width, canvas.height, canvas.bgra, canvas.dirty);
                    blit_sprite(
                        sub,
                        SpriteSource::from_loaded_image(img),
                        src_rect,
                        scale_rect(dst),
                        flip_x,
                        rotation,
                        tint_rgba,
                    );
                }
            }
            WorldDrawOp::SolidRect { dst, bgra } => {
                fill_world_rect(canvas, scale_rect(dst), bgra);
            }
        });
    }
}

fn fill_world_rect(canvas: &mut CpuCanvas<'_>, rect: (f32, f32, f32, f32), bgra: [u8; 4]) {
    let (x, y, w, h) = rect;
    if w <= 0.0 || h <= 0.0 || bgra[3] == 0 {
        return;
    }
    let x0 = (x - 0.5).ceil() as i32;
    let x1 = (x + w - 0.5).ceil() as i32;
    let y0 = (y - 0.5).ceil() as i32;
    let y1 = (y + h - 0.5).ceil() as i32;
    let r = RectI32::new(x0, y0, x1 - x0, y1 - y0).clamp(canvas.width as i32, canvas.height as i32);
    if !r.is_empty() {
        canvas.fill_solid_bgra_clipped(r, bgra);
        canvas.mark_dirty(r);
    }
}

pub struct CpuOffscreenBuffer {
    pub renderer: CpuWorldRenderer,
    pub fb: CpuFramebuffer,
}

impl CpuOffscreenBuffer {
    pub fn new(assets: &SpriteAssets, width: u32, height: u32) -> Self {
        Self {
            renderer: CpuWorldRenderer::from_assets(assets),
            fb: CpuFramebuffer::new(width, height),
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.fb.resize(width, height);
    }

    pub fn framebuffer(&self) -> &CpuFramebuffer {
        &self.fb
    }

    pub fn framebuffer_mut(&mut self) -> &mut CpuFramebuffer {
        &mut self.fb
    }

    pub fn to_straight_rgba(&self) -> Vec<u8> {
        self.fb.to_straight_rgba()
    }

    pub fn save_png(&self, path: &Path) -> Result<(), String> {
        self.fb.save_png(path)
    }

    pub fn render_world_and_ui(
        &mut self,
        input: &WorldRenderInput<'_>,
        textures_delta: Option<&TexturesDelta>,
        paint_jobs: &[ClippedPrimitive],
        pixels_per_point: f32,
    ) -> Option<RectI32> {
        let mut canvas = self.fb.as_canvas();
        self.renderer.render_to_canvas(
            &mut canvas,
            input,
            textures_delta,
            paint_jobs,
            pixels_per_point,
        )
    }
}
