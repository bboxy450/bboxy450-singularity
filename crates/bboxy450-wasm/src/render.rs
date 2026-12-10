// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Draw what an artifact draws (feature `render`). One [`Renderer`] draws a frame's [`Draw`]s with
//! wgpu in a single pass: lit, fogged boxes with depth, then alpha-blended rectangles and text on
//! top, 4x multisampled. Every host uses it, so a cartridge looks the same in a game window, on a
//! phone and as a picture inside a document.
//! Moved here from Lanternkit (bboxy450's game engine); the wgpu setup follows bbt-render.

use crate::Draw;
use bytemuck::{Pod, Zeroable};
use std::{sync::mpsc, time::Duration};

pub const SAMPLES: u32 = 4;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const CUBE_ATTRS: &[wgpu::VertexAttribute] =
    &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];
const BOX_ATTRS: &[wgpu::VertexAttribute] =
    &wgpu::vertex_attr_array![2 => Float32x3, 3 => Float32x3, 4 => Float32x4];
const QUAD_ATTRS: &[wgpu::VertexAttribute] = &wgpu::vertex_attr_array![0 => Float32x2];
const RECT_ATTRS: &[wgpu::VertexAttribute] =
    &wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BoxI {
    pos: [f32; 3],
    size: [f32; 3],
    color: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RectI {
    rect: [f32; 4],
    color: [f32; 4],
}

/// The camera orbits `target`: `yaw` turns around it, `pitch` looks down on it, `dist` stands off.
#[derive(Clone, Copy)]
struct Cam {
    target: [f32; 3],
    yaw: f32,
    pitch: f32,
    dist: f32,
    fov: f32,
}

/// Everything one frame draws, ready for the GPU: linear colours, rect coordinates in pixels.
struct Scene {
    boxes: Vec<BoxI>,
    rects: Vec<RectI>,
    sky: [f32; 3],
    cam: Cam,
}
impl Scene {
    fn new() -> Self {
        Scene {
            boxes: vec![],
            rects: vec![],
            sky: lin(0x05050a),
            cam: Cam {
                target: [0.; 3],
                yaw: 0.6,
                pitch: 0.75,
                dist: 14.,
                fov: 40.,
            },
        }
    }

    /// Turn draws into instances; `scale` is pixels per point.
    fn build(&mut self, draws: &[Draw], scale: f32) {
        *self = Scene::new();
        for d in draws {
            match d {
                Draw::Box {
                    pos,
                    size,
                    rgb,
                    glow,
                } => {
                    let c = lin(*rgb);
                    self.boxes.push(BoxI {
                        pos: *pos,
                        size: *size,
                        color: [c[0], c[1], c[2], *glow],
                    });
                }
                Draw::Rect {
                    x,
                    y,
                    w,
                    h,
                    rgb,
                    alpha,
                } => {
                    let c = lin(*rgb);
                    self.rects.push(RectI {
                        rect: [x * scale, y * scale, w * scale, h * scale],
                        color: [c[0], c[1], c[2], *alpha],
                    });
                }
                Draw::Text {
                    x,
                    y,
                    text,
                    size,
                    rgb,
                    alpha,
                } => {
                    let c = lin(*rgb);
                    crate::font::layout(text, x * scale, y * scale, size * scale, |x, y, w, h| {
                        self.rects.push(RectI {
                            rect: [x, y, w, h],
                            color: [c[0], c[1], c[2], *alpha],
                        })
                    });
                }
                Draw::Camera {
                    target,
                    yaw,
                    pitch,
                    dist,
                    fov,
                } => {
                    self.cam = Cam {
                        target: *target,
                        yaw: *yaw,
                        pitch: *pitch,
                        dist: *dist,
                        fov: *fov,
                    }
                }
                Draw::Sky { rgb } => self.sky = lin(*rgb),
            }
        }
    }
}

/// sRGB `0xRRGGBB` to linear light.
fn lin(rgb: u32) -> [f32; 3] {
    let c = |s: u32| ((s & 255) as f32 / 255.).powf(2.2);
    [c(rgb >> 16), c(rgb >> 8), c(rgb)]
}

/// How many points wide `text` is in the host font at `size` points per font pixel (its longest line).
pub fn text_width(text: &str, size: f32) -> f32 {
    crate::font::width(text, size)
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    vp: [[f32; 4]; 4],
    eye: [f32; 4],
    fog: [f32; 4],
    range: [f32; 4],
    screen: [f32; 4],
}

pub struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub format: wgpu::TextureFormat,
    boxes: wgpu::RenderPipeline,
    rects: wgpu::RenderPipeline,
    cube: wgpu::Buffer,
    quad: wgpu::Buffer,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    inst: Option<(wgpu::Buffer, u64)>,
    targets: Option<(u32, u32, wgpu::TextureView, wgpu::TextureView)>,
    scene: Scene,
}

impl Renderer {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bboxy450-wasm"),
            source: wgpu::ShaderSource::Wgsl(include_str!("render.wgsl").into()),
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniform"),
            size: size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let attrs =
            |a: &'static [wgpu::VertexAttribute], stride: usize, step| wgpu::VertexBufferLayout {
                array_stride: stride as u64,
                step_mode: step,
                attributes: a,
            };
        let pipe =
            |vs: &str, fs: &str, bufs: &[Option<wgpu::VertexBufferLayout>], depth: bool, blend| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(vs),
                    layout: Some(&pl),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some(vs),
                        compilation_options: Default::default(),
                        buffers: bufs,
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: DEPTH,
                        depth_write_enabled: Some(depth),
                        depth_compare: Some(if depth {
                            wgpu::CompareFunction::Less
                        } else {
                            wgpu::CompareFunction::Always
                        }),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: wgpu::MultisampleState {
                        count: SAMPLES,
                        ..Default::default()
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(fs),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            };
        let v = wgpu::VertexStepMode::Vertex;
        let i = wgpu::VertexStepMode::Instance;
        let boxes = pipe(
            "vs_box",
            "fs_box",
            &[
                Some(attrs(CUBE_ATTRS, 24, v)),
                Some(attrs(BOX_ATTRS, size_of::<BoxI>(), i)),
            ],
            true,
            None,
        );
        let rects = pipe(
            "vs_rect",
            "fs_rect",
            &[
                Some(attrs(QUAD_ATTRS, 8, v)),
                Some(attrs(RECT_ATTRS, size_of::<RectI>(), i)),
            ],
            false,
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let cube = buffer(
            &device,
            bytemuck::cast_slice(&cube_vertices()),
            wgpu::BufferUsages::VERTEX,
        );
        let quad = buffer(
            &device,
            bytemuck::cast_slice(&[0f32, 0., 1., 0., 1., 1., 0., 0., 1., 1., 0., 1.]),
            wgpu::BufferUsages::VERTEX,
        );
        Renderer {
            device,
            queue,
            format,
            boxes,
            rects,
            cube,
            quad,
            uniform,
            bind,
            inst: None,
            targets: None,
            scene: Scene::new(),
        }
    }

    /// Draw `draws` into `view`, which is `w` by `h` pixels; `scale` is pixels per point.
    /// The view's format must be the one this renderer was made for.
    pub fn draw(&mut self, view: &wgpu::TextureView, w: u32, h: u32, draws: &[Draw], scale: f32) {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        self.encode(&mut encoder, view, [w, h], draws, scale);
        self.queue.submit([encoder.finish()]);
    }

    /// Encode the cartridge's pass into a host frame on the same device.
    /// Use one renderer per pane, with at most one encode per submission:
    /// the renderer reuses its pane's uniform and instance storage.
    pub fn encode(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        [w, h]: [u32; 2],
        draws: &[Draw],
        scale: f32,
    ) {
        let mut scene = std::mem::replace(&mut self.scene, Scene::new());
        scene.build(draws, scale);
        self.paint(encoder, view, w, h, &scene);
        self.scene = scene;
    }

    fn paint(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        w: u32,
        h: u32,
        scene: &Scene,
    ) {
        if self.targets.as_ref().is_none_or(|t| t.0 != w || t.1 != h) {
            let tex = |format, usage| {
                self.device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: None,
                        size: wgpu::Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: SAMPLES,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            };
            self.targets = Some((
                w,
                h,
                tex(self.format, wgpu::TextureUsages::RENDER_ATTACHMENT),
                tex(DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT),
            ));
        }
        let c = scene.cam;
        let (sy, cy, sp, cp) = (c.yaw.sin(), c.yaw.cos(), c.pitch.sin(), c.pitch.cos());
        let eye = [
            c.target[0] + c.dist * cp * sy,
            c.target[1] + c.dist * sp,
            c.target[2] + c.dist * cp * cy,
        ];
        let vp = mul(
            perspective(
                c.fov.to_radians(),
                w as f32 / h as f32,
                0.1,
                c.dist * 6. + 50.,
            ),
            look_at(eye, c.target),
        );
        let u = Uniform {
            vp,
            eye: [eye[0], eye[1], eye[2], 0.],
            fog: [scene.sky[0], scene.sky[1], scene.sky[2], 1.],
            range: [c.dist * 1.15, c.dist * 3.2, 0., 0.],
            screen: [w as f32, h as f32, 0., 0.],
        };
        self.queue
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
        let bb: &[u8] = bytemuck::cast_slice(&scene.boxes);
        let rb: &[u8] = bytemuck::cast_slice(&scene.rects);
        let need = (bb.len() + rb.len()).max(256) as u64;
        if self.inst.as_ref().is_none_or(|(_, n)| *n < need) {
            let n = need.next_power_of_two();
            self.inst = Some((
                self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("instances"),
                    size: n,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                n,
            ));
        }
        let inst = &self.inst.as_ref().unwrap().0;
        if !bb.is_empty() {
            self.queue.write_buffer(inst, 0, bb);
        }
        if !rb.is_empty() {
            self.queue.write_buffer(inst, bb.len() as u64, rb);
        }
        let (_, _, msaa, depth) = self.targets.as_ref().unwrap();
        {
            let s = scene.sky;
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: msaa,
                    depth_slice: None,
                    resolve_target: Some(view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: s[0] as f64,
                            g: s[1] as f64,
                            b: s[2] as f64,
                            a: 1.,
                        }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.bind, &[]);
            if !scene.boxes.is_empty() {
                pass.set_pipeline(&self.boxes);
                pass.set_vertex_buffer(0, self.cube.slice(..));
                pass.set_vertex_buffer(1, inst.slice(0..bb.len() as u64));
                pass.draw(0..36, 0..scene.boxes.len() as u32);
            }
            if !scene.rects.is_empty() {
                pass.set_pipeline(&self.rects);
                pass.set_vertex_buffer(0, self.quad.slice(..));
                pass.set_vertex_buffer(
                    1,
                    inst.slice(bb.len() as u64..(bb.len() + rb.len()) as u64),
                );
                pass.draw(0..6, 0..scene.rects.len() as u32);
            }
        }
    }
}

fn buffer(device: &wgpu::Device, bytes: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    let b = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: bytes.len() as u64,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: true,
    });
    b.slice(..)
        .get_mapped_range_mut()
        .expect("mapped at creation")
        .copy_from_slice(bytes);
    b.unmap();
    b
}

/// A unit box: x and z from 0 to 1, y from 0 to 1; six faces, two triangles each, with normals.
fn cube_vertices() -> Vec<[f32; 6]> {
    let mut out = vec![];
    for axis in 0..3 {
        for side in [0f32, 1.] {
            let mut n = [0f32; 3];
            n[axis] = side * 2. - 1.;
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            for (u, v) in [(0., 0.), (1., 0.), (1., 1.), (0., 0.), (1., 1.), (0., 1.)] {
                let mut p = [0f32; 3];
                p[axis] = side;
                p[a] = u;
                p[b] = v;
                out.push([p[0], p[1], p[2], n[0], n[1], n[2]]);
            }
        }
    }
    out
}

// Column-major 4x4 matrices: just the three a camera needs.
type M = [[f32; 4]; 4];
fn mul(a: M, b: M) -> M {
    let mut r = [[0f32; 4]; 4];
    for c in 0..4 {
        for row in 0..4 {
            r[c][row] = (0..4).map(|k| a[k][row] * b[c][k]).sum();
        }
    }
    r
}
fn perspective(fovy: f32, aspect: f32, near: f32, far: f32) -> M {
    let f = 1. / (fovy / 2.).tan();
    [
        [f / aspect, 0., 0., 0.],
        [0., f, 0., 0.],
        [0., 0., far / (near - far), -1.],
        [0., 0., near * far / (near - far), 0.],
    ]
}
fn look_at(eye: [f32; 3], at: [f32; 3]) -> M {
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let norm = |a: [f32; 3]| {
        let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-6);
        [a[0] / l, a[1] / l, a[2] / l]
    };
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let f = norm(sub(at, eye));
    let s = norm(cross(f, [0., 1., 0.]));
    let u = cross(s, f);
    [
        [s[0], u[0], -f[0], 0.],
        [s[1], u[1], -f[1], 0.],
        [s[2], u[2], -f[2], 0.],
        [-dot(s, eye), -dot(u, eye), dot(f, eye), 1.],
    ]
}

impl Renderer {
    /// A renderer on the system GPU with no window, for pictures and tests.
    #[allow(
        clippy::disallowed_methods,
        reason = "a headless picture blocks its own thread on the GPU; a window draws with draw() and never waits"
    )]
    pub fn headless() -> Result<Renderer, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: None,
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        Ok(Renderer::new(
            device,
            queue,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        ))
    }

    /// Draw `draws` into a `w` by `h` RGBA picture (sRGB, rows top down).
    #[allow(
        clippy::disallowed_methods,
        reason = "a headless picture blocks its own thread on the GPU; a window draws with draw() and never waits"
    )]
    pub fn snapshot(
        &mut self,
        w: u32,
        h: u32,
        draws: &[Draw],
        scale: f32,
    ) -> Result<Vec<u8>, String> {
        let gpu = self;
        let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shot"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: gpu.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let row = w * 4;
        let padded =
            row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let rb = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (padded * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        gpu.encode(
            &mut enc,
            &tex.create_view(&Default::default()),
            [w, h],
            draws,
            scale,
        );
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &rb,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let sub = gpu.queue.submit([enc.finish()]);
        let (tx, rx) = mpsc::sync_channel(1);
        rb.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        gpu.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(sub),
                timeout: Some(Duration::from_secs(20)),
            })
            .map_err(|e| e.to_string())?;
        rx.recv_timeout(Duration::from_secs(20))
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let mapped = rb.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
        let mut out = Vec::with_capacity((row * h) as usize);
        for r in mapped.chunks_exact(padded as usize) {
            out.extend_from_slice(&r[..row as usize]);
        }
        Ok(out)
    }
}

/// Run the artifact `wasm` with no ports for `frames` frames of 1/60 s on a `w` by `h` point
/// screen and return its last frame as RGBA: the still an artifact shows where it cannot run live.
pub fn still(
    renderer: &mut Renderer,
    wasm: &[u8],
    w: u32,
    h: u32,
    frames: u32,
) -> Result<Vec<u8>, String> {
    renderer.snapshot(w, h, &still_draws(wasm, w, h, frames)?, 1.)
}

/// Run an isolated cartridge to the frame used for its still image.
pub fn still_draws(wasm: &[u8], w: u32, h: u32, frames: u32) -> Result<Vec<Draw>, String> {
    let mut cart =
        crate::Cart::new(wasm, &[], crate::Limits::default()).map_err(|e| e.to_string())?;
    cart.init().map_err(|e| e.to_string())?;
    let mut input = crate::Input {
        w: w as f32,
        h: h as f32,
        ..Default::default()
    };
    let mut draws = vec![];
    for i in 0..frames.max(1) {
        input.t = f64::from(i) / 60.;
        draws = cart
            .frame(1. / 60., &input)
            .map_err(|e| e.to_string())?
            .to_vec();
    }
    Ok(draws)
}
