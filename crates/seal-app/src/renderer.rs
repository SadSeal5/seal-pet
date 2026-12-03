use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use seal_core::pet::FEET;
use seal_core::world::minigame::{MiniGame, MiniGameMode, DURATION as MINIGAME_DURATION};
use seal_core::world::{DecorManager, FriendsManager, Toy};
use seal_core::{FrameRect, Pet};
use wgpu::util::DeviceExt;
use winit::dpi::PhysicalSize;
use winit::window::Window;

use crate::sprites::{LoadedImage, SpriteAssets};

const SHADOW_R: f32 = 0x0b as f32 / 255.0;
const SHADOW_G: f32 = 0x12 as f32 / 255.0;
const SHADOW_B: f32 = 0x20 as f32 / 255.0;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct QuadVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GlobalsUniform {
    projection: [[f32; 4]; 4],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuadSpec {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub uv: [f32; 4],
    pub flip_x: bool,
    pub rotation: f32,
    pub color: [f32; 4],
}

impl QuadSpec {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            x,
            y,
            w,
            h,
            uv: [0.0, 0.0, 1.0, 1.0],
            flip_x: false,
            rotation: 0.0,
            color: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

pub fn ortho_projection(width: f32, height: f32) -> [[f32; 4]; 4] {
    let w = width.max(1.0);
    let h = height.max(1.0);
    [
        [2.0 / w, 0.0, 0.0, 0.0],
        [0.0, -2.0 / h, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0, 1.0],
    ]
}

pub fn uv_subrect(rect: FrameRect, tex_width: u32, tex_height: u32) -> [f32; 4] {
    let tw = tex_width.max(1) as f32;
    let th = tex_height.max(1) as f32;
    [
        rect.x as f32 / tw,
        rect.y as f32 / th,
        (rect.x + rect.w) as f32 / tw,
        (rect.y + rect.h) as f32 / th,
    ]
}

pub fn build_sprite_quad(spec: QuadSpec) -> [QuadVertex; 4] {
    let [u0, v0, u1, v1] = spec.uv;
    let (ul, ur) = if spec.flip_x { (u1, u0) } else { (u0, u1) };

    let hw = spec.w * 0.5;
    let hh = spec.h * 0.5;
    let cx = spec.x + hw;
    let cy = spec.y + hh;

    let (sin, cos) = if spec.rotation.abs() > 1e-6 {
        spec.rotation.sin_cos()
    } else {
        (0.0, 1.0)
    };

    let rotate =
        |lx: f32, ly: f32| -> [f32; 2] { [cx + lx * cos - ly * sin, cy + lx * sin + ly * cos] };

    [
        QuadVertex {
            pos: rotate(-hw, -hh),
            uv: [ul, v0],
            color: spec.color,
        },
        QuadVertex {
            pos: rotate(hw, -hh),
            uv: [ur, v0],
            color: spec.color,
        },
        QuadVertex {
            pos: rotate(hw, hh),
            uv: [ur, v1],
            color: spec.color,
        },
        QuadVertex {
            pos: rotate(-hw, hh),
            uv: [ul, v1],
            color: spec.color,
        },
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TexId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpriteKey<'a> {
    White,
    Ellipse,
    Seal(&'a str),
    Friend(&'a str),
    Prop(&'a str),
    Accessory(&'a str),
    Decor(&'a str),
}

pub trait TextureLookup {
    fn lookup(&self, key: SpriteKey<'_>) -> Option<(TexId, u32, u32)>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatchRun {
    pub tex_id: TexId,
    pub index_start: u32,
    pub index_count: u32,
}

#[derive(Debug, Default)]
pub struct QuadBatch {
    vertices: Vec<QuadVertex>,
    indices: Vec<u32>,
    runs: Vec<BatchRun>,
}

impl QuadBatch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
        self.runs.clear();
    }

    pub fn push(&mut self, tex_id: TexId, spec: QuadSpec) {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&build_sprite_quad(spec));
        let index_start = self.indices.len() as u32;
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);

        if let Some(last) = self.runs.last_mut().filter(|r| r.tex_id == tex_id) {
            last.index_count += 6;
        } else {
            self.runs.push(BatchRun {
                tex_id,
                index_start,
                index_count: 6,
            });
        }
    }

    pub fn vertices(&self) -> &[QuadVertex] {
        &self.vertices
    }

    pub fn indices(&self) -> &[u32] {
        &self.indices
    }

    pub fn runs(&self) -> &[BatchRun] {
        &self.runs
    }

    pub fn quad_count(&self) -> usize {
        self.vertices.len() / 4
    }
}

pub struct WorldRenderInput<'a> {
    pub width: f32,
    pub height: f32,
    pub pet: &'a Pet,
    pub decor: &'a DecorManager,
    pub friends: &'a FriendsManager,
    pub ball: Option<&'a Toy>,
    pub fish: Option<&'a Toy>,
    pub minigame: &'a MiniGame,
}

pub fn collect_world_quads(
    input: &WorldRenderInput<'_>,
    textures: &dyn TextureLookup,
    batch: &mut QuadBatch,
) {
    batch.clear();
    let ground_y = f64::from(input.height) - 4.0;

    // 1. Decor (bunting tiled horizontally at y=18 at 4x scale; grounded decor with bob)
    for d in &input.decor.list {
        let Some((tex_id, _, _)) = textures.lookup(SpriteKey::Decor(&d.id)) else {
            continue;
        };
        if d.is_bunting() {
            for (tx, ty, tile) in d.bunting_tiles(f64::from(input.width)) {
                batch.push(
                    tex_id,
                    QuadSpec::new(tx as f32, ty as f32, tile as f32, tile as f32),
                );
            }
        } else {
            let y = d.y(ground_y);
            batch.push(
                tex_id,
                QuadSpec::new(
                    d.x.round() as f32,
                    y.round() as f32,
                    d.w() as f32,
                    d.h() as f32,
                ),
            );
        }
    }

    // 2. Ground shadow ellipses (pet + friends)
    if let Some((ellipse_id, _, _)) = textures.lookup(SpriteKey::Ellipse) {
        let s = f64::from(input.pet.scale);
        let feet = input.pet.y + FEET * s;
        let lift = (ground_y - feet).max(0.0);
        let alpha = (0.26 - lift / 900.0).max(0.06) as f32;
        let rx = (15.0 * s * (1.0 - lift / 700.0).max(0.45)) as f32;
        let ry = (3.0 * s) as f32;
        let cx = input.pet.center_x() as f32;
        let cy = (ground_y - 2.0) as f32;
        let mut shadow = QuadSpec::new(cx - rx, cy - ry, rx * 2.0, ry * 2.0);
        shadow.color = [SHADOW_R, SHADOW_G, SHADOW_B, alpha];
        batch.push(ellipse_id, shadow);

        for friend in &input.friends.list {
            let frx = (friend.w * 0.3) as f32;
            let fry = 3.0_f32;
            let fcx = friend.center_x() as f32;
            let fcy = (friend.ground_y - 1.0) as f32;
            let mut fshadow = QuadSpec::new(fcx - frx, fcy - fry, frx * 2.0, fry * 2.0);
            fshadow.color = [SHADOW_R, SHADOW_G, SHADOW_B, 0.18];
            batch.push(ellipse_id, fshadow);
        }
    }

    // 3. Friends sprites
    for friend in &input.friends.list {
        let key = format!("{}_{}", friend.species.as_str(), friend.active_clip_name());
        let Some((tex_id, tw, th)) = textures.lookup(SpriteKey::Friend(&key)) else {
            continue;
        };
        let Some(rect) = friend.frame_rect() else {
            continue;
        };
        let mut spec = QuadSpec::new(
            friend.x.round() as f32,
            friend.y().round() as f32,
            friend.w as f32,
            friend.h as f32,
        );
        spec.uv = uv_subrect(rect, tw, th);
        spec.flip_x = friend.dir < 0;
        batch.push(tex_id, spec);
    }

    // 4. Ball & fish toys
    if let Some(ball) = input.ball {
        if let Some((tex_id, _, _)) = textures.lookup(SpriteKey::Prop("ball")) {
            batch.push(
                tex_id,
                QuadSpec::new(
                    ball.x.round() as f32,
                    ball.y.round() as f32,
                    ball.w() as f32,
                    ball.h() as f32,
                ),
            );
        }
    }
    if let Some(fish) = input.fish {
        if let Some((tex_id, _, _)) = textures.lookup(SpriteKey::Prop("fish")) {
            batch.push(
                tex_id,
                QuadSpec::new(
                    fish.x.round() as f32,
                    fish.y.round() as f32,
                    fish.w() as f32,
                    fish.h() as f32,
                ),
            );
        }
    }

    // 5. Pet clip frame + equipped accessories in slot order
    let px = input.pet.x.round() as f32;
    let py = input.pet.y.round() as f32;
    let size = input.pet.box_w() as f32;
    let flip_x = input.pet.facing < 0;
    let clip_name = input.pet.anim.clip_name().unwrap_or("idle");
    if let (Some((tex_id, tw, th)), Some(rect)) = (
        textures.lookup(SpriteKey::Seal(clip_name)),
        input.pet.anim.frame_rect(),
    ) {
        let mut spec = QuadSpec::new(px, py, size, size);
        spec.uv = uv_subrect(rect, tw, th);
        spec.flip_x = flip_x;
        batch.push(tex_id, spec);
    }

    for acc_id in input.pet.equipped.values() {
        if let Some((tex_id, _, _)) = textures.lookup(SpriteKey::Accessory(acc_id)) {
            let mut spec = QuadSpec::new(px, py, size, size);
            spec.flip_x = flip_x;
            batch.push(tex_id, spec);
        }
    }

    // 6. Minigame items & HUD bar
    if input.minigame.active {
        for item in &input.minigame.items {
            match item.mode {
                MiniGameMode::FishCatch => {
                    if let Some((tex_id, _, _)) = textures.lookup(SpriteKey::Prop("fish")) {
                        let mut spec = QuadSpec::new(
                            item.x as f32,
                            item.y as f32,
                            item.w as f32,
                            item.h as f32,
                        );
                        spec.rotation = item.rot as f32;
                        batch.push(tex_id, spec);
                    }
                }
                MiniGameMode::BubblePop => {
                    if let Some((tex_id, _, _)) = textures.lookup(SpriteKey::Prop("bubble")) {
                        let mut spec = QuadSpec::new(
                            item.x.round() as f32,
                            item.y.round() as f32,
                            item.w as f32,
                            item.h as f32,
                        );
                        spec.color = [1.0, 1.0, 1.0, 0.9];
                        batch.push(tex_id, spec);
                    }
                }
            }
        }

        if let Some((white_id, _, _)) = textures.lookup(SpriteKey::White) {
            let hud_w = 240.0_f32.min((input.width - 24.0).max(40.0));
            let hud_x = ((input.width - hud_w) * 0.5).round();
            let hud_y = 14.0_f32;
            let hud_h = 26.0_f32;

            let mut bg = QuadSpec::new(hud_x, hud_y, hud_w, hud_h);
            bg.color = [16.0 / 255.0, 22.0 / 255.0, 31.0 / 255.0, 0.82];
            batch.push(white_id, bg);

            let border = [
                0x6d as f32 / 255.0,
                0x8a as f32 / 255.0,
                0xa8 as f32 / 255.0,
                1.0,
            ];
            for (bx, by, bw, bh) in [
                (hud_x, hud_y, hud_w, 2.0),
                (hud_x, hud_y + hud_h - 2.0, hud_w, 2.0),
                (hud_x, hud_y + 2.0, 2.0, hud_h - 4.0),
                (hud_x + hud_w - 2.0, hud_y + 2.0, 2.0, hud_h - 4.0),
            ] {
                let mut edge = QuadSpec::new(bx, by, bw, bh);
                edge.color = border;
                batch.push(white_id, edge);
            }

            let bar_w = (hud_w - 12.0).max(1.0);
            let mut track = QuadSpec::new(hud_x + 6.0, hud_y + 22.0, bar_w, 3.0);
            track.color = [
                0x33 as f32 / 255.0,
                0x46 as f32 / 255.0,
                0x5c as f32 / 255.0,
                1.0,
            ];
            batch.push(white_id, track);

            let pct = (input.minigame.time / MINIGAME_DURATION).clamp(0.0, 1.0) as f32;
            let mut fill = QuadSpec::new(hud_x + 6.0, hud_y + 22.0, bar_w * pct, 3.0);
            fill.color = if input.minigame.time < 6.0 {
                [1.0, 0x8a as f32 / 255.0, 0xa8 as f32 / 255.0, 1.0]
            } else {
                [1.0, 0xd1 as f32 / 255.0, 0x66 as f32 / 255.0, 1.0]
            };
            batch.push(white_id, fill);
        }
    }
}

struct GpuTexture {
    width: u32,
    height: u32,
    _texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

pub struct SpriteBank {
    textures: Vec<GpuTexture>,
    white: TexId,
    ellipse: TexId,
    seal: HashMap<String, TexId>,
    friends: HashMap<String, TexId>,
    props: HashMap<String, TexId>,
    accessories: HashMap<String, TexId>,
    decor: HashMap<String, TexId>,
}

impl SpriteBank {
    fn from_assets(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        assets: &SpriteAssets,
    ) -> Self {
        let mut textures = Vec::new();
        let mut upload = |img: &LoadedImage| -> TexId {
            let id = TexId(textures.len());
            textures.push(upload_texture(device, queue, layout, img));
            id
        };

        let white = upload(&assets.white);
        let ellipse = upload(&assets.ellipse);

        let seal = assets
            .seal
            .iter()
            .map(|(k, img)| (k.clone(), upload(img)))
            .collect();
        let friends = assets
            .friends
            .iter()
            .map(|(k, img)| (k.clone(), upload(img)))
            .collect();
        let props = assets
            .props
            .iter()
            .map(|(k, img)| (k.clone(), upload(img)))
            .collect();
        let accessories = assets
            .accessories
            .iter()
            .map(|(k, img)| (k.clone(), upload(img)))
            .collect();
        let decor = assets
            .decor
            .iter()
            .map(|(k, img)| (k.clone(), upload(img)))
            .collect();

        Self {
            textures,
            white,
            ellipse,
            seal,
            friends,
            props,
            accessories,
            decor,
        }
    }
}

impl TextureLookup for SpriteBank {
    fn lookup(&self, key: SpriteKey<'_>) -> Option<(TexId, u32, u32)> {
        let id = match key {
            SpriteKey::White => self.white,
            SpriteKey::Ellipse => self.ellipse,
            SpriteKey::Seal(name) => *self.seal.get(name)?,
            SpriteKey::Friend(name) => *self.friends.get(name)?,
            SpriteKey::Prop(name) => *self.props.get(name)?,
            SpriteKey::Accessory(name) => *self.accessories.get(name)?,
            SpriteKey::Decor(name) => *self.decor.get(name)?,
        };
        let tex = self.textures.get(id.0)?;
        Some((id, tex.width, tex.height))
    }
}

fn upload_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    img: &LoadedImage,
) -> GpuTexture {
    let size = wgpu::Extent3d {
        width: img.width.max(1),
        height: img.height.max(1),
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sprite_texture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::ImageCopyTexture {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &img.premul_rgba,
        wgpu::ImageDataLayout {
            offset: 0,
            bytes_per_row: Some(4 * img.width.max(1)),
            rows_per_image: Some(img.height.max(1)),
        },
        size,
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sprite_tex_bg"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&view),
        }],
    });
    GpuTexture {
        width: img.width,
        height: img.height,
        _texture: texture,
        bind_group,
    }
}

pub struct UiFrame<'a> {
    pub textures_delta: &'a egui::TexturesDelta,
    pub paint_jobs: &'a [egui::ClippedPrimitive],
    pub screen_descriptor: &'a egui_wgpu::ScreenDescriptor,
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    globals_buffer: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,
    vertex_buffer: wgpu::Buffer,
    vertex_capacity: usize,
    index_buffer: wgpu::Buffer,
    index_capacity: usize,
    bank: SpriteBank,
    batch: QuadBatch,
    egui_renderer: egui_wgpu::Renderer,
    logical_size: (f32, f32),
}

impl Renderer {
    pub fn new(
        window: Arc<Window>,
        assets: &SpriteAssets,
        logical_size: (f32, f32),
    ) -> Result<Self, String> {
        let physical = window.inner_size();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..Default::default()
        });
        let surface = instance
            .create_surface(Arc::clone(&window))
            .map_err(|e| format!("create_surface failed: {e}"))?;

        let adapter = select_adapter(&instance, &surface)?;
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("fok_device"),
                required_features: wgpu::Features::empty(),
                required_limits:
                    wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        ))
        .map_err(|e| format!("request_device failed: {e}"))?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| "surface has no supported formats".to_owned())?;

        let alpha_mode = select_alpha_mode(&caps.alpha_modes);
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
            wgpu::PresentMode::Fifo
        } else {
            caps.present_modes
                .first()
                .copied()
                .unwrap_or(wgpu::PresentMode::AutoVsync)
        };

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: physical.width.max(1),
            height: physical.height.max(1),
            present_mode,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        };
        surface.configure(&device, &config);

        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
                    count: None,
                },
            ],
        });

        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("texture_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nearest_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let globals = GlobalsUniform {
            projection: ortho_projection(logical_size.0, logical_size.1),
        };
        let globals_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("globals_uniform"),
            contents: bytemuck::bytes_of(&globals),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals_bind_group"),
            layout: &globals_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sprite_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/sprite.wgsl").into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sprite_pipeline_layout"),
            bind_group_layouts: &[&globals_layout, &texture_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sprite_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<QuadVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                        wgpu::VertexAttribute {
                            offset: 8,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                        wgpu::VertexAttribute {
                            offset: 16,
                            shader_location: 2,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                    ],
                }],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let initial_quads = 256;
        let vertex_capacity = initial_quads * 4;
        let index_capacity = initial_quads * 6;
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("quad_vertices"),
            size: (vertex_capacity * std::mem::size_of::<QuadVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("quad_indices"),
            size: (index_capacity * std::mem::size_of::<u32>()) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bank = SpriteBank::from_assets(&device, &queue, &texture_layout, assets);
        let egui_renderer = egui_wgpu::Renderer::new(&device, format, None, 1, true);

        Ok(Self {
            surface,
            device,
            queue,
            config,
            pipeline,
            globals_buffer,
            globals_bind_group,
            vertex_buffer,
            vertex_capacity,
            index_buffer,
            index_capacity,
            bank,
            batch: QuadBatch::new(),
            egui_renderer,
            logical_size,
        })
    }

    pub fn resize(&mut self, physical: PhysicalSize<u32>, logical_size: (f32, f32)) {
        if physical.width == 0 || physical.height == 0 {
            return;
        }
        self.config.width = physical.width;
        self.config.height = physical.height;
        self.surface.configure(&self.device, &self.config);
        self.logical_size = logical_size;
        let globals = GlobalsUniform {
            projection: ortho_projection(logical_size.0, logical_size.1),
        };
        self.queue
            .write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));
    }

    pub fn reconfigure(&self) {
        self.surface.configure(&self.device, &self.config);
    }

    pub fn alpha_mode(&self) -> wgpu::CompositeAlphaMode {
        self.config.alpha_mode
    }

    pub fn render_world(&mut self, input: &WorldRenderInput<'_>) -> Result<(), wgpu::SurfaceError> {
        self.render(input, None)
    }

    pub fn render(
        &mut self,
        input: &WorldRenderInput<'_>,
        ui: Option<UiFrame<'_>>,
    ) -> Result<(), wgpu::SurfaceError> {
        let frame = self.surface.get_current_texture()?;
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("world_render_encoder"),
            });
        self.encode_world(&mut encoder, &view, input);
        if let Some(ui_frame) = ui {
            let callback_cmds = self.encode_ui(&mut encoder, &view, &ui_frame);
            self.queue.submit(
                callback_cmds
                    .into_iter()
                    .chain(std::iter::once(encoder.finish())),
            );
            for id in &ui_frame.textures_delta.free {
                self.egui_renderer.free_texture(id);
            }
        } else {
            self.queue.submit(Some(encoder.finish()));
        }
        frame.present();
        Ok(())
    }

    pub fn apply_egui_textures(&mut self, delta: &egui::TexturesDelta) {
        for (id, image_delta) in &delta.set {
            self.egui_renderer
                .update_texture(&self.device, &self.queue, *id, image_delta);
        }
        for id in &delta.free {
            self.egui_renderer.free_texture(id);
        }
    }

    pub fn render_to_png(
        &mut self,
        input: &WorldRenderInput<'_>,
        ui: Option<UiFrame<'_>>,
        path: &Path,
    ) -> Result<(), String> {
        let width = self.config.width.max(1);
        let height = self.config.height.max(1);
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("smoke_dump_texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let unpadded_row = width * 4;
        let padded_row = unpadded_row.div_ceil(align) * align;
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("smoke_dump_staging"),
            size: u64::from(padded_row) * u64::from(height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("smoke_dump_encoder"),
            });
        self.encode_world(&mut encoder, &view, input);
        let callback_cmds = if let Some(ref ui_frame) = ui {
            self.encode_ui(&mut encoder, &view, ui_frame)
        } else {
            Vec::new()
        };
        encoder.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::ImageCopyBuffer {
                buffer: &staging,
                layout: wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(
            callback_cmds
                .into_iter()
                .chain(std::iter::once(encoder.finish())),
        );
        if let Some(ref ui_frame) = ui {
            for id in &ui_frame.textures_delta.free {
                self.egui_renderer.free_texture(id);
            }
        }

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| format!("readback channel error: {e}"))?
            .map_err(|e| format!("buffer map failed: {e:?}"))?;

        let mapped = slice.get_mapped_range();
        let is_bgra = matches!(
            self.config.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for row in 0..height as usize {
            let start = row * padded_row as usize;
            let row_bytes = &mapped[start..start + unpadded_row as usize];
            for &[c0, c1, c2, a] in row_bytes.as_chunks::<4>().0 {
                let (r, g, b) = if is_bgra { (c2, c1, c0) } else { (c0, c1, c2) };
                if a == 0 {
                    rgba.extend_from_slice(&[0, 0, 0, 0]);
                } else if a < 255 {
                    let a_u16 = u16::from(a);
                    let unpremul =
                        |c: u8| -> u8 { ((u16::from(c) * 255 + a_u16 / 2) / a_u16).min(255) as u8 };
                    rgba.extend_from_slice(&[unpremul(r), unpremul(g), unpremul(b), a]);
                } else {
                    rgba.extend_from_slice(&[r, g, b, a]);
                }
            }
        }
        drop(mapped);
        staging.unmap();

        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create dump parent dir: {e}"))?;
        }
        image::save_buffer(path, &rgba, width, height, image::ColorType::Rgba8)
            .map_err(|e| format!("failed to save PNG {}: {e}", path.display()))?;
        Ok(())
    }

    fn encode_world(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        input: &WorldRenderInput<'_>,
    ) {
        if (input.width - self.logical_size.0).abs() > 0.5
            || (input.height - self.logical_size.1).abs() > 0.5
        {
            self.logical_size = (input.width, input.height);
            let globals = GlobalsUniform {
                projection: ortho_projection(input.width, input.height),
            };
            self.queue
                .write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));
        }

        collect_world_quads(input, &self.bank, &mut self.batch);
        self.ensure_buffers();

        if !self.batch.vertices().is_empty() {
            self.queue.write_buffer(
                &self.vertex_buffer,
                0,
                bytemuck::cast_slice(self.batch.vertices()),
            );
            self.queue.write_buffer(
                &self.index_buffer,
                0,
                bytemuck::cast_slice(self.batch.indices()),
            );
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("world_render_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });

        if !self.batch.runs().is_empty() {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);

            for run in self.batch.runs() {
                let tex = &self.bank.textures[run.tex_id.0];
                pass.set_bind_group(1, &tex.bind_group, &[]);
                pass.draw_indexed(run.index_start..run.index_start + run.index_count, 0, 0..1);
            }
        }
    }

    fn encode_ui(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        ui: &UiFrame<'_>,
    ) -> Vec<wgpu::CommandBuffer> {
        for (id, image_delta) in &ui.textures_delta.set {
            self.egui_renderer
                .update_texture(&self.device, &self.queue, *id, image_delta);
        }
        let callback_cmds = self.egui_renderer.update_buffers(
            &self.device,
            &self.queue,
            encoder,
            ui.paint_jobs,
            ui.screen_descriptor,
        );
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui_render_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            let mut pass = pass.forget_lifetime();
            self.egui_renderer
                .render(&mut pass, ui.paint_jobs, ui.screen_descriptor);
        }
        callback_cmds
    }

    fn ensure_buffers(&mut self) {
        let v_needed = self.batch.vertices().len();
        if v_needed > self.vertex_capacity {
            self.vertex_capacity = v_needed.next_power_of_two();
            self.vertex_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("quad_vertices"),
                size: (self.vertex_capacity * std::mem::size_of::<QuadVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        let i_needed = self.batch.indices().len();
        if i_needed > self.index_capacity {
            self.index_capacity = i_needed.next_power_of_two();
            self.index_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("quad_indices"),
                size: (self.index_capacity * std::mem::size_of::<u32>()) as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
    }
}

fn select_alpha_mode(modes: &[wgpu::CompositeAlphaMode]) -> wgpu::CompositeAlphaMode {
    if modes.contains(&wgpu::CompositeAlphaMode::PreMultiplied) {
        wgpu::CompositeAlphaMode::PreMultiplied
    } else if modes.contains(&wgpu::CompositeAlphaMode::PostMultiplied) {
        wgpu::CompositeAlphaMode::PostMultiplied
    } else if modes.contains(&wgpu::CompositeAlphaMode::Inherit) {
        wgpu::CompositeAlphaMode::Inherit
    } else {
        modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Opaque)
    }
}

fn select_adapter(
    instance: &wgpu::Instance,
    surface: &wgpu::Surface<'_>,
) -> Result<wgpu::Adapter, String> {
    let candidates = instance.enumerate_adapters(wgpu::Backends::VULKAN);
    let mut best: Option<(u8, wgpu::Adapter)> = None;
    for adapter in candidates {
        let caps = surface.get_capabilities(&adapter);
        if caps.formats.is_empty() {
            continue;
        }
        let supports_alpha = caps
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
            || caps
                .alpha_modes
                .contains(&wgpu::CompositeAlphaMode::PostMultiplied);
        let is_low_power = adapter.get_info().device_type == wgpu::DeviceType::IntegratedGpu;
        let score = (if supports_alpha { 2 } else { 0 }) + u8::from(is_low_power);
        if best
            .as_ref()
            .is_none_or(|(best_score, _)| score > *best_score)
        {
            best = Some((score, adapter));
        }
    }
    if let Some((_, adapter)) = best {
        return Ok(adapter);
    }

    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: Some(surface),
        force_fallback_adapter: false,
    }))
    .ok_or_else(|| "no compatible wgpu adapter found".to_owned())
}
